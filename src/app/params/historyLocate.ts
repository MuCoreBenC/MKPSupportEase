import type { HistoryEntry, HistoryItem } from './useParams'

/**
 * 历史条目里第一个当前机型/版本能定位到的参数项。
 *
 * 一条记录可能带多项（批量操作 / 整批行）；取第一个在当前组合里有落点的项，
 * 全都找不到（例如历史来自别的机型/版本）就返回 null —— 这一行不可点击定位。
 */
export function firstLocatableItem(
  entry: HistoryEntry,
  canLocate: (key: string) => boolean,
): HistoryItem | null {
  for (const item of entry.items) {
    if (canLocate(item.key)) return item
  }
  return null
}
