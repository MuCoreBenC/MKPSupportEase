/*
 * 拖拽卡片调参页（dev-only，`/?pp=drag`）：实时预览 + 滑杆 / 取色器。
 *
 * 参数唯一真源是 `src-tauri/drag-card-style.json`（Rust 编译期 `include_str!` 嵌入）：
 * 这里调好后「复制 JSON」或「下载 JSON」覆盖那份文件，重启 / 重新编译 dev 即生效。
 * 预览用 canvas 按与 Rust 相同的公式画（透明度渐隐逐像素算），不是另画一份假卡片。
 */
import { useEffect, useMemo, useRef, useState } from 'react'
import defaults from '../../src-tauri/drag-card-style.json'
import s from './DragCardTuner.module.css'

interface ThemeStyle {
  background: string
  icon: string
  kind: string
  name: string
  cursorDash: string
  cursorShadow: string | null
}

interface CardStyle {
  height: number
  padLeft: number
  padRight: number
  iconWidth: number
  iconHeight: number
  gap: number
  textGap: number
  fontSize: number
  maxNameChars: number
  fadeAngle: number
  maxAlpha: number
  minAlpha: number
  fadeCurve: number
  light: ThemeStyle
  dark: ThemeStyle
}

type NumKey =
  | 'height'
  | 'padLeft'
  | 'padRight'
  | 'iconWidth'
  | 'iconHeight'
  | 'gap'
  | 'textGap'
  | 'fontSize'
  | 'maxNameChars'
  | 'fadeAngle'
  | 'maxAlpha'
  | 'minAlpha'
  | 'fadeCurve'

type ColorKey = 'background' | 'icon' | 'kind' | 'name' | 'cursorDash'
type Mode = 'light' | 'dark'

const DEFAULTS: CardStyle = defaults as CardStyle
const STORE = 'mkpse.dragcard.tuner.v1'

interface Knob {
  key: NumKey
  label: string
  unit: string
  min: number
  max: number
  step: number
}

const SIZE_KNOBS: readonly Knob[] = [
  { key: 'height', label: '卡片高度', unit: 'px', min: 16, max: 80, step: 1 },
  { key: 'padLeft', label: '左内边距', unit: 'px', min: 0, max: 80, step: 1 },
  { key: 'padRight', label: '右内边距', unit: 'px', min: 0, max: 60, step: 1 },
  { key: 'iconWidth', label: '图标宽', unit: 'px', min: 4, max: 40, step: 1 },
  { key: 'iconHeight', label: '图标高', unit: 'px', min: 4, max: 48, step: 1 },
  { key: 'gap', label: '图标间距', unit: 'px', min: 0, max: 40, step: 1 },
  { key: 'textGap', label: '文字间距', unit: 'px', min: 0, max: 40, step: 1 },
  { key: 'fontSize', label: '字号', unit: 'px', min: 8, max: 36, step: 1 },
  { key: 'maxNameChars', label: '文件名最多字数', unit: '字', min: 6, max: 80, step: 1 },
]

const FADE_KNOBS: readonly Knob[] = [
  { key: 'fadeAngle', label: '渐隐角度', unit: '°', min: 0, max: 360, step: 1 },
  { key: 'maxAlpha', label: '起点不透明度', unit: '', min: 0.1, max: 1, step: 0.01 },
  { key: 'minAlpha', label: '终点不透明度', unit: '', min: 0, max: 0.9, step: 0.01 },
  { key: 'fadeCurve', label: '渐隐曲线', unit: '', min: 0.2, max: 3, step: 0.05 },
]

const COLOR_KNOBS: readonly { key: ColorKey; label: string }[] = [
  { key: 'background', label: '背景色' },
  { key: 'icon', label: '文件图标色' },
  { key: 'kind', label: '种类文字色' },
  { key: 'name', label: '文件名颜色' },
  { key: 'cursorDash', label: '虚线框颜色' },
]

const KINDS = ['原始文件', '处理后文件'] as const
const SAMPLE_NAME = 'Calibration_Combined_20270101171725.gcode'

function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v))
}

