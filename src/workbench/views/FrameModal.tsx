/*
 * **加投影**（2026-12-02）。
 *
 * > 「我就还是觉得他有这种背景啊，有这种透明的一个阴影比较好看……可以把我的图片
 * >   稍微缩小一点……这个功能的话，我希望在工作台资产库里面一个单独的功能」
 *
 * # 它做什么
 *
 * 把选中的那张图**缩小一点、四周留白、切圆角、垫一层柔和阴影**，产出一张**新图**。
 * 画布尺寸与原图一致 —— 客户端那边所有 `max-width` / 宽高比都不用动。
 *
 * # 源可以是同族里的任意一张（2026-12-31）
 *
 * 弹窗里直接挑「源图」：原图 / 当前 / 各个派生件都在下拉里，选哪张就以它当底图，
 * 产出 `<源干名>.frame.<ext>` 并设为当前选用 —— 不必先去「同族 · 压缩」点一次「用」。
 *
 * # 什么时候渲（作者 2026-12-02：「它一直在这闪，一直闪」）
 *
 * **只在三处渲**：打开弹窗 / 换源一次、点「预览」一次、套预设一次。改参数不渲。
 *
 * 上一版每帧都渲，根因不是依赖数组写错一个名字，而是**回调是内联箭头函数**：
 * 父组件每次重渲染都给它一个新身份 ⇒ effect 重跑 ⇒ `setPreview` ⇒ 再重渲染 ⇒ 死循环。
 * 所以这里回调一律进 `useRef`，渲染入口只挂在 `[open, assetId]` 与一个自增序号上。
 *
 * # 底色
 *
 * 浅色底用**纯白**（作者：「浅色底真的是用白色的呀」），深色底 `#1c1d1f`；
 * 放大层里还能选「无底」（棋盘格）—— 阴影是烧进像素的，三种底各看一次才知道浓度够不够。
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import { listen } from '@tauri-apps/api/event'

import {
  FRAME_PARAMS_DEFAULT,
  FRAME_PROGRESS_EVENT,
  assetUrl,
  isAppError,
  wb,
} from '../api'
import type { AssetView, FamilyEntry, FrameLayout, FrameParams, FrameProgress } from '../api'
import ImageZoom from '../components/ImageZoom'
import ModalC14 from '../c14/ModalC14'
import SelectField from '../c14/field/SelectField'
import FrameLab from './FrameLab'
import FrameParamsPanel from './FrameParamsPanel'
import FramePresetPanel from './FramePresetPanel'
import { DEFAULT_FAMILY_ID, familyById, paramsFromFamily } from '../frameFamilies'
import type { FrameShadow, FrameShape } from '../framePresets'
import { frameProgressText } from './frameStage'
import s from './FrameModal.module.css'

interface Props {
  open: boolean
  asset: AssetView | null
  onClose: () => void
  /** 落一次（页面自己刷新清单） */
  onApplied: () => void
  /** 失败把话抛给页面的 toast */
  onError: (text: string) => void
  /** 资产清单：调参台里"从资产库选"那一档用 */
  assets: readonly AssetView[]
  /** 「用回原图」：把台账那条指回同族里上一张（不删文件、不重新渲染） */
  onRevert: (rel: string) => void
}

type Plate = 'light' | 'dark' | 'grid' | 'none'

/** 产出文件名（与后端 `frame_rel_path` 同一口径；只用来在界面上说清落点） */
function frameOutputRel(rel: string): string {
  const slash = rel.lastIndexOf('/')
  let dir = slash >= 0 ? rel.slice(0, slash) : ''
  const file = slash >= 0 ? rel.slice(slash + 1) : rel
  if (dir === 'source') dir = ''
  else if (dir.endsWith('/source')) dir = dir.slice(0, -'/source'.length)
  const dot = file.lastIndexOf('.')
  const stem = dot > 0 ? file.slice(0, dot) : file
  const name = stem.endsWith('.frame') ? `${stem}.2.webp` : `${stem}.frame.webp`
  return dir === '' ? name : `${dir}/${name}`
}

/** 下拉里的短标签：去掉目录只留文件名，避免一行太长 */
function shortRel(rel: string): string {
  const i = rel.lastIndexOf('/')
  return i >= 0 ? rel.slice(i + 1) : rel
}

