/*
 * 涂胶段的分组（试验台口径）。
 *
 * 内核里有两档（`crates/postprocess/src/postproc/pass1/glue_group.rs`）：
 *   · `global` —— [`groupSegmentsGlobal`]，组 bbox 迭代聚类，产物的默认档；
 *   · `kernel` —— [`groupSegments`]，逐条复刻 `group_consecutive_segments`。
 * 下面两段必须与 Rust 那边同判据：改一处就要同时改另一处。
 *
 * 内核那边（`crates/postprocess/src/postproc/pass1/model_iface.rs`）是：
 *   按 `;ZJUMP_START` 切段 → **顺序**扫一遍，每段只跟「当前组累积 bbox」比：
 *     · bbox IoU > 0            → 并入
 *     · 否则 bbox 间隙 < 2mm    → 并入
 *     · 否则                    → 开新组
 *
 * 三个不能改的口径：
 *   · 顺序合并，不是全局聚类 —— 新段只跟当前组的并集 bbox 比，不看后面；
 *   · 间隙是 `max(gapX, gapY)`（切比雪夫），不是欧氏距离；
 *   · `< 2.0` 与 `> 0.0` 都是严格比较，退化 bbox 的 IoU 记 0。
 *
 * 产物坐标是笔尖偏移之后的喷嘴坐标，与内核 iface 只差一个平移；IoU 与间隙
 * 都不受平移影响，所以可以直接拿产物坐标分组。
 */

import type { BBox, GroupMark, LabBlock } from './parse'
import type { Point } from './parse'

/** 一个连续落笔段：`LabBlock.segments` 里的一段，配上几何与长度 */
export interface SegInfo {
  /** 段在这一块里的下标，与 `LabBlock.segments` 对齐 */
  index: number
  /** 段首那条移动在产物里的 0 基行号 */
  firstLine: number
  /** 折线顶点，首尾相接；长度按相邻两点欧氏距离累加 */
  points: Point[]
  bbox: BBox
  /** 单段涂胶长度（mm），不含空走 */
  lengthMm: number
}

/** 这一段为什么会并进当前组（首段没有原因） */
export type JoinReason =
  | { kind: 'first' }
  /** 与当前组的并集 bbox 重叠 */
  | { kind: 'iou' }
  /** 与当前组的并集 bbox 间隙小于阈值（切比雪夫，mm） */
  | { kind: 'gap'; mm: number }
  /** 落在同一片支撑面上（按模型层归属，不看段间距） */
  | { kind: 'surface' }
  /** 不落在任何支撑面上（涂到模型外/悬空） */
  | { kind: 'outside' }
  /** 按产物里的组注释归到同一组 */
  | { kind: 'annotation' }

export interface SegGroup {
  /** 从 0 开始的组号，与绘制颜色一一对应 */
  index: number
  /** 成员在 `SegInfo[]` 里的下标，顺序与 G-code 一致 */
  members: number[]
  /** 与 `members` 等长：每段并入时的依据 */
  reasons: JoinReason[]
  /** 组的并集 bbox */
  bbox: BBox
  /** 组内所有段长度之和（mm） */
  lengthMm: number
  /** 这一组没有落在任何支撑面上（涂到模型外/悬空） */
  outside?: boolean
  /** 注释档：这一组的涂胶速度（mm/min）与组末等待（ms） */
  feedMmMin?: number | null
  waitMs?: number
}

/** 该层一片支撑面的范围（按模型对象取） */
export interface SurfaceBox {
  /** 模型对象 id（`; start printing object … label id: N`） */
  id: number
  bbox: BBox
}

export interface GroupOptions {
  /** bbox 间隙阈值（mm），内核写死 2.0；留参数只为测试边界 */
  gapMm?: number
}

const EPS = 1e-9

