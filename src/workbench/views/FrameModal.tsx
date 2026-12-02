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
 * # 什么时候渲（作者 2026-12-02：「它一直在这闪，一直闪」）
 *
 * **只在两处渲**：打开弹窗一次、点「预览」一次。改参数不渲。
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

import { FRAME_PARAMS_DEFAULT, assetUrl, isAppError, wb } from '../api'
import type { AssetView, FrameParams } from '../api'
import ImageZoom from '../components/ImageZoom'
import ModalC14 from '../c14/ModalC14'
import FrameLab from './FrameLab'
import FrameParamsPanel from './FrameParamsPanel'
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

type Plate = 'light' | 'dark' | 'none'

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
  const [busy, setBusy] = useState(false)
  const [plate, setPlate] = useState<Plate>('light')
  /** 放大的是哪一张：`null` = 关着 */
  const [zoom, setZoom] = useState<'original' | 'frame' | null>(null)
  /** 调参台（红框那颗「调试」）开着没有 */
  const [lab, setLab] = useState(false)

  /* 回调进 ref：父组件每次重渲染都会给一个新的箭头函数，进依赖就会无限渲 */
  const errRef = useRef(onError)
  errRef.current = onError

  const assetId = asset?.id ?? ''
  const dirty = shown !== null && JSON.stringify(shown) !== JSON.stringify(params)

  const render = useCallback(
    (id: string, p: FrameParams) => {
      if (id === '') return
      setBusy(true)
      void (async () => {
        try {
          const b64 = await wb.framePreview(id, p)
          setPreview(`data:image/webp;base64,${b64}`)
          setShown(p)
        } catch (e) {
          errRef.current(isAppError(e) ? e.message : String(e))
        } finally {
          setBusy(false)
        }
      })()
    },
    [],
  )

  /* 打开（或换了一条资产）⇒ 参数复位 + 渲一次。**只有这两个依赖** */
  useEffect(() => {
    if (!open || assetId === '') return
    setParams(FRAME_PARAMS_DEFAULT)
    setPreview(null)
    setShown(null)
    setPlate('light')
    render(assetId, FRAME_PARAMS_DEFAULT)
  }, [open, assetId, render])

  const apply = () => {
    if (assetId === '' || busy || shown === null) return
    setBusy(true)
    void (async () => {
      try {
        await wb.frameApply(assetId, shown)
        onApplied()
        onClose()
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      } finally {
        setBusy(false)
      }
    })()
  }

  return (
    <ModalC14
      open={open}
      size="lg"
      title="加投影"
      subtitle={asset?.display ?? ''}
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
            onClick={() => render(assetId, params)}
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
        <div className={s.compare}>
          {/* 底色对两块**同时**生效 —— 不然"原图 vs 加投影"比的就不是同一件事 */}
          <div className={s.plateRow}>
            <span className={s.paramLabel}>对照底色</span>
            <div className={s.seg}>
              {(['light', 'dark'] as const).map((p) => (
                <button
                  key={p}
                  type="button"
                  className={s.segBtn}
                  data-on={plate === p ? 'yes' : 'no'}
                  onClick={() => setPlate(p)}
                >
                  {p === 'light' ? '白' : '深'}
                </button>
              ))}
            </div>
          </div>
          <div className={s.previews}>
            <figure className={`${s.slot} ${plate === 'dark' ? s.dark : s.light}`}>
              <button type="button" className={s.canvas} onClick={() => setZoom('original')} title="点开看大图">
                {asset !== null ? (
                  <img src={assetUrl(asset.url)} alt="原图" className={s.img} />
                ) : (
                  <span className={s.loading}>—</span>
                )}
              </button>
              <figcaption className={s.cap}>原图（截图像素，未处理）</figcaption>
            </figure>
            <figure className={`${s.slot} ${plate === 'dark' ? s.dark : s.light}`}>
              <button type="button" className={s.canvas} onClick={() => setZoom('frame')} title="点开看大图">
                {preview !== null ? (
                  <img src={preview} alt="加投影预览" className={s.img} />
                ) : (
                  <span className={s.loading}>正在生成预览…</span>
                )}
              </button>
              <figcaption className={s.cap}>
                加投影后（{Math.round(params.insetX * 100)}×{Math.round(params.insetY * 100)}% 留白）
              </figcaption>
            </figure>
          </div>
        </div>

        <div className={s.side}>
          <p className={s.lead}>
            内容缩小居中、四角切圆角、底下一层柔和阴影；<b>画布尺寸与原图一致</b>，
            客户端拿到的宽高比不变。
          </p>

          <FrameParamsPanel value={params} onChange={setParams} />

          <p className={s.note}>
            产出的是新文件（<code>{(asset?.path ?? '').replace(/\.([^.]+)$/, '.frame.$1')}</code>
            ），原图与标注源稿原地保留。
          </p>
        </div>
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
          }}
          onError={(t) => errRef.current(t)}
        />
      )}

      <ImageZoom
        open={zoom !== null}
        src={zoom === 'original' ? (asset === null ? '' : assetUrl(asset.url)) : (preview ?? '')}
        alt={zoom === 'original' ? '原图' : '加投影预览'}
        plate={plate}
        onClose={() => setZoom(null)}
      />
    </ModalC14>
  )
}
