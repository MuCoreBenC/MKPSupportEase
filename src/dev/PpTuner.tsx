/*
 * 后处理框调参台（dev-only）：挂在 `?pp=<场景>` 预览上，拖滑杆直接改真实组件
 * 吃到的 CSS 变量 —— 改的是同一套变量，不是另画一份假框。
 *
 * 场景按钮重放 mock 里的假快照，不刷新页面；调好的值存 localStorage 并给出
 * 可复制的 CSS 片段，方便搬回 tokens.css。产品构建里这段代码不会被加载。
 */
import { useEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { switchPpScene } from '../api/mock'
import { PP_GROUPS, PP_SCENES } from './ppScenes'
import s from './PpTuner.module.css'

interface Knob {
  key: string
  label: string
  unit: 'px' | 'ms'
  min: number
  max: number
  step: number
  fallback: number
}

const GROUPS: ReadonlyArray<{ title: string; items: readonly Knob[] }> = [
  {
    title: '框体',
    items: [
      { key: '--postproc-modal-width', label: '宽度', unit: 'px', min: 320, max: 760, step: 4, fallback: 500 },
      { key: '--postproc-modal-height', label: '高度', unit: 'px', min: 260, max: 720, step: 4, fallback: 412 },
      { key: '--modal-radius', label: '圆角', unit: 'px', min: 0, max: 40, step: 1, fallback: 22 },
      { key: '--pp-lead-h', label: 'Hero 位', unit: 'px', min: 60, max: 220, step: 2, fallback: 104 },
    ],
  },
  {
    title: '顶栏',
    items: [
      { key: '--pp-head-h', label: '高度', unit: 'px', min: 24, max: 96, step: 1, fallback: 46 },
    ],
  },
  {
    title: '正文',
    items: [
      { key: '--pp-body-pad-top', label: 'Hero 上边距', unit: 'px', min: 0, max: 40, step: 1, fallback: 18 },
      { key: '--pp-lead-gap', label: 'Hero 下边距', unit: 'px', min: 0, max: 40, step: 1, fallback: 0 },
      { key: '--pp-body-pad-bottom', label: '下内衬', unit: 'px', min: 0, max: 40, step: 1, fallback: 0 },
      { key: '--pp-body-gap', label: '块间距', unit: 'px', min: 0, max: 60, step: 1, fallback: 26 },
      { key: '--pp-boundary-gap', label: '越界块距', unit: 'px', min: 0, max: 60, step: 1, fallback: 12 },
    ],
  },
  {
    title: '底栏',
    items: [
      { key: '--pp-foot-h', label: '高度', unit: 'px', min: 32, max: 120, step: 1, fallback: 54 },
      { key: '--pp-foot-x', label: '左右内衬', unit: 'px', min: 0, max: 40, step: 1, fallback: 12 },
      { key: '--pp-foot-gap', label: '按钮间距', unit: 'px', min: 0, max: 32, step: 1, fallback: 12 },
    ],
  },
  {
    title: '过场',
    items: [
      { key: '--pp-morph-open-ms', label: '展开', unit: 'ms', min: 120, max: 900, step: 10, fallback: 380 },
      { key: '--pp-morph-close-ms', label: '收起', unit: 'ms', min: 120, max: 1000, step: 10, fallback: 540 },
    ],
  },
]

const ALL = GROUPS.flatMap((g) => g.items)
const STORE = 'mkpse.pp.tuner.v2'

type Values = Record<string, number>

function load(): Values {
  try {
    const raw = localStorage.getItem(STORE)
    if (raw === null) return {}
    const parsed: unknown = JSON.parse(raw)
    if (parsed === null || typeof parsed !== 'object') return {}
    const out: Values = {}
    for (const k of ALL) {
      const v = (parsed as Record<string, unknown>)[k.key]
      if (typeof v === 'number' && Number.isFinite(v)) out[k.key] = v
    }
    return out
  } catch {
    return {}
  }
}

function shown(v: number): string {
  return String(Math.round(v * 100) / 100)
}

export default function PpTuner({ standalone = false }: { standalone?: boolean }) {
  const [values, setValues] = useState<Values>(load)
  const [scene, setScene] = useState(
    () => new URLSearchParams(window.location.search).get('pp') ?? 'result',
  )
  const [open, setOpen] = useState(true)
  const [copied, setCopied] = useState(false)
  const [hotspot, setHotspot] = useState(false)

  /* 热区：只往 head 注入一张 dev-only 的样式表，结构选择器不依赖 hash 类名 */
  useEffect(() => {
    if (!hotspot) return
    const style = document.createElement('style')
    style.id = 'pp-tuner-hotspot'
    style.textContent = `
      [data-testid='postprocess-dialog'] > header { outline: 2px dashed #ff4d9d !important; outline-offset: -2px; }
      [data-testid='postprocess-dialog'] > div { outline: 2px dashed #ffd166 !important; outline-offset: -2px; }
      [data-testid='postprocess-dialog'] > div > div { outline: 2px dashed #4dd0e1 !important; outline-offset: -2px; }
      [data-testid='postprocess-dialog'] > div > div > div:first-child { outline: 2px dashed #8bc34a !important; outline-offset: -2px; }
      [data-testid='postprocess-dialog'] > footer { outline: 2px dashed #5c9dff !important; outline-offset: -2px; }
      [data-testid='postprocess-dialog'] footer > div { outline: 2px dashed #ff8a65 !important; outline-offset: -2px; }
    `
    document.head.appendChild(style)
    return () => style.remove()
  }, [hotspot])

  useEffect(() => {
    for (const k of ALL) {
      const v = values[k.key] ?? k.fallback
      document.documentElement.style.setProperty(k.key, k.unit === 'px' ? `${v}px` : String(v))
    }
    try {
      localStorage.setItem(STORE, JSON.stringify(values))
    } catch {
      /* 浏览器不给写本地存储时只影响下次刷新，调参本身照常 */
    }
  }, [values])

  const change = (k: Knob, raw: string) => {
    const n = Number(raw)
    if (!Number.isFinite(n)) return
    const v = Math.min(k.max, Math.max(k.min, n))
    setValues((prev) => ({ ...prev, [k.key]: v }))
  }

  const go = (id: string) => {
    switchPpScene(id)
    setScene(id)
    const url = new URL(window.location.href)
    url.searchParams.set('pp', id)
    window.history.replaceState(null, '', url)
  }

  const css = ALL.map(
    (k) => `  ${k.key}: ${shown(values[k.key] ?? k.fallback)}${k.unit === 'px' ? 'px' : ''};`,
  ).join('\n')

  const copy = () => {
    void navigator.clipboard?.writeText(css).then(
      () => {
        setCopied(true)
        window.setTimeout(() => setCopied(false), 1500)
      },
      () => {},
    )
  }

  const reset = () => {
    setValues({})
    for (const k of ALL) document.documentElement.style.removeProperty(k.key)
  }

  return createPortal(
    <div className={s.panel}>
      <div className={s.head}>
        <span className={s.title}>后处理框调参</span>
        <button type="button" className={s.fold} onClick={() => setOpen((v) => !v)}>
          {open ? '收起' : '展开'}
        </button>
      </div>
      {open && (
        <div className={s.scroll}>
          {!standalone &&
            PP_GROUPS.map((g) => (
              <section className={s.group} key={g.id}>
                <h4 className={s.groupTitle}>{g.name}</h4>
                <div className={s.scenes}>
                  {PP_SCENES.filter((item) => item.group === g.id).map((item) => (
                    <button
                      type="button"
                      key={item.id}
                      title={item.note}
                      className={`${s.scene} ${scene === item.id ? s.sceneOn : ''}`}
                      onClick={() => go(item.id)}
                    >
                      {item.name}
                    </button>
                  ))}
                </div>
              </section>
            ))}
          <section className={s.group}>
            <h4 className={s.groupTitle}>查看</h4>
            <div className={s.scenes}>
              <button type="button" className={s.scene} onClick={() => setHotspot((v) => !v)}>
                {hotspot ? '隐藏热区' : '显示热区'}
              </button>
              <button
                type="button"
                className={s.scene}
                onClick={() => {
                  window.location.href = '/?pp=drag'
                }}
              >
                拖拽卡片调参
              </button>
              <button
                type="button"
                className={s.scene}
                onClick={() => {
                  document
                    .querySelector<HTMLElement>(
                      '[data-testid="postprocess-dialog"] footer button[aria-label]',
                    )
                    ?.click()
                }}
              >
                翻页
              </button>
            </div>
          </section>
          {GROUPS.map((g) => (
            <section className={s.group} key={g.title}>
              <h4 className={s.groupTitle}>{g.title}</h4>
              {g.items.map((k) => (
                <div className={s.row} key={k.key}>
                  <span className={s.label}>{k.label}</span>
                  <input
                    className={s.slider}
                    type="range"
                    min={k.min}
                    max={k.max}
                    step={k.step}
                    value={values[k.key] ?? k.fallback}
                    aria-label={k.label}
                    onChange={(e) => change(k, e.target.value)}
                  />
                  <span className={s.numWrap}>
                    <input
                      className={s.num}
                      type="number"
                      min={k.min}
                      max={k.max}
                      step={k.step}
                      value={shown(values[k.key] ?? k.fallback)}
                      aria-label={`${k.label}数值`}
                      onChange={(e) => change(k, e.target.value)}
                    />
                    <span className={s.unit}>{k.unit}</span>
                  </span>
                </div>
              ))}
            </section>
          ))}
          <textarea className={s.cssArea} readOnly value={css} aria-label="当前 CSS 变量" />
        </div>
      )}
      <div className={s.actions}>
        <button type="button" className={s.btn} onClick={copy}>
          {copied ? '已复制' : '复制 CSS'}
        </button>
        <button type="button" className={s.btn} onClick={reset}>
          恢复默认
        </button>
      </div>
    </div>,
    document.body,
  )
}
