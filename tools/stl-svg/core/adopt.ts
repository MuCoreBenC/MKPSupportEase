/**
 * 反向读产物：把 `*.generated.ts` 认回成工作台能编辑的 `Doc` + 参数。
 *
 * 为什么可以这么做：`d` 由 `build.ts` 的 `pathOf` 生成，只有 `M x y L x y … Z` 一种形态，
 * 坐标又已经按 `geom.decimals` 圆整过 —— 反解再导出必须逐字节一致，这是本模块的验收线。
 *
 * 认不出就抛错，不返回半块板：残缺的几何一旦写回项目就是脏产物。
 */
import { applyShapePatches } from './classify.ts'
import { VAR_MAP, mergeConfig } from './emit.ts'
import { shoelace } from './outline.ts'
import { DEFAULTS } from './types.ts'
import type { Config, Doc, Pt, Role, Shape, TextRun, ThemeOptions } from './types.ts'

const PATH_ROLES = new Set<Role>(['plate', 'pad', 'mark', 'bar', 'glyph'])
const round = (v: number, d = 3) => Number(v.toFixed(d))

export interface ArtifactPath {
  role: Role
  id: string
  value?: number
  label?: string
  /** 只有三角面并集（重叠图形）才带 */
  rule?: 'nonzero'
  /** 默认不显示的图形 */
  hidden?: boolean
  /** XY 板校准线的归属轴 */
  axis?: 'x' | 'y'
  hit: boolean
  d: string
}

export interface ArtifactText {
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

export interface Artifact {
  model: string
  viewBox: [number, number, number, number]
  fontFamily: string
  fontWeight: number
  paths: ArtifactPath[]
  texts: ArtifactText[]
  /** 回填 index / axis / 定标标记，其余字段导出时会重算 */
  hotspots: { id: string; index?: number; axis?: string; value?: number; label?: string }[]
  hitGrow: number
  hitShape: 'path' | 'rect'
  selectMode: 'single' | 'multi'
  /** 套名 → 完整 ThemeOptions（差异化交给 main.ts 的 BUILTIN 口径去做） */
  themes: Record<string, ThemeOptions>
  activeTheme: string
}

const fail = (msg: string): never => {
  throw new Error(msg)
}

/** 取单行标量：`export const X = 值` */
const scalar = (src: string, name: string) =>
  new RegExp(`^export const ${name}(?::[^=]+)? = (.+)$`, 'm')
    .exec(src)?.[1]
    .trim()
    .replace(/ as const$/, '')
    .replace(/,$/, '') ?? null

/** 取多行块：`export const X = [ … \n]` 或 `{ … \n}` */
function block(src: string, name: string, close: ']' | '}') {
  const at = src.indexOf(`export const ${name}`)
  if (at < 0) return null
  const from = src.indexOf('=', at) + 1
  const to = src.indexOf(`\n${close}`, from)
  return to < 0 ? null : src.slice(from, to + 2).trim()
}

/** `M x y L x y … Z` 的逆，pathOf 的镜像。出现别的指令就是不认识的产物 */
export function loopsOf(d: string, id: string): Pt[][] {
  if (/[^MLZ\d.\-\s]/.test(d)) fail(`「${id}」的 d 里有 M/L/Z 之外的指令，这不是本工具生成的产物`)
  return d
    .split('M')
    .filter((s) => s.length > 0)
    .map((seg) => {
      if (!seg.endsWith('Z')) fail(`「${id}」有一段没闭合（缺 Z）`)
      return seg.slice(0, -1).split('L').map((pt): Pt => {
        const [x, y] = pt.trim().split(/\s+/).map(Number)
        if (!Number.isFinite(x) || !Number.isFinite(y)) fail(`「${id}」的 d 里有认不出的坐标：${pt}`)
        return [x, y]
      })
    })
}

const PATH_LINE =
  /^\s*\{ role: '([a-z]+)', id: '([^']+)'(?:, value: (-?[\d.]+))?(?:, label: '([^']*)')?(?:, rule: '(nonzero)')?(?:, hidden: (true))?(?:, axis: '(x|y)')?, hit: (true|false), d: '([^']*)' \},?$/

const TEXT_LINE =
  /^\s*\{ id: '([^']+)', text: ("(?:[^"\\]|\\.)*"), x: (-?[\d.]+), y: (-?[\d.]+), fontSize: (-?[\d.]+), anchor: '(start|middle|end)'(?:, rotate: (-?[\d.]+))?(?:, textLength: (-?[\d.]+))?, hit: (true|false) \},?$/

/** THEMES：套名是 JSON 串、变量名与值是单引号，JSON.parse 吃不下，按形状抠 */
function parseThemes(src: string): Record<string, Record<string, string>> {
  const out: Record<string, Record<string, string>> = {}
  const body = block(src, 'THEMES', '}') ?? ''
  for (const m of body.matchAll(/("(?:[^"\\]|\\.)*"):\s*\{([^}]*)\}/g)) {
    const vars: Record<string, string> = {}
    for (const v of m[2].matchAll(/'(--calib-[a-z-]+)':\s*'([^']*)'/g)) vars[v[1]] = v[2]
    out[JSON.parse(m[1]) as string] = vars
  }
  return out
}

