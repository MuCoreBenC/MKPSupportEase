/**
 * 把折线化的刻字聚成「文本行」：记住每段的包围盒与方向，界面用真字按包围盒对齐。
 *
 * 不做 OCR。方向不靠 PCA 猜，而是用「跨行重叠 + 同行间隙」两条几何判据分别试横排与竖排 ——
 * 判据是可解释的，调不准时你在面板上改 charGap / overlap 就能看到结果。
 */
import type { Shape, TextOptions, TextPatch, TextRun } from './types.ts'

type BBox = [number, number, number, number]

const w = (b: BBox) => b[2] - b[0]
const h = (b: BBox) => b[3] - b[1]
const cx = (b: BBox) => (b[0] + b[2]) / 2
const cy = (b: BBox) => (b[1] + b[3]) / 2

/** 两个盒子在某个轴上的重叠比（相对较小的那个尺寸） */
function overlapRatio(a: BBox, b: BBox, axis: 0 | 1) {
  const lo = Math.max(a[axis], b[axis])
  const hi = Math.min(a[axis + 2], b[axis + 2])
  const span = Math.min(axis === 0 ? w(a) : h(a), axis === 0 ? w(b) : h(b))
  return span <= 0 ? 0 : Math.max(0, hi - lo) / span
}

/** 沿某轴的间隙（负数表示已经交叠） */
function gap(a: BBox, b: BBox, axis: 0 | 1) {
  return Math.max(a[axis], b[axis]) - Math.min(a[axis + 2], b[axis + 2])
}

function unite(n: number) {
  const parent = Array.from({ length: n }, (_, i) => i)
  const find = (a: number): number => {
    let r = a
    while (parent[r] !== r) r = parent[r]
    while (parent[a] !== r) {
      const next = parent[a]
      parent[a] = r
      a = next
    }
    return r
  }
  return {
    find,
    join: (a: number, b: number) => {
      const ra = find(a)
      const rb = find(b)
      if (ra !== rb) parent[rb] = ra
    },
    groups: () => {
      const map = new Map<number, number[]>()
      for (let i = 0; i < n; i += 1) {
        const r = find(i)
        const list = map.get(r)
        if (list) list.push(i)
        else map.set(r, [i])
      }
      return [...map.values()]
    },
  }
}

/** 先粗成行：只看跨行重叠 + 一个宽松的间隙上限 */
function linesAlong(boxes: BBox[], idx: number[], axis: 0 | 1, opt: TextOptions, em: number) {
  const uf = unite(idx.length)
  for (let i = 0; i < idx.length; i += 1) {
    for (let j = i + 1; j < idx.length; j += 1) {
      const a = boxes[idx[i]]
      const b = boxes[idx[j]]
      const cross: 0 | 1 = axis === 0 ? 1 : 0
      if (overlapRatio(a, b, cross) < opt.overlap) continue
      if (gap(a, b, axis) > opt.lineGap * em) continue
      uf.join(i, j)
    }
  }
  return uf.groups().map((g) => g.map((k) => idx[k]))
}

/**
 * 再按「这一行自己的字号」断句。
 * 阈值不能用全局中位数：一个汉字会拆成多个笔画连通体，全局中位数被笔画拉得很小，
 * 一句话会被切成好几段；也不能用逐对的尺寸，遇到「。」「，」这类矮标点又会缩得太小。
 */
function splitLine(boxes: BBox[], ids: number[], axis: 0 | 1, opt: TextOptions) {
  const sorted = [...ids].sort((p, q) => boxes[p][axis] - boxes[q][axis])
  const lineEm = Math.max(...sorted.map((i) => (axis === 0 ? h(boxes[i]) : w(boxes[i]))))
  const out: number[][] = []
  let cur: number[] = [sorted[0]]
  for (let k = 1; k < sorted.length; k += 1) {
    const prev = boxes[sorted[k - 1]]
    const next = boxes[sorted[k]]
    if (gap(prev, next, axis) > opt.charGap * lineEm) {
      out.push(cur)
      cur = [sorted[k]]
    } else {
      cur.push(sorted[k])
    }
  }
  out.push(cur)
  return out
}

const median = (list: number[]) => {
  if (list.length === 0) return 1
  const s = [...list].sort((a, b) => a - b)
  return s[Math.floor(s.length / 2)]
}

const bboxOf = (boxes: BBox[], ids: number[]): BBox => [
  Math.min(...ids.map((i) => boxes[i][0])),
  Math.min(...ids.map((i) => boxes[i][1])),
  Math.max(...ids.map((i) => boxes[i][2])),
  Math.max(...ids.map((i) => boxes[i][3])),
]

const round = (v: number, d = 3) => Number(v.toFixed(d))

/**
 * 就近匹配上次的文案：中心点与尺寸都接近就算同一段。
 * 换模型重跑时靠这条把文案认回来，而不是让人重新打一遍。
 */
