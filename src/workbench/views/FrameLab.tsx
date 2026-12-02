/*
 * **加投影调参台**（2026-12-02）。
 *
 * > 「我希望我这个圈起来的地方加一个按钮啊，就是那种调试或者测试吧。这样的话，我可以
 * >   左边导入一张图片，右边导入一张图片，资产库的，我还可以从我的文件夹里面选择……
 * >   这些阴影到时候我改好也要保存下来呀」
 *
 * # 它和「加投影」弹窗的分工
 *
 * - 弹窗：对台账里那一条图动手（产出新文件、改台账）。
 * - 这里：**不碰任何资产**，纯粹拿两张图试参数。左边一张、右边一张（资产库或本地文件），
 *   同一套参数渲两次，并排看差在哪。
 *
 * # 参数要能存
 *
 * 调好的一套存在 `localStorage`（`mkpse.framePresets`）里，带名字；可命名保存、点用、删。
 * 这是工作台的**本地偏好**，不进 `presets/`、不进交付，也不需要台账。
 */
import { useCallback, useEffect, useRef, useState } from 'react'

import { assetUrl, isAppError, wb } from '../api'
import type { AssetView, FrameParams } from '../api'
import ImageZoom from '../components/ImageZoom'
import ModalC14 from '../c14/ModalC14'
import FrameParamsPanel from './FrameParamsPanel'
import s from './FrameLab.module.css'

interface Props {
  open: boolean
  /** 从资产库挑（打开它的那一条预选在左槽） */
  assets: readonly AssetView[]
  initial: FrameParams
  onClose: () => void
  /** 「用这套参数」：把参数送回加投影弹窗 */
  onUse: (p: FrameParams) => void
  onError: (text: string) => void
}

/** 一个槽：图从哪来、渲染结果是什么 */
interface Slot {
  /** 资产 id（`asset` 档） */
  assetId: string
  /** 本地文件名（`file` 档，只为显示） */
  fileName: string
  /** 本地文件的 base64（`file` 档，送后端用） */
  data: string
  /** 可直接塞给 `<img>` 的地址（本地文件是 dataURL；资产档不用它） */
  url: string
}

const EMPTY: Slot = { assetId: '', fileName: '', data: '', url: '' }

const STORE_KEY = 'mkpse.framePresets'

interface Preset {
  name: string
  params: FrameParams
}

function loadPresets(): Preset[] {
  const raw = window.localStorage.getItem(STORE_KEY)
  if (raw === null) return []
  const parsed: unknown = JSON.parse(raw)
  return Array.isArray(parsed) ? (parsed as Preset[]) : []
}

