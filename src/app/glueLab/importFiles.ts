import {
  gcodeNameOfMeta,
  gcodeNameOfOriginal,
  gcodeNameOfTrace,
  isOriginalName,
  pairsWith,
  pairsWithOriginal,
  pairsWithTrace,
  stemOf,
} from './files'

export type ImportRole = 'product' | 'original' | 'meta' | 'trace' | 'zip' | 'other'

export interface ImportFileLike {
  name: string
  size?: number
  lastModified?: number
}

export interface ImportCandidate<F extends ImportFileLike = File> {
  file: F
  name: string
  role: ImportRole
  group: string
  /** 这一组里最新的修改时间；列表按它倒序排 */
  groupTime: number
  checked: boolean
  note: string
}

const baseOf = (name: string): string => name.split(/[\\/]/).pop() ?? name

/** 角色只看文件名；配对判据全部复用 `files.ts`。 */
export function classifyName(name: string): ImportRole {
  const base = baseOf(name).toLowerCase()
  if (base.endsWith('.zip')) return 'zip'
  if (isOriginalName(name)) return 'original'
  if (base.endsWith('.gcode')) return 'product'
  if (base.endsWith('.json')) return 'meta'
  if (base.endsWith('.jsonl')) return 'trace'
  return 'other'
}

function groupKey(name: string, role: ImportRole): string {
  const base = baseOf(name)
  switch (role) {
    case 'product':
      return stemOf(base).toLowerCase()
    case 'original':
      return stemOf(gcodeNameOfOriginal(base) ?? base).toLowerCase()
    case 'meta':
      return stemOf(gcodeNameOfMeta(base) ?? base).toLowerCase()
    case 'trace':
      return stemOf(gcodeNameOfTrace(base) ?? base).toLowerCase()
    default:
      return base.toLowerCase()
  }
}

/**
 * 一次拖入多个文件时，按产物主干分组并默认勾选一份产物及其同名 sidecar。
 * 其余组保留在列表里让用户自己勾选，不静默丢掉。
 */
export function buildImportCandidates<F extends ImportFileLike>(
  files: readonly F[],
  currentName = '',
): ImportCandidate<F>[] {
  const candidates = files.map((file) => {
    const name = baseOf(file.name)
    const role = classifyName(name)
    return { file, name, role, group: groupKey(name, role), groupTime: 0, checked: false, note: '' }
  })
  const groups = new Map<string, ImportCandidate<F>[]>()
  const groupTimes = new Map<string, number>()
  for (const c of candidates) {
    const list = groups.get(c.group) ?? []
    list.push(c)
    groups.set(c.group, list)
    const t = c.file.lastModified ?? 0
    groupTimes.set(c.group, Math.max(groupTimes.get(c.group) ?? 0, t))
  }
  for (const c of candidates) c.groupTime = groupTimes.get(c.group) ?? 0

  const wanted = currentName === '' ? '' : groupKey(currentName, 'product')
  const anchor =
    (wanted !== '' && groups.has(wanted) ? wanted : '') ||
    [...groups.entries()].find(([, list]) => list.some((c) => c.role === 'product'))?.[0] ||
    [...groups.keys()][0] ||
    ''
  if (anchor === '') return candidates

  const list = groups.get(anchor) ?? []
  const product = list.find((c) => c.role === 'product')
  let productChecked = false
  for (const c of list) {
    if (c.role === 'product') {
      if (!productChecked) {
        c.checked = true
        c.note = '本次打开的产物'
        productChecked = true
      } else {
        c.note = '另一份产物 · 未勾选'
      }
      continue
    }
    if (c.role === 'original' || c.role === 'meta' || c.role === 'trace') {
      c.checked = true
      const paired =
        product !== undefined &&
        (c.role === 'original'
          ? pairsWithOriginal(product.name, c.name)
          : c.role === 'meta'
            ? pairsWith(product.name, c.name)
            : pairsWithTrace(product.name, c.name))
      c.note = paired
        ? '同名配对'
        : currentName !== ''
          ? '同名配对 · 补到当前产物'
          : '唯一候选 · 已勾选'
      continue
    }
    if (c.role === 'zip') {
      c.checked = true
      c.note = '压缩包'
    }
  }

  for (const c of candidates) {
    if (c.group === anchor || c.note !== '') continue
    c.note = c.role === 'product' ? '另一份产物 · 未勾选' : '不属于本次产物'
  }
  const roleOrder: Record<ImportRole, number> = {
    product: 0,
    original: 1,
    meta: 2,
    trace: 3,
    zip: 4,
    other: 5,
  }
  return candidates.sort((a, b) => {
    if (a.groupTime !== b.groupTime) return b.groupTime - a.groupTime
    if (a.group !== b.group) return a.group.localeCompare(b.group)
    if (roleOrder[a.role] !== roleOrder[b.role]) return roleOrder[a.role] - roleOrder[b.role]
    return (b.file.lastModified ?? 0) - (a.file.lastModified ?? 0)
  })
}
