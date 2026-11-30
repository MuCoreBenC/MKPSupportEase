/*
 * **「后处理脚本怎么填」那一段教程**（2026-11-30）。
 *
 * # 它讲什么
 *
 * 切片器不会自己跑后处理：得在它的「后处理脚本」框里填一次命令，那条命令由本软件
 * 的「复制脚本」给出。普通模式下这个框是藏着的，要先开「高级」——教程的步骤就是
 * 这条路径（作者给的对照截图就是这两屏）。
 *
 * # 图为什么是空的
 *
 * 作者 2026-11-30：「我目前先只做 mac 的，到时候 Windows 的就先占空缺出来」——
 * 先落文案与结构，截图随后补。**缺图时整块图区不画、只显示文字**（与
 * `GuideImageModal` 同一条规矩：不留灰块、不留裂图、不写一个字解释"图还没来"）。
 *
 * 作者已经攒了四张 mac 截图（他会在工作台「标注台」里画框）：① 左侧「工艺」那一行的
 * 「高级」开关 ② 「其他」页签拉到最底的「后处理脚本」空框 ③ 首选项 →「其他」→
 * 「开发者模式」 ④ 菜单栏「设置…」。到齐之后按下面这条路径进代码：
 *
 * 走 `.3mf 打开方式` 那处**同一条取图路径**：截图原图与标注源稿住
 * `presets/assets/guides/`，台账里登记成 `type = 'guide'` 的资产并归一个组；
 * 这里按"当前平台 + 组"取这几页（浅 / 深各一张，`GuideFigureSpec`），
 * 多页由 `TutorialModal` 页脚的 ‹ n/m › 翻。
 * ⇒ 换图、补 Windows 那几张都只是数据与资产的事，**渲染层一行不用改**。
 *
 * 以后还要往这一屏里加**测试教程**与**视频链接**（作者 2026-11-30 说的）：
 * 前者是同一份 `TutorialDef` 再加几段，后者给 `TutorialDef` 补一个链接表即可。
 */

import type { StringKey } from '../../i18n'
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

/** 图还没到（见文件头）。**同一个数组**：调用方每次渲染都拿它，不必记引用 */
const NO_FIGURES: readonly GuideFigureSpec[] = []

/**
 * 这一段的图（一页一张，可翻页、点开可放大）。
 *
 * ★ **现在两个平台都返回空** —— 作者的截图还没出（见文件头）。返回空数组不是"忘了写"：
 *   渲染层据此整块不画图区，只留文字。
 */
export function postprocTutorialFigures(): readonly GuideFigureSpec[] {
  return NO_FIGURES
}
