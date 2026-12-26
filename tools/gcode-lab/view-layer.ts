/*
 * 层视图：像切片预览那样一层一层看。
 *
 * 一层里有两份东西：
 *   · **模型**（`PrintModel` 里按 `; FEATURE:` 分好的挤出移动）—— 细线、低饱和，当背景；
 *   · **涂胶**（这一层 `LabBlock` 里被空走断开的连续落笔段）—— 粗线、高饱和，当主角。
 *
 * 涂胶有两种着色：
 *   · `raw`   —— 每个落笔段一色，看切片器把它拆成了几块；
 *   · `group` —— 按内核 `group_consecutive_segments` 合并后同色，看哪些块其实是一张面。
 *   组内靠「仅 bbox 间隙」并进来的段画虚线：它跟组里别的东西并不真的相连。
 *
 * 坐标与 `view2d` 同一套：世界 y 向上，屏幕 y 向下。
 */

import type { BBox, PrintKind, PrintModel } from '../../src/app/glueLab/parse'
import type { ProjectionClass, ProjectionResult } from '../../src/app/glueLab/projection'
import { describeProjection } from '../../src/app/glueLab/projection'
import type { FaceAssignment } from '../../src/app/glueLab/faces'
import type { HeightPiece, HeightStats } from '../../src/app/glueLab/height'
import type { SegGroup, SegInfo } from '../../src/app/glueLab/groups'
import { PRINT_KINDS } from '../../src/app/glueLab/parse'
import { HIGHLIGHT_CHANNELS, highlightColor, isAbsoluteSegment } from './highlight'
import type { HighlightGroups } from './highlight'
import { palette } from './theme'
import type { Palette } from './theme'

export type LayerColorMode = 'raw' | 'group'

export interface LayerViewData {
  /** `print.layers` 里的下标；没有 print 时为 -1 */
  layerIndex: number
  /** 打印层总数 */
  layerCount: number
  /** 这一层的层高 */
  layerZ: number
  print: PrintModel | null
  /** 只看某个 `label id`；`null` = 全部模型 */
  objectFilter: number | null
  /** 哪些模型类别可见（与 3D 的「显示」面板共用） */
  kinds: ReadonlySet<PrintKind>
  /** 这一层的涂胶段（没有涂胶时是空数组） */
  segs: readonly SegInfo[]
  /** 分组结果；下标与 `segs` 对齐 */
  groups: readonly SegGroup[]
  /** 段 → 组号（`-1` 不会有，空层除外） */
  groupOf: Int32Array
  mode: LayerColorMode
  /** 这一层有没有涂胶块 */
  hasBlock: boolean
  /** 投影对照开关（界面上的按钮状态） */
  projectionActive?: boolean
  /** 投影对照结果：当前层支撑面按正上方第一材料层分类；`null` = 这一层没有支撑路径/没开 */
  projection?: ProjectionResult | null
  /** 高度着色：低/中/高三档路径与低位占比统计 */
  height?: {
    pieces: HeightPiece[]
    stats: HeightStats
    hideRaised: boolean
  } | null
  /** 支撑面面片标识叠加（当前层支撑材料连通面片） */
  faces?: FaceAssignment | null
}

/** 组色板：12 色循环，首色青蓝；都避开背景的灰蓝 */
export const GROUP_COLORS = [
  '#4FC3F7',
  '#FFB74D',
  '#81C784',
  '#BA68C8',
  '#E57373',
  '#4DB6AC',
  '#FFD54F',
  '#7986CB',
  '#A1887F',
  '#90A4AE',
  '#F06292',
  '#AED581',
] as const

/**
 * 模型各类别的线色：从主题变量取，再整体压透明度。
 * 写死一套深色值在浅色主题下会淡成看不见 —— 两个主题各有一份 CSS 变量。
 */
const MODEL_COLORS: Record<PrintKind, (p: Palette) => string> = {
  outer: (p) => p.text,
  inner: (p) => p.dim,
  fill: (p) => p.dim,
  support: (p) => p.amber,
  supportFace: (p) => p.amber,
  ironing: (p) => p.violet,
  travel: (p) => p.up,
  other: (p) => p.dim,
}

/** 原始段色：黄金角散开，同一个下标永远同一个颜色 */
function rawColor(index: number): string {
  const h = (index * 137.508) % 360
  return `hsl(${h.toFixed(0)}, 68%, 64%)`
}

function groupColor(group: number): string {
  const i = ((group % GROUP_COLORS.length) + GROUP_COLORS.length) % GROUP_COLORS.length
  return GROUP_COLORS[i] as string
}

/** 点到线段的像素距离 */
function segDistance(
  px: number,
  py: number,
  ax: number,
  ay: number,
  bx: number,
  by: number,
): number {
  const dx = bx - ax
  const dy = by - ay
  const len2 = dx * dx + dy * dy
  const t = len2 > 0 ? Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / len2)) : 0
  return Math.hypot(px - (ax + dx * t), py - (ay + dy * t))
}

