/** 三份导出物：SVG / 热区 JSON / 可直接 import 的 TS */
import { pathOf } from './build.ts'
import { anchorOf, fitFontSize } from './textruns.ts'
import type { Config, Doc, Shape, ShapePatch, TextPatch, TextRun, ThemeOptions } from './types.ts'

/** 主题键 ↔ CSS 变量名的唯一对照表：导出用它写、`adopt.ts` 用它反查 */
export const VAR_MAP: [keyof ThemeOptions, string][] = [
  ['bg', '--calib-bg'],
  ['plateFill', '--calib-plate-fill'],
  ['plateStroke', '--calib-plate-stroke'],
  ['plateWidth', '--calib-plate-width'],
  ['padFill', '--calib-pad-fill'],
  ['padStroke', '--calib-pad-stroke'],
  ['padWidth', '--calib-pad-width'],
  ['markFill', '--calib-mark-fill'],
  ['markStroke', '--calib-mark-stroke'],
  ['markWidth', '--calib-mark-width'],
  ['xFill', '--calib-x-fill'],
  ['xStroke', '--calib-x-stroke'],
  ['xSel', '--calib-x-sel'],
  ['yFill', '--calib-y-fill'],
  ['yStroke', '--calib-y-stroke'],
  ['ySel', '--calib-y-sel'],
  ['barFill', '--calib-bar-fill'],
  ['barStroke', '--calib-bar-stroke'],
  ['barWidth', '--calib-bar-width'],
  ['glyphFill', '--calib-glyph-fill'],
  ['glyphStroke', '--calib-glyph-stroke'],
  ['glyphWidth', '--calib-glyph-width'],
  ['selFill', '--calib-sel-fill'],
  ['selStroke', '--calib-sel-stroke'],
  ['selWidth', '--calib-sel-width'],
]

export function themeVars(theme: ThemeOptions, indent = '    '): string {
  return VAR_MAP.map(([key, name]) => `${indent}${name}: ${theme[key]};`).join('\n')
}

const ROLE_STYLE = `  .plate { fill: var(--calib-plate-fill); stroke: var(--calib-plate-stroke); stroke-width: var(--calib-plate-width) }
  .pad   { fill: var(--calib-pad-fill);   stroke: var(--calib-pad-stroke);   stroke-width: var(--calib-pad-width) }
  .mark  { fill: var(--calib-mark-fill);  stroke: var(--calib-mark-stroke);  stroke-width: var(--calib-mark-width) }
  .bar   { fill: var(--calib-bar-fill);   stroke: var(--calib-bar-stroke);   stroke-width: var(--calib-bar-width) }
  .axis-x { fill: var(--calib-x-fill); stroke: var(--calib-x-stroke); stroke-width: var(--calib-mark-width) }
  .axis-y { fill: var(--calib-y-fill); stroke: var(--calib-y-stroke); stroke-width: var(--calib-mark-width) }
  .axis-x[data-on="true"] { fill: var(--calib-x-sel) }
  .axis-y[data-on="true"] { fill: var(--calib-y-sel) }
  .glyph { fill: var(--calib-glyph-fill); stroke: var(--calib-glyph-stroke); stroke-width: var(--calib-glyph-width) }
  .open  { fill: none; stroke: #d9714a; stroke-width: .25 }
  .tri   { stroke: none }
  .hit   { fill: transparent; stroke: none }
  [data-hit="true"] { cursor: pointer }
  [data-hit="false"] { pointer-events: none }
  path[data-on="true"] { fill: var(--calib-sel-fill); stroke: var(--calib-sel-stroke); stroke-width: var(--calib-sel-width) }`

const ORDER = { plate: 0, mark: 1, bar: 2, glyph: 3, pad: 4, text: 8, ignore: 9 }

export const visible = (doc: Doc) =>
  doc.shapes
    .filter((s) => s.role !== 'ignore' && s.role !== 'text' && !s.hidden)
    .sort((a, b) => ORDER[a.role] - ORDER[b.role] || b.area - a.area)

/** 已填文案、成员图形已让位的文本行 */
export const liveRuns = (doc: Doc) => doc.texts.filter((r) => r.filled && r.text.length > 0)

const esc = (s: string) =>
  s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')

/** 行宽对齐：textLength 只调字距不拉字形，所以真字能落进原刻字的包围盒 */
function fitAttrs(run: TextRun, cfg: Config) {
  if (cfg.text.letterFit === 'textLength' && run.text.length > 1) {
    return ` textLength="${run.runLength}" lengthAdjust="spacing"`
  }
  if (cfg.text.letterFit === 'letterSpacing' && run.text.length > 1) {
    const size = fitFontSize(run)
    const per = (run.runLength - size * run.text.length) / Math.max(run.text.length - 1, 1)
    return ` letter-spacing="${Number(per.toFixed(3))}"`
  }
  return ''
}

