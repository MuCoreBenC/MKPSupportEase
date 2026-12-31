/*
 * 统一素材选择器（C14 移植，2026-12-31 重做版式）。
 *
 * 与原型的两处差别，都是后端契约决定的：
 *
 *  1. **候选来自资产库**（`wb_assets`，`presets/assets.toml`），不是「public 下的文件名」。
 *     机型定义的 image / icon 在 Task 8.6 起就是**资产 id**，加载期校验它认得出来 ——
 *     所以 14.6 的原则在这里落地为：只许从库里挑，**没有手打文件名那条路**。
 *  2. **没有「图片 / SVG」页签** —— 原型那对页签是按扩展名分家；产品的资产库
 *     按 `kind` 分家（image / icon / model / slicerProfile），调用方把清单按 kind
 *     过滤好再交进来，框本体不再认第二套分类。
 *
 * 版式：左边搜索 + 紧凑缩略图网格（可滚动），右边预览 + 资产 id / 尺寸 /
 * 路径；多选模式下右边还能看到已选顺序并上下挪 / 移除。
 */
import { useEffect, useMemo, useState } from 'react'
import type { AssetView } from '../api'
import { assetUrl } from '../api'
import ModalC14 from './ModalC14'
import s from '../c14.module.css'
import p from './AssetPicker.module.css'

interface Props {
  open: boolean
  /** 框的完整标题（含「选择什么」），也当无障碍名 */
  title: string
  /** 候选清单。调用方按 kind 过滤好（机型图给 image，图标给 icon） */
  options: AssetView[]
  /** 当前值：资产 id。null = 还没配（单选模式） */
  value?: string | null
  /** 多选模式的当前已选清单 */
  values?: string[]
  /** 一次挑多张（描述图片用）；确认走 `onPickMany` */
  multiple?: boolean
  onCancel: () => void
  /** null = 清空这一格（可选字段空着是正常状态）。`multiple` 模式可不传 */
  onPick?: (next: string | null) => void
  /** `multiple` 模式的确认回调，按勾选顺序给 assetId */
  onPickMany?: (next: string[]) => void
}