/** CSS 变量表 → ThemeOptions：数值键按默认值的类型转，缺的键回落默认 */
function themeOf(vars: Record<string, string>): ThemeOptions {
  const out = { ...DEFAULTS.theme } as unknown as Record<string, unknown>
  for (const [key, name] of VAR_MAP) {
    const raw = vars[name]
    if (raw === undefined) continue
    out[key] = typeof DEFAULTS.theme[key] === 'number' ? Number(raw) : raw
  }
  return out as unknown as ThemeOptions
}

export function parseGenerated(src: string): Artifact {
  const model = /export const MODEL = '([^']+)'/.exec(src)?.[1] ?? fail('产物里找不到 MODEL')
  const viewBox = JSON.parse(scalar(src, 'VIEW_BOX') ?? fail('产物里找不到 VIEW_BOX'))

  const paths: ArtifactPath[] = []
  const pathBody = block(src, 'PATHS', ']') ?? fail('产物里找不到 PATHS')
  for (const line of pathBody.split('\n')) {
    const t = line.trim()
    if (t === '[' || t === ']' || t.length === 0) continue
    const m = PATH_LINE.exec(line) ?? fail(`PATHS 第 ${paths.length + 1} 条认不出，产物可能被手改过：\n${t.slice(0, 90)}…`)
    const role = m[1] as Role
    if (!PATH_ROLES.has(role)) fail(`认不出的角色「${role}」`)
    paths.push({
      role,
      id: m[2],
      ...(m[3] === undefined ? {} : { value: Number(m[3]) }),
      ...(m[4] === undefined ? {} : { label: m[4] }),
      ...(m[5] === undefined ? {} : { rule: 'nonzero' as const }),
      ...(m[6] === undefined ? {} : { hidden: true }),
      ...(m[7] === undefined ? {} : { axis: m[7] as 'x' | 'y' }),
      hit: m[8] === 'true',
      d: m[9],
    })
  }

  const texts: ArtifactText[] = []
  for (const line of (block(src, 'TEXTS', ']') ?? '[]').split('\n')) {
    const t = line.trim()
    if (t === '[' || t === ']' || t.length === 0) continue
    const m = TEXT_LINE.exec(line) ?? fail(`TEXTS 第 ${texts.length + 1} 条认不出：\n${t.slice(0, 90)}…`)
    texts.push({
      id: m[1],
      text: JSON.parse(m[2]) as string,
      x: Number(m[3]),
      y: Number(m[4]),
      fontSize: Number(m[5]),
      anchor: m[6] as ArtifactText['anchor'],
      ...(m[7] === undefined ? {} : { rotate: Number(m[7]) }),
      ...(m[8] === undefined ? {} : { textLength: Number(m[8]) }),
      hit: m[9] === 'true',
    })
  }

  const themesRaw = parseThemes(src)
  const themes: Record<string, ThemeOptions> = {}
  for (const [name, vars] of Object.entries(themesRaw)) themes[name] = themeOf(vars)

  return {
    model,
    viewBox,
    fontFamily: JSON.parse(scalar(src, 'FONT_FAMILY') ?? '"system-ui, sans-serif"') as string,
    fontWeight: Number(scalar(src, 'FONT_WEIGHT') ?? 400),
    paths,
    texts,
    hotspots: JSON.parse(scalar(src, 'HOTSPOTS') ?? '[]'),
    hitGrow: Number(scalar(src, 'HIT_GROW') ?? DEFAULTS.hit.hitGrow),
    hitShape: JSON.parse(scalar(src, 'HIT_SHAPE') ?? '"path"'),
    selectMode: JSON.parse(scalar(src, 'SELECT_MODE') ?? '"single"'),
    themes,
    activeTheme: JSON.parse(scalar(src, 'ACTIVE_THEME') ?? '""') as string,
  }
}

/** 产物里的一条 path → 可编辑的 Shape。派生字段按 build.ts 同一口径重算 */
function shapeOf(p: ArtifactPath, index: number | undefined): Shape {
  const loops = loopsOf(p.d, p.id)
  const flat = loops.flat()
  const xs = flat.map((q) => q[0])
  const ys = flat.map((q) => q[1])
  const bbox: Shape['bbox'] = [
    Math.min(...xs),
    Math.min(...ys),
    Math.max(...xs),
    Math.max(...ys),
  ]
  return {
    id: p.id,
    role: p.role,
    loops,
    open: false,
    ...(p.rule === 'nonzero' ? { tri: true } : {}),
    bbox,
    w: round(bbox[2] - bbox[0]),
    h: round(bbox[3] - bbox[1]),
    area: round(loops.reduce((s, l) => s + shoelace(l), 0)),
    z: 0,
    points: flat.length,
    ...(p.value === undefined ? {} : { value: p.value }),
    ...(p.label === undefined ? {} : { label: p.label }),
    ...(p.hidden ? { hidden: true } : {}),
    ...(p.axis === undefined ? {} : { axis: p.axis }),
    ...(index === undefined ? {} : { index }),
  }
}

