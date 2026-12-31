/*
 * 预设详情卡左列的**版本描述区**（利用「理由」下方那片留白）。
 *
 * 一段紧凑信息：描述 1~2 行省略、悬停 tooltip 显示全文；模型地址蓝色可点、
 * 点击交给 `api.openUrl` 用系统默认浏览器打开；描述图片以小缩略图横排，
 * 点击走 `ZoomLayer` 放大。三样都没有就整块返回 `null`，不占高度。
 *
 * 数据来源是工作台写在 `presets/machines/*.toml` 的 `[[versions]]`，
 * 经目录下发到客户端；图片只按资产库 assetId 引用，复用引导图那套缓存与寻址。
 */
import { useRef, useState } from 'react'
import { createPortal } from 'react-dom'

import { api } from '../../api'
import { useT } from '../../i18n'
import type { GuideImageSource } from '../assets/guideAsset'
import { descriptionImageSourceOf, type GuideIndex } from '../assets/guideAsset'
import ZoomLayer from '../../components/zoom/ZoomLayer'
import { useGuideImage } from '../guide/useGuideImage'
import type { DescriptionData } from './descriptionData'
import s from './DescriptionBlock.module.css'

function Thumb({
  source,
  label,
  onOpen,
}: {
  source: GuideImageSource
  label: string
  onOpen: (from: DOMRect, source: GuideImageSource, alt: string) => void
}) {
  const { display } = useGuideImage(source)
  const btnRef = useRef<HTMLButtonElement>(null)
  /* 云端图还在路上 / 取不到：不摆空框、不占位 */
  if (display.src === null) return null
  return (
    <button
      ref={btnRef}
      type="button"
      className={s.thumbBtn}
      data-tip={label}
      aria-label={label}
      onClick={() =>
        onOpen(btnRef.current?.getBoundingClientRect() ?? new DOMRect(), source, label)
      }
    >
      <img className={s.thumb} src={display.src} alt={label} draggable={false} />
    </button>
  )
}

function ZoomedImage({ source, alt }: { source: GuideImageSource; alt: string }) {
  const { display } = useGuideImage(source)
  if (display.src === null) return <span className={s.zoomWait}>…</span>
  return <img className={s.zoomImg} src={display.src} alt={alt} draggable={false} />
}

export default function DescriptionBlock({
  data,
  index,
}: {
  data: DescriptionData | null
  index: GuideIndex
}) {
  const tr = useT()
  const [zoom, setZoom] = useState<{
    from: DOMRect
    source: GuideImageSource
    alt: string
  } | null>(null)

  if (data === null) return null
  const sources = data.images
    .map((id) => ({ id, source: descriptionImageSourceOf(index, id) }))
    .filter((x): x is { id: string; source: GuideImageSource } => x.source !== null)

  if (data.description === '' && data.url === null && sources.length === 0) return null

  return (
    <div className={s.block} data-debug-id="preset.detail.description">
      {data.description !== '' && (
        <div className={s.row}>
          <span className={s.key}>{tr('presets.table.detail.key.description')}</span>
          <span className={`${s.val} ${s.clamp}`} data-tip={data.description}>
            {data.description}
          </span>
        </div>
      )}
      {data.url !== null && (
        <div className={s.row}>
          <span className={s.key}>{tr('presets.table.detail.key.modelUrl')}</span>
          <span className={s.val}>
            <button
              type="button"
              className={s.link}
              data-tip={data.url}
              title={data.url}
              onClick={() => void api.openUrl(data.url!)}
            >
              {data.url}
            </button>
          </span>
        </div>
      )}
      {sources.length > 0 && (
        <div className={s.row}>
          <span className={s.key}>{tr('presets.table.detail.key.descriptionImages')}</span>
          <span className={`${s.val} ${s.thumbs}`}>
            {sources.map((item) => (
              <Thumb
                key={item.id}
                source={item.source}
                label={index.assets.get(item.id)?.name ?? item.id}
                onOpen={(from, source, alt) => setZoom({ from, source, alt })}
              />
            ))}
          </span>
        </div>
      )}
      {zoom !== null &&
        createPortal(
          <ZoomLayer
            from={zoom.from}
            returnTo={() => zoom.from}
            onGone={() => setZoom(null)}
          >
            <ZoomedImage source={zoom.source} alt={zoom.alt} />
          </ZoomLayer>,
          document.body,
        )}
    </div>
  )
}
