/*
 * **「后处理脚本怎么填」那一段教程**（2026-11-30）。
 *
 * # 它讲什么
 *
 * 切片器不会自己跑后处理：得在它的「后处理脚本」框里填一次命令，那条命令由本软件
 * 的「复制脚本」给出。普通模式下这个框是藏着的，要先开「高级」——教程的步骤就是
 * 这条路径（作者给的对照截图就是那两屏）。
 *
 * # 图（2026-11-30 到位，mac）
 *
 * 作者给的四张截图，按走法排：
 *
 *   ① `guide-bambu-advanced`  「工艺」那一行的「高级」开关
 *   ② `guide-bambu-script`    「其他」页签拉到最底的「后处理脚本」空框
 *   ③ `guide-bambu-menu`      菜单栏 →「设置…」
 *   ④ `guide-bambu-devmode`   首选项 →「其他」→「开发者模式」
 *
 * Windows 还空着（作者：「我目前先只做 mac 的，到时候 Windows 的就先占空缺出来」）——
 * 那边返回空数组，`TutorialModal` **整块图区不画、只显示文字**（不留灰块、不留裂图、
 * 不写一个字解释"图还没来"）。
 *
 * 图住**资产台账**（`presets/assets.toml` 的 `type = 'guide'`），按资产 id 拿目录里的
 * SHA 描述符（与 `openWithGuide` 同一条路）。换图 / 补 Windows 那几张都只是数据与资产
 * 的事，渲染层一行不用改。
 *
 * 以后还要往这一屏里加**测试教程**与**视频链接**（作者 2026-11-30 说的）：
 * 前者是同一份 `TutorialDef` 再加几段，后者给 `TutorialDef` 补一个链接表即可。
 */

import type { CatalogAsset, RuntimeCatalogFile } from '../../api/contract'
import { t } from '../../i18n'
import type { StringKey } from '../../i18n'
import { PLATFORM } from '../../hooks/usePlatform'
import { buildGuideIndex, guideImageSourceOf } from '../assets/guideAsset'
import type { GuideFigureSpec } from './GuideImage'

/** 一步：正文 + 可选的一句小字（"普通模式看不到这一项"这种） */
export interface TutorialStep {
  text: StringKey
  note?: StringKey
}

/** 一段教程的形状（标题 / 开头一句 / 编号步骤 / 末尾一句补充） */
export interface TutorialDef {
  title: StringKey
  lead: StringKey
  steps: readonly TutorialStep[]
  /** 步骤之后的一句补充（可选） */
  note?: StringKey
}

/** 当前这一段教程 */
export const POSTPROC_TUTORIAL: TutorialDef = {
  title: 'postproc.guide.title',
  lead: 'postproc.guide.lead',
  steps: [
    { text: 'postproc.guide.s1' },
    { text: 'postproc.guide.s2', note: 'postproc.guide.s2note' },
    { text: 'postproc.guide.s3' },
    { text: 'postproc.guide.s4' },
  ],
  note: 'postproc.guide.dev',
}

/** 耗材情形那一段教程（图先占位，等截图到位后填 `materialTutorialFigures`） */
export const MATERIAL_TUTORIAL: TutorialDef = {
  title: 'postproc.material.guide.title',
  lead: 'postproc.material.guide.lead',
  steps: [
    { text: 'postproc.material.guide.s1' },
    { text: 'postproc.material.guide.s2' },
  ],
}

/** 教程图现在还没有：返回空数组，教程框只显示文字，不留灰块 */
export function materialTutorialFigures(): readonly GuideFigureSpec[] {
  return []
}

/** 图还没到（Windows 那一侧）。**同一个数组**：调用方每次渲染都拿它，不必记引用 */
const NO_FIGURES: readonly GuideFigureSpec[] = []

/**
 * 这一段的四页（资产 id + 这页在说什么）。
 *
 * 顺序 = 教程的走法：先「高级」，再「后处理脚本框」，然后才是首选项那条（菜单 →
 * 开发者模式）。名字只在这个文件里用，台账那边叫什么都行。
 */
const PAGES: readonly { id: string; alt: StringKey }[] = [
  { id: 'guide-bambu-advanced', alt: 'postproc.guide.altAdvanced' },
  { id: 'guide-bambu-script', alt: 'postproc.guide.altScript' },
  { id: 'guide-bambu-menu', alt: 'postproc.guide.altMenu' },
  { id: 'guide-bambu-devmode', alt: 'postproc.guide.altDevmode' },
]

/**
 * 这一段的图（一页一张，可翻页、点开可放大）。
 *
 * 取不到的页**直接跳过**（catalog 还没换新 / 少了那条资产）—— 返回空数组不是"忘了写"：
 * 渲染层据此整块不画图区，只留文字。
 */
export function postprocTutorialFigures(
  assets: CatalogAsset[],
  files: RuntimeCatalogFile[],
  lqip: Record<string, string>,
): readonly GuideFigureSpec[] {
  if (PLATFORM !== 'macos') return NO_FIGURES
  const index = buildGuideIndex(assets, files, lqip)
  const pages: GuideFigureSpec[] = []
  for (const page of PAGES) {
    const image = guideImageSourceOf(index, page.id)
    if (image === null) continue
    pages.push({
      light: image,
      dark: image,
      alt: t(page.alt),
      marks: [],
      /* 台账那条 `path` 是成品图：框已经在像素里，不叠画 */
      rendered: true,
    })
  }
  return pages
}