export default function FrameLab({ open, assets, initial, onClose, onUse, onError }: Props) {
  const [params, setParams] = useState<FrameParams>(initial)
  const [a, setA] = useState<Slot>(EMPTY)
  const [b, setB] = useState<Slot>(EMPTY)
  const [outB, setOutB] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [presets, setPresets] = useState<Preset[]>([])
  const [presetName, setPresetName] = useState('')
  /** 哪个槽的选图面板开着（`null` = 都关着） */
  const [picking, setPicking] = useState<'a' | 'b' | null>(null)
  /** 点开放大的那张（`null` = 关着） */
  const [zoomSrc, setZoomSrc] = useState<string | null>(null)

  const errRef = useRef(onError)
  errRef.current = onError

  useEffect(() => {
    if (!open) return
    setParams(initial)
    setPresets(loadPresets())
    setOutB(null)
  }, [open, initial])

  /** 一个槽渲一次：资产走 `framePreview`，本地文件走 `framePreviewBytes` */
  const renderSlot = useCallback(async (slot: Slot): Promise<string | null> => {
    if (slot.assetId !== '') {
      const b64 = await wb.framePreview(slot.assetId, params)
      return `data:image/webp;base64,${b64}`
    }
    if (slot.data !== '') {
      const b64 = await wb.framePreviewBytes(slot.data, params)
      return `data:image/webp;base64,${b64}`
    }
    return null
  }, [params])

  const render = () => {
    setBusy(true)
    void (async () => {
      try {
        /* 左图是原图（直接显示），只有右边要渲染 —— 省一次往返，也不会闪 */
        setOutB(await renderSlot(b))
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      } finally {
        setBusy(false)
      }
    })()
  }

  const pickFile = (slot: 'a' | 'b', file: File | undefined) => {
    if (file === undefined) return
    const reader = new FileReader()
    reader.onload = () => {
      const url = String(reader.result ?? '')
      const data = url.includes(',') ? url.slice(url.indexOf(',') + 1) : ''
      const next: Slot = { assetId: '', fileName: file.name, data, url }
      if (slot === 'a') setA(next)
      else setB(next)
    }
    reader.readAsDataURL(file)
  }

  const savePreset = () => {
    const name = presetName.trim()
    if (name === '') return
    const next = [...presets.filter((p) => p.name !== name), { name, params }]
    setPresets(next)
    window.localStorage.setItem(STORE_KEY, JSON.stringify(next))
    setPresetName('')
  }

  const removePreset = (name: string) => {
    const next = presets.filter((p) => p.name !== name)
    setPresets(next)
    window.localStorage.setItem(STORE_KEY, JSON.stringify(next))
  }

  /** 某个槽的**原图**地址（不做任何处理，选完立刻能看） */
  const slotRaw = (slot: Slot): string | null => {
    if (slot.assetId !== '') {
      const hit = assets.find((x) => x.id === slot.assetId)
      return hit === undefined ? null : assetUrl(hit.url)
    }
    return slot.url === '' ? null : slot.url
  }

  /** 一个槽：选图（缩略图网格）+ 结果 */
  const slotUi = (
    slot: Slot,
    set: (v: Slot) => void,
    out: string | null,
    title: string,
    raw: string | null,
  ) => {
    const which = title.startsWith('左图') ? 'a' : 'b'
    const picked = assets.find((x) => x.id === slot.assetId)
    return (
      <div className={s.slot}>
        <div className={s.slotHead}>
          <h4 className={s.slotTitle}>{title}</h4>
          <button
            type="button"
            className={s.pickBtn}
            data-on={picking === which ? 'yes' : 'no'}
            onClick={() => setPicking(picking === which ? null : which)}
          >
            {picked !== undefined
              ? picked.display
              : slot.fileName !== ''
                ? slot.fileName
                : '选图…'}
          </button>
        </div>

        {picking === which && (
          <div className={s.picker}>
            <div className={s.grid}>
              {assets.filter((x) => x.present && /\.(png|jpe?g|webp|gif)$/i.test(x.path)).map((x) => (
                <button
                  key={x.id}
                  type="button"
                  className={s.thumb}
                  data-on={x.id === slot.assetId ? 'yes' : 'no'}
                  title={x.display}
                  onClick={() => {
                    set({ ...EMPTY, assetId: x.id })
                    setPicking(null)
                  }}
                >
                  <img src={assetUrl(x.url)} alt={x.display} loading="lazy" />
                  <span className={s.thumbName}>{x.display}</span>
                </button>
              ))}
            </div>
            <label className={s.fileBtn}>
              从本地文件选…
              <input
                type="file"
                accept="image/*"
                className={s.fileInput}
                onChange={(e) => {
                  pickFile(which, e.target.files?.[0])
                  setPicking(null)
                }}
              />
            </label>
          </div>
        )}

        <button
          type="button"
          className={s.canvas}
          onClick={() => {
            const src = raw ?? out
            if (src !== null) setZoomSrc(src)
          }}
          title={raw !== null || out !== null ? '点开看大图' : undefined}
        >
          {raw !== null ? (
            <img src={raw} alt={title} className={s.img} />
          ) : out !== null ? (
            <img src={out} alt={title} className={s.img} />
          ) : (
            <span className={s.hint}>
              {slot.assetId !== '' || slot.data !== '' ? '点「渲染预览」' : '还没选图'}
            </span>
          )}
        </button>
        {/* 渲染中：一条走的进度条（后端已经挪出主线程，这里只是别让人以为卡死） */}
        {busy && which === 'b' && (
          <div className={s.progress}>
            <span />
          </div>
        )}
      </div>
    )
  }

  const matched = presets.find((p) => JSON.stringify(p.params) === JSON.stringify(params))

  return (
    <ModalC14
      open={open}
      size="xl"
      title="调参台"
      subtitle="不碰任何资产：两张图、一套参数，并排看差别"
      onClose={onClose}
      footer={
        <>
          <button type="button" className={s.btn} onClick={onClose}>
            关闭
          </button>
          <button type="button" className={s.btn} onClick={render} disabled={busy}>
            {busy ? '正在渲染…' : '渲染预览'}
          </button>
          <button type="button" className={s.btnPrimary} onClick={() => onUse(params)}>
            用这套参数
          </button>
        </>
      }
    >
      <div className={s.wrap}>
        <div className={s.previews}>
          {slotUi(a, setA, null, '左图（原图，不渲染）', slotRaw(a))}
          {slotUi(b, setB, outB, '右图（加投影后）', null)}
        </div>

        <aside className={s.side}>
          <FrameParamsPanel value={params} onChange={setParams} />

          <section className={s.presets}>
            <div className={s.presetHead}>
              <h4 className={s.groupTitle}>预设</h4>
              <span className={s.dirtyState} data-saved={matched !== undefined ? 'yes' : 'no'}>
                {matched !== undefined ? `当前：${matched.name}` : '当前：未保存'}
              </span>
            </div>
            <button
              type="button"
              className={s.btn}
              onClick={() => setParams(initial)}
              title="退回打开调参台时那套参数"
            >
              回到上次
            </button>
            <div className={s.saveRow}>
              <input
                className={s.nameInput}
                type="text"
                placeholder="给这套参数起个名"
                value={presetName}
                onChange={(e) => setPresetName(e.target.value)}
              />
              <button type="button" className={s.btn} onClick={savePreset} disabled={presetName.trim() === ''}>
                保存
              </button>
            </div>
            {presets.length === 0 ? (
              <p className={s.hint}>还没存过。存下来的是这台机器上的偏好，不进交付。</p>
            ) : (
              <ul className={s.list}>
                {presets.map((p) => (
                  <li key={p.name} className={s.item}>
                    <button type="button" className={s.itemName} onClick={() => setParams(p.params)}>
                      {p.name}
                    </button>
                    <button
                      type="button"
                      className={s.itemDel}
                      onClick={() => removePreset(p.name)}
                      title="删掉这条预设"
                    >
                      ×
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </aside>
      </div>

      <ImageZoom
        open={zoomSrc !== null}
        src={zoomSrc ?? ''}
        alt="调参台预览"
        plate="light"
        onClose={() => setZoomSrc(null)}
      />
    </ModalC14>
  )
}
