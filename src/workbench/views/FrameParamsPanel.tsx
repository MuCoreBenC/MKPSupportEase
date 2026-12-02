/*
 * **加投影的八个旋钮**（2026-12-02）。
 *
 * > 「要是能叠两层，你都要把参数给我呀，说不定我可以自己改」
 *
 * 两层阴影各自三个数：接触阴影（贴边、清楚）与环境光（大而淡、决定离地高度），
 * 外加共用的内边距与圆角。渲染与夹范围都在 `frame.rs`，这里只管输入。
 */
import type { FrameParams } from '../api'
import s from './FrameModal.module.css'

/** 一格输入：标签 + 数字 + 单位 */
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

const GROUPS: ReadonlyArray<{ title: string; hint: string; fields: readonly Field[] }> = [
  {
    title: '形状',
    hint: '左右与上下分开填、四角切多圆',
    fields: [
      { key: 'insetX', label: '左右留白', unit: '%', min: 0, max: 45, step: 1, percent: true },
      { key: 'insetY', label: '上下留白', unit: '%', min: 0, max: 45, step: 1, percent: true },
      { key: 'radius', label: '圆角', unit: 'px', min: 0, max: 200, step: 2 },
    ],
  },
  {
    title: '接触阴影',
    hint: '贴着边缘的那一层，决定边缘立不立得住',
    fields: [
      { key: 'blur', label: '模糊', unit: '', min: 0, max: 80, step: 1 },
      { key: 'offsetY', label: '向下偏移', unit: 'px', min: -200, max: 200, step: 1 },
      { key: 'alpha', label: '浓度', unit: '%', min: 0, max: 100, step: 1, percent: true },
    ],
  },
  {
    title: '环境光',
    hint: '大而淡的那一层，决定"离地多高"',
    fields: [
      { key: 'blurAmbient', label: '模糊', unit: '', min: 0, max: 160, step: 1 },
      { key: 'offsetAmbientY', label: '向下偏移', unit: 'px', min: -300, max: 300, step: 1 },
      { key: 'alphaAmbient', label: '浓度', unit: '%', min: 0, max: 100, step: 1, percent: true },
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
  const shownValue = (f: Field): string => {
    const v = value[f.key]
    return f.percent ? String(Math.round((v as number) * 100)) : String(v)
  }

  const change = (f: Field, raw: string) => {
    const n = Number(raw)
    if (!Number.isFinite(n)) return
    onChange({ ...value, [f.key]: f.percent ? n / 100 : n })
  }

  return (
    <div className={s.groups}>
      {GROUPS.map((g) => (
        <section key={g.title} className={s.group}>
          <header className={s.groupHead}>
            <h4 className={s.groupTitle}>{g.title}</h4>
            <span className={s.groupHint}>{g.hint}</span>
          </header>
          {g.fields.map((f) => (
            <label key={f.key} className={s.param}>
              <span className={s.paramLabel}>{f.label}</span>
              <span className={s.inputWrap}>
                <input
                  className={s.input}
                  type="number"
                  min={f.min}
                  max={f.max}
                  step={f.step}
                  value={shownValue(f)}
                  disabled={disabled}
                  onChange={(e) => change(f, e.target.value)}
                />
                {f.unit && <span className={s.unit}>{f.unit}</span>}
              </span>
            </label>
          ))}
        </section>
      ))}
    </div>
  )
}