/** `bboxOfLines` 的等价物：点集极值；没有点给退化 bbox */
export function bboxOfPoints(points: readonly Point[]): BBox {
  if (points.length === 0) {
    return { minX: Number.POSITIVE_INFINITY, minY: Number.POSITIVE_INFINITY,
      maxX: Number.NEGATIVE_INFINITY, maxY: Number.NEGATIVE_INFINITY }
  }
  let minX = Number.POSITIVE_INFINITY
  let minY = Number.POSITIVE_INFINITY
  let maxX = Number.NEGATIVE_INFINITY
  let maxY = Number.NEGATIVE_INFINITY
  for (const p of points) {
    if (p.x < minX) minX = p.x
    if (p.y < minY) minY = p.y
    if (p.x > maxX) maxX = p.x
    if (p.y > maxY) maxY = p.y
  }
  return { minX, minY, maxX, maxY }
}

/** 折线长度（XY 欧氏距离），空走不在里面 */
export function polylineLength(points: readonly Point[]): number {
  let total = 0
  for (let i = 1; i < points.length; i += 1) {
    const a = points[i - 1]
    const b = points[i]
    if (a === undefined || b === undefined) continue
    total += Math.hypot(b.x - a.x, b.y - a.y)
  }
  return total
}

/** `LabBlock` → 逐段的几何信息；段的切法沿用 `parse.ts`（笔落着连续走） */
export function segmentInfos(block: LabBlock): SegInfo[] {
  return block.segments.map((seg, index) => {
    const points: Point[] = []
    let lengthMm = 0
    for (let i = seg.first; i <= seg.last; i += 1) {
      const move = block.moves[i]
      if (move === undefined) continue
      if (i === seg.first) points.push({ x: move.from.x, y: move.from.y })
      points.push({ x: move.to.x, y: move.to.y })
      /* 段内短跳转也是空走：走的是笔不是胶，不算涂胶长度 */
      if (!move.travel) {
        lengthMm += Math.hypot(move.to.x - move.from.x, move.to.y - move.from.y)
      }
    }
    return {
      index,
      firstLine: block.moves[seg.first]?.line ?? block.beginLine,
      points,
      bbox: bboxOfPoints(points),
      lengthMm,
    }
  })
}

/** `calc_bbox_iou`（model_z_map.go:60）：交集 / 并集，退化 bbox 返 0 */
export function bboxIoU(a: BBox, b: BBox): number {
  if (a.minX > a.maxX || b.minX > b.maxX) return 0
  const interMinX = Math.max(a.minX, b.minX)
  const interMinY = Math.max(a.minY, b.minY)
  const interMaxX = Math.min(a.maxX, b.maxX)
  const interMaxY = Math.min(a.maxY, b.maxY)
  let interArea = 0
  if (interMaxX > interMinX && interMaxY > interMinY) {
    interArea = (interMaxX - interMinX) * (interMaxY - interMinY)
  }
  const areaA = (a.maxX - a.minX) * (a.maxY - a.minY)
  const areaB = (b.maxX - b.minX) * (b.maxY - b.minY)
  const union = areaA + areaB - interArea
  if (union <= 0) return 0
  return interArea / union
}

/** `bbox_distance`（model_iface.rs:108）：`max(gapX, gapY)`，相交为 0 */
export function bboxGap(a: BBox, b: BBox): number {
  let gapX = Math.max(a.minX - b.maxX, b.minX - a.maxX)
  let gapY = Math.max(a.minY - b.maxY, b.minY - a.maxY)
  gapX = Math.max(gapX, 0)
  gapY = Math.max(gapY, 0)
  return Math.max(gapX, gapY)
}

function mergeBBox(a: BBox, b: BBox): BBox {
  return {
    minX: Math.min(a.minX, b.minX),
    minY: Math.min(a.minY, b.minY),
    maxX: Math.max(a.maxX, b.maxX),
    maxY: Math.max(a.maxY, b.maxY),
  }
}

/**
 * 逐段分组，返回的组顺序与 G-code 顺序一致。
 *
 * 只跟**当前组的并集 bbox** 比 —— 这是内核的顺序合并，不是全局聚类。
 */
