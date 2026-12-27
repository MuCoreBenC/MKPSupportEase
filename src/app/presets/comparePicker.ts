/** 参数对比来源选择器的打开条件（纯函数，便于单测）。 */
export function canOpenComparePicker(
  pickedCount: number,
  availableCandidateCount: number,
  deletedCount: number,
  maxPicked = 3,
): boolean {
  if (pickedCount >= maxPicked) return false
  return availableCandidateCount > 0 || deletedCount > 0
}