export class ViewLayer {
  private readonly canvas: HTMLCanvasElement
  private readonly ctx: CanvasRenderingContext2D
  private data: LayerViewData | null = null
  private selected: number | null = null
  /** 选中整组时，组内每段都亮（与 `selected` 互斥） */
  private selectedGroup: number | null = null
  /** 分通道的段高亮（只读） */
  private highlights: HighlightGroups = {}
  /** 全文 G-code move 的独立高亮层，换层不清 */
  private absoluteHighlights: HighlightGroups = {}
  private scale = 3
  private cx = 0
  private cy = 0
  private w = 1
  private h = 1
  private dragging = false
  private moved = false
  private dragFrom = { x: 0, y: 0, cx: 0, cy: 0 }
  private emptyText = '把产物 G-code 拖进窗口'
  readonly onScale: (mmPer100px: number) => void
  readonly onPick: (index: number | null) => void

  constructor(
    canvas: HTMLCanvasElement,
    onScale: (mmPer100px: number) => void,
    onPick: (index: number | null) => void,
  ) {
    this.canvas = canvas
    const ctx = canvas.getContext('2d')
    if (!ctx) throw new Error('层视图拿不到 2d 上下文')
    this.ctx = ctx
    this.onScale = onScale
    this.onPick = onPick

    canvas.addEventListener('wheel', this.handleWheel, { passive: false })
    canvas.addEventListener('pointerdown', this.handleDown)
    canvas.addEventListener('pointermove', this.handleMove)
    canvas.addEventListener('pointerup', this.handleUp)
    canvas.addEventListener('pointercancel', this.handleUp)
    canvas.addEventListener('dblclick', () => this.fitAll())
    canvas.addEventListener('contextmenu', (e) => e.preventDefault())
  }

  resize(): void {
    const rect = this.canvas.getBoundingClientRect()
    const dpr = window.devicePixelRatio || 1
    this.w = Math.max(1, rect.width)
    this.h = Math.max(1, rect.height)
    this.canvas.width = Math.round(this.w * dpr)
    this.canvas.height = Math.round(this.h * dpr)
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    this.draw()
  }

  setData(data: LayerViewData, refit = false): void {
    /* 换层就重新铺满：上一层的涂胶位置跟这一层可能差着半个盘 */
    const layerChanged = this.data === null || this.data.layerIndex !== data.layerIndex
    this.data = data
    if (layerChanged) {
      /* 段号与组号都是「这一层里的」，换层就作废 */
      this.selected = null
      this.selectedGroup = null
      this.highlights = {}
    } else if (this.selected !== null && this.selected >= data.segs.length) {
      this.selected = null
      this.selectedGroup = null
    }
    if (refit || layerChanged || !this.inView()) this.fit()
    else this.draw()
  }

  select(index: number | null): void {
    this.selected = index
    this.selectedGroup = null
    this.draw()
  }

  /** 点组头：整组一起亮 */
  selectGroup(groupIndex: number | null): void {
    this.selectedGroup = groupIndex
    this.selected = null
    this.draw()
  }

  selectedOf(): number | null {
    return this.selected
  }

  selectedGroupOf(): number | null {
    return this.selectedGroup
  }

  /** 旧调用只给事件通道；新调用可以一次给多层 */
  setEventHighlight(segs: readonly number[] | null): void {
    this.setHighlights({ event: segs ?? [] })
  }

  setHighlights(groups: HighlightGroups): void {
    this.highlights = groups
    this.draw()
  }

  /** 全文 G-code move 的独立高亮层，不依赖当前层的 segment 下标 */
  setAbsoluteHighlights(groups: HighlightGroups): void {
    this.absoluteHighlights = groups
    this.draw()
  }

  /** 按目标 Bounds 取景，不框整层 */
  frameBounds(bbox: BBox, ratio = 0.72): void {
    this.applyFit(bbox, ratio)
  }

  clear(emptyText = '把产物 G-code 拖进窗口'): void {
    this.data = null
    this.selected = null
    this.selectedGroup = null
    this.highlights = {}
    this.emptyText = emptyText
    this.draw()
  }

  /**
   * 铺满画面：**以涂胶为主角**。
   *
   * 一个 7×12mm 的涂胶面放在 256mm 的模型里，按并集铺满就只剩几个像素；
   * 所以有涂胶时只框涂胶，模型超出视野就裁掉。想看整层用双击（[`fitAll`]）。
   */
  fit(): void {
    const bbox = this.projectionBBox() ?? this.segsBBox() ?? this.modelBBox()
    if (bbox === null) {
      this.scale = 3
      this.draw()
      return
    }
    this.applyFit(bbox, 0.72)
  }

  /** 双击：整层（模型 + 涂胶）都进来 */
  fitAll(): void {
    const bbox = this.viewBBox()
    if (bbox === null) {
      this.scale = 3
      this.draw()
      return
    }
    this.applyFit(bbox, 0.86)
  }

  private applyFit(bbox: BBox, ratio: number): void {
    const bw = Math.max(0.5, bbox.maxX - bbox.minX)
    const bh = Math.max(0.5, bbox.maxY - bbox.minY)
    this.scale = Math.max(0.05, Math.min(600, Math.min(this.w / bw, this.h / bh) * ratio))
    this.cx = (bbox.minX + bbox.maxX) / 2
    this.cy = (bbox.minY + bbox.maxY) / 2
    this.draw()
  }