export default function FrameModal({
  open,
  asset,
  onClose,
  onApplied,
  onError,
  onRevert,
  assets,
}: Props) {
  const [params, setParams] = useState<FrameParams>(FRAME_PARAMS_DEFAULT)
  /** 上一次真正渲出来用的那套参数 —— 「应用」认它，保证"看到的就是落盘的" */
  const [shown, setShown] = useState<FrameParams | null>(null)
  const [preview, setPreview] = useState<string | null>(null)
  /** 后端回来的几何（实际留白像素，不是参数里那两个百分比） */
  const [layout, setLayout] = useState<FrameLayout | null>(null)
  const [busy, setBusy] = useState(false)
  /** 后端推来的进度；`null` = 第一条还没到 */
  const [prog, setProg] = useState<FrameProgress | null>(null)
  const [plate, setPlate] = useState<Plate>('light')
  /** 放大的是哪一张：`null` = 关着 */
  const [zoom, setZoom] = useState<'original' | 'frame' | null>(null)
  /** 调参台（红框那颗「调试」）开着没有 */
  const [lab, setLab] = useState(false)
  /** 同族成员（源下拉）与当前选中的源 */
  const [family, setFamily] = useState<FamilyEntry[]>([])
  const [sourceRel, setSourceRel] = useState('')
  const sourceRef = useRef('')
  /** 渲染序号：换源 / 打开时旧请求晚到就丢掉，别把新图盖回旧图 */
  const renderSeq = useRef(0)
  /**
   * 这张图（按"资产 + 源"）已经按默认族自动套过一次。
   *
   * 只在新图第一次出结果时套，而且**只套一次** —— 之后改参数、套预设都不许再被
   * 默认族盖回去（否则「改了一下参数，它又变回去了」）。
   */
  const autoApplied = useRef('')
  /* 回调进 ref：父组件每次重渲染都会给一个新的箭头函数，进依赖就会无限渲 */
  const errRef = useRef(onError)
  errRef.current = onError

  const assetId = asset?.id ?? ''

  const dirty = shown !== null && JSON.stringify(shown) !== JSON.stringify(params)

  const render = useCallback(
    (id: string, p: FrameParams, src: string) => {
      if (id === '') return
      const seq = ++renderSeq.current
      setBusy(true)
      setProg(null)
      void (async () => {
        try {
          const out = await wb.framePreview(id, p, undefined, src === '' ? undefined : src)
          if (seq !== renderSeq.current) return
          setPreview(`data:image/webp;base64,${out.image}`)
          setLayout(out.layout)
          setShown(p)
          /*
           * 这张图第一次出结果：按族把四边/圆角换成它该有的数，再渲一版。
           * 直接用第一次回来的原图尺寸算，省一次"先渲错、再渲对"的等待。
           */
          const key = `${id}|${src}`
          if (autoApplied.current !== key) {
            autoApplied.current = key
            const f = familyById(DEFAULT_FAMILY_ID)
            if (f !== undefined) {
              const auto = {
                ...p,
                ...paramsFromFamily(f, out.layout.srcWidth, out.layout.srcHeight, p.freeCanvas),
              }
              const again = await wb.framePreview(id, auto, undefined, src === '' ? undefined : src)
              if (seq !== renderSeq.current) return
              setPreview(`data:image/webp;base64,${again.image}`)
              setLayout(again.layout)
              setShown(auto)
              setParams(auto)
            }
          }
        } catch (e) {
          if (seq === renderSeq.current) {
            errRef.current(isAppError(e) ? e.message : String(e))
          }
        } finally {
          if (seq === renderSeq.current) {
            setBusy(false)
            setProg(null)
          }
        }
      })()
    },
    [],
  )

  /* 进度订阅：只在这个弹窗开着时听 */
  useEffect(() => {
    if (!open) return
    let alive = true
    let off: (() => void) | undefined
    void listen<FrameProgress>(FRAME_PROGRESS_EVENT, (e) => {
      if (alive) setProg(e.payload)
    }).then((fn) => {
      if (alive) off = fn
      else fn()
    })
    return () => {
      alive = false
      off?.()
    }
  }, [open])

  /* 打开（或换了一条资产）⇒ 参数复位 + 拉同族 + 按当前选用那张渲一次。**只有这两个依赖** */
  const startRel = asset?.path ?? ''
  useEffect(() => {
    if (!open || assetId === '') return
    let alive = true
    const start = startRel.trim()
    sourceRef.current = start
    setSourceRel(start)
    setFamily([])
    setParams(FRAME_PARAMS_DEFAULT)
    setPreview(null)
    setLayout(null)
    setShown(null)
    setPlate('light')
    autoApplied.current = ''
    void wb
      .assetFamily(assetId)
      .then((f) => {
        if (alive) setFamily(f)
      })
      .catch(() => undefined)
    render(assetId, FRAME_PARAMS_DEFAULT, start)
    return () => {
      alive = false
    }
  }, [open, assetId, startRel, render])

  /*
   * 套一组预设值：先把「这张图已自动套过」钉住，再立刻渲一版。
   * 这个弹窗只在打开 / 预览 / 套用时渲（见文件头），所以套预设要自己点名渲。
   */
  const applyPart = (part: Partial<FrameParams>) => {
    const next = { ...params, ...part }
    autoApplied.current = `${assetId}|${sourceRef.current}`
    setParams(next)
    render(assetId, next, sourceRef.current)
  }

  const applyShape = (shape: FrameShape) => applyPart(shape)
  const applyShadow = (shadow: FrameShadow) => applyPart(shadow)
  const applyCombo = (shape: FrameShape, shadow: FrameShadow) =>
    applyPart({ ...shape, ...shadow })

  /** 换源：以新源为底重新来一遍（复位参数、按新尺寸重新套默认族） */
  const selectSource = (rel: string) => {
    if (rel === sourceRef.current) return
    sourceRef.current = rel
    setSourceRel(rel)
    autoApplied.current = ''
    setParams(FRAME_PARAMS_DEFAULT)
    render(assetId, FRAME_PARAMS_DEFAULT, rel)
  }

  const apply = () => {
    if (assetId === '' || busy || shown === null) return
    setBusy(true)
    setProg(null)
    void (async () => {
      try {
        await wb.frameApply(assetId, shown, sourceRef.current === '' ? undefined : sourceRef.current)
        onApplied()
        onClose()
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      } finally {
        setBusy(false)
        setProg(null)
      }
    })()
  }

  const sourceEntry = family.find((e) => e.rel === sourceRel)
  const fallbackEntry: FamilyEntry | null =
    asset === null
      ? null
      : {
          rel: asset.path,
          url: asset.url,
          tag: '当前',
          width: layout?.srcWidth ?? 0,
          height: layout?.srcHeight ?? 0,
          bytes: 0,
          format: '',
          modified: 0,
        }
  const activeSource = sourceEntry ?? fallbackEntry
  const sourceUrl = activeSource === null ? '' : assetUrl(activeSource.url)
  const sourceLabel =
    activeSource === null
      ? '未选择'
      : `${activeSource.tag} · ${activeSource.width}×${activeSource.height}`

  return (
    <ModalC14
      open={open}
      size="xl"
      title="加投影"
      subtitle={asset?.display ?? ''}
      bodyScroll={false}
      onClose={onClose}
      headerExtra={
        <button
          type="button"
          className={s.btn}
          onClick={() => setLab(true)}
          title="拿两张图并排试参数（不碰资产）"
        >
          调参台…
        </button>
      }
      footLead="原图不会被修改，随时可以切回"
      footer={
        <>
          {dirty && <span className={s.dirty}>参数已改，点「预览」看效果</span>}
          {/* 已经加过投影的，给一条直接退回上一张的路（比去「同族」里找快） */}
          {(asset?.variants.length ?? 0) > 0 && /\.frame(\.\d+)?\.[^.]+$/.test(asset?.path ?? '') && (
            <button
              type="button"
              className={s.btn}
              onClick={() => onRevert(asset?.variants[0] ?? '')}
              disabled={busy}
              title="把台账指回同族里上一张（文件都还在）"
            >
              用回原图
            </button>
          )}
          <button type="button" className={s.btn} onClick={onClose} disabled={busy}>
            取消
          </button>
          <button
            type="button"
            className={s.btn}
            onClick={() => render(assetId, params, sourceRef.current)}
            disabled={busy}
          >
            {busy ? '正在生成…' : '预览'}
          </button>
          <button
            type="button"
            className={s.btnPrimary}
            onClick={apply}
            disabled={busy || dirty || shown === null}
            title={dirty ? '先把参数预览一次' : '按预览里那份落盘'}
          >
            应用
          </button>
        </>
      }
    >
      <div className={s.wrap}>
        <div className={s.left}>
          {/* 顶栏：源图 + 对照底色 */}
          <div className={s.toolbar}>
            <div
              className={s.sourcePick}
              title="选同族里的哪一张来加投影（原图 / 当前 / 各派生件）"
            >
              <span className={s.barLabel}>同族源图</span>
              <SelectField
                label="同族源图"
                size="sm"
                value={sourceRel}
                disabled={busy || family.length === 0}
                options={
                  family.length === 0
                    ? [{ value: sourceRel, label: shortRel(sourceRel) }]
                    : family.map((e) => ({
                        value: e.rel,
                        label: `[${e.tag}] ${shortRel(e.rel)}（${e.width}×${e.height}）`,
                      }))
                }
                onChange={(v) => selectSource(v)}
              />
            </div>
            <div className={s.platePick}>
              <span className={s.barLabel}>对照底色</span>
              <div className={s.seg}>
                {(['light', 'dark', 'grid'] as const).map((p) => (
                  <button
                    key={p}
                    type="button"
                    className={s.segBtn}
                    data-on={plate === p ? 'yes' : 'no'}
                    onClick={() => setPlate(p)}
                  >
                    {p === 'light' ? '白' : p === 'dark' ? '深' : '格'}
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* 底色对两块**同时**生效 —— 不然"源图 vs 加投影"比的就不是同一件事 */}
          <div className={s.previews}>
            <figure className={`${s.slot} ${plate === 'dark' ? s.dark : plate === 'grid' ? s.grid : s.light}`}>
              <button type="button" className={s.canvas} onClick={() => setZoom('original')} title="点开看大图">
                {activeSource !== null ? (
                  <img src={sourceUrl} alt="源图" className={s.img} />
                ) : (
                  <span className={s.loading}>—</span>
                )}
              </button>
              <figcaption className={s.cap}>
                源图（{sourceLabel}，未处理）
              </figcaption>
            </figure>
            <figure className={`${s.slot} ${plate === 'dark' ? s.dark : plate === 'grid' ? s.grid : s.light}`}>
              <button type="button" className={s.canvas} onClick={() => setZoom('frame')} title="点开看大图">
                {preview !== null ? (
                  <img src={preview} alt="加投影预览" className={s.img} />
                ) : (
                  <span className={s.loading}>正在生成预览…</span>
                )}
              </button>
              {busy && (
                <div className={s.progressRow}>
                  <div className={s.progress} data-on={prog === null ? 'move' : 'set'}>
                    <span
                      style={
                        prog === null ? undefined : { width: `${Math.round(prog.fraction * 100)}%` }
                      }
                    />
                  </div>
                  <span className={s.progressText}>{frameProgressText(prog)}</span>
                </div>
              )}
              <figcaption className={s.cap}>
                {layout === null
                  ? '加投影后'
                  : `加投影后（内容 ${layout.contentWidth}×${layout.contentHeight} · 留白 左${layout.left} 上${layout.top} 右${layout.right} 下${layout.bottom}）`}
              </figcaption>
            </figure>
          </div>

          <p className={s.note}>
            产出新文件 <code>{frameOutputRel(sourceRel || startRel)}</code>
            ，设为当前选用；源图与其它同族文件原地保留。
          </p>
        </div>

        <aside className={s.side}>
          <FramePresetPanel
            params={params}
            targetW={layout === null ? 0 : layout.srcWidth}
            targetH={layout === null ? 0 : layout.srcHeight}
            onApplyShape={applyShape}
            onApplyShadow={applyShadow}
            onApplyCombo={applyCombo}
            onError={(t) => errRef.current(t)}
          />

          <FrameParamsPanel value={params} onChange={setParams} />
        </aside>
      </div>

      {asset !== null && (
        <FrameLab
          open={lab}
          assets={assets}
          initial={params}
          onClose={() => setLab(false)}
          onUse={(p) => {
            setParams(p)
            setLab(false)
            /* 带着这套参数立刻出一张 —— 否则回到弹窗还停在旧图上，等于白调 */
            render(assetId, p, sourceRef.current)
          }}
          onError={(t) => errRef.current(t)}
        />
      )}

      <ImageZoom
        open={zoom !== null}
        src={zoom === 'original' ? sourceUrl : (preview ?? '')}
        alt={zoom === 'original' ? '源图' : '加投影预览'}
        plate={plate}
        onPlate={() => setPlate(plate === 'light' ? 'dark' : plate === 'dark' ? 'grid' : 'light')}
        plateText={plate === 'light' ? '白底' : plate === 'dark' ? '深底' : '棋盘格'}
        onClose={() => setZoom(null)}
      />
    </ModalC14>
  )
}