const emsOf = (text: string) =>
  [...text].reduce((s, ch) => s + (ch.charCodeAt(0) < 0x2e80 ? 0.55 : 1), 0)

/**
 * `CalibText` → `TextRun`：`anchorOf` 与 `fitFontSize` 的逆。
 * 落点按 bbox 反推，所以再导出一遍 x/y 逐位相同；字号在产物里已是收敛值，再取 min 还是它。
 */
function runOf(t: ArtifactText, text: Config['text']): TextRun {
  const vertical = !!t.rotate
  const len = t.textLength ?? round(t.fontSize * emsOf(t.text))
  const thick = round(t.fontSize / text.sizeFactor)
  const n = text.baselineNudge
  const bbox: TextRun['bbox'] = vertical
    ? [t.x - thick / 2, t.y - n - len / 2, t.x + thick / 2, t.y - n + len / 2]
    : t.anchor === 'middle'
      ? [t.x - len / 2, t.y - n - thick, t.x + len / 2, t.y - n]
      : t.anchor === 'end'
        ? [t.x - len, t.y - n - thick, t.x, t.y - n]
        : [t.x, t.y - n - thick, t.x + len, t.y - n]
  return {
    id: t.id,
    text: t.text,
    bbox: bbox.map((v) => round(v)) as TextRun['bbox'],
    vertical,
    rotate: t.rotate ?? 0,
    fontSize: t.fontSize,
    runLength: len,
    anchor: t.anchor,
    members: [],
    filled: true,
    hit: t.hit,
    symbol: false,
  }
}

export interface Adopted {
  doc: Doc
  cfg: Config
  /** 产物里内嵌的全部配色套（完整值）；差异化交给调用方按自己的 BUILTIN 口径做 */
  themes: Record<string, ThemeOptions>
  /** 要在状态栏说清的降级项 */
  notes: string[]
}

/**
 * 主入口：产物文本（+ 可选的 config.json）→ 可编辑状态。
 * 几何、角色、刻度值、文案、热区、配色全部以产物为真相；config.json 只补产物里没有的参数。
 */
export function adopt(ts: string, configText: string | null): Adopted {
  const art = parseGenerated(ts)
  const notes: string[] = []

  const cfg: Config = structuredClone(DEFAULTS)
  if (configText) {
    // 只收非几何用不到的那些参数：hover 三个开关、排版细节等产物里没有的键
    Object.assign(cfg, mergeConfig(cfg, JSON.parse(configText)))
  } else {
    notes.push('这块板没有 config.json：hover 的三个开关与排版参数按默认值起步')
  }

  // 产物是真相，覆盖回 cfg
  cfg.hit = {
    ...cfg.hit,
    hitGrow: art.hitGrow,
    hitShape: art.hitShape,
    selectMode: art.selectMode,
    // 「哪些角色可点」是偏好，不是这块板的事实：config.json 有就照抄（这块板上没出现过
    // 的角色也要留着，不然写回时偏好被悄悄削窄），没有才从 hit: true 的角色反推
    clickableRoles: configText
      ? cfg.hit.clickableRoles
      : [...new Set(art.paths.filter((p) => p.hit).map((p) => p.role))],
  }
  cfg.text = { ...cfg.text, fontFamily: art.fontFamily, fontWeight: art.fontWeight }
  if (art.activeTheme) cfg.palette = art.activeTheme

  const active = art.themes[art.activeTheme]
  if (active) cfg.theme = active
  else if (Object.keys(art.themes).length > 0) {
    notes.push(`产物里没有「${art.activeTheme}」这一套，配色回落默认`)
  }
  // 角色与刻度值以产物为真相；config.json 里的补丁只用来补一件产物里没有的事：
  // 「这个图形的角色是手工定的」（locked），不然写回 config.json 会把它悄悄丢掉
  const spotBy = new Map(art.hotspots.map((h) => [h.id, h]))
  const shapes = art.paths.map((p) => {
    const s = shapeOf(p, spotBy.get(p.id)?.index)
    const spot = spotBy.get(p.id)
    if (spot) {
      // 定标热区带 value/label/index：标为 calibrated，防止后续 renumber 把定值冲掉
      if (spot.value !== undefined || spot.label !== undefined) s.calibrated = true
      if (spot.axis) s.axis = spot.axis
    }
    return s
  })
  applyShapePatches(shapes, cfg.shapes)
  const texts = art.texts.map((t) => runOf(t, cfg.text))
  if (texts.length > 0) {
    notes.push('文案已经是真字：清空某一段不会变回刻字折线（原折线不在产物里）')
  }

  const doc: Doc = {
    model: art.model,
    viewBox: art.viewBox,
    shapes,
    texts,
    stats: {
      triangles: 0,
      vertices: 0,
      components: shapes.length,
      bbox: [0, 0, 0, 0, 0, 0],
      thickness: 0,
      rawPoints: shapes.reduce((s, x) => s + x.points, 0),
      points: shapes.reduce((s, x) => s + x.points, 0),
      ms: 0,
      runs: texts.length,
      pending: 0,
      plane: '产物',
    },
  }

  return { doc, cfg, themes: art.themes, notes }
}