export function textNode(run: TextRun, cfg: Config, indent = '  ') {
  const at = anchorOf(run, cfg.text.baselineNudge)
  const rot = at.rotate ? ` transform="rotate(${at.rotate} ${at.x} ${at.y})"` : ''
  const anchor = run.vertical || run.anchor === 'middle' ? 'middle' : run.anchor
  const mid = run.vertical || run.anchor === 'middle' ? ' dominant-baseline="central"' : ''
  return (
    `${indent}<text class="label" data-id="${run.id}" data-hit="${run.hit}" x="${at.x}" y="${at.y}"` +
    ` font-size="${fitFontSize(run)}" text-anchor="${anchor}"${mid}${rot}${fitAttrs(run, cfg)}>` +
    `${esc(run.text)}</text>`
  )
}

const axisClass = (s: Shape) =>
  s.role === 'mark' && (s.axis === 'x' || s.axis === 'y') ? ` axis-${s.axis}` : ''

const attrs = (s: Shape, cfg: Config) => {
  const hit = cfg.hit.clickableRoles.includes(s.role)
  const cls = `${s.open ? 'open' : s.role}${axisClass(s)}${s.tri ? ' tri' : ''}`
  const bits = [`class="${cls}"`, `data-id="${s.id}"`, `data-hit="${hit}"`]
  if (s.value !== undefined) bits.push(`data-value="${s.value}"`)
  if (s.label) bits.push(`data-label="${s.label}"`)
  return bits.join(' ')
}

const fillRule = (s: Shape) => (s.tri ? 'nonzero' : 'evenodd')

/** 命中用图形本身还是额外矩形（细线太细时矩形更好点）。热区不上色，只接鼠标 */
const hitRect = (s: Shape, grow: number) =>
  `<rect class="hit" x="${(s.bbox[0] - grow).toFixed(3)}" y="${(s.bbox[1] - grow).toFixed(3)}" width="${(s.bbox[2] - s.bbox[0] + grow * 2).toFixed(3)}" height="${(s.bbox[3] - s.bbox[1] + grow * 2).toFixed(3)}"`

