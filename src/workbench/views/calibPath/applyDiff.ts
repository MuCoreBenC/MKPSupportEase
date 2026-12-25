/**
 * 校准路径「应用为正式配置」的展示用纯逻辑（不碰盘、不调 IPC）：
 * 坐标 / 哈希格式化、差异行文案、走法字段中文名。
 */
import type { CalibStroke, CalibStrokeChange } from '../../api'

export const fmtNum = (v: number): string =>
  Number.isInteger(v) ? v.toFixed(1) : String(Number(v.toFixed(3)))

export const strokeCoords = (s: CalibStroke): string =>
  `(${fmtNum(s.x1)}, ${fmtNum(s.y1)}) → (${fmtNum(s.x2)}, ${fmtNum(s.y2)})`

export type ChangeKind = 'add' | 'del' | 'edit'

export const changeKind = (c: CalibStrokeChange): ChangeKind =>
  !c.before ? 'add' : !c.after ? 'del' : 'edit'

export const changeKindLabel = (kind: ChangeKind): string =>
  kind === 'add' ? '新增' : kind === 'del' ? '删除' : '修改'

const WALK_LABELS: Record<string, string> = {
  strokeOffsets: '偏移趟次（mm）',
  roundTrip: '来回（画去再画回）',
  plungeRightAngle: '直角落笔',
  liftZ: '抬笔高度（mm）',
  noDwell: '无等待（不写 G4）',
}

export const walkLabel = (key: string): string => WALK_LABELS[key] ?? key

export const walkValue = (value: string): string => {
  if (value === 'true') return '开'
  if (value === 'false') return '关'
  if (value.startsWith('[') && value.endsWith(']')) {
    const inner = value.slice(1, -1).trim()
    return inner ? `${inner} mm` : '空（回退单线来回）'
  }
  return value
}

export const shortSha = (sha: string | null | undefined, n = 8): string => {
  if (!sha) return '—'
  return sha.length <= n ? sha : `${sha.slice(0, n)}…`
}