  private segsBBox(): BBox | null {
    const d = this.data
    if (d === null || d.segs.length === 0) return null
    let minX = Number.POSITIVE_INFINITY
    let minY = Number.POSITIVE_INFINITY
    let maxX = Number.NEGATIVE_INFINITY
    let maxY = Number.NEGATIVE_INFINITY
    for (const seg of d.segs) {
      minX = Math.min(minX, seg.bbox.minX)
      minY = Math.min(minY, seg.bbox.minY)
      maxX = Math.max(maxX, seg.bbox.maxX)
      maxY = Math.max(maxY, seg.bbox.maxY)
    }
    return { minX, minY, maxX, maxY }
  }

  private modelBBox(): BBox | null {
    const d = this.data
    if (d === null || d.print === null || d.layerIndex < 0) return null
    const i = d.layerIndex
    let minX = Number.POSITIVE_INFINITY
    let minY = Number.POSITIVE_INFINITY
    let maxX = Number.NEGATIVE_INFINITY
    let maxY = Number.NEGATIVE_INFINITY
    let any = false
    for (const obj of d.print.objects) {
      if (d.objectFilter !== null && obj.id !== d.objectFilter) continue
      for (const kind of PRINT_KINDS) {
        if (!d.kinds.has(kind)) continue
        const arr = obj.kinds[kind]
        const from = (obj.bounds[kind][i] ?? 0) * 6
        const to = (obj.bounds[kind][i + 1] ?? 0) * 6
        for (let k = from; k < to; k += 6) {
          for (const [x, y] of [
            [arr[k], arr[k + 1]],
            [arr[k + 3], arr[k + 4]],
          ] as const) {
            if (!Number.isFinite(x) || !Number.isFinite(y)) continue
            minX = Math.min(minX, x)
            minY = Math.min(minY, y)
            maxX = Math.max(maxX, x)
            maxY = Math.max(maxY, y)
            any = true
          }
        }
      }
    }
    return any ? { minX, minY, maxX, maxY } : null
  }

  /** 投影对照（支撑路径 + 上方第一材料层投影）的外接框 */
  private projectionBBox(): BBox | null {
    const res = this.data?.projection
    if (res == null) return null
    let minX = Number.POSITIVE_INFINITY
    let minY = Number.POSITIVE_INFINITY
    let maxX = Number.NEGATIVE_INFINITY
    let maxY = Number.NEGATIVE_INFINITY
    let any = false
    const add = (x: number, y: number): void => {
      if (!Number.isFinite(x) || !Number.isFinite(y)) return
      minX = Math.min(minX, x)
      minY = Math.min(minY, y)
      maxX = Math.max(maxX, x)
      maxY = Math.max(maxY, y)
      any = true
    }
    for (const s of res.segments) {
      add(s.from.x, s.from.y)
      add(s.to.x, s.to.y)
    }
    for (const s of res.aboveStrokes) {
      add(s.from.x, s.from.y)
      add(s.to.x, s.to.y)
    }
    return any ? { minX, minY, maxX, maxY } : null
  }

  /** 这一层看得见的东西的外接框：模型、涂胶与投影取并集 */
  private viewBBox(): BBox | null {
    const d = this.data
    if (d === null) return null
    const boxes = [this.modelBBox(), this.segsBBox(), this.projectionBBox()].filter(
      (b): b is BBox => b !== null,
    )
    if (boxes.length === 0) return null
    let minX = Number.POSITIVE_INFINITY
    let minY = Number.POSITIVE_INFINITY
    let maxX = Number.NEGATIVE_INFINITY
    let maxY = Number.NEGATIVE_INFINITY
    for (const b of boxes) {
      minX = Math.min(minX, b.minX)
      minY = Math.min(minY, b.minY)
      maxX = Math.max(maxX, b.maxX)
      maxY = Math.max(maxY, b.maxY)
    }
    return { minX, minY, maxX, maxY }
  }

  /** 当前画面与这一层的内容有交集吗（切层时决定要不要重新铺满） */
  private inView(): boolean {
    const bbox = this.projectionBBox() ?? this.segsBBox() ?? this.modelBBox()
    if (bbox === null) return true
    const [ax, ay] = this.fromScreen(0, 0)
    const [bx, by] = this.fromScreen(this.w, this.h)
    const x0 = Math.min(ax, bx)
    const x1 = Math.max(ax, bx)
    const y0 = Math.min(ay, by)
    const y1 = Math.max(ay, by)
    return bbox.maxX >= x0 && bbox.minX <= x1 && bbox.maxY >= y0 && bbox.minY <= y1
  }

  private toScreen(x: number, y: number): [number, number] {
    return [(x - this.cx) * this.scale + this.w / 2, this.h / 2 - (y - this.cy) * this.scale]
  }

  private fromScreen(px: number, py: number): [number, number] {
    return [this.cx + (px - this.w / 2) / this.scale, this.cy - (py - this.h / 2) / this.scale]
  }