export function groupSegments(segs: readonly SegInfo[], options: GroupOptions = {}): SegGroup[] {
  const gapMm = options.gapMm ?? 2.0
  const groups: SegGroup[] = []

  for (let i = 0; i < segs.length; i += 1) {
    const seg = segs[i]
    if (seg === undefined) continue

    if (groups.length === 0) {
      groups.push({
        index: 0,
        members: [i],
        reasons: [{ kind: 'first' }],
        bbox: { ...seg.bbox },
        lengthMm: seg.lengthMm,
      })
      continue
    }

    const group = groups[groups.length - 1]
    if (group === undefined) continue

    const iou = bboxIoU(seg.bbox, group.bbox)
    let reason: JoinReason | null = null
    if (iou > 0) {
      reason = { kind: 'iou' }
    } else {
      const gap = bboxGap(seg.bbox, group.bbox)
      if (gap < gapMm - EPS) reason = { kind: 'gap', mm: gap }
    }

    if (reason === null) {
      groups.push({
        index: groups.length,
        members: [i],
        reasons: [{ kind: 'first' }],
        bbox: { ...seg.bbox },
        lengthMm: seg.lengthMm,
      })
      continue
    }

    group.members.push(i)
    group.reasons.push(reason)
    group.bbox = mergeBBox(group.bbox, seg.bbox)
    group.lengthMm += seg.lengthMm
  }

  return groups
}

/**
 * 全局聚类：**任意两段**满足「bbox 重叠或间隙 < 阈值」就属于同一组。
 *
 * 与 [`groupSegments`] 的差别只在比较对象：内核是顺序合并（新段只跟当前组比，
 * 一旦开新组就不再回头），而 G-code 里段的顺序不是空间顺序，同一片面会被切开。
 * 这里用并查集把整张连通图求出来，再把每组成员按段号升序排好。
 *
 * `reasons` 仍是「这一段并进组的依据」，按 BFS 从首段往外记，保证与成员一一对应。
 */
export function groupSegmentsGlobal(
  segs: readonly SegInfo[],
  options: GroupOptions = {},
): SegGroup[] {
  const gapMm = options.gapMm ?? 2.0
  const n = segs.length
  if (n === 0) return []

  const parent = new Int32Array(n)
  const box: BBox[] = new Array<BBox>(n)
  for (let i = 0; i < n; i += 1) {
    parent[i] = i
    box[i] = { ...(segs[i] as SegInfo).bbox }
  }

  const find = (x: number): number => {
    let root = x
    while ((parent[root] as number) !== root) root = parent[root] as number
    let cur = x
    while ((parent[cur] as number) !== root) {
      const next = parent[cur] as number
      parent[cur] = root
      cur = next
    }
    return root
  }

  /*
   * **拿组 bbox 比，不是段 bbox 比。**
   *
   * 内核顺序合并之所以能把一张长条/螺旋面连起来，靠的正是「组 bbox 越来越大」：
   * 后一段只要挨着已经并好的那一整片就进来。这里保留这一点，同时反复扫到不再
   * 发生变化 —— 组变大后能连上别的段，别的段再让组变大，跨顺序也能回头并组。
   */
  const linkedBox = (a: BBox, b: BBox): JoinReason | null => {
    if (bboxIoU(a, b) > 0) return { kind: 'iou' }
    const gap = bboxGap(a, b)
    return gap < gapMm - EPS ? { kind: 'gap', mm: gap } : null
  }

  let merged = true
  while (merged) {
    merged = false
    for (let i = 0; i < n; i += 1) {
      for (let j = i + 1; j < n; j += 1) {
        const ri = find(i)
        const rj = find(j)
        if (ri === rj) continue
        const bi = box[ri]
        const bj = box[rj]
        if (bi === undefined || bj === undefined) continue
        if (linkedBox(bi, bj) === null) continue
        parent[rj] = ri
        box[ri] = mergeBBox(bi, bj)
        merged = true
      }
    }
  }

  /* 显示用的依据仍按「段对段」记；靠组 bbox 才连上的，给出它到首段的实际间隙 */
  const linked = (a: number, b: number): JoinReason | null => {
    const sa = segs[a]
    const sb = segs[b]
    if (sa === undefined || sb === undefined) return null
    if (bboxIoU(sa.bbox, sb.bbox) > 0) return { kind: 'iou' }
    const gap = bboxGap(sa.bbox, sb.bbox)
    return gap < gapMm - EPS ? { kind: 'gap', mm: gap } : null
  }

  const buckets = new Map<number, number[]>()
  for (let i = 0; i < n; i += 1) {
    const root = find(i)
    const arr = buckets.get(root)
    if (arr === undefined) buckets.set(root, [i])
    else arr.push(i)
  }

  const groups: SegGroup[] = []
  for (const members of buckets.values()) {
    members.sort((a, b) => a - b)
    const first = members[0] as number
    const reasonOf = new Map<number, JoinReason>()
    reasonOf.set(first, { kind: 'first' })
    /* 从首段往外 BFS，记下每条「把这段拉进组」的边 */
    const queue: number[] = [first]
    const seen = new Set<number>([first])
    for (let head = 0; head < queue.length; head += 1) {
      const cur = queue[head] as number
      for (const m of members) {
        if (seen.has(m)) continue
        const reason = linked(cur, m)
        if (reason === null) continue
        reasonOf.set(m, reason)
        seen.add(m)
        queue.push(m)
      }
    }
    for (const m of members) {
      if (reasonOf.has(m)) continue
      const sm = segs[m]
      reasonOf.set(m, {
        kind: 'gap',
        mm: sm === undefined ? 0 : bboxGap(sm.bbox, segs[first]?.bbox ?? sm.bbox),
      })
    }

    let bbox: BBox = { ...(segs[first] as SegInfo).bbox }
    let lengthMm = 0
    for (const m of members) {
      const seg = segs[m]
      if (seg === undefined) continue
      bbox = mergeBBox(bbox, seg.bbox)
      lengthMm += seg.lengthMm
    }
    groups.push({
      index: 0,
      members,
      reasons: members.map((m) => reasonOf.get(m) as JoinReason),
      bbox,
      lengthMm,
    })
  }

  /* 组号按首段编号排，颜色与「顺序分组」下同一片面对得上 */
  groups.sort((a, b) => (a.members[0] ?? 0) - (b.members[0] ?? 0))
  for (let i = 0; i < groups.length; i += 1) {
    const group = groups[i]
    if (group !== undefined) group.index = i
  }
  return groups
}

