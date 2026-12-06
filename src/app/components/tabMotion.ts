/*
 * 标题栏页签「文字 ↔ 图标」那一档的动画常量与回滞判据。
 *
 * 判据只有这一份：`TopTabs` 量出文字需要多宽、页签条有多少可用宽度，再问这里
 * 该不该收成图标；CSS 那边的时长也读这里（同一个数，改一处）。
 */

/** 文字 / 图标互切的时长（毫秒）—— 标签收起、图标展开、内衬变化都走这一条 */
export const TAB_MORPH_MS = 240

/**
 * 从图标切回文字要多出的余量（px）。
 *
 * 图标比文字窄：不收这一档的话，窗口拖到阈值附近会出现「切成图标 ⇒ 文字又放得下 ⇒
 * 切回文字 ⇒ 又放不下」的来回闪。留着它，阈值两侧各走各的，拖过去只切一次。
 */
export const TAB_ICON_SLACK = 24

/**
 * 这一档现在该不该用图标。
 *
 * - 当前是文字档：文字放不下（超过可用宽度 1px 的容差）⇒ 切图标；
 * - 当前是图标档：要多出 [`TAB_ICON_SLACK`] 的余量才切回文字；
 * - 量不出来（0 / NaN / 负数）⇒ 保持现状，不拿一个假数改档。
 */
export function nextIconMode(need: number, avail: number, current: boolean): boolean {
  if (!Number.isFinite(need) || !Number.isFinite(avail) || avail <= 0) return current
  if (current) return !(need + TAB_ICON_SLACK <= avail)
  return need > avail + 1
}