export default function AssetPicker({
  open,
  title,
  options,
  value = null,
  values = [],
  multiple = false,
  onCancel,
  onPick,
  onPickMany,
}: Props) {
  /* 文件还没搬进资产库的候选 —— 照样列出来（`present: false` 是状态，不是错误） */
  const [picked, setPicked] = useState<string | null>(value)
  const [selected, setSelected] = useState<string[]>(values)
  const [q, setQ] = useState('')
  /* 预览图的实际像素。null = 还没加载出来 */
  const [pixels, setPixels] = useState<string | null>(null)
  const [broken, setBroken] = useState(false)

  /* 每次打开都从当前值重新开始 —— 上次关掉时选过什么，都不该留到下一次。
     ★ 依赖必须用 `valuesKey`（字符串）而不是 `values` 数组：调用方不传时
     默认参数 `[]` 每次渲染都是新数组，直接依赖会 setSelected → 重渲染 → 死循环。 */
  const valuesKey = values.join('\u0001')
  useEffect(() => {
    if (!open) return
    setPicked(value)
    setSelected(valuesKey === '' ? [] : valuesKey.split('\u0001'))
    setQ('')
  }, [open, value, valuesKey])

  const shown = useMemo(() => {
    const kW = q.trim().toLowerCase()
    if (kW === '') return options
    return options.filter(
      (a) =>
        a.display.toLowerCase().includes(kW) ||
        a.name.toLowerCase().includes(kW) ||
        a.id.toLowerCase().includes(kW),
    )
  }, [options, q])

  const previewId = multiple ? (selected[selected.length - 1] ?? null) : picked
  const pickedView = options.find((a) => a.id === previewId) ?? null

  /* 换了一张，尺寸与「坏没坏」都要重新算 */
  useEffect(() => {
    setPixels(null)
    setBroken(false)
  }, [previewId])

  const toggle = (id: string) => {
    setSelected((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id],
    )
  }

  const movePicked = (idx: number, dir: -1 | 1) => {
    setSelected((prev) => {
      const j = idx + dir
      if (j < 0 || j >= prev.length) return prev
      const next = [...prev]
      ;[next[idx], next[j]] = [next[j], next[idx]]
      return next
    })
  }

  const removePicked = (id: string) => {
    setSelected((prev) => prev.filter((x) => x !== id))
  }

  const byId = useMemo(() => new Map(options.map((a) => [a.id, a])), [options])

  return (
    <ModalC14
      open={open}
      title={title}
      subtitle="候选来自资产库 presets/assets.toml —— 只从库里挑，不手填路径；文件还没搬进去的条目也列出并标注"
      size="lg"
      closeOnScrim={false}
      onClose={onCancel}
      footer={
        <>
          <button
            type="button"
            className={`${s.btn} ${s.btnSm}`}
            onClick={() => (multiple ? setSelected([]) : onPick?.(null))}
            title={multiple ? '清空已勾选的图片' : '这个位置不配（可选字段空着是正常状态）'}
          >
            清空
          </button>
          <span className={s.grow} />
          <button type="button" className={s.btn} onClick={onCancel}>
            取消
          </button>
          <button
            type="button"
            className={`${s.btn} ${s.btnPrimary}`}
            disabled={multiple ? selected.length === 0 : !picked}
            onClick={() => (multiple ? onPickMany?.(selected) : onPick?.(picked))}
          >
            {multiple ? `选好了${selected.length ? `（${selected.length}）` : ''}` : '选择'}
          </button>
        </>
      }
    >
      <div className={p.wrap}>
        <div className={p.left}>
          <div className={p.toolbar}>
            <input
              className={p.search}
              type="text"
              placeholder="搜图片名称或资产 id"
              value={q}
              onChange={(e) => setQ(e.target.value)}
              aria-label="搜索候选图片"
            />
            <span className={p.count}>
              {shown.length === options.length ? `${options.length} 张` : `${shown.length} / ${options.length}`}
            </span>
          </div>
          <div className={p.scroll}>
            {shown.length === 0 ? (
              <p className={p.empty}>
                {options.length === 0
                  ? '资产库里还没有这一类的条目 —— 先去资产库登记。'
                  : `没有匹配「${q.trim()}」的图片`}
              </p>
            ) : (
              <div className={p.grid}>
                {shown.map((a) => {
                  const on = multiple ? selected.includes(a.id) : a.id === picked
                  const order = multiple && on ? selected.indexOf(a.id) + 1 : null
                  return (
                    <button
                      key={a.id}
                      type="button"
                      className={p.card}
                      data-on={on ? 'yes' : 'no'}
                      aria-pressed={on}
                      title={a.present ? `${a.display}（${a.id}）` : `${a.display} —— 文件还没搬进资产库`}
                      onClick={() => (multiple ? toggle(a.id) : setPicked(a.id))}
                    >
                      {!a.present ? (
                        <span className={p.missing}>未搬</span>
                      ) : order !== null ? (
                        <span className={p.badge}>{order}</span>
                      ) : on ? (
                        <span className={p.check}>✓</span>
                      ) : null}
                      <span className={p.thumb}>
                        {a.present ? (
                          <img src={assetUrl(a.url)} alt={a.display} loading="lazy" />
                        ) : (
                          <span className={p.ph}>文件还没搬</span>
                        )}
                      </span>
                      <span className={p.name}>{a.display}</span>
                    </button>
                  )
                })}
              </div>
            )}
          </div>
        </div>

        <aside className={p.right}>
          <div className={p.preview}>
            {pickedView ? (
              pickedView.present && !broken ? (
                <img
                  key={pickedView.id}
                  src={assetUrl(pickedView.url)}
                  alt={pickedView.display}
                  onLoad={(e) =>
                    setPixels(`${e.currentTarget.naturalWidth} × ${e.currentTarget.naturalHeight}`)
                  }
                  onError={() => setBroken(true)}
                />
              ) : (
                <span className={p.ph}>
                  {broken
                    ? '图加载不出来'
                    : '文件还没搬进资产库 —— 选它界面上会显示占位说明'}
                </span>
              )
            ) : (
              <span className={p.ph}>
                {multiple ? '点左侧图片选择（可多选，按点选顺序）' : '点左侧图片查看预览'}
              </span>
            )}
          </div>
          <div className={p.meta}>
            <span className={p.metaRow}>
              <span className={p.metaKey}>资产</span>
              <span className={p.metaValMono}>{pickedView?.id ?? '—'}</span>
            </span>
            <span className={p.metaRow}>
              <span className={p.metaKey}>尺寸</span>
              <span className={p.metaValMono}>{pixels ?? '—'}</span>
            </span>
            <span className={p.metaRow}>
              <span className={p.metaKey}>路径</span>
              <span className={p.metaValMono} title={pickedView?.path || undefined}>
                {pickedView ? pickedView.path || '（生成产物）' : '—'}
              </span>
            </span>
            {pickedView !== null && !pickedView.present && (
              <span className={`${p.metaRow} ${p.metaWarn}`}>
                <span className={p.metaKey}>状态</span>
                <span>文件还没搬进资产库</span>
              </span>
            )}
          </div>
          {multiple && (
            <>
              <p className={p.pickedHead}>
                <span>已选 {selected.length} 张</span>
                {selected.length > 1 && <span className={p.pickedOrder}>按下面顺序生成描述</span>}
              </p>
              {selected.length > 0 && (
                <ol className={p.pickedList}>
                  {selected.map((id, i) => {
                    const a = byId.get(id)
                    return (
                      <li key={id} className={p.pickedRow}>
                        <span className={p.pickedNo}>{i + 1}</span>
                        <span className={p.pickedName} title={a?.display ?? id}>
                          {a?.display ?? id}
                        </span>
                        <span className={p.pickedOps}>
                          <button
                            type="button"
                            className={p.mini}
                            disabled={i === 0}
                            aria-label={`把 ${a?.display ?? id} 上移`}
                            title="上移"
                            onClick={() => movePicked(i, -1)}
                          >
                            ↑
                          </button>
                          <button
                            type="button"
                            className={p.mini}
                            disabled={i === selected.length - 1}
                            aria-label={`把 ${a?.display ?? id} 下移`}
                            title="下移"
                            onClick={() => movePicked(i, 1)}
                          >
                            ↓
                          </button>
                          <button
                            type="button"
                            className={p.mini}
                            aria-label={`移除 ${a?.display ?? id}`}
                            title="移除"
                            onClick={() => removePicked(id)}
                          >
                            ×
                          </button>
                        </span>
                      </li>
                    )
                  })}
                </ol>
              )}
            </>
          )}
        </aside>
      </div>
    </ModalC14>
  )
}

