/*
 * **加投影的十个旋钮**（2026-12-03 第三版：滑块 + 数字）。
 *
 * > 「它是个百分比啊，不只是改这个数字啊，这样好讨厌的，我希望还有可以拖动的……
 * >   我可以左右拖动，很直观地看到哪个效果，而不是我改一个数字然后渲染一下」
 *
 * 每一格都是 `<input type="range">` + `<input type="number">`：拖的是手感，填的是准数，
 * 两边读写同一个值。拖动时父组件直接重新预览（调参台那条链是"最新优先"的队列，
 * 拖多快都只渲染最后一帧）。
 *
 * 形状那一组：四边**各占一格**。"自由画布"打开时四边互不影响（画布跟着留白长大）；
 * 关掉则画布锁成原图尺寸，上下两格退化成"余量怎么分"的比值。
 *
 * 版式（2026-12-31）：一格两行 —— 上面是「标签 / 数值框」，下面是滑块；
 * 两列并排，整组高度砍半，右栏不用一路往下滚才能看全。
 */
import type { FrameParams } from '../api'
import s from './FrameModal.module.css'

/** 一格输入：标签 + 数字 + 滑块 */
interface Field {
  key: keyof FrameParams
  label: string
  unit: string
  min: number
  max: number
  step: number
  /** 界面上按百分比显示（存进去还是 0~1） */
  percent?: boolean
}

/*
 * 步长分两档：留白 / 浓度是**比例**，按 0.1 走（量出来的 4.1% 才是那个 4.1%）；
 * 圆角按 0.5px；模糊与偏移是 Rust 那边的整数像素，**必须整格**，否则反序列化直接报错。
 */
const GROUPS: ReadonlyArray<{ title: string; hint: string; fields: readonly Field[] }> = [
  {
    title: '形状',
    hint: '自由画布下四边互不影响',
    fields: [
      { key: 'insetX', label: '左留白', unit: '%', min: 0, max: 45, step: 0.1, percent: true },
      { key: 'insetRight', label: '右留白', unit: '%', min: 0, max: 45, step: 0.1, percent: true },
      { key: 'insetTop', label: '上留白', unit: '%', min: 0, max: 45, step: 0.1, percent: true },
      { key: 'insetBottom', label: '下留白', unit: '%', min: 0, max: 45, step: 0.1, percent: true },
      { key: 'radius', label: '圆角', unit: 'px', min: 0, max: 512, step: 0.5 },
      { key: 'smooth', label: '平滑', unit: '%', min: 0, max: 100, step: 1, percent: true },
    ],
  },
  {
    title: '接触阴影',
    hint: '贴边的那层，决定边缘立不立得住',
    fields: [
      { key: 'blur', label: '模糊', unit: '', min: 0, max: 160, step: 1 },
      { key: 'offsetY', label: '向下偏移', unit: 'px', min: -300, max: 300, step: 1 },
      { key: 'alpha', label: '浓度', unit: '%', min: 0, max: 100, step: 0.1, percent: true },
    ],
  },
  {
    title: '环境光',
    hint: '大而淡的那层，决定"离地多高"',
    fields: [
      { key: 'blurAmbient', label: '模糊', unit: '', min: 0, max: 200, step: 1 },
      { key: 'offsetAmbientY', label: '向下偏移', unit: 'px', min: -400, max: 400, step: 1 },
      { key: 'alphaAmbient', label: '浓度', unit: '%', min: 0, max: 100, step: 0.1, percent: true },
    ],
  },
]

interface Props {
  value: FrameParams
  onChange: (next: FrameParams) => void
  /** 只读（看预设时用） */
  disabled?: boolean
}

export default function FrameParamsPanel({ value, onChange, disabled = false }: Props) {
  /* 显示：百分比留一位小数（4.1%），其余按格走；`step: 1` 的一律取整 */
  const shown = (f: Field): number => {
    const v = value[f.key] as number
    return f.percent ? Math.round(v * 1000) / 10 : Math.round(v * 10) / 10
  }

  const change = (f: Field, raw: string) => {
    const n = Number(raw)
    if (!Number.isFinite(n)) return
    const next = Math.min(f.max, Math.max(f.min, n))
    /*
     * 存的时候把浮点尾巴抹掉：`4.1 / 100` 会带出 0.041000000000000005，
     * 一路进参数、进导出的 JSON 就都是一串脏数字。
     */
    const stored = f.percent
      ? Math.round((next / 100) * 10000) / 10000
      : f.step < 1
        ? Math.round(next * 10) / 10
        : Math.round(next)
    onChange({ ...value, [f.key]: stored })
  }

  return (
    <div className={s.groups}>
      {GROUPS.map((g) => (
        <section key={g.title} className={s.group}>
          <header className={s.groupHead}>
            <h4 className={s.groupTitle}>{g.title}</h4>
            <span className={s.groupHint}>{g.hint}</span>
          </header>
          {g.title === '形状' && (
            <label
              className={s.checkRow}
              title="打开：画布跟着留白长，四边都能拖准；关闭：画布锁成原图尺寸"
            >
              <input
                type="checkbox"
                checked={value.freeCanvas}
                disabled={disabled}
                onChange={(e) => onChange({ ...value, freeCanvas: e.target.checked })}
              />
              自由画布
            </label>
          )}
          <div className={s.grid2}>
            {g.fields.map((f) => (
              <div key={f.key} className={s.field}>
                <div className={s.fieldHead}>
                  <span className={s.fieldLabel}>{f.label}</span>
                  <span className={s.num}>
                    <input
                      className={s.numInput}
                      type="number"
                      min={f.min}
                      max={f.max}
                      step={f.step}
                      value={shown(f)}
                      disabled={disabled}
                      aria-label={f.label}
                      onChange={(e) => change(f, e.target.value)}
                      /*
                       * 失焦时把显示拉回规范写法：`048.1` → `48.1`。
                       * 直接写 DOM 是刻意的 —— 值没变的话 React 不会重渲染，文本会一直停在 `048.1`。
                       */
                      onBlur={(e) => {
                        const canon = String(shown(f))
                        if (e.currentTarget.value !== canon) e.currentTarget.value = canon
                      }}
                    />
                    {f.unit && <span className={s.unit}>{f.unit}</span>}
                  </span>
                </div>
                <input
                  className={s.slider}
                  type="range"
                  min={f.min}
                  max={f.max}
                  step={f.step}
                  value={shown(f)}
                  disabled={disabled}
                  onChange={(e) => change(f, e.target.value)}
                  aria-label={`${f.label}滑块`}
                />
              </div>
            ))}
          </div>
        </section>
      ))}
    </div>
  )
}
