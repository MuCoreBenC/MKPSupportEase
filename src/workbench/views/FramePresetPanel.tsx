/*
 * **预设区块**：形状 / 阴影 / 组合三页签，调参台与加投影弹窗共用。
 *
 * # 为什么是三个页签
 *
 * 留白（形状）与阴影是两套算法，各自存、各自套；组合只是把它们配成一对。
 * 所以页签不是分类展示，而是三份各存各的清单 —— 换掉形状不该动阴影。
 *
 * # 勾选是反推的
 *
 * 不记"当前用了哪条"，每次按参数比一遍（见 `framePresets` 的 `match*`）。
 * 于是改了任意一格，勾自然消失、落到「未保存」；在组合态下单独换一侧，
 * 组合的勾也会消失，再存一条即可。
 *
 * # 数据
 *
 * 清单在 `framePresets` 的模块级 store 里（`useSyncExternalStore`），
 * 一处保存另一处立刻看到 —— 不必关掉重开弹窗。
 */
import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'

import type { FrameParams } from '../api'
import { FRAME_FAMILIES, detectFamily, paramsFromFamily } from '../frameFamilies'
import {
  clearPresetError,
  comboAt,
  matchCombo,
  matchShadow,
  matchShape,
  presetsStore,
  removePreset,
  saveCombo,
  saveShadow,
  saveShape,
  shadowAt,
  shadowFromParams,
  shapeAt,
  shapeFromParams,
} from '../framePresets'
import type { FrameShadow, FrameShape } from '../framePresets'
import s from './FramePresetPanel.module.css'

type Tab = 'shape' | 'shadow' | 'combo'

const TABS: ReadonlyArray<{ id: Tab; label: string }> = [
  { id: 'shape', label: '形状' },
  { id: 'shadow', label: '阴影' },
  { id: 'combo', label: '组合' },
]

interface Props {
  params: FrameParams
  /** 目标原图（内容）尺寸；`0` = 还没选图 */
  targetW: number
  targetH: number
  onApplyShape: (shape: FrameShape) => void
  onApplyShadow: (shadow: FrameShadow) => void
  onApplyCombo: (shape: FrameShape, shadow: FrameShadow) => void
  onError: (text: string) => void
  disabled?: boolean
}

/** `7.6`（留白与浓度按一位小数显示） */
const pct = (v: number): number => Math.round(v * 1000) / 10
/** `48.3` */
const px = (v: number): number => Math.round(v * 10) / 10