/**
 * 按支撑面归属：一段落在哪片支撑面上，就跟那片面上的所有段一组。
 *
 * 这是**不靠间距阈值**的口径：同一片面上的段不管隔多远（梳齿、螺旋、断续线）
 * 都算一块，不同面的段哪怕挨着也分开。模型层里没有支撑面数据时退化成「全部面外」，
 * 界面上会把它当异常显示。
 *
 * 归属判据：段的 **bbox 中心**落在哪片面的 bbox 里；落在多片里取面积最小的那片
 * （更具体的面优先）。一片都没落进去 ⇒ `outside`，单独成组并打标。
 */
export function groupSegmentsBySurface(
  segs: readonly SegInfo[],
  surfaces: readonly SurfaceBox[],
): SegGroup[] {
  const groups: SegGroup[] = []
  const bySurface = new Map<number, SegGroup>()
  let outside: SegGroup | null = null

  const push = (group: SegGroup, seg: SegInfo, reason: JoinReason): void => {
    group.members.push(seg.index)
    group.reasons.push(reason)
    group.bbox = mergeBBox(group.bbox, seg.bbox)
    group.lengthMm += seg.lengthMm
  }

  for (const seg of segs) {
    const cx = (seg.bbox.minX + seg.bbox.maxX) / 2
    const cy = (seg.bbox.minY + seg.bbox.maxY) / 2
    let hit: SurfaceBox | null = null
    let hitArea = Number.POSITIVE_INFINITY
    for (const surface of surfaces) {
      const b = surface.bbox
      if (cx < b.minX || cx > b.maxX || cy < b.minY || cy > b.maxY) continue
      const area = Math.max(0, b.maxX - b.minX) * Math.max(0, b.maxY - b.minY)
      if (area < hitArea) {
        hit = surface
        hitArea = area
      }
    }

    if (hit === null) {
      if (outside === null) {
        outside = {
          index: 0,
          members: [],
          reasons: [],
          bbox: { ...seg.bbox },
          lengthMm: 0,
          outside: true,
        }
        groups.push(outside)
      }
      push(outside, seg, { kind: 'outside' })
      continue
    }

    let group = bySurface.get(hit.id)
    if (group === undefined) {
      group = {
        index: 0,
        members: [],
        reasons: [],
        bbox: { ...seg.bbox },
        lengthMm: 0,
      }
      groups.push(group)
      bySurface.set(hit.id, group)
    }
    push(group, seg, { kind: 'surface' })
  }

  /* 面外那组永远排最后：它是异常，不是一张面 */
  groups.sort((a, b) => (a.outside === true ? 1 : 0) - (b.outside === true ? 1 : 0))
  for (let i = 0; i < groups.length; i += 1) {
    const group = groups[i]
    if (group === undefined) continue
    group.index = i
    if (group.members.length > 0) group.reasons[0] = { kind: 'first' }
  }
  return groups
}

