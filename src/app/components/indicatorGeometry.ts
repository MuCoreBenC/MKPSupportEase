/*
 * 标题栏下划线（活动页签那条 1px 指示条）的几何与「变了没有」的判据。
 *
 * 几何直接取活动页签**内容**的左右缘（图标 + 标签，两者相邻），不再读
 * `getComputedStyle` 反推内衬 —— 拖窗口时每帧少一次样式解析，结果还更贴肉眼看到的字/图标。
 */

export interface IndicatorBox {
  /** 指示条左缘相对**标题栏**左缘的像素（指示条锚在标题栏上，见 `TopTabs.module.css`） */
  x: number
  /** 指示条宽度（内容宽：文字档是标签宽，图标档是图标宽，切档时是两者之和） */
  w: number
}

/** 活动页签内容左右缘 + 标题栏左缘 → 下划线该在的位置 */
export function indicatorBox(barLeft: number, contentLeft: number, contentRight: number): IndicatorBox {
  return {
    x: contentLeft - barLeft,
    w: Math.max(0, contentRight - contentLeft),
  }
}

/**
 * 图标槽 + 标签两个盒合成「可见内容」的左右缘。
 *
 * 文字档里图标槽宽 0、图标档里标签宽 0，切档过渡里两者同时有宽度：
 * 只取**有宽度**的那一侧当边缘，下划线便与文字 / 图标严格同宽、同心。
 * 不能拿 0 宽的图标槽 `left` 当文字左缘 —— Windows WebView 上它的矩形
 * 会与实际文字盒错开一两像素，绿线就整体偏左、没有居中在字下面。
 */
export function contentEdges(
  first: { left: number; right: number; width: number },
  last: { left: number; right: number; width: number },
): { left: number; right: number } {
  return {
    left: first.width > 0 ? first.left : last.left,
    right: last.width > 0 ? last.right : first.right,
  }
}

/**
 * 数值变了才算变（默认半像素容差）。
 *
 * 拖窗口时页签宽每帧都可能动零点几像素，写进去看不出差别、却会让样式/布局失效 ——
 * 这条闸就是给那种写入用的。`prev` 不是有限数（还没量过）时一律算变。
 */
export function changedEnough(prev: number, next: number, eps = 0.5): boolean {
  return !Number.isFinite(prev) || Math.abs(next - prev) > eps
}
