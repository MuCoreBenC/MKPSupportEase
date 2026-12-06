/*
 * 引导图的**本进程缓存**（2026-12-06）。
 *
 * # 为什么还要这一层
 *
 * 后端的磁盘缓存一直在（`assets-cache/<sha256>`，按内容寻址、**没有 TTL**）：
 * 同一张图再问一次不会重新下载，只是读盘 + 一趟 IPC。可界面每次挂载都从「等待取图」
 * 重新开始，于是"已经下载过一遍、翻页翻回来还是先闪一下"——作者看见的就是这个。
 *
 * 这里记一层的意义只有一件事：取回来一次，这一趟运行里再画就**同步**有图。
 * 不落盘、不跨进程，退出即失效（磁盘那份该是唯一的长久缓存）。
 *
 * 只记**当前这一版**（目录 SHA 对得上的那串字节）；"上次那张"（stale）不进缓存 ——
 * 它只是兜底，不是这一版。
 */

import { api } from '../../api'
import type { AssetState } from '../../api/contract'
import type { CloudGuideImage, GuideImageSource } from '../assets/guideAsset'

export type GuidePhase = 'loading' | 'ready' | 'failed' | 'stale'

/** 一张引导图此刻该画什么 */
export interface GuideDisplay {
  phase: GuidePhase
  /** 真正画出来的图（成品 / 旧缓存）。`null` 时只摆一小块等待位。 */
  src: string | null
  /** 这一张是**刚取到**的（loading → ready）：给它一次淡入；缓存直接命中的不淡 */
  fresh: boolean
}

/** `sourceKey` → 当前这一版的 data URL */
const READY = new Map<string, string>()

/** 正在路上的同一张（翻页来回点只发一趟） */
const INFLIGHT = new Map<string, Promise<AssetState>>()

/** 预热已经试过（失败的不自动重打 —— 重试是用户那一下按钮的事） */
const TRIED = new Set<string>()

/** 这一张的缓存身份：同一个 id 换了一版（SHA 变了）就是另一张 */
export function sourceKeyOf(source: GuideImageSource): string {
  return typeof source === 'string' ? `url:${source}` : `cloud:${source.assetId}:${source.sha256}`
}

/** 内存里有没有这一版 */
export function hasLoaded(source: GuideImageSource): boolean {
  return typeof source !== 'string' && READY.has(sourceKeyOf(source))
}

/** 还没取到的那一张从什么开始画：内存里有过就直接是图，没有才是等待位 */
export function displayFor(source: GuideImageSource): GuideDisplay {
  if (typeof source === 'string') return { phase: 'ready', src: source, fresh: false }
  const hit = READY.get(sourceKeyOf(source))
  return hit === undefined
    ? { phase: 'loading', src: null, fresh: false }
    : { phase: 'ready', src: hit, fresh: false }
}

/** 取一张云端图（同一张并发只发一趟） */
function fetchGuide(source: CloudGuideImage): Promise<AssetState> {
  const key = sourceKeyOf(source)
  const running = INFLIGHT.get(key)
  if (running !== undefined) return running
  const task = api.loadGuideAsset(source.assetId)
  INFLIGHT.set(key, task)
  void task.then(
    () => INFLIGHT.delete(key),
    () => INFLIGHT.delete(key),
  )
  return task
}

/** 后端给的状态 → 这一张画什么（成功的那一版顺手记进内存缓存） */
export function displayOf(source: CloudGuideImage, state: AssetState): GuideDisplay {
  if (state.dataUrl !== null) {
    if (state.sha256 === source.sha256) READY.set(sourceKeyOf(source), state.dataUrl)
    return { phase: 'ready', src: state.dataUrl, fresh: true }
  }
  if (state.staleDataUrl !== null) {
    return { phase: 'stale', src: state.staleDataUrl, fresh: true }
  }
  return { phase: 'failed', src: state.bundledUrl, fresh: false }
}

/** 取一张图并顺手记进内存缓存（失败照常抛，调用方决定怎么收） */
export function loadGuideImage(source: CloudGuideImage): Promise<GuideDisplay> {
  return fetchGuide(source).then((state) => displayOf(source, state))
}

/**
 * 预热：一屏里会翻到的几张图一次取回来。
 *
 * 已经取过 / 正在取 / 试过且失败的都只是一次查表 —— 所以调用方跟着渲染重跑也没代价。
 * 失败什么都不做：翻到那一页时照常走它自己的等待位与重试。
 */
export function prefetchGuideImages(sources: readonly GuideImageSource[]): void {
  for (const source of sources) {
    if (typeof source === 'string') continue
    const key = sourceKeyOf(source)
    if (READY.has(key) || INFLIGHT.has(key) || TRIED.has(key)) continue
    TRIED.add(key)
    void fetchGuide(source).then(
      (state) => {
        if (state.dataUrl !== null && state.sha256 === source.sha256) READY.set(key, state.dataUrl)
      },
      () => {
        /* 预热失败不打扰任何人 */
      },
    )
  }
}
