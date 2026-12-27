/*
 * 精度选项的线性方向键导航（2026-12-27）。
 *
 * 用户口径：「向右切换到下一行」—— 四个选项按 DOM 顺序线性推进，
 * Right / Down 去下一个（自然从第一行末尾跨到第二行开头），Left / Up 去上一个，
 * 到首尾停住不环绕（不「在 4 格里打转」）。Tab 不拦，跳出选项组去页脚「终止 / 确认」。
 */

/** 给定当前下标与方向键，返回下一个下标；非方向键或到边界返回 null。 */
export function linearNextIndex(
  count: number,
  index: number,
  key: string,
): number | null {
  if (count <= 0 || index < 0 || index >= count) return null
  switch (key) {
    case 'ArrowRight':
    case 'ArrowDown':
      return index + 1 < count ? index + 1 : null
    case 'ArrowLeft':
    case 'ArrowUp':
      return index - 1 >= 0 ? index - 1 : null
    default:
      return null
  }
}