/**
 * 按产物里的 `;MKP_STAGE: GlueGroup` 标记分组。
 *
 * 段的切法比内核细（段内跳转也会切成几段），所以一组里可能落着好几段——这正是要看的东西：
 * 内核把它们当成同一张面。`marks` 为空（旧产物）时返回空数组，调用方回退到聚类。
 */
export interface GroupParseIssue {
  code:
    | 'begin-without-end'
    | 'end-without-begin'
    | 'mismatched-end'
    | 'duplicate-occ'
    | 'id-gap'
    | 'of-mismatch'
    | 'length-mismatch'
    | 'segment-outside-marks'
  /** 0 基行号；没有具体行时记 -1 */
  line: number
  message: string
}

export interface GroupParseResult {
  groups: SegGroup[]
  issues: GroupParseIssue[]
}

interface MarkInterval {
  id: number
  occ: number
  beginLine: number
  endLine: number
  protocol: boolean
  lengthMm: number
  feedMmMin: number | null
  waitMs: number
}

/**
 * 按产物里的 `;MKP_GROUP_BEGIN/END` 注释分组。
 *
 * 事务按**行号顺序**读：BEGIN 开区间、END 闭区间；同一个 `id` 可能被别的组插开，
 * 于是有多个 `occ` 区间，最后按 `id` 归并回一个逻辑组。旧产物的 `;MKP_STAGE`
 * 也能读，但没有 occ，重复 id 仍按行号归并。
 */