/**
 * 字段位上的素材格：**缩略图 + 当前条目 + [更换]**（C14 原样，值从文件名换成资产条目）。
 *
 * 名字是落盘表现（资产 id），人认的是图 —— 两个都给。选择器本身由宿主渲染
 * （`Modal` 是 `absolute inset:0`，挂在页面那一层才盖得住），这里只负责把入口摆出来。
 */
export function AssetField({
  label,
  asset,
  onOpen,
}: {
  label: string
  /** 当前值解析出来的资产条目；null = 还没配 */
  asset: AssetView | null
  onOpen: () => void
}) {
  const [ok, setOk] = useState(true)
  useEffect(() => setOk(true), [asset?.id])

  return (
    <span className={s.assetField}>
      {asset ? (
        asset.present && ok ? (
          <img
            key={asset.id}
            className={s.assetThumb}
            src={assetUrl(asset.url)}
            alt={asset.name}
            onError={() => setOk(false)}
          />
        ) : (
          <span className={s.assetThumbPh} data-tip={asset.present ? '图加载不出来' : '文件还没搬'}>
            缺图
          </span>
        )
      ) : (
        <span className={s.assetThumbPh}>未配</span>
      )}
      <span className={`${s.mono} ${s.assetName}`}>{asset?.id ?? '—'}</span>
      <button
        type="button"
        className={`${s.btn} ${s.btnSm}`}
        aria-label={`${label}：${asset ? '更换' : '挑一张'}`}
        onClick={onOpen}
      >
        {asset ? '更换' : '挑一张…'}
      </button>
    </span>
  )
}
