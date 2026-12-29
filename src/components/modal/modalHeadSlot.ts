/*
 * 模态框**标题栏的两个借位槽**（2026-10-10 动作槽；2026-10-17 回执槽）。
 *
 * 作者：「这个修改历史可以放到叉叉的旁边，就放到上面标题那个头部那些地方」——
 * 框里的内容要往标题栏放东西时，**用 `createPortal(node, slot)` 过来**：
 * 状态与逻辑留在原地（那颗按钮的开关、脏数据都还在它的组件里），位置借出来。
 *
 * 不在模态框里（`slot === null`）时，调用方照旧把东西渲染在原处 ——
 * 同一份代码，两种住处。
 *
 * # 两个槽，别混用
 *
 *   `ModalHeadSlotContext`      动作槽 = **按钮**（修改历史、回到已应用…），排在 `×` 左边
 *   `ModalHeadNoteSlotContext`  回执槽 = **一句状态**（已写回 / 被拦住 / 失败），排在**标题右边**
 *
 * 回执槽是作者 2026-10-17 要的：「这个我想换一个位置，在模态框的框架上面可以吗」——
 * 那句保存回执原本是内容区顶上的一行绿字，每出现一次就把参数列表往下顶一行。
 *
 * ★ 同一天晚上又挪了一次（作者：「利用起来标题旁边的空间」「文字长的话会导致换行」）：
 *   原来挂在副标题（文件名）右边，回执一长就顶着文件名与右侧动作簇。
 *   现在住在**标题那一行**的空位里 —— `.titleRow` = 标题 + 这一格，格子里
 *   `flex: 1 1 auto; min-width: 0`，里面那句永远 `nowrap + ellipsis`（全文在 `title` 上）。
 *   于是"长"只表现为省略号，不会换行、不会顶走右上的按钮。
 * ★ 三条状态（成功 / 被写值闸拦住 / 失败）**共用这一格**，只换颜色 —— 别为失败另开一处。
 */

import { createContext, useContext } from 'react'

/** 标题栏那颗**动作槽**的落点；不在框里时是 `null` */
export const ModalHeadSlotContext = createContext<HTMLElement | null>(null)

/** 标题栏那颗**回执槽**的落点（副标题右边）；不在框里时是 `null` */
export const ModalHeadNoteSlotContext = createContext<HTMLElement | null>(null)

/** 动作槽的落点；不在框里时是 `null` */
export function useModalHeadSlot(): HTMLElement | null {
  return useContext(ModalHeadSlotContext)
}

/** 回执槽的落点；不在框里时是 `null` */
export function useModalHeadNoteSlot(): HTMLElement | null {
  return useContext(ModalHeadNoteSlotContext)
}

/**
 * **这块内容是从哪一扇 Modal 里触发出来的**（2026-11-24 立、2026-12-29 升级为来源身份）。
 *
 * 放大层不再靠调用点写 `elevated` 布尔值，而是读这份来源：
 *   · `layerId` = Modal 实例的唯一身份（与 `modalSession` 的记录一一对应），
 *     宿主消失 / 隐藏时状态机据此自动收起它打开的放大层；
 *   · `priority` = 与 `modalPriority` / `modalSession` 同一套优先级，
 *     后处理那一屏（97）及其嵌套教程（98）由此认出「我是后处理内部」；
 *   · `nested` = 从另一扇框内部再打开的那一层。
 *
 * `null` = 不在任何 Modal 里（页面里直接点开的图，例如报告页俯视图）。
 */
export interface LayerOrigin {
  layerId: symbol
  priority: number
  nested: boolean
}

export const InsideModalContext = createContext<LayerOrigin | null>(null)

/** 当前组件在不在打开的 Modal 里 */
export function useInsideModal(): boolean {
  return useContext(InsideModalContext) !== null
}