  private draw(): void {
    const { ctx } = this
    const p = palette()
    ctx.clearRect(0, 0, this.w, this.h)
    ctx.fillStyle = p.bg
    ctx.fillRect(0, 0, this.w, this.h)

    const d = this.data
    if (d === null) {
      this.drawCenterText(this.emptyText, p.dim)
      return
    }

    this.drawGrid(p.grid)
    if (d.faces != null) this.drawFaceOverlay(d, p)
    if (d.projection != null) {
      /* 投影对照：底层淡色画上方第一材料层，中层画当前支撑面层按上方材料三色分类 */
      this.drawProjectionAbove(d, p)
      this.drawProjectionSupport(d, p)
      this.drawSegments(d)
      this.drawHighlights(d)
      this.drawLabels(d)
      this.drawHud(d, p.dim, p.text)
      this.drawProjectionHud(d, p)
    } else {
      this.drawModels(d, p)
      if (d.height != null) {
        this.drawHeightPieces(d, p)
        this.drawHud(d, p.dim, p.text)
        this.drawHeightHud(d, p)
      } else {
        this.drawSegments(d)
        this.drawHighlights(d)
        this.drawLabels(d)
        this.drawHud(d, p.dim, p.text)
        if (d.projectionActive === true) {
          this.drawProjectionHint('这一层没有支撑面路径，无法投影对照', p.dim)
        }
      }
    }
    if (!d.hasBlock) this.drawCenterText('这一层没有涂胶面', p.dim)

    this.onScale(100 / this.scale)
  }

  /** 面片叠加：当前层支撑材料按面片同色，并在每片 bbox 左上标「面 N」 */
  private drawFaceOverlay(d: LayerViewData, p: Palette): void {
    const faces = d.faces
    if (faces == null) return
    const { ctx } = this
    ctx.save()
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'
    ctx.lineWidth = 2.2
    ctx.globalAlpha = 0.78
    for (const s of faces.strokes) {
      ctx.strokeStyle = groupColor(s.face)
      const [ax, ay] = this.toScreen(s.from.x, s.from.y)
      const [bx, by] = this.toScreen(s.to.x, s.to.y)
      ctx.beginPath()
      ctx.moveTo(ax, ay)
      ctx.lineTo(bx, by)
      ctx.stroke()
    }
    ctx.globalAlpha = 1
    ctx.font = '11px ui-monospace, SFMono-Regular, Menlo, monospace'
    ctx.textBaseline = 'bottom'
    ctx.textAlign = 'left'
    for (const patch of faces.patches) {
      const [px, py] = this.toScreen(patch.bbox.minX, patch.bbox.maxY)
      if (px < -200 || py < -200 || px > this.w + 200 || py > this.h + 200) continue
      const label = `面 ${patch.id + 1} · ${patch.strokeCount}线 · ${patch.lengthMm.toFixed(1)}mm`
      const width = ctx.measureText(label).width + 8
      ctx.fillStyle = 'rgba(14, 17, 22, 0.78)'
      ctx.beginPath()
      ctx.roundRect(px, py - 16, width, 15, 3)
      ctx.fill()
      ctx.fillStyle = groupColor(patch.id)
      ctx.fillText(label, px + 4, py - 3)
    }
    ctx.restore()
    void p
  }

  /** 高度着色：low 绿 / raised 橙 / high 蓝（虚线淡） */
  private drawHeightPieces(d: LayerViewData, p: Palette): void {
    const h = d.height
    if (h == null) return
    const { ctx } = this
    ctx.save()
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'
    const pass: { cls: HeightPiece['cls']; color: string; width: number; dash: number[]; alpha: number }[] =
      [
        { cls: 'high', color: p.blue, width: 1.1, dash: [4, 3], alpha: 0.35 },
        { cls: 'raised', color: p.amber, width: 2.0, dash: [], alpha: 0.9 },
        { cls: 'low', color: p.green, width: 2.8, dash: [], alpha: 0.98 },
      ]
    for (const o of pass) {
      ctx.strokeStyle = o.color
      ctx.lineWidth = o.width
      ctx.setLineDash(o.dash)
      ctx.globalAlpha = o.alpha
      for (const piece of h.pieces) {
        if (piece.cls !== o.cls) continue
        ctx.beginPath()
        for (let i = 0; i < piece.points.length; i += 1) {
          const pt = piece.points[i]!
          const [px, py] = this.toScreen(pt.x, pt.y)
          if (i === 0) ctx.moveTo(px, py)
          else ctx.lineTo(px, py)
        }
        ctx.stroke()
      }
    }
    ctx.restore()
  }