function load(): CardStyle {
  try {
    const raw = localStorage.getItem(STORE)
    if (raw === null) return structuredClone(DEFAULTS)
    const parsed: unknown = JSON.parse(raw)
    if (parsed === null || typeof parsed !== 'object') return structuredClone(DEFAULTS)
    const obj = parsed as Partial<CardStyle>
    const merged: CardStyle = {
      ...structuredClone(DEFAULTS),
      ...obj,
      light: { ...DEFAULTS.light, ...(obj.light ?? {}) },
      dark: { ...DEFAULTS.dark, ...(obj.dark ?? {}) },
    }
    return merged
  } catch {
    return structuredClone(DEFAULTS)
  }
}

function shown(v: number): string {
  return String(Math.round(v * 100) / 100)
}

function elideMiddle(name: string, max: number): string {
  const chars = Array.from(name)
  if (chars.length <= max) return name
  const tail = Math.min(22, Math.max(0, max - 2))
  const head = Math.max(0, max - 2 - tail)
  return `${chars.slice(0, head).join('')}…${chars.slice(chars.length - tail).join('')}`
}

function cssHex(hex: string): string {
  const m = /^#([0-9a-fA-F]{6})/.exec(hex.trim())
  return m ? `#${m[1]}` : '#000000'
}

function hexAlpha(hex: string): number {
  const m = /^#([0-9a-fA-F]{8})$/.exec(hex.trim())
  return m ? parseInt(m[1].slice(6, 8), 16) : 255
}

function withAlpha(rgbHex: string, alpha: number): string {
  const a = clamp(Math.round(alpha), 0, 255).toString(16).padStart(2, '0')
  return `${cssHex(rgbHex)}${a}`
}

/** 按与 Rust `build_drag_chip` 同一套公式画卡片并逐像素乘透明度渐隐。 */
function drawCard(
  canvas: HTMLCanvasElement,
  st: CardStyle,
  dark: boolean,
  kind: string,
  name: string,
): void {
  const theme = dark ? st.dark : st.light
  const dpr = Math.max(1, Math.min(3, Math.round(window.devicePixelRatio || 1)))
  const probe = canvas.getContext('2d')
  if (probe === null) return
  const font = `500 ${st.fontSize}px "Microsoft YaHei", "Segoe UI", sans-serif`
  probe.font = font
  const kindText = kind
  const nameText = elideMiddle(name, Math.max(4, st.maxNameChars))
  const kindW = probe.measureText(kindText).width
  const nameW = probe.measureText(nameText).width
  const cardW = Math.max(
    8,
    st.padLeft + st.iconWidth + st.gap + kindW + st.textGap + nameW + st.padRight,
  )
  const cardH = Math.max(8, st.height)
  canvas.width = Math.max(1, Math.ceil(cardW * dpr))
  canvas.height = Math.max(1, Math.ceil(cardH * dpr))
  canvas.style.width = `${Math.ceil(cardW)}px`
  canvas.style.height = `${Math.ceil(cardH)}px`
  const ctx = canvas.getContext('2d')
  if (ctx === null) return
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
  ctx.clearRect(0, 0, cardW, cardH)

  ctx.fillStyle = cssHex(theme.background)
  ctx.fillRect(0, 0, cardW, cardH)

  /* 文件图标（折角纸，比例同 Rust） */
  const ix = st.padLeft
  const iy = Math.floor((cardH - st.iconHeight) / 2)
  const iw = Math.max(2, st.iconWidth)
  const ih = Math.max(2, st.iconHeight)
  const fold = Math.max(1, Math.min(Math.floor(iw / 3), Math.floor(ih / 2), Math.floor(iw / 2)))
  ctx.strokeStyle = cssHex(theme.icon)
  ctx.lineWidth = 1
  ctx.beginPath()
  ctx.moveTo(ix + 0.5, iy + 0.5)
  ctx.lineTo(ix + iw - fold + 0.5, iy + 0.5)
  ctx.lineTo(ix + iw + 0.5, iy + fold + 0.5)
  ctx.lineTo(ix + iw + 0.5, iy + ih + 0.5)
  ctx.lineTo(ix + 0.5, iy + ih + 0.5)
  ctx.closePath()
  ctx.stroke()
  ctx.beginPath()
  ctx.moveTo(ix + iw - fold + 0.5, iy + 0.5)
  ctx.lineTo(ix + iw - fold + 0.5, iy + fold + 0.5)
  ctx.lineTo(ix + iw + 0.5, iy + fold + 0.5)
  ctx.stroke()

  /* 文字：种类词 + 文件名 */
  ctx.font = font
  ctx.textBaseline = 'middle'
  const tx = st.padLeft + iw + st.gap
  const ty = cardH / 2
  ctx.fillStyle = cssHex(theme.kind)
  ctx.fillText(kindText, tx, ty)
  ctx.fillStyle = cssHex(theme.name)
  ctx.fillText(nameText, tx + kindW + st.textGap, ty)

  /* 透明度渐隐：与 Rust 相同的角度 / 两轴相乘 / 曲线公式 */
  const img = ctx.getImageData(0, 0, canvas.width, canvas.height)
  const data = img.data
  const W = canvas.width
  const H = canvas.height
  const rad = (st.fadeAngle * Math.PI) / 180
  const dx = Math.sin(rad)
  const dy = -Math.cos(rad)
  const ax = Math.abs(dx) / Math.max(1e-6, Math.abs(dx) + Math.abs(dy))
  const ay = Math.abs(dy) / Math.max(1e-6, Math.abs(dx) + Math.abs(dy))
  const expX = 2 * ax
  const expY = 2 * ay
  const maxA = clamp(st.maxAlpha, 0, 1)
  const minA = clamp(st.minAlpha, 0, maxA)
  const curve = Math.max(0.05, st.fadeCurve)
  for (let y = 0; y < H; y++) {
    const v = H <= 1 ? 0 : y / (H - 1)
    const fy = dy >= 0 ? 1 - v : v
    for (let x = 0; x < W; x++) {
      const u = W <= 1 ? 0 : x / (W - 1)
      const fx = dx >= 0 ? 1 - u : u
      const base = Math.pow(fx, expX) * Math.pow(fy, expY)
      const a = clamp(minA + (maxA - minA) * Math.pow(base, curve), 0, 1)
      const idx = (y * W + x) * 4
      data[idx + 3] = Math.round(data[idx + 3] * a)
    }
  }
  ctx.putImageData(img, 0, 0)
}

