/**
 * 笔偏移对比（2026-12-24）：判断本次 X/Y/Z 相对“紧邻的上一次同预设后处理”是否变了。
 *
 * 后端只在同一份预设连续后处理时才下发 `previousOffsets`（换了预设 ⇒ null，
 * 新的第一次不标变化）；这里只做数值判定，不猜、不编。
 */
export function offsetChanged(
  current: number | undefined,
  previous: number | undefined,
): boolean {
  if (
    current === undefined ||
    previous === undefined ||
    !Number.isFinite(current) ||
    !Number.isFinite(previous)
  ) {
    return false
  }
  return Math.abs(current - previous) > 1e-9
}
