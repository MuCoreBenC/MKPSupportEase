/*
 * 无稀疏层图示共用的纯判据（俯视 / 侧面 / 高度对比三视图都用得到）。
 */
import type { StringKey } from '../../i18n'

/** 碰撞部件 → 文案键；未知部件返回 `null`，由调用方原样显示。 */
export function partKey(part: string | null | undefined): StringKey | null {
  switch (part) {
    case 'nozzle':
      return 'compact.part.nozzle'
    case 'toolhead':
      return 'compact.part.toolhead'
    case 'rod':
      return 'compact.part.rod'
    case 'lid':
      return 'compact.part.lid'
    default:
      return null
  }
}

/** 位移量：两点相同（含缺省）时返回 `null`，不画「旧→新」箭头/虚框。 */
export function shiftOf(
  from: readonly [number, number],
  to: readonly [number, number] | null | undefined,
): [number, number] | null {
  if (to == null) return null
  const dx = to[0] - from[0]
  const dy = to[1] - from[1]
  if (dx === 0 && dy === 0) return null
  return [dx, dy]
}