/** 画光标预览：白色箭头 + 右下角小虚线方框（同 Rust 的像素布局）。 */
function drawCursor(
  canvas: HTMLCanvasElement,
  st: CardStyle,
  dark: boolean,
  bg: string,
): void {
  const theme = dark ? st.dark : st.light
  const dpr = Math.max(1, Math.min(3, Math.round(window.devicePixelRatio || 1)))
  const size = 40
  canvas.width = size * dpr
  canvas.height = size * dpr
  canvas.style.width = `${size}px`
  canvas.style.height = `${size}px`
  const ctx = canvas.getContext('2d')
  if (ctx === null) return
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
  ctx.fillStyle = bg
  ctx.fillRect(0, 0, size, size)
  ctx.fillStyle = '#ffffff'
  ctx.strokeStyle = '#000000'
  ctx.lineWidth = 1
  ctx.beginPath()
  ctx.moveTo(0.5, 0.5)
  ctx.lineTo(0.5, 17.5)
  ctx.lineTo(4.5, 13.5)
  ctx.lineTo(7.5, 19.5)
  ctx.lineTo(10.5, 18.5)
  ctx.lineTo(7.5, 12.5)
  ctx.lineTo(12.5, 12.5)
  ctx.closePath()
  ctx.fill()
  ctx.stroke()
  const bx0 = 5
  const by0 = 19
  const boxSize = 12
  const ring: [number, number][] = []
  for (let x = bx0; x < bx0 + boxSize; x++) ring.push([x, by0])
  for (let y = by0 + 1; y < by0 + boxSize; y++) ring.push([bx0 + boxSize - 1, y])
  for (let x = bx0 + boxSize - 2; x >= bx0; x--) ring.push([x, by0 + boxSize - 1])
  for (let y = by0 + boxSize - 2; y > by0; y--) ring.push([bx0, y])
  const shadow = theme.cursorShadow === null ? null : theme.cursorShadow
  ring.forEach(([x, y], idx) => {
    if (Math.floor(idx / 2) % 2 !== 0) return
    if (shadow !== null) {
      ctx.fillStyle = shadow
      ctx.fillRect(x + 1, y + 1, 1, 1)
    }
    ctx.fillStyle = cssHex(theme.cursorDash)
    ctx.fillRect(x, y, 1, 1)
  })
}