export function parseGroupMarks(
  segs: readonly SegInfo[],
  marks: readonly GroupMark[],
): GroupParseResult {
  const issues: GroupParseIssue[] = []
  const ordered = marks.slice().sort((a, b) => a.line - b.line)
  const intervals: MarkInterval[] = []
  let open: GroupMark | null = null
  let humanOcc = 0
  const seenOcc = new Set<string>()

  const close = (begin: GroupMark, endLine: number, occ: number): void => {
    if (!begin.protocol) humanOcc += 1
    intervals.push({
      id: begin.index,
      occ: begin.protocol ? begin.occ : occ,
      beginLine: begin.line,
      endLine,
      protocol: begin.protocol,
      lengthMm: begin.lengthMm,
      feedMmMin: begin.feedMmMin,
      waitMs: begin.waitMs,
    })
  }

  for (const mark of ordered) {
    if (mark.kind === 'begin') {
      if (mark.protocol) {
        const key = `${mark.index}:${mark.occ}`
        if (seenOcc.has(key)) {
          issues.push({
            code: 'duplicate-occ',
            line: mark.line,
            message: `组 ${mark.index} 的 occ=${mark.occ} 重复`,
          })
        }
        seenOcc.add(key)
      }
      if (open !== null) {
        issues.push({
          code: 'begin-without-end',
          line: open.line,
          message: `组 ${open.index} 的 BEGIN 没有 END 就遇到下一个 BEGIN`,
        })
        close(open, mark.line - 1, humanOcc + 1)
      }
      open = mark
      continue
    }

    if (open === null) {
      issues.push({ code: 'end-without-begin', line: mark.line, message: 'END 没有对应的 BEGIN' })
      continue
    }
    if (open.index !== mark.index || (open.protocol && open.occ !== mark.occ)) {
      issues.push({
        code: 'mismatched-end',
        line: mark.line,
        message: `END id=${mark.index} occ=${mark.occ} 与 BEGIN id=${open.index} occ=${open.occ} 不匹配`,
      })
    }
    close(open, mark.line, humanOcc + 1)
    open = null
  }
  if (open !== null) {
    issues.push({
      code: 'begin-without-end',
      line: open.line,
      message: `组 ${open.index} 的 BEGIN 到块尾都没有 END`,
    })
    close(open, Number.MAX_SAFE_INTEGER, humanOcc + 1)
  }

  const groups: SegGroup[] = []
  const byId = new Map<number, SegGroup>()
  const assigned = new Set<number>()
  for (const interval of intervals) {
    let group = byId.get(interval.id)
    if (group === undefined) {
      group = {
        index: 0,
        members: [],
        reasons: [],
        bbox: {
          minX: Number.POSITIVE_INFINITY,
          minY: Number.POSITIVE_INFINITY,
          maxX: Number.NEGATIVE_INFINITY,
          maxY: Number.NEGATIVE_INFINITY,
        },
        lengthMm: 0,
        feedMmMin: interval.feedMmMin,
        waitMs: interval.waitMs,
      }
      byId.set(interval.id, group)
      groups.push(group)
    }
    for (const seg of segs) {
      if (seg.firstLine < interval.beginLine || seg.firstLine > interval.endLine) continue
      if (assigned.has(seg.index)) continue
      assigned.add(seg.index)
      group.members.push(seg.index)
      group.reasons.push(group.members.length === 1 ? { kind: 'first' } : { kind: 'annotation' })
      group.bbox = mergeBBox(group.bbox, seg.bbox)
      group.lengthMm += seg.lengthMm
    }
  }

  for (const seg of segs) {
    if (assigned.has(seg.index)) continue
    issues.push({
      code: 'segment-outside-marks',
      line: seg.firstLine,
      message: `段 ${seg.index + 1} 不落在任何组事务区间里`,
    })
  }

  const ranked = Array.from(byId.entries())
    .sort(([a], [b]) => a - b)
    .map(([, group]) => group)
  const kept = ranked.filter((group) => group.members.length > 0)
  kept.forEach((group, i) => {
    group.index = i
  })

  const ids = new Set(intervals.filter((x) => x.protocol).map((x) => x.id))
  for (let id = 1; id <= Math.max(0, ...ids); id += 1) {
    if (!ids.has(id)) issues.push({ code: 'id-gap', line: -1, message: `组号 ${id} 缺失` })
  }
  for (const interval of intervals) {
    const begin = ordered.find((m) => m.line === interval.beginLine && m.kind === 'begin')
    if (begin?.protocol && begin.of > 0 && begin.of !== ids.size) {
      issues.push({
        code: 'of-mismatch',
        line: begin.line,
        message: `BEGIN of=${begin.of} 与实到组数 ${ids.size} 不一致`,
      })
    }
    const group = byId.get(interval.id)
    if (
      interval.protocol &&
      interval.lengthMm > 0 &&
      group !== undefined &&
      Math.abs(group.lengthMm - interval.lengthMm) > 0.5
    ) {
      issues.push({
        code: 'length-mismatch',
        line: interval.beginLine,
        message: `组 ${interval.id} 注释长度 ${interval.lengthMm.toFixed(2)}mm，lab 实算 ${group.lengthMm.toFixed(2)}mm`,
      })
    }
  }

  return { groups: kept, issues }
}

/** 只取组的旧入口；要诊断请用 [`parseGroupMarks`] */
export function groupSegmentsFromMarks(
  segs: readonly SegInfo[],
  marks: readonly GroupMark[],
): SegGroup[] {
  return parseGroupMarks(segs, marks).groups
}

/** 段 → 组号（`-1` = 不在任何组，只在空输入时出现） */
export function groupOfSegments(groups: readonly SegGroup[], segCount: number): Int32Array {
  const out = new Int32Array(segCount).fill(-1)
  for (const group of groups) {
    for (const member of group.members) {
      if (member >= 0 && member < segCount) out[member] = group.index
    }
  }
  return out
}
