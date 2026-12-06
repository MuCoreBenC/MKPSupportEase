import { palette } from './theme'
import type { TraceHunk } from '../../src/app/glueLab/trace'

/** 只画 hunk 里识得出的 G1 X/Y 行：回放看的是「这一步改了哪条线」 */
export class FlowView {
  private canvas: HTMLCanvasElement
  private ctx: CanvasRenderingContext2D
  private hunk: TraceHunk | null = null
  private w = 1
  private h = 1
  private dpr = window.devicePixelRatio || 1

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas
    const ctx = canvas.getContext('2d')
    if (ctx === null) throw new Error('flow canvas 拿不到 2d context')
    this.ctx = ctx
    this.resize()
  }

  resize(): void {
    const rect = this.canvas.getBoundingClientRect()
    this.w = Math.max(1, rect.width)
    this.h = Math.max(1, rect.height)
    this.canvas.width = Math.round(this.w * this.dpr)
    this.canvas.height = Math.round(this.h * this.dpr)
    this.ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0)
    this.draw()
  }

  setHunk(hunk: TraceHunk | null): void {
    this.hunk = hunk
    this.draw()
  }

  private draw(): void {
    const p = palette()
    const { ctx } = this
    ctx.clearRect(0, 0, this.w, this.h)
    ctx.fillStyle = p.bg
    ctx.fillRect(0, 0, this.w, this.h)
    const hunk = this.hunk
    if (hunk === null) {
      ctx.fillStyle = p.dim
      ctx.font = '12px ui-monospace, monospace'
      ctx.fillText('这一步没有逐行差异 · 看上方行段色带', 12, 22)
      return
    }

    ctx.fillStyle = p.dim
    ctx.font = '11px ui-monospace, monospace'
    ctx.fillText(`行 ${hunk.beforeStart}–${hunk.beforeEnd} → 行 ${hunk.afterStart}–${hunk.afterEnd}`, 12, 18)

    const before = pointsOf(hunk.before)
    const after = pointsOf(hunk.after)
    const all = [...before, ...after]
    if (all.length === 0) {
      ctx.fillText('这段 hunk 里没有 G1 X/Y', 12, 36)
      return
    }
    let minX = Number.POSITIVE_INFINITY
    let minY = Number.POSITIVE_INFINITY
    let maxX = Number.NEGATIVE_INFINITY
    let maxY = Number.NEGATIVE_INFINITY
    for (const pt of all) {
      minX = Math.min(minX, pt.x)
      minY = Math.min(minY, pt.y)
      maxX = Math.max(maxX, pt.x)
      maxY = Math.max(maxY, pt.y)
    }
    const spanX = Math.max(0.5, maxX - minX)
    const spanY = Math.max(0.5, maxY - minY)
    const topPad = 30
    const scale = Math.min((this.w - 40) / spanX, (this.h - topPad - 20) / spanY)
    const cx = (minX + maxX) / 2
    const cy = (minY + maxY) / 2
    const at = (pt: { x: number; y: number }) => ({
      x: this.w / 2 + (pt.x - cx) * scale,
      y: topPad + (this.h - topPad - 20) / 2 - (pt.y - cy) * scale,
    })

    ctx.lineWidth = 2
    ctx.lineJoin = 'round'
    ctx.setLineDash([4, 3])
    ctx.strokeStyle = '#d98080'
    trace(ctx, before, at)
    ctx.setLineDash([])
    ctx.strokeStyle = '#7bc8a0'
    trace(ctx, after, at)
  }
}

interface Pt {
  x: number
  y: number
}

function pointsOf(lines: readonly string[]): Pt[] {
  const out: Pt[] = []
  for (const line of lines) {
    const m = /^\s*G1\b.*?\bX(-?[\d.]+).*?\bY(-?[\d.]+)/i.exec(line)
    if (m === null) continue
    out.push({ x: Number(m[1]), y: Number(m[2]) })
  }
  return out
}

function trace(ctx: CanvasRenderingContext2D, pts: Pt[], at: (p: Pt) => Pt): void {
  if (pts.length === 0) return
  ctx.beginPath()
  const first = at(pts[0] as Pt)
  ctx.moveTo(first.x, first.y)
  for (let i = 1; i < pts.length; i += 1) {
    const p = at(pts[i] as Pt)
    ctx.lineTo(p.x, p.y)
  }
  ctx.stroke()
}