function CardPreview({
  st,
  dark,
  kind,
  name,
  bg,
}: {
  st: CardStyle
  dark: boolean
  kind: string
  name: string
  bg: string
}) {
  const ref = useRef<HTMLCanvasElement | null>(null)
  useEffect(() => {
    if (ref.current !== null) drawCard(ref.current, st, dark, kind, name)
  }, [st, dark, kind, name])
  return (
    <div className={s.previewStage} style={{ background: bg }}>
      <canvas ref={ref} className={s.cardCanvas} />
    </div>
  )
}

function CursorPreview({ st, dark, bg }: { st: CardStyle; dark: boolean; bg: string }) {
  const ref = useRef<HTMLCanvasElement | null>(null)
  useEffect(() => {
    if (ref.current !== null) drawCursor(ref.current, st, dark, bg)
  }, [st, dark, bg])
  return <canvas ref={ref} className={s.cursorCanvas} />
}

export default function DragCardTuner() {
  const [style, setStyle] = useState<CardStyle>(load)
  const [kind, setKind] = useState<string>(KINDS[1])
  const [copied, setCopied] = useState(false)

  useEffect(() => {
    try {
      localStorage.setItem(STORE, JSON.stringify(style))
    } catch {
      /* 隐私模式写不了本地存储：只影响下次刷新，调参照常 */
    }
  }, [style])

  const json = useMemo(() => `${JSON.stringify(style, null, 2)}\n`, [style])

  const setNum = (key: NumKey, raw: string) => {
    const n = Number(raw)
    if (!Number.isFinite(n)) return
    const knob = [...SIZE_KNOBS, ...FADE_KNOBS].find((k) => k.key === key)
    const v = knob === undefined ? n : clamp(n, knob.min, knob.max)
    setStyle((prev) => ({ ...prev, [key]: v }))
  }

  const setColor = (mode: Mode, key: ColorKey, hex: string) => {
    setStyle((prev) => ({ ...prev, [mode]: { ...prev[mode], [key]: cssHex(hex) } }))
  }

  const setShadowColor = (mode: Mode, hex: string) => {
    setStyle((prev) => {
      const cur = prev[mode].cursorShadow
      const alpha = cur === null ? 150 : hexAlpha(cur)
      return { ...prev, [mode]: { ...prev[mode], cursorShadow: withAlpha(hex, alpha) } }
    })
  }

  const setShadowAlpha = (mode: Mode, alpha: number) => {
    setStyle((prev) => {
      const cur = prev[mode].cursorShadow
      return {
        ...prev,
        [mode]: { ...prev[mode], cursorShadow: withAlpha(cur ?? '#000000', alpha) },
      }
    })
  }

  const toggleShadow = (mode: Mode) => {
    setStyle((prev) => ({
      ...prev,
      [mode]: {
        ...prev[mode],
        cursorShadow: prev[mode].cursorShadow === null ? '#00000096' : null,
      },
    }))
  }

  const copy = () => {
    void navigator.clipboard?.writeText(json).then(
      () => {
        setCopied(true)
        window.setTimeout(() => setCopied(false), 1500)
      },
      () => {},
    )
  }

  const download = () => {
    const blob = new Blob([json], { type: 'application/json' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = 'drag-card-style.json'
    a.click()
    URL.revokeObjectURL(url)
  }

  const reset = () => {
    setStyle(structuredClone(DEFAULTS))
  }

  const renderKnobs = (knobs: readonly Knob[]) =>
    knobs.map((k) => (
      <div className={s.row} key={k.key}>
        <span className={s.label}>{k.label}</span>
        <input
          className={s.slider}
          type="range"
          min={k.min}
          max={k.max}
          step={k.step}
          value={style[k.key]}
          aria-label={k.label}
          onChange={(e) => setNum(k.key, e.target.value)}
        />
        <span className={s.numWrap}>
          <input
            className={s.num}
            type="number"
            min={k.min}
            max={k.max}
            step={k.step}
            value={shown(style[k.key])}
            aria-label={`${k.label}数值`}
            onChange={(e) => setNum(k.key, e.target.value)}
          />
          <span className={s.unit}>{k.unit}</span>
        </span>
      </div>
    ))

  const renderTheme = (mode: Mode, title: string) => {
    const theme = style[mode]
    const shadow = theme.cursorShadow
    return (
      <section className={s.group}>
        <h4 className={s.groupTitle}>{title}</h4>
        {COLOR_KNOBS.map((c) => (
          <div className={s.row} key={c.key}>
            <span className={s.label}>{c.label}</span>
            <span className={s.colorWrap}>
              <input
                className={s.color}
                type="color"
                value={cssHex(theme[c.key])}
                aria-label={`${title}${c.label}`}
                onChange={(e) => setColor(mode, c.key, e.target.value)}
              />
              <input
                className={s.hex}
                type="text"
                value={theme[c.key]}
                aria-label={`${title}${c.label}十六进制`}
                onChange={(e) => setColor(mode, c.key, e.target.value)}
              />
            </span>
          </div>
        ))}
        <div className={s.row}>
          <span className={s.label}>虚线框投影</span>
          <span className={s.colorWrap}>
            <input
              type="checkbox"
              checked={shadow !== null}
              aria-label={`${title}虚线框投影开关`}
              onChange={() => toggleShadow(mode)}
            />
            {shadow !== null && (
              <>
                <input
                  className={s.color}
                  type="color"
                  value={cssHex(shadow)}
                  aria-label={`${title}虚线框投影色`}
                  onChange={(e) => setShadowColor(mode, e.target.value)}
                />
                <input
                  className={s.slider}
                  type="range"
                  min={0}
                  max={255}
                  step={1}
                  value={hexAlpha(shadow)}
                  aria-label={`${title}虚线框投影透明度`}
                  onChange={(e) => setShadowAlpha(mode, Number(e.target.value))}
                />
              </>
            )}
          </span>
        </div>
      </section>
    )
  }

  return (
    <div className={s.page}>
      <header className={s.header}>
        <h1 className={s.h1}>拖拽卡片调参</h1>
        <p className={s.hint}>
          调好后点「复制 JSON」或「下载 JSON」，覆盖仓库里的{' '}
          <code>src-tauri/drag-card-style.json</code>，重启 dev / 重新编译生效。
        </p>
      </header>

      <div className={s.layout}>
        <div className={s.previewCol}>
          <section className={s.group}>
            <h4 className={s.groupTitle}>实时预览</h4>
            <div className={s.kindRow}>
              {KINDS.map((k) => (
                <button
                  key={k}
                  type="button"
                  className={`${s.scene} ${kind === k ? s.sceneOn : ''}`}
                  onClick={() => setKind(k)}
                >
                  {k}
                </button>
              ))}
              <span className={s.sampleName}>{SAMPLE_NAME}</span>
            </div>
            <p className={s.caption}>浅色模式（应用底色 #f7f9fa）</p>
            <CardPreview st={style} dark={false} kind={kind} name={SAMPLE_NAME} bg="#f7f9fa" />
            <p className={s.caption}>深色模式（应用底色 #1c1c1c）</p>
            <CardPreview st={style} dark kind={kind} name={SAMPLE_NAME} bg="#1c1c1c" />
            <div className={s.cursorRow}>
              <div>
                <p className={s.caption}>光标（浅色）</p>
                <CursorPreview st={style} dark={false} bg="#f7f9fa" />
              </div>
              <div>
                <p className={s.caption}>光标（深色）</p>
                <CursorPreview st={style} dark bg="#1c1c1c" />
              </div>
            </div>
          </section>
          <section className={s.group}>
            <h4 className={s.groupTitle}>当前 JSON</h4>
            <textarea className={s.jsonArea} readOnly value={json} aria-label="拖拽卡片 JSON" />
          </section>
        </div>

        <div className={s.controlCol}>
          <section className={s.group}>
            <h4 className={s.groupTitle}>尺寸 / 长度</h4>
            {renderKnobs(SIZE_KNOBS)}
          </section>
          <section className={s.group}>
            <h4 className={s.groupTitle}>透明度渐隐</h4>
            {renderKnobs(FADE_KNOBS)}
          </section>
          {renderTheme('light', '浅色模式')}
          {renderTheme('dark', '深色模式')}
        </div>
      </div>

      <div className={s.actions}>
        <button type="button" className={s.btn} onClick={copy}>
          {copied ? '已复制' : '复制 JSON'}
        </button>
        <button type="button" className={s.btn} onClick={download}>
          下载 JSON
        </button>
        <button type="button" className={s.btn} onClick={reset}>
          恢复默认
        </button>
      </div>
    </div>
  )
}