export function emitSvg(doc: Doc, cfg: Config, all?: Record<string, ThemeOptions>): string {
  const [, , w, h] = doc.viewBox
  const body = visible(doc)
    .map((s) => {
      const path = `  <path ${attrs(s, cfg)} fill-rule="${fillRule(s)}" d="${pathOf(s)}"/>`
      if (cfg.hit.hitShape !== 'rect' || !cfg.hit.clickableRoles.includes(s.role)) return path
      const plain = `  <path class="${s.open ? 'open' : s.role}${axisClass(s)}${s.tri ? ' tri' : ''}" data-hit="false" fill-rule="${fillRule(s)}" d="${pathOf(s)}"/>`
      return `${plain}\n  ${hitRect(s, cfg.hit.hitGrow)} ${attrs(s, cfg)}/>`
    })
    .join('\n')

  const labels = liveRuns(doc)
    .map((r) => textNode(r, cfg))
    .join('\n')

  // 全部配色套都内嵌进来：改根元素的 data-theme 就整套换色，不用重新导出。
  // 每套只有 20 多行 CSS 变量，相对上百 KB 的路径数据可以忽略
  const active = cfg.palette ?? ''
  const themed = Object.entries(all ?? {})
    .map(([name, t]) => `  svg[data-theme="${esc(name).replace(/"/g, '&quot;')}"] {\n${themeVars(t)}\n  }`)
    .join('\n')

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" data-model="${doc.model}" data-unit="mm"${active ? ` data-theme="${esc(active).replace(/"/g, '&quot;')}"` : ''}>
<style>
  svg {
${themeVars(cfg.theme)}
    background: var(--calib-bg);
  }
${themed ? `${themed}\n` : ''}${ROLE_STYLE}
  .label {
    fill: var(--calib-glyph-fill);
    font-family: ${cfg.text.fontFamily};
    font-weight: ${cfg.text.fontWeight};
    white-space: pre;
  }
</style>
${body}${labels ? `\n${labels}` : ''}
</svg>
`
}

export interface Hotspot {
  id: string
  role: string
  value?: number
  label?: string
  index?: number
  axis?: string
  bbox: [number, number, number, number]
  center: [number, number]
}

export const hotspotsOf = (doc: Doc, cfg: Config): Hotspot[] => [
  ...visible(doc)
    .filter((s) => cfg.hit.clickableRoles.includes(s.role))
    .sort((a, b) => (a.index ?? 0) - (b.index ?? 0) || a.bbox[0] - b.bbox[0])
    .map((s) => ({
      id: s.id,
      role: s.role,
      ...(s.value === undefined ? {} : { value: s.value }),
      ...(s.label ? { label: s.label } : {}),
      ...(s.index === undefined ? {} : { index: s.index }),
      ...(s.axis === undefined ? {} : { axis: s.axis }),
      bbox: s.bbox,
      center: [
        Number(((s.bbox[0] + s.bbox[2]) / 2).toFixed(3)),
        Number(((s.bbox[1] + s.bbox[3]) / 2).toFixed(3)),
      ] as [number, number],
    })),
  ...liveRuns(doc)
    .filter((r) => r.hit)
    .map((r) => ({
      id: r.id,
      role: 'text',
      label: r.text,
      bbox: r.bbox,
      center: [
        Number(((r.bbox[0] + r.bbox[2]) / 2).toFixed(3)),
        Number(((r.bbox[1] + r.bbox[3]) / 2).toFixed(3)),
      ] as [number, number],
    })),
]

export function emitHotspots(doc: Doc, cfg: Config): string {
  return `${JSON.stringify(
    {
      model: doc.model,
      viewBox: doc.viewBox,
      unit: 'mm',
      hitGrow: cfg.hit.hitGrow,
      selectMode: cfg.hit.selectMode,
      hotspots: hotspotsOf(doc, cfg),
    },
    null,
    2,
  )}\n`
}

/** 应用直接 import：真实 path 数组 + 热区 + 全部配色，运行时零解析 */
export function emitTs(doc: Doc, cfg: Config, all?: Record<string, ThemeOptions>): string {
  // 和 emitSvg 同样的绘制层序（底板 → 细线 → 连接条 → 刻字 → 刻度块），
  // 但不滤掉 hidden，以便产物保留 s0 这类默认隐藏的图形供工作台切换显隐
  const paths = doc.shapes
    .filter((s) => s.role !== 'ignore' && s.role !== 'text')
    .sort((a, b) => ORDER[a.role] - ORDER[b.role] || b.area - a.area)
    .map((s) => {
      const bits = [`role: '${s.role}'`, `id: '${s.id}'`]
      if (s.value !== undefined) bits.push(`value: ${s.value}`)
      if (s.label) bits.push(`label: '${s.label}'`)
      // 三角面并集（重叠图形）必须走 nonzero；普通单环/带孔轮廓走 evenodd
      if (s.tri) bits.push(`rule: 'nonzero'`)
      if (s.hidden) bits.push(`hidden: true`)
      if (s.role === 'mark' && (s.axis === 'x' || s.axis === 'y'))
        bits.push(`axis: '${s.axis}'`)
      bits.push(`hit: ${cfg.hit.clickableRoles.includes(s.role)}`)
      bits.push(`d: '${pathOf(s)}'`)
      return `  { ${bits.join(', ')} },`
    })
    .join('\n')

  const theme = VAR_MAP.map(([key, name]) => `  '${name}': '${cfg.theme[key]}',`).join('\n')
  // 全部配色套一起导出，下游按名字挑、或按背景亮度自己推导亮暗
  const themes = Object.entries(all ?? { [cfg.palette ?? 'default']: cfg.theme })
    .map(
      ([name, t]) =>
        `  ${JSON.stringify(name)}: {\n${VAR_MAP.map(([key, v]) => `    '${v}': '${t[key]}',`).join('\n')}\n  },`,
    )
    .join('\n')

  const texts = liveRuns(doc)
    .map((r) => {
      const at = anchorOf(r, cfg.text.baselineNudge)
      const bits = [
        `id: '${r.id}'`,
        `text: ${JSON.stringify(r.text)}`,
        `x: ${at.x}`,
        `y: ${at.y}`,
        `fontSize: ${fitFontSize(r)}`,
        `anchor: '${r.vertical || r.anchor === 'middle' ? 'middle' : r.anchor}'`,
      ]
      if (at.rotate) bits.push(`rotate: ${at.rotate}`)
      if (cfg.text.letterFit === 'textLength' && r.text.length > 1) {
        bits.push(`textLength: ${r.runLength}`)
      }
      bits.push(`hit: ${r.hit}`)
      return `  { ${bits.join(', ')} },`
    })
    .join('\n')

  return `/* 由 tools/stl-svg 生成，勿手改。重跑工作台或 npm run stl:svg 覆盖。 */
export interface CalibPath {
  role: 'plate' | 'pad' | 'mark' | 'bar' | 'glyph'
  id: string
  value?: number
  label?: string
  /** 只有三角面并集（重叠图形）才带；缺省按 evenodd 填 */
  rule?: 'nonzero'
  /** 默认不显示的图形（如外框），工作台可再切显隐 */
  hidden?: boolean
  /** XY 板可点校准线的归属轴：x = 竖线、y = 横线 */
  axis?: 'x' | 'y'
  hit: boolean
  d: string
}

export interface CalibText {
  id: string
  text: string
  x: number
  y: number
  fontSize: number
  anchor: 'start' | 'middle' | 'end'
  rotate?: number
  textLength?: number
  hit: boolean
}

export const MODEL = '${doc.model}'
export const VIEW_BOX: [number, number, number, number] = ${JSON.stringify(doc.viewBox)}
export const UNIT = 'mm'
export const FONT_FAMILY = ${JSON.stringify(cfg.text.fontFamily)}
export const FONT_WEIGHT = ${cfg.text.fontWeight}

export const PATHS: CalibPath[] = [
${paths}
]

export const TEXTS: CalibText[] = [
${texts}
]

export const HOTSPOTS = ${JSON.stringify(hotspotsOf(doc, cfg))} as const

/** 命中层：矩形 = 热区 bbox 四边各外扩 HIT_GROW（与导出的 SVG 里那层 .hit 同一口径） */
export const HIT_GROW = ${cfg.hit.hitGrow}
export const HIT_SHAPE = ${JSON.stringify(cfg.hit.hitShape)}
export const SELECT_MODE = ${JSON.stringify(cfg.hit.selectMode)}


/** 全部配色套：套名 → CSS 变量表。换配色把某一套灌进 style 即可 */
export const THEMES: Record<string, Record<string, string>> = {
${themes}
}

export const ACTIVE_THEME = ${JSON.stringify(cfg.palette ?? Object.keys(all ?? {})[0] ?? 'default')}

/** 当前那一套，等于 THEMES[ACTIVE_THEME]；保留这个导出，老代码不用改 */
export const THEME: Record<string, string> = {
${theme}
}
`
}

/** 把当前文本行写回配置，换模型重跑时靠它把文案认回来 */
export const textPatches = (doc: Doc): TextPatch[] =>
  doc.texts
    .filter((r) => r.text.length > 0)
    .map((r) => ({
      match: {
        center: [
          Number(((r.bbox[0] + r.bbox[2]) / 2).toFixed(3)),
          Number(((r.bbox[1] + r.bbox[3]) / 2).toFixed(3)),
        ] as [number, number],
        size: [
          Number((r.bbox[2] - r.bbox[0]).toFixed(3)),
          Number((r.bbox[3] - r.bbox[1]).toFixed(3)),
        ] as [number, number],
      },
      text: r.text,
      fontSize: r.fontSize,
      anchor: r.anchor,
      rotate: r.rotate,
      hit: r.hit,
    }))

/** 手工改过的图形写回配置：角色、隐藏、刻度值 */
export const shapePatches = (doc: Doc): ShapePatch[] =>
  doc.shapes
    .filter((s) => s.locked || s.hidden || s.label !== undefined)
    .map((s) => ({
      match: {
        center: [
          Number(((s.bbox[0] + s.bbox[2]) / 2).toFixed(3)),
          Number(((s.bbox[1] + s.bbox[3]) / 2).toFixed(3)),
        ] as [number, number],
        size: [s.w, s.h] as [number, number],
      },
      role: s.role,
      ...(s.hidden ? { hidden: true } : {}),
      ...(s.value === undefined ? {} : { value: s.value }),
      ...(s.label === undefined ? {} : { label: s.label }),
      ...(s.axis === undefined ? {} : { axis: s.axis }),
      ...(s.calibrated ? { calibrated: true } : {}),
    }))

export const emitConfig = (cfg: Config, doc?: Doc) =>
  `${JSON.stringify(
    doc ? { ...cfg, texts: textPatches(doc), shapes: shapePatches(doc) } : cfg,
    null,
    2,
  )}\n`

/** 宽松合并：缺的键用默认值，多的键忽略 */
export function mergeConfig(base: Config, patch: unknown): Config {
  if (!patch || typeof patch !== 'object') return base
  const p = patch as Partial<Config>
  return {
    geom: { ...base.geom, ...(p.geom ?? {}) },
    group: { ...base.group, ...(p.group ?? {}) },
    theme: { ...base.theme, ...(p.theme ?? {}) },
    hit: { ...base.hit, ...(p.hit ?? {}) },
    text: { ...base.text, ...(p.text ?? {}) },
    ...(p.palette ? { palette: p.palette } : {}),
    ...(p.palettes ? { palettes: p.palettes } : {}),
    ...(p.texts ? { texts: p.texts } : {}),
    ...(p.shapes ? { shapes: p.shapes } : {}),
  }
}