  /** 高度着色右上角面板：低位/边缘抬升/跳转统计与占比 */
  private drawHeightHud(d: LayerViewData, p: Palette): void {
    const h = d.height
    if (h == null) return
    const { ctx } = this
    const title = h.hideRaised ? '高度着色 · 仅低位（已隐藏抬高）' : '高度着色'
    const rows: { color: string; dash: boolean; text: string }[] = [
      { color: p.green, dash: false, text: `低位正常落笔 ${h.stats.lowMm.toFixed(2)} mm` },
      { color: p.amber, dash: false, text: `边缘抬升 ${h.stats.raisedMm.toFixed(2)} mm` },
      { color: p.blue, dash: true, text: `跳转/平飞 ${h.stats.highMm.toFixed(2)} mm` },
      {
        color: p.text,
        dash: false,
        text: `低位占落笔 ${(h.stats.lowRatio * 100).toFixed(1)}%`,
      },
      {
        color: p.text,
        dash: false,
        text: `小面积低段 ${h.stats.smallLowRuns} 个（≤2.0mm）`,
      },
      {
        color: p.text,
        dash: false,
        text: `低位停留 ${h.stats.dwellCount} 次`,
      },
    ]
    ctx.save()
    ctx.font = '11px ui-monospace, SFMono-Regular, Menlo, monospace'
    ctx.textBaseline = 'top'
    ctx.textAlign = 'left'
    let maxW = ctx.measureText(title).width
    for (const r of rows) maxW = Math.max(maxW, 16 + ctx.measureText(r.text).width)
    const pad = 8
    const rowH = 15
    const panelW = Math.ceil(maxW) + pad * 2
    const panelH = pad * 2 + 16 + rows.length * rowH
    const x0 = Math.max(8, this.w - panelW - 10)
    const y0 = 10
    ctx.fillStyle = p.bg1
    ctx.globalAlpha = 0.92
    ctx.beginPath()
    ctx.roundRect(x0, y0, panelW, panelH, 6)
    ctx.fill()
    ctx.globalAlpha = 1
    ctx.strokeStyle = p.line
    ctx.lineWidth = 1
    ctx.beginPath()
    ctx.roundRect(x0, y0, panelW, panelH, 6)
    ctx.stroke()
    let y = y0 + pad
    ctx.fillStyle = p.text
    ctx.fillText(title, x0 + pad, y)
    y += 16
    for (const r of rows) {
      if (r.dash) {
        ctx.strokeStyle = r.color
        ctx.lineWidth = 2
        ctx.setLineDash([3, 2])
        ctx.beginPath()
        const sy = y + 6
        ctx.moveTo(x0 + pad, sy)
        ctx.lineTo(x0 + pad + 10, sy)
        ctx.stroke()
        ctx.setLineDash([])
      } else {
        ctx.fillStyle = r.color
        ctx.fillRect(x0 + pad, y + 4, 10, 4)
      }
      ctx.fillStyle = p.dim
      ctx.fillText(r.text, x0 + pad + 16, y)
      y += rowH
    }
    ctx.restore()
  }

  private drawGrid(color: string): void {
    const { ctx } = this
    const stepMm = this.scale >= 12 ? 5 : this.scale >= 4 ? 10 : 50
    const step = stepMm * this.scale
    if (step < 8) return
    const [x0, y0] = this.fromScreen(0, 0)
    const [x1, y1] = this.fromScreen(this.w, this.h)
    ctx.save()
    ctx.strokeStyle = color
    ctx.lineWidth = 1
    ctx.beginPath()
    const startX = Math.floor(Math.min(x0, x1) / stepMm) * stepMm
    const endX = Math.max(x0, x1)
    for (let x = startX; x <= endX; x += stepMm) {
      const [px] = this.toScreen(x, 0)
      ctx.moveTo(Math.round(px) + 0.5, 0)
      ctx.lineTo(Math.round(px) + 0.5, this.h)
    }
    const startY = Math.floor(Math.min(y0, y1) / stepMm) * stepMm
    const endY = Math.max(y0, y1)
    for (let y = startY; y <= endY; y += stepMm) {
      const [, py] = this.toScreen(0, y)
      ctx.moveTo(0, Math.round(py) + 0.5)
      ctx.lineTo(this.w, Math.round(py) + 0.5)
    }
    ctx.stroke()
    ctx.restore()
  }

  private drawModels(d: LayerViewData, p: Palette): void {
    const print = d.print
    if (print === null || d.layerIndex < 0) return
    const { ctx } = this
    const i = d.layerIndex
    ctx.save()
    ctx.lineWidth = 0.8
    ctx.globalAlpha = 0.55
    for (const obj of print.objects) {
      if (d.objectFilter !== null && obj.id !== d.objectFilter) continue
      for (const kind of PRINT_KINDS) {
        if (!d.kinds.has(kind)) continue
        const arr = obj.kinds[kind]
        const from = (obj.bounds[kind][i] ?? 0) * 6
        const to = (obj.bounds[kind][i + 1] ?? 0) * 6
        if (to <= from) continue
        ctx.strokeStyle = MODEL_COLORS[kind](p)
        ctx.beginPath()
        for (let k = from; k < to; k += 6) {
          const [ax, ay] = this.toScreen(arr[k] as number, arr[k + 1] as number)
          const [bx, by] = this.toScreen(arr[k + 3] as number, arr[k + 4] as number)
          ctx.moveTo(ax, ay)
          ctx.lineTo(bx, by)
        }
        ctx.stroke()
      }
    }
    ctx.restore()
  }

