/**
 * 主页签 —— 界面结构数据，属于应用本身，不属于 API mock。
 *
 * 试验场里这份表活在 `src/mock/mkpFull.ts` 的 `tabs`，再由 v023 的 `AppV023.tsx` 做两处覆盖。
 * 那边不敢直接改 mock：同一份 `tabs` 被 #5…#21 全部老稿引用，改了老稿的标题栏就跟着变、
 * 回头对比稿子不算数。产品仓只有一个界面，所以覆盖直接落到这张表里，不再分两层。
 *
 * 保留的覆盖：第一页叫「首页」不叫「机型」——它已经是五步向导的入口与总览，
 * "机型"只是第一步要选的东西。路由 id 仍是 `machine`（不改 id：改它会连带动 `App.tsx`
 * 的落地页判断）。（曾经还有一处图标覆盖 —— 首页换小房子、设置换真齿轮；mini 档页签
 * 图标 2026-10-04 整个退役，`icon` 字段随之撤掉。）
 *
 * 「客户端接发布包」这一轮加了「BBS 预设」一条 —— 顺序照试验场 A40 的顶栏：
 * - **工艺**（`bbs`）：Bambu Studio 工艺预设查看器。它有两个入口，另一个是预设页右键
 *   菜单里那一项（跨页带目标文件名，见 `App.tsx` 的 `pendingBbs`）。
 *   页签只叫「工艺」（2026-10-13 作者口径）：**路由 id 仍是 `bbs` 不改** —— 它连着
 *   `App.tsx` 的落地页判断与预设页右键的跨页跳转。
 * - **同步**（`sync`）原来也在这张表里（说明书自动同步 + 「获取预设」）—— 2026-10-02
 *   作者裁决**整页退役**：普通用户完全不需要"同步"这个概念（catalog 随包走、更新是
 *   内部机制），数据源配置降级成设置页里的开发后门。
 * - **参数**（`params`）**2026-10-09 整页退场**：参数是"某一份预设的属性"，不是一块
 *   常驻的工作台 —— 它已经能**从预设那一行右键「打开参数」进去**（`PresetParamsModal`，
 *   里面就是同一个 `PageParams`）。顶栏再留一个"参数"页签，用户点进去还得先挑一份，
 *   与"右键这一份改这一份"是同一条路的两个入口，留一个就够。导航只剩 6 条。
 */
import type { StringKey } from '../../i18n'

/**
 * 页签的 `label` 是**字典键**（2026-10-25 起），不是句子。
 *
 * ★ 为什么不能直接放句子：这张表是模块级常量，求值一次就冻住 —— 放中文就永远是中文。
 *   渲染时由 `TopTabs` 用 `useT()` 取当前语言的那一份（语言一换，页签同帧换字）。
 * ★ `id` 仍是路由真值（`machine` / `preset` / …），**不随语言变**。
 */
export interface Tab {
  id: string
  label: StringKey
}

export const tabs: Tab[] = [
  { id: 'machine', label: 'tabs.home' },
  { id: 'preset', label: 'tabs.presets' },
  { id: 'files', label: 'tabs.files' },
  { id: 'calib', label: 'tabs.calib' },
  { id: 'bbs', label: 'tabs.bbs' },
  { id: 'report', label: 'tabs.report' },
  { id: 'settings', label: 'tabs.settings' },
]