export function applyPatches(runs: TextRun[], patches: TextPatch[] | undefined) {
  if (!patches?.length) return runs
  const used = new Set<number>()
  for (const run of runs) {
    const rc: [number, number] = [cx(run.bbox), cy(run.bbox)]
    const rw = w(run.bbox)
    const rh = h(run.bbox)
    // 容差按行高给，且必须尺寸也接近 —— 松了会把文案配到相邻那一行去
    const near = Math.max(rh * 0.6, 0.3)
    let best = -1
    let bestScore = Infinity
    patches.forEach((p, i) => {
      if (used.has(i)) return
      const dc = Math.hypot(p.match.center[0] - rc[0], p.match.center[1] - rc[1])
      if (dc > near) return
      const dw = Math.abs(p.match.size[0] - rw) / Math.max(p.match.size[0], rw, 0.01)
      const dh = Math.abs(p.match.size[1] - rh) / Math.max(p.match.size[1], rh, 0.01)
      if (dw > 0.25 || dh > 0.25) return
      const score = dc + (dw + dh) * rh
      if (score < bestScore) {
        bestScore = score
        best = i
      }
    })
    if (best < 0) continue
    const p = patches[best]
    used.add(best)
    run.text = p.text
    run.filled = p.text.length > 0
    if (p.fontSize !== undefined) run.fontSize = p.fontSize
    if (p.anchor) run.anchor = p.anchor
    if (p.rotate !== undefined) run.rotate = p.rotate
    if (p.hit !== undefined) run.hit = p.hit
  }
  return runs
}

/** 主入口：吃 glyph 图形，吐文本行（并把成员图形标成 text） */
export function buildRuns(shapes: Shape[], opt: TextOptions): TextRun[] {
  const glyphs = shapes.filter((s) => s.role === 'glyph' && !s.locked)
  if (glyphs.length === 0) return []

  const boxes: BBox[] = glyphs.map((s) => s.bbox)
  const all = boxes.map((_, i) => i)
  const em = median(boxes.map((b) => Math.max(w(b), h(b))))

  // 横排：先粗成行，再按本行字号断句；只剩一个成员的留给竖排再试
  const hLines = linesAlong(boxes, all, 0, opt, em)
  const rows: number[][] = []
  const leftover: number[] = []
  for (const line of hLines) {
    if (line.length === 1) {
      leftover.push(line[0])
      continue
    }
    for (const piece of splitLine(boxes, line, 0, opt)) {
      if (piece.length === 1) leftover.push(piece[0])
      else rows.push(piece)
    }
  }

  const vLines = linesAlong(boxes, leftover, 1, opt, em)
  const cols: number[][] = []
  const loners: number[] = []
  for (const line of vLines) {
    if (line.length === 1) {
      loners.push(line[0])
      continue
    }
    for (const piece of splitLine(boxes, line, 1, opt)) {
      if (piece.length === 1) loners.push(piece[0])
      else cols.push(piece)
    }
  }

  const runs: TextRun[] = []
  let seq = 0

  const push = (ids: number[], isVertical: boolean) => {
    const bbox = bboxOf(boxes, ids)
    const lineSize = isVertical ? w(bbox) : h(bbox)
    const symbol = ids.length === 1 && Math.max(w(bbox), h(bbox)) <= opt.symbolMax
    runs.push({
      id: `t${seq++}`,
      text: '',
      bbox: bbox.map((v) => round(v)) as BBox,
      vertical: isVertical,
      rotate: isVertical ? 90 : 0,
      fontSize: round(lineSize * opt.sizeFactor),
      runLength: round(isVertical ? h(bbox) : w(bbox)),
      anchor: symbol || ids.length === 1 ? 'middle' : 'start',
      members: ids.map((i) => glyphs[i].id),
      filled: false,
      hit: false,
      symbol,
    })
  }

  for (const g of rows) push(g.sort((a, b) => boxes[a][0] - boxes[b][0]), false)
  for (const g of cols) push(g.sort((a, b) => boxes[a][1] - boxes[b][1]), true)
  for (const i of loners) push([i], false)

  // 阅读顺序：先上后下、再左后右
  runs.sort((a, b) => a.bbox[1] - b.bbox[1] || a.bbox[0] - b.bbox[0])
  runs.forEach((r, i) => {
    r.id = `t${i}`
  })
  return runs
}

/**
 * 字号取「行高推的」与「行宽能放下的」两者较小值。
 * 只按行高推会偏大：CJK 一个字的字面高度小于 em，43 个字按 3.8mm 排要 163mm，
 * 塞进 119mm 的包围盒里就成了叠字（第一版就是这么糊的）。
 */
export function fitFontSize(run: TextRun): number {
  if (!run.text) return run.fontSize
  const ems = [...run.text].reduce((s, ch) => s + (ch.charCodeAt(0) < 0x2e80 ? 0.55 : 1), 0)
  const byLength = run.runLength / Math.max(ems, 1)
  return Number(Math.min(run.fontSize, byLength).toFixed(3))
}

/** 真字的落点：横排取左下角基线，竖排绕包围盒中心旋转 */
export function anchorOf(run: TextRun, nudge: number) {
  if (run.vertical) {
    return { x: round(cx(run.bbox)), y: round(cy(run.bbox) + nudge), rotate: run.rotate }
  }
  const x = run.anchor === 'middle' ? cx(run.bbox) : run.anchor === 'end' ? run.bbox[2] : run.bbox[0]
  return { x: round(x), y: round(run.bbox[3] + nudge), rotate: run.rotate }
}
