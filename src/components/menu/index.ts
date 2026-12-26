/*
 * 通用右键菜单的出口（A34）。
 *
 * 用法（三步）：
 *
 * ```tsx
 * const menu = useContextMenu<Row>()               // 1. 一个列表一个
 * <tr {...menu.triggerProps(row)}>…</tr>           // 2. 摊在行上（自带 tabIndex）
 * <ContextMenu at={menu.at} entries={entriesOf(menu.target)} onClose={menu.close} />
 * ```
 *
 * 两条硬约定：
 *
 *   1. **宿主要包在 `<FieldLayer>` 里**（菜单 portal 到这一层，z-index 与坐标基准都取自它）。
 *   2. **触发只有右键**：鼠标右键 / 触屏长按（浏览器自己转成 contextmenu）/ Shift+F10 与菜单键。
 *      不做行尾的 ⋯ 按钮 —— 同一件事两个入口只会让人猜哪个才是真的。
 *
 * 菜单本身用 Radix UI 的 Menu 原语（`@radix-ui/react-menu`）：键盘导航、焦点管理、
 * typeahead、子菜单与碰撞定位都是它那套经过验证的无障碍实现，见 `ContextMenu.tsx`。
 */

export { default as ContextMenu } from './ContextMenu'
export { useContextMenu } from './useContextMenu'
export { isSeparator } from './types'
export type {
  ContextMenuEntry,
  ContextMenuItem,
  ContextMenuPoint,
  ContextMenuSeparator,
} from './types'
export type { ContextMenuApi } from './useContextMenu'