  private drawSegments(d: LayerViewData): void {
    const { ctx } = this
    ctx.save()
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'

    ctx.setLineDash([])
    /* 深色垫底：浅色主题下亮色线在白底上会淡得看不见 */
    ctx.strokeStyle = 'rgba(12, 16, 22, 0.45)'
    for (const seg of d.segs) {
      ctx.lineWidth = this.isHighlighted(seg.index, d) ? 5.8 : 3.1
      this.traceSegment(seg)
      ctx.stroke()
    }

    /* 先把没选中的画完，再把选中的压上去 */
    const lit: SegInfo[] = []
    for (const seg of d.segs) {
      if (this.isHighlighted(seg.index, d)) {
        lit.push(seg)
        continue
      }
      this.strokeSegment(seg, d, 1.7)
    }
    for (const seg of lit) this.strokeSegment(seg, d, 3.2)
    if (lit.length > 0) {
      ctx.strokeStyle = 'rgba(255, 255, 255, 0.95)'
      ctx.lineWidth = 1.2
      ctx.setLineDash([])
      for (const seg of lit) {
        this.traceSegment(seg)
        ctx.stroke()
      }
    }
    ctx.restore()
  }

  /** 这一条要不要亮：选了整组就按组，选了单段就按段 */
  private isHighlighted(index: number, d: LayerViewData): boolean {
    if (this.selectedGroup !== null) return (d.groupOf[index] ?? -1) === this.selectedGroup
    return index === this.selected
  }

  private drawHighlights(d: LayerViewData): void {
    const { ctx } = this
    const byIndex = new Map(d.segs.map((seg) => [seg.index, seg]))
    const p = palette()
    ctx.save()
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'
    ctx.lineWidth = 5.4
    ctx.globalAlpha = 0.92
    ctx.setLineDash([])
    for (const channel of HIGHLIGHT_CHANNELS) {
      const values = [
        ...(this.highlights[channel] ?? []),
        ...(this.absoluteHighlights[channel] ?? []),
      ]
      if (values.length === 0) continue
      ctx.strokeStyle = highlightColor(channel, p)
      for (const value of values) {
        if (isAbsoluteSegment(value)) {
          const [ax, ay] = this.toScreen(value.from.x, value.from.y)
          const [bx, by] = this.toScreen(value.to.x, value.to.y)
          ctx.beginPath()
          ctx.moveTo(ax, ay)
          ctx.lineTo(bx, by)
          ctx.stroke()
          continue
        }
        const seg = byIndex.get(value)
        if (seg === undefined) continue
        this.traceSegment(seg)
        ctx.stroke()
      }
    }
    ctx.restore()
  }

  /** 段色 / 组的虚线由这里统一决定 */
  private strokeSegment(seg: SegInfo, d: LayerViewData, width: number): void {
    const { ctx } = this
    if (d.mode === 'raw') {
      ctx.strokeStyle = rawColor(seg.index)
      ctx.setLineDash([])
    } else {
      const g = d.groupOf[seg.index] ?? 0
      const group = d.groups[g]
      /* 面外是异常，灰掉；其余按组色 */
      ctx.strokeStyle = group?.outside === true ? 'rgba(154, 164, 176, 0.95)' : groupColor(g)
      const reason = group?.reasons[group.members.indexOf(seg.index)]
      /* 只是距离近、bbox 并不相交 —— 画虚线提醒「它跟组里别的不真的连着」；
         贴着（≤0.5mm）的那点缝不值得单独标出来 */
      const dashed = reason?.kind === 'gap' && reason.mm > 0.5
      ctx.setLineDash(dashed ? [5, 4] : [])
    }
    ctx.lineWidth = width
    this.traceSegment(seg)
    ctx.stroke()
  }

  private traceSegment(seg: SegInfo): void {
    const { ctx } = this
    ctx.beginPath()
    for (let i = 0; i < seg.points.length; i += 1) {
      const point = seg.points[i]
      if (point === undefined) continue
      const [px, py] = this.toScreen(point.x, point.y)
      if (i === 0) ctx.moveTo(px, py)
      else ctx.lineTo(px, py)
    }
  }

  private drawLabels(d: LayerViewData): void {
    if (d.segs.length === 0) return
    const { ctx } = this
    const labelAll = d.segs.length <= 60
    ctx.save()
    ctx.font = '10px ui-monospace, SFMono-Regular, Menlo, monospace'
    ctx.textBaseline = 'middle'
    ctx.textAlign = 'left'

    const placed: { x: number; y: number }[] = []
    const canPlace = (x: number, y: number): boolean => {
      for (const p of placed) {
        if (Math.abs(p.x - x) < 18 && Math.abs(p.y - y) < 12) return false
      }
      placed.push({ x, y })
      return true
    }

    for (const seg of d.segs) {
      const first = seg.points[0]
      if (first === undefined) continue
      if (!labelAll && !this.isHighlighted(seg.index, d)) {
        /* 段太多时只标每组的首块，避免糊成一片 */
        const g = d.groupOf[seg.index] ?? 0
        const group = d.groups[g]
        if (group === undefined || group.members[0] !== seg.index) continue
      }
      const [px, py] = this.toScreen(first.x, first.y)
      if (px < 4 || py < 4 || px > this.w - 4 || py > this.h - 4) continue
      if (!canPlace(px, py)) continue
      const label = d.mode === 'group' ? `${(d.groupOf[seg.index] ?? 0) + 1}.${seg.index + 1}` : String(seg.index + 1)
      const width = ctx.measureText(label).width + 6
      ctx.fillStyle = 'rgba(14, 17, 22, 0.82)'
      ctx.beginPath()
      ctx.roundRect(px + 3, py - 7, width, 12, 3)
      ctx.fill()
      ctx.fillStyle = '#d8e2ec'
      ctx.fillText(label, px + 6, py - 1)
    }
    ctx.restore()
  }

