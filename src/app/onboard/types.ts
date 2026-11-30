/*
 * 应用内引导（onboarding）的**契约**：一趟引导 = 一串步骤，每一步只认一颗按钮。
 *
 * # 为什么只有"点中目标"这一种推进方式
 *
 * 作者 2026-11-30：「用户是点了我们指定的它这个按钮才消失，他点其他的都可以在」。
 * 所以推进判据不是"点了一下"，而是"点击落在这个锚点元素上"；提示条本身**不吃鼠标**
 * （整层 `pointer-events: none`），用户该怎么操作还怎么操作。
 *
 * # 锚点是一把钥匙，不是一个选择器
 *
 * 宿主在目标按钮上挂 `data-tour="<anchor>"`，这里只写那把钥匙。
 * 以后加引导 = 注册表加一条 + 目标挂一把钥匙，**不写页面逻辑**（没有"第几步该指哪儿"
 * 这种散在页面里的判断）。
 */

import type { StringKey } from '../../i18n'

/** 一步 */
export interface TourStep {
  /** 目标元素上的 `data-tour` 值（全站唯一一把钥匙） */
  anchor: string
  /** 提示正文的字典键（渲染处 `tr(...)`，换语言同帧换字） */
  text: StringKey
  /**
   * 推进方式。**只有点击目标这一种** —— 见文件头。
   * 留成字段是为了以后真有"看完点下一步"的场合时不必改结构。
   */
  advance: 'click'
  /**
   * 提示条想贴目标的哪一边（放不下会自动翻边，见 `placement.ts`）。
   * 不写 = 按 右 → 左 → 下 → 上 找第一个放得下的。
   */
  side?: 'right' | 'left' | 'bottom' | 'top'
  /**
   * **同一站按目标的状态换一句话**：锚点元素带 `data-tour-variant="<字>"` 时用
   * `variants[<字>]` 顶掉 `text`；没有这一档就仍用 `text`。
   *
   * 为什么要它：「从云端获取」那颗按钮，本机**已有缓存**和**还没下载**是两种事 ——
   * 提示还写"还没下载"就是撒谎（作者 2026-11-30 当场指出）。状态在宿主组件里，
   * 所以由宿主写在锚点身上，引导层只负责按字取句。
   */
  variants?: Record<string, StringKey>
}

/** 一趟引导 */
export interface TourDef {
  id: string
  steps: readonly TourStep[]
}

/** 这一趟走到哪儿了（存 localStorage；读坏了按"还没开始"处理） */
export interface TourProgress {
  /** 当前第几步（0 起） */
  step: number
  /** 走完了（这一趟以后不再出现，直到在设置里重新打开） */
  done: boolean
}
