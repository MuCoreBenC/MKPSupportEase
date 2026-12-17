/*
 * 右键菜单的形状（A34）。
 *
 * # 支持二级子菜单（Hover Intent + 安全三角 + 点击钉住）
 *
 * 菜单项可以带 `submenu` 子项列表；子菜单向右展开、右侧放不下时翻到左侧。
 * 悬停展开的按安全走廊决定去留；点击或键盘展开的钉住，鼠标移开不收。
 * 几何判据见 `menuGeometry.ts`。
 *
 * # 禁用一定带原因
 *
 * `disabled` 不是布尔，是**那句话**。灰一个项不说为什么，用户只会以为坏了 ——
 * 「云端文件不能改名，复制一份再改」这种话必须显示出来，所以类型上就不给「只灰不说」的余地。
 *
 * # 二次确认**不在**菜单里（2026-10-20 改判）
 *
 * 不可逆的动作（删除）仍要先问一句，但问句不归菜单管：确认框是调用方的**居中模态框**
 * （预设页的 `removeAsk`）。原因是菜单里那一层只能摆在鼠标落点上（它没有别的位置可去），
 * 而它又"点外面不关" —— 作者原话：「这个点开了之后，我右键在哪里，它就跟随在哪里了，
 * 就点不出右键菜单了」。所以类型里只有 `danger`（红字），确认话术由调用方自己持有。
 *
 * # 图标：预设页的菜单项每一项都挂
 *
 * `icon` 在类型上仍可选 —— 菜单组件是共用的，别的调用方可以有例外；预设页三张表
 * （MKP 本地 / MKP 云端 / 切片器）的每一项都给。图标槽恒占宽（见 `ContextMenu`
 * 的 `.ico`），所以条件项来不来都不会让行左缘参差。
 */

import type { IconName } from '../Icon'

/** 一个菜单项。`onSelect` 由调用方闭包好当前那一行，组件不碰业务数据 */
export interface ContextMenuItem {
  id: string
  label: string
  /**
   * 左边那枚图标。**省略 = 这一项确定不挂**（见文件头"挂的与不挂的交替"），
   * 不是"忘了挂"。名字取自 `components/Icon` 那张表，两边一处也不重复定义。
   */
  icon?: IconName
  /** **为什么不能点**。有值 = 禁用，这句话会显示在 title 里 */
  disabled?: string
  /** 红字。不可逆的动作才给（确认框由调用方自己弹，见文件头） */
  danger?: boolean
  /** 子菜单：有值则悬停/方向键向右打开这一层子项，自身 `onSelect` 不执行 */
  submenu?: ContextMenuEntry[]
  onSelect: () => void
}

/** 分隔线。写成对象而不是 `null`，是为了让 `entries.map` 不用先过滤 */
export interface ContextMenuSeparator {
  separator: true
}

export type ContextMenuEntry = ContextMenuItem | ContextMenuSeparator

export function isSeparator(e: ContextMenuEntry): e is ContextMenuSeparator {
  return 'separator' in e
}

/** 打开的位置。**视口坐标** —— 换算成层内坐标的活在 ContextMenu 里做 */
export interface ContextMenuPoint {
  x: number
  y: number
}