  private drawHud(d: LayerViewData, dim: string, text: string): void {
    const { ctx } = this
    ctx.save()
    ctx.font = '11px ui-monospace, SFMono-Regular, Menlo, monospace'
    ctx.textBaseline = 'top'
    ctx.textAlign = 'left'
    const layerText =
      d.layerIndex >= 0
        ? `第 ${d.layerIndex + 1}/${d.layerCount} 层 · Z${d.layerZ.toFixed(2)}`
        : `Z${d.layerZ.toFixed(2)}`
    /* 左下角：左上角留给「显示」眼睛面板，别互相压 */
    ctx.fillStyle = dim
    ctx.fillText(layerText, 10, this.h - 44)
    if (d.segs.length > 0) {
      ctx.fillStyle = text
      ctx.fillText(`${d.segs.length} 段 · ${d.groups.length} 组`, 10, this.h - 28)
    }

    /* 右下角比例尺：100px 对应多少毫米 */
    const barPx = 100
    const mm = barPx / this.scale
    const x = this.w - barPx - 12
    const y = this.h - 18
    ctx.strokeStyle = dim
    ctx.lineWidth = 1
    ctx.setLineDash([])
    ctx.beginPath()
    ctx.moveTo(x, y)
    ctx.lineTo(x + barPx, y)
    ctx.moveTo(x, y - 3)
    ctx.lineTo(x, y + 3)
    ctx.moveTo(x + barPx, y - 3)
    ctx.lineTo(x + barPx, y + 3)
    ctx.stroke()
    ctx.fillStyle = dim
    ctx.textBaseline = 'bottom'
    ctx.fillText(`100px = ${mm.toFixed(1)}mm`, x, y - 5)
    ctx.restore()
  }

  /** 投影对照：上方第一材料层的淡色投影（模型蓝青 / 支撑橙） */
  private drawProjectionAbove(d: LayerViewData, p: Palette): void {
    const res = d.projection
    if (res == null) return
    const { ctx } = this
    ctx.save()
    ctx.lineWidth = 1.1
    ctx.lineCap = 'round'
    for (const kind of ['model', 'support'] as const) {
      ctx.strokeStyle = kind === 'model' ? p.blue : p.amber
      ctx.globalAlpha = kind === 'model' ? 0.3 : 0.22
      ctx.beginPath()
      for (const s of res.aboveStrokes) {
        if (s.kind !== kind) continue
        const [ax, ay] = this.toScreen(s.from.x, s.from.y)
        const [bx, by] = this.toScreen(s.to.x, s.to.y)
        ctx.moveTo(ax, ay)
        ctx.lineTo(bx, by)
      }
      ctx.stroke()
    }
    ctx.restore()
  }

  /** 投影对照：当前支撑面层的路径按上方材料三色着色 */
  private drawProjectionSupport(d: LayerViewData, p: Palette): void {
    const res = d.projection
    if (res == null) return
    const { ctx } = this
    const order: { cls: ProjectionClass; color: string; width: number; dash: number[] }[] = [
      { cls: 'none', color: p.dim, width: 1.4, dash: [4, 3] },
      { cls: 'support', color: p.amber, width: 2.6, dash: [] },
      { cls: 'model', color: p.green, width: 3.4, dash: [] },
    ]
    ctx.save()
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'
    for (const o of order) {
      ctx.strokeStyle = o.color
      ctx.lineWidth = o.width
      ctx.setLineDash(o.dash)
      ctx.globalAlpha = 0.95
      ctx.beginPath()
      for (const s of res.segments) {
        if (s.cls !== o.cls) continue
        const [ax, ay] = this.toScreen(s.from.x, s.from.y)
        const [bx, by] = this.toScreen(s.to.x, s.to.y)
        ctx.moveTo(ax, ay)
        ctx.lineTo(bx, by)
      }
      ctx.stroke()
    }
    ctx.restore()
  }

