/*
 * 手动刷新云端目录 —— 全站唯一内核（预设页那颗胶囊、「打开模型」框左下那颗圆钮共用）。
 *
 * 判据与自动巡检 `checkBootstrapOnce` 完全同源：
 *   - **只比目录这一代**（`checkRemoteUpdate`：`revision` 内容指纹 + `publishTag`
 *     发布身份，任一前进 = 有新目录），不碰任何模型 / 预设文件；
 *   - 有变化且读得懂才 `applyRemoteUpdate` —— 换的是**本地那一份 catalog**（旧目录自动归档），
 *     **绝不自动下载任何模型 / 预设文件**；
 *   - 远端这一代读不懂（`readable === false` 或 `applyRemoteUpdate` 抛回 `NOT_SUPPORTED`）：
 *     **不换目录、不报错**，只把结局报成 `unreadable`，由调用方去开「需升级」那句；
 *   - 其余失败照抛给调用方，不在这里吞。
 *
 * 两处外观不同（预设页是往左展开的胶囊并带回执文案；打开模型框是固定宽度的圆钮、
 * 只转图标），但**内核与状态机共用这一份**，不写第二套判据。
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import { api } from '../../api'
import { isAppError } from '../../api/contract'
import { catalogMutated } from '../state/deliveryState'

export type CatalogRefreshResult = 'same' | 'synced' | 'unreadable'
export type RefreshPhase = 'idle' | 'busy' | 'same' | 'synced' | 'failed'

/** 回执在胶囊上留多久再收回图标（与预设页原值一致） */
export const REFRESH_HOLD_MS = 4000

/** 去重窗口：10 秒内再点只重演云端这边的结果，不再问云端；本地那半仍每次重读 */
const REFRESH_DEDUPE_MS = 10_000

/** 「检查中…」至少留这么久才许换成结果（本地常常几十毫秒就回来，太早换字会抖） */
const REFRESH_MIN_BUSY_MS = 420

/**
 * 刷新内核：向云端要一次目录，只比这一代、读得懂才换，绝不下载任何文件。
 * 全部调用点都走这一条，判据只有这一处。
 */
export async function refreshRemoteCatalog(): Promise<CatalogRefreshResult> {
  const check = await api.checkRemoteUpdate()
  if (check.upToDate) return 'same'
  if (!check.readable) return 'unreadable'
  try {
    await api.applyRemoteUpdate()
  } catch (e: unknown) {
    if (isAppError(e) && e.code === 'NOT_SUPPORTED') return 'unreadable'
    throw e
  }
  /* 目录换代：广播给别的页（runtime catalog / 打开模型缓存对照实时重读） */
  catalogMutated()
  return 'synced'
}

interface Options {
  /** 与云端并行、每次都跑的本地重读（预设页扫盘 + 已放入；打开模型框重读这份模型对照） */
  local: () => Promise<unknown>
  /** 云端那一趟（预设页走含本页重读的 `refreshCatalog`，打开模型框直接走 `refreshRemoteCatalog`） */
  cloud: () => Promise<CatalogRefreshResult>
  /** 失败原因由调用方决定放哪（预设页进页脚 note；打开模型框进标题右边 HeadNote） */
  onFailure?: (e: unknown) => void
}

/** 刷新按钮共用的状态机：busy 防重入、去重窗口、代次守卫、回执停留 */
export function useCatalogRefresh({ local, cloud, onFailure }: Options) {
  const [phase, setPhase] = useState<RefreshPhase>('idle')
  const holdRef = useRef(0)
  const startRef = useRef(0)
  const lastRef = useRef<{ at: number; outcome: 'same' | 'synced' } | null>(null)
  const genRef = useRef(0)
  const optsRef = useRef({ local, cloud, onFailure })
  optsRef.current = { local, cloud, onFailure }

  const stopHold = useCallback(() => window.clearTimeout(holdRef.current), [])
  /** 到期把回执收回图标；点空白 / 指针进入胶囊时也可由调用方提前调 */
  const hold = useCallback(
    (ms: number = REFRESH_HOLD_MS) => {
      stopHold()
      holdRef.current = window.setTimeout(() => setPhase('idle'), ms)
    },
    [stopHold],
  )

  const run = useCallback((): void => {
    const o = optsRef.current
    /* 检查中不许再点；回执那一档可以点（再问一遍，旧那趟按代次作废） */
    if (phase === 'busy') return
    stopHold()
    const now = performance.now()
    startRef.current = now
    const afterMin = (fn: () => void): void => {
      const elapsed = performance.now() - startRef.current
      window.clearTimeout(holdRef.current)
      holdRef.current = window.setTimeout(fn, Math.max(0, REFRESH_MIN_BUSY_MS - elapsed))
    }

    /* 云端那半在去重窗口内复用上次成功结局；本地那半每次都重读 */
    const cached = lastRef.current
    const reuse = cached !== null && now - cached.at < REFRESH_DEDUPE_MS
    const cloudRun = reuse ? Promise.resolve(cached.outcome) : o.cloud()
    const gen = ++genRef.current
    setPhase('busy')
    void Promise.all([o.local(), cloudRun]).then(
      ([, outcome]) => {
        if (gen !== genRef.current) return
        if (outcome === 'unreadable') {
          lastRef.current = null
          afterMin(() => setPhase('idle'))
          return
        }
        if (!reuse) lastRef.current = { at: performance.now(), outcome }
        afterMin(() => {
          setPhase(outcome)
          hold()
        })
      },
      (e: unknown) => {
        if (gen !== genRef.current) return
        /* 失败不进去重窗口：再点就是要真重试 */
        lastRef.current = null
        o.onFailure?.(e)
        afterMin(() => {
          setPhase('failed')
          hold(REFRESH_HOLD_MS + 800)
        })
      },
    )
  }, [phase, stopHold, hold])

  /** 点空白 / 点别处时立刻收回回执（仅回执档会被调用方监听） */
  const reset = useCallback((): void => {
    stopHold()
    setPhase('idle')
  }, [stopHold])

  /* 卸载时把定时器带走 */
  useEffect(() => () => window.clearTimeout(holdRef.current), [])

  return { phase, run, reset }
}
