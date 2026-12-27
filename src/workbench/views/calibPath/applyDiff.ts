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

const RING_LABELS: Record<string, string> = {
  ringGrid: '圆环阵列',
  centerX: '阵列中心 X（mm）',
  centerY: '阵列中心 Y（mm）',
  columns: '列数',
  rows: '行数',
  spacing: '间距（mm）',
  radius: '胶圈半径（mm）',
  fillGap: '内部填充间距（mm，0=只画外圈）',
  offsetStepX: 'X 偏移步距（mm）',
  offsetStepY: 'Y 偏移步距（mm）',
  segments: '圆分段数',
  order: '顺序',
  start: '起点',
}

export const ringLabel = (key: string): string => RING_LABELS[key] ?? key

const RECT_LABELS: Record<string, string> = {
  rectGlue: '矩形涂胶参数',
  rectW: '矩形宽（路径外框 mm）',
  rectH: '矩形高（路径外框 mm）',
  count: '槽位总数（含预留）',
  centerX: '中心 X（中间矩形 0 点 mm）',
  centerY: '中心 Y（中间矩形 0 点 mm）',
  pitch: '基准间距（垫块中心距 mm）',
  offsetStep: '每列偏移步距（= 精度 mm）',
  reserveRight: '最右槽位预留',
  loopInset: '内圈内缩（mm）',
  fillInset: '填充内缩（mm）',
  fillStep: '填充步距（mm）',
}

export const rectLabel = (key: string): string => RECT_LABELS[key] ?? key

export const ringValue = (value: string): string => {
  if (value === 'shortest') return '最短路径'
  if (value === 'row') return '按行'
  if (value === 'col') return '按列'
  if (value === 'center') return '中心环'
  if (value === 'first') return '第一环'
  return value
}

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
