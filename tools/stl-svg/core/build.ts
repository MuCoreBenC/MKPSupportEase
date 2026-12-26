/** 把一份 STL 变成一份可渲染 / 可导出的 Doc */
import { parseStl, reorient, splitComponents } from './stl.ts'
import { faceOutline, outlineOf, shoelace, triangleFill, unionOutline, upSpan } from './outline.ts'
import { applyShapePatches, classify, renumber } from './classify.ts'
import { applyPatches, buildRuns } from './textruns.ts'
import { PREFILL } from './prefill.ts'
import type { Config, Doc, Pt, Shape, TextRun } from './types.ts'

const round = (v: number, d: number) => Number(v.toFixed(d))

export function buildDoc(buf: ArrayBuffer, model: string, cfg: Config, now = 0): Doc {
  const t0 = now || (typeof performance !== 'undefined' ? performance.now() : 0)
  const parsed = parseStl(buf)
  // 先摆正：哪个轴最薄就把它当厚度轴，导出时 Up 是 Y 还是 Z 都能吃
  const oriented = reorient(parsed)
  const thickness = parsed.bbox[5] - parsed.bbox[2]
  const flat = thickness <= cfg.geom.flatTol
  // 压成一层面的平板件：法线朝哪都算；一个面就是一条轮廓，不做边抵消
  const geom = {
    ...cfg.geom,
    absNormals: cfg.geom.absNormals || flat,
    faceMode: cfg.geom.faceMode || flat,
  }
  // 面模式用自己的简化容差（默认 0 = 原样输出，保住字形孔洞的桥）
  if (geom.faceMode) geom.tol = cfg.geom.tolFace
  const { groups, vertices } = geom.faceMode
    ? { groups: parsed.tris.map((t) => [t]), vertices: parsed.vertices }
    : splitComponents(parsed.tris, geom.weld)

  interface Raw {
    loops: Pt[][]
    open: boolean
    tri: boolean
    z: number
  }
  const raws: Raw[] = []
  let rawPoints = 0
  let minX = Infinity
  let minY = Infinity
  let maxX = -Infinity
  let maxY = -Infinity

  for (const comp of groups) {
    // 面模式：面本身就是轮廓；斜面带：三角面填充；普通平面：优先求重叠三角面的干净并集轮廓
    let tri = !geom.faceMode && geom.triFallback && upSpan(comp, geom.nzMin, geom.absNormals) > geom.flatTol
    let o = geom.faceMode
      ? faceOutline(comp, geom)
      : tri
        ? triangleFill(comp, geom)
        : { loops: [], open: false, rawPoints: 0 }
    if (!geom.faceMode && !tri) {
      /*
       * 新 STL 的字形/图形常由互相重叠的小三角面拼成（SVG 拉伸常见）：
       * 老「只留一次性边」的轮廓会漏掉重叠区，退回原始三角面虽然面积完整但全是三角锯齿边。
       * 能求出「三角面并集边界」就用它（干净可简化、evenodd 可填）；求不出再退回老路。
       */
      const u = geom.byZ ? null : unionOutline(comp, geom)
      if (u && u.loops.length > 0 && !u.open) {
        o = u
      } else {
        o = outlineOf(comp, geom)
        if (geom.triFallback) {
          const loopArea = o.loops.reduce((s, l) => s + shoelace(l), 0)
          let triArea = 0
          for (const t of comp) {
            if ((geom.absNormals ? Math.abs(t.nz) : t.nz) <= geom.nzMin) continue
            for (let k = 1; k + 1 < t.v.length; k += 1) {
              const [ax, ay] = t.v[0]
              const [bx, by] = t.v[k]
              const [cx, cy] = t.v[k + 1]
              triArea += Math.abs((bx - ax) * (cy - ay) - (by - ay) * (cx - ax)) / 2
            }
          }
          if (triArea > loopArea * 1.02 + 1e-6) {
            o = triangleFill(comp, geom)
            tri = true
          }
        }
      }
    }
    if (o.loops.length === 0) continue
    rawPoints += o.rawPoints
    let z = -Infinity
    for (const t of comp) for (const v of t.v) z = Math.max(z, v[2])
    for (const loop of o.loops) {
      for (const [x, y] of loop) {
        if (x < minX) minX = x
        if (x > maxX) maxX = x
        if (y < minY) minY = y
        if (y > maxY) maxY = y
      }
    }
    raws.push({ loops: o.loops, open: o.open, tri, z })
  }

  const d = cfg.geom.decimals
  const shapes: Shape[] = []
  let points = 0

  raws.forEach((raw, i) => {
    // SVG 坐标：原点挪到左下角，y 向下翻转
    const loops = raw.loops.map((loop) =>
      loop.map(([x, y]): Pt => [round(x - minX, d), round(maxY - y, d)]),
    )
    const flat = loops.flat()
    points += flat.length
    const xs = flat.map((p) => p[0])
    const ys = flat.map((p) => p[1])
    const bbox: Shape['bbox'] = [
      Math.min(...xs),
      Math.min(...ys),
      Math.max(...xs),
      Math.max(...ys),
    ]
    shapes.push({
      id: `s${i}`,
      role: 'glyph',
      loops,
      open: raw.open,
      tri: raw.tri,
      bbox,
      w: round(bbox[2] - bbox[0], 3),
      h: round(bbox[3] - bbox[1], 3),
      area: round(
        loops.reduce((s, l) => s + shoelace(l), 0),
        3,
      ),
      z: round(raw.z, 3),
      points: flat.length,
    })
  })

  classify(shapes, cfg.group)
  // 手工改动（角色 / 隐藏 / 刻度值）也在这里认回来：以前只有工作台页面做这一步，
  // 命令行重生成就把「这条线是底板」这类改动悄悄丢了，两条路必须一致。
  applyShapePatches(shapes, cfg.shapes)
  renumber(shapes, cfg.group)

  // 刻字聚成文本行：成员图形整组转成 text，导出时不再吐折线路径
  let texts: TextRun[] = []
  if (cfg.text.autoRuns) {
    texts = applyPatches(buildRuns(shapes, cfg.text), cfg.texts ?? PREFILL[model])
    const byId = new Map(shapes.map((s) => [s.id, s]))
    for (const run of texts) {
      if (!run.filled) continue
      for (const id of run.members) {
        const s = byId.get(id)
        if (s) s.role = 'text'
      }
    }
  }

  const t1 = typeof performance !== 'undefined' ? performance.now() : t0
  return {
    model,
    viewBox: [0, 0, round(maxX - minX, d), round(maxY - minY, d)],
    shapes,
    texts,
    stats: {
      triangles: parsed.tris.length,
      vertices,
      components: groups.length,
      bbox: parsed.bbox,
      thickness: round(parsed.bbox[5] - parsed.bbox[2], 3),
      rawPoints,
      points,
      ms: Math.round(t1 - t0),
      runs: texts.length,
      pending: texts.filter((r) => !r.filled).length,
      plane: oriented.plane,
    },
  }
}

export const pathOf = (shape: Shape) =>
  shape.loops.map((l) => `M${l.map((p) => `${p[0]} ${p[1]}`).join('L')}Z`).join('')