  /** 投影对照右上角面板：标题 + 三色图例 + 结论 */
  private drawProjectionHud(d: LayerViewData, p: Palette): void {
    const res = d.projection
    if (res == null) return
    const { ctx } = this
    const legend: { color: string; dash: boolean; text: string }[] = [
      { color: p.green, dash: false, text: '接触模型（上方是模型）' },
      { color: p.amber, dash: false, text: '支撑叠支撑（上方是支撑）' },
      { color: p.dim, dash: true, text: '上方无材料' },
    ]
    const conclusion = describeProjection(res).split('；')
    const title = `投影对照 · z=${d.layerZ.toFixed(2)} 支撑面`
    ctx.save()
    ctx.font = '11px ui-monospace, SFMono-Regular, Menlo, monospace'
    ctx.textBaseline = 'top'
    ctx.textAlign = 'left'
    let maxW = ctx.measureText(title).width
    for (const l of legend) maxW = Math.max(maxW, 16 + ctx.measureText(l.text).width)
    for (const c of conclusion) maxW = Math.max(maxW, ctx.measureText(c).width)
    const pad = 8
    const rowH = 15
    const panelW = Math.ceil(maxW) + pad * 2
    const panelH = pad * 2 + 16 + legend.length * rowH + conclusion.length * rowH
    const x0 = Math.max(8, this.w - panelW - 10)
    const y0 = 10
    ctx.fillStyle = p.bg1
    ctx.globalAlpha = 0.92
    ctx.beginPath()
    ctx.roundRect(x0, y0, panelW, panelH, 6)
    ctx.fill()
    ctx.globalAlpha = 1
    ctx.strokeStyle = p.line
    ctx.lineWidth = 1
    ctx.beginPath()
    ctx.roundRect(x0, y0, panelW, panelH, 6)
    ctx.stroke()
    let y = y0 + pad
    ctx.fillStyle = p.text
    ctx.fillText(title, x0 + pad, y)
    y += 16
    for (const l of legend) {
      ctx.strokeStyle = l.color
      ctx.lineWidth = 2.4
      ctx.setLineDash(l.dash ? [3, 2] : [])
      ctx.beginPath()
      const sy = y + 6
      ctx.moveTo(x0 + pad, sy)
      ctx.lineTo(x0 + pad + 10, sy)
      ctx.stroke()
      ctx.setLineDash([])
      ctx.fillStyle = p.dim
      ctx.fillText(l.text, x0 + pad + 16, y)
      y += rowH
    }
    ctx.fillStyle = p.text
    for (const c of conclusion) {
      ctx.fillText(c, x0 + pad, y)
      y += rowH
    }
    ctx.restore()
  }

  private drawProjectionHint(message: string, color: string): void {
    const { ctx } = this
    ctx.save()
    ctx.font = '11px ui-monospace, SFMono-Regular, Menlo, monospace'
    ctx.textAlign = 'right'
    ctx.textBaseline = 'top'
    ctx.fillStyle = color
    ctx.fillText(message, this.w - 10, 10)
    ctx.restore()
  }

  private drawCenterText(message: string, color: string): void {
    const { ctx } = this
    ctx.save()
    ctx.font = '13px ui-sans-serif, system-ui, sans-serif'
    ctx.textAlign = 'center'
    ctx.textBaseline = 'middle'
    ctx.fillStyle = color
    ctx.fillText(message, this.w / 2, this.h / 2)
    ctx.restore()
  }

  private handleWheel = (e: WheelEvent): void => {
    e.preventDefault()
    const rect = this.canvas.getBoundingClientRect()
    const px = e.clientX - rect.left
    const py = e.clientY - rect.top
    const before = this.fromScreen(px, py)
    const factor = Math.exp(-e.deltaY * 0.0015)
    this.scale = Math.max(0.05, Math.min(600, this.scale * factor))
    const after = this.fromScreen(px, py)
    this.cx += before[0] - after[0]
    this.cy += before[1] - after[1]
    this.draw()
  }

  private handleDown = (e: PointerEvent): void => {
    if (e.button !== 0) return
    this.dragging = true
    this.moved = false
    this.dragFrom = { x: e.clientX, y: e.clientY, cx: this.cx, cy: this.cy }
    this.canvas.setPointerCapture(e.pointerId)
  }

  private handleMove = (e: PointerEvent): void => {
    if (!this.dragging) return
    const dx = e.clientX - this.dragFrom.x
    const dy = e.clientY - this.dragFrom.y
    if (Math.abs(dx) + Math.abs(dy) > 3) this.moved = true
    this.cx = this.dragFrom.cx - dx / this.scale
    this.cy = this.dragFrom.cy + dy / this.scale
    this.draw()
  }

  private handleUp = (e: PointerEvent): void => {
    if (!this.dragging) return
    this.dragging = false
    this.canvas.releasePointerCapture(e.pointerId)
    if (this.moved) return
    const rect = this.canvas.getBoundingClientRect()
    const hit = this.pick(e.clientX - rect.left, e.clientY - rect.top)
    this.select(hit)
    this.onPick(hit)
  }

  /** 屏幕点最近的涂胶段（像素阈值 8px） */
  private pick(px: number, py: number): number | null {
    const d = this.data
    if (d === null) return null
    let best: number | null = null
    let bestDistance = 8
    for (const seg of d.segs) {
      for (let i = 1; i < seg.points.length; i += 1) {
        const a = seg.points[i - 1]
        const b = seg.points[i]
        if (a === undefined || b === undefined) continue
        const [ax, ay] = this.toScreen(a.x, a.y)
        const [bx, by] = this.toScreen(b.x, b.y)
        const distance = segDistance(px, py, ax, ay, bx, by)
        if (distance < bestDistance) {
          bestDistance = distance
          best = seg.index
        }
      }
    }
    return best
  }
}