export default function FramePresetPanel({
  params,
  targetW,
  targetH,
  onApplyShape,
  onApplyShadow,
  onApplyCombo,
  onError,
  disabled = false,
}: Props) {
  const snap = useSyncExternalStore(presetsStore.subscribe, presetsStore.get)
  const [tab, setTab] = useState<Tab>('shape')
  const [name, setName] = useState('')

  const errRef = useRef(onError)
  errRef.current = onError

  /* 读坏了报一次就清掉，别每次重渲染都弹同一句 */
  useEffect(() => {
    if (snap.error === null) return
    errRef.current(snap.error)
    clearPresetError()
  }, [snap.error])

  const ready = targetW > 0 && targetH > 0
  const targetShort = ready ? Math.min(targetW, targetH) : 0
  const book = snap.book

  /*
   * 族表要按目标图的原图尺寸反解（它存的是像素），所以匹配走 `detectFamily`；
   * 自存形状套存的是比例，直接比当前参数。
   */
  const activeFamily = useMemo(
    () => (ready ? detectFamily(params, targetW, targetH) : null),
    [params, ready, targetW, targetH],
  )
  const activeShape = useMemo(
    () => matchShape(book, params, targetShort),
    [book, params, targetShort],
  )
  const activeShadow = useMemo(
    () => matchShadow(book, params, targetShort),
    [book, params, targetShort],
  )
  const activeCombo = useMemo(
    () => matchCombo(book, params, targetShort),
    [book, params, targetShort],
  )

  const switchTab = (next: Tab) => {
    setTab(next)
    setName('')
  }

  /** 保存失败（配额、序列化）当场报，不静默 */
  const guard = (fn: () => void) => {
    try {
      fn()
    } catch (e) {
      errRef.current(e instanceof Error ? e.message : String(e))
    }
  }

  const saveName = name.trim()

  const commitShape = (id: string) => {
    if (!ready) return
    const f = FRAME_FAMILIES.find((x) => x.id === id)
    if (f === undefined) return
    /* 族存的是像素，按这张图的原图尺寸反解成比例（与「来源」那颗同一口径） */
    onApplyShape({
      ...paramsFromFamily(f, targetW, targetH, params.freeCanvas),
      freeCanvas: params.freeCanvas,
    })
  }

  const save = () => {
    if (saveName === '' || disabled) return
    guard(() => {
      if (tab === 'shape') saveShape(saveName, shapeFromParams(params), targetShort)
      else if (tab === 'shadow') saveShadow(saveName, shadowFromParams(params), targetShort)
      else
        saveCombo(saveName, {
          shape: shapeFromParams(params),
          shadow: shadowFromParams(params),
          shapeRef: activeShape?.name ?? null,
          shadowRef: activeShadow?.name ?? null,
          refShort: targetShort,
        })
      setName('')
    })
  }

  const del = (kind: 'shape' | 'shadow' | 'combo', presetName: string) => {
    guard(() => removePreset(kind, presetName))
  }

  /** 一行：勾选标记 + 名字 + 副标题。整行是一颗按钮，右侧删除另起一颗 */
  const row = (opts: {
    key: string
    on: boolean
    label: string
    sub: string
    title: string
    onPick: () => void
    onDelete?: () => void
    canPick: boolean
  }) => (
    <li key={opts.key} className={s.row} data-on={opts.on ? 'yes' : 'no'}>
      <button
        type="button"
        className={s.pick}
        aria-pressed={opts.on}
        disabled={disabled || !opts.canPick}
        title={opts.title}
        onClick={opts.onPick}
      >
        <span className={s.check} aria-hidden="true">
          {opts.on ? '✓' : ''}
        </span>
        <span className={s.rowName}>{opts.label}</span>
        <span className={s.rowSub}>{opts.sub}</span>
      </button>
      {opts.onDelete !== undefined && (
        <button
          type="button"
          className={s.del}
          disabled={disabled}
          title="删掉这条预设"
          onClick={opts.onDelete}
        >
          ×
        </button>
      )}
    </li>
  )

  return (
    <section className={s.panel}>
      <header className={s.head}>
        <h4 className={s.title}>预设</h4>
        <div className={s.tabs} role="tablist">
          {TABS.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              className={s.tab}
              data-on={tab === t.id ? 'yes' : 'no'}
              onClick={() => switchTab(t.id)}
            >
              {t.label}
            </button>
          ))}
        </div>
      </header>

      <ul className={s.list}>
        {tab === 'shape' && (
          <>
            <li className={s.group}>实测</li>
            {FRAME_FAMILIES.map((f) =>
              row({
                key: `f-${f.id}`,
                on: activeFamily !== null && activeFamily.id === f.id,
                label: f.label,
                sub: `${f.left} / ${f.top} / ${f.right} / ${f.bottom}`,
                title: f.note,
                canPick: ready,
                onPick: () => commitShape(f.id),
              }),
            )}
            <li className={s.group}>我的</li>
            {book.shapes.length === 0 && <li className={s.empty}>还没存过形状</li>}
            {book.shapes.map((p) => {
              /* 副标题报的是**套到这张图上**的圆角，不是存下来那天的像素 */
              const at = shapeAt(p.shape, p.refShort, targetShort)
              return row({
                key: `s-${p.name}`,
                on: activeShape !== null && activeShape.name === p.name,
                label: p.name,
                sub: `${pct(at.insetX)}% · R ${px(at.radius)}`,
                title: '套用这套留白与圆角',
                canPick: true,
                onPick: () => onApplyShape(at),
                onDelete: () => del('shape', p.name),
              })
            })}
          </>
        )}

        {tab === 'shadow' && (
          <>
            {book.shadows.length === 0 && <li className={s.empty}>还没存过阴影</li>}
            {book.shadows.map((p) =>
              row({
                key: `x-${p.name}`,
                on: activeShadow !== null && activeShadow.name === p.name,
                label: p.name,
                sub: `${p.shadow.blur}/${p.shadow.offsetY} · ${pct(p.shadow.alpha)}%`,
                title: '套用这套阴影',
                canPick: true,
                onPick: () => onApplyShadow(shadowAt(p.shadow, p.refShort, targetShort)),
                onDelete: () => del('shadow', p.name),
              }),
            )}
          </>
        )}

        {tab === 'combo' && (
          <>
            {book.combos.length === 0 && <li className={s.empty}>还没存过组合</li>}
            {book.combos.map((p) =>
              row({
                key: `c-${p.name}`,
                on: activeCombo !== null && activeCombo.name === p.name,
                label: p.name,
                sub: `${p.shapeRef ?? '自定义'} × ${p.shadowRef ?? '自定义'}`,
                title: '形状与阴影一起套',
                canPick: true,
                onPick: () => {
                  const at = comboAt(p, targetShort)
                  onApplyCombo(at.shape, at.shadow)
                },
                onDelete: () => del('combo', p.name),
              }),
            )}
          </>
        )}
      </ul>

      {/* 勾上了就不用再说一遍；只有落到「没有对应预设」时才提示 */}
      {((tab === 'shape' && activeShape === null && activeFamily === null) ||
        (tab === 'shadow' && activeShadow === null) ||
        (tab === 'combo' && activeCombo === null)) && <p className={s.state}>当前：未保存</p>}

      <div className={s.saveRow}>
        <input
          className={s.nameInput}
          type="text"
          placeholder={tab === 'combo' ? '给这对配个名' : '给这套起个名'}
          value={name}
          disabled={disabled}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') save()
          }}
        />
        <button
          type="button"
          className={s.save}
          disabled={disabled || saveName === ''}
          title={
            tab === 'combo' ? '把当前形状与阴影存成一对' : '把当前这一组存下来（同名覆盖）'
          }
          onClick={save}
        >
          保存
        </button>
      </div>
    </section>
  )
}

