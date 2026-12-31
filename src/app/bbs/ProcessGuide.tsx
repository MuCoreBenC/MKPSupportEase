/*
 * 工艺页 · 支撑设置教程（OTA）。
 *
 * 内容来自云端目录的 `tutorials`（id = `support-guide`，源 `presets/tutorials.toml`，
 * 工作台「图片教程」页可改方案/小节/项与显隐）；老目录没有这条时回落到内置文案。
 *
 * 结构：顶部「喷嘴」下拉（profiles 方案，工作台可关掉这一行显示），下面同时展开当前方案的
 * 多套样式小节（混合树 / 普通支撑…），每节一张 参数→改成 的表；上方普通段落说明「仅涂模型
 * 接触区域」开启/关闭两种做法，并带行内小缩略图（点了放大）；右侧栏放常规参考图（可放大）。
 */

import { useMemo, useRef, useState } from 'react'
import type { CSSProperties, ReactNode } from 'react'
import { createPortal } from 'react-dom'

import { useLocale, useT, type StringKey, type Tr } from '../../i18n'
import { SelectField } from '../../components/field'
import type { GuideImageSource } from '../assets/guideAsset'
import { buildGuideIndex, guideImageSourceOf } from '../assets/guideAsset'
import ZoomLayer from '../../components/zoom/ZoomLayer'
import { useGuideImage } from '../guide/useGuideImage'
import type { TutorialItemView, TutorialProfileView, TutorialSectionView } from '../guide/tutorials'
import { localizeTutorial, tutorialById } from '../guide/tutorials'
import { useCatalog } from '../home/useCatalog'
import s from './ProcessGuide.module.css'

/** 工艺页教程在目录里登记的 id（`presets/tutorials.toml`） */
const GUIDE_TUTORIAL_ID = 'support-guide'

/** 老目录没有这条教程时的内置回退：混合树参数行 */
function fallbackHybrid(tr: Tr): TutorialItemView[] {
  return [
    { key: 'enable_support', kind: 'check', label: tr('bbs.guide.p.enableSupport'), value: '' },
    { key: 'support_type', kind: 'text', label: tr('bbs.guide.p.type'), value: tr('bbs.guide.v.treeAuto') },
    { key: 'support_style', kind: 'text', label: tr('bbs.guide.p.style'), value: tr('bbs.guide.v.mixedTree') },
    { key: 'support_threshold_angle', kind: 'text', label: tr('bbs.guide.p.thresholdAngle'), value: tr('bbs.guide.v.deg30') },
    { key: 'support_on_build_plate_only', kind: 'check', label: tr('bbs.guide.p.buildPlateOnly'), value: '' },
    { key: 'support_remove_small_overhang', kind: 'check', label: tr('bbs.guide.p.removeSmallOverhang'), value: '' },
    { key: 'support_top_z_distance', kind: 'text', label: tr('bbs.guide.p.topZDistance'), value: tr('bbs.guide.v.mm0') },
    { key: 'support_interface_top_layers', kind: 'text', label: tr('bbs.guide.p.interfaceTopLayers'), value: tr('bbs.guide.v.layers3') },
    { key: 'support_interface_spacing', kind: 'text', label: tr('bbs.guide.p.interfaceSpacing'), value: tr('bbs.guide.v.mm0') },
    { key: 'tree_support_tip_diameter', kind: 'text', label: tr('bbs.guide.p.tipDiameter'), value: tr('bbs.guide.v.mm01') },
  ]
}

/** 老目录没有这条教程时的内置回退：普通支撑参数行 */
function fallbackNormal(tr: Tr): TutorialItemView[] {
  return [
    { key: 'enable_support', kind: 'check', label: tr('bbs.guide.p.enableSupport'), value: '' },
    { key: 'support_type', kind: 'text', label: tr('bbs.guide.p.type'), value: tr('bbs.guide.v.normalAuto') },
    { key: 'support_style', kind: 'text', label: tr('bbs.guide.p.style'), value: tr('bbs.guide.v.grid') },
    { key: 'support_threshold_angle', kind: 'text', label: tr('bbs.guide.p.thresholdAngle'), value: tr('bbs.guide.v.deg30') },
    { key: 'support_top_z_distance', kind: 'text', label: tr('bbs.guide.p.topZDistance'), value: tr('bbs.guide.v.mm0') },
    { key: 'support_interface_top_layers', kind: 'text', label: tr('bbs.guide.p.interfaceTopLayers'), value: tr('bbs.guide.v.layers3') },
    { key: 'support_interface_spacing', kind: 'text', label: tr('bbs.guide.p.interfaceSpacing'), value: tr('bbs.guide.v.mm0') },
  ]
}

function fallbackProfiles(tr: Tr): TutorialProfileView[] {
  const hybrid: TutorialSectionView = {
    id: 'hybrid-tree',
    label: tr('bbs.guide.section.hybridTree'),
    items: fallbackHybrid(tr),
  }
  const normal: TutorialSectionView = {
    id: 'normal',
    label: tr('bbs.guide.section.normal'),
    items: fallbackNormal(tr),
  }
  return ['0.2', '0.4'].map((id) => ({
    id,
    label: `${id} ${tr('bbs.guide.nozzle')}`,
    sections: [hybrid, normal],
  }))
}

const FALLBACK_STEPS: readonly StringKey[] = [
  'bbs.guide.step1',
  'bbs.guide.step2',
  'bbs.guide.step3',
  'bbs.guide.step4',
  'bbs.guide.step5',
  'bbs.guide.step6',
]

/** 回退图片：资产 id + 说明键 + 是否行内 */
const FALLBACK_PAGES: readonly { asset: string; caption: StringKey; alt: StringKey; inline: boolean }[] = [
  { asset: 'guide-bbs-support', caption: 'bbs.guide.imageNote', alt: 'bbs.guide.imageAlt', inline: false },
  {
    asset: 'guide-bbs-support-material',
    caption: 'bbs.guide.imageNoteMaterial',
    alt: 'bbs.guide.imageAltMaterial',
    inline: false,
  },
  {
    asset: 'guide-bbs-glue-contact-region',
    caption: 'bbs.guide.glueCaption',
    alt: 'bbs.guide.glueCaption',
    inline: true,
  },
]

/** 图片里可见内容（含投影）的包围盒；带投影的参考图四周有大片透明留白，放大时按它裁掉 */
interface ContentCrop {
  x: number
  y: number
  w: number
  h: number
  totalW: number
  totalH: number
  ar: number
}

const cropCache = new Map<string, ContentCrop | null>()

function cropKeyOf(src: string): string {
  return `${src.length}:${src.slice(0, 32)}:${src.slice(-32)}`
}

function contentCropOf(img: HTMLImageElement, src: string): ContentCrop | null {
  const key = cropKeyOf(src)
  const hit = cropCache.get(key)
  if (hit !== undefined) return hit
  const totalW = img.naturalWidth
  const totalH = img.naturalHeight
  if (totalW === 0 || totalH === 0 || !img.complete) return null
  try {
    const canvas = document.createElement('canvas')
    canvas.width = totalW
    canvas.height = totalH
    const ctx = canvas.getContext('2d', { willReadFrequently: true })
    if (ctx === null) return null
    ctx.drawImage(img, 0, 0)
    const data = ctx.getImageData(0, 0, totalW, totalH).data
    let minX = totalW
    let minY = totalH
    let maxX = -1
    let maxY = -1
    for (let y = 0; y < totalH; y++) {
      const base = y * totalW * 4
      for (let x = 0; x < totalW; x++) {
        if (data[base + x * 4 + 3] > 8) {
          if (x < minX) minX = x
          if (x > maxX) maxX = x
          if (y < minY) minY = y
          if (y > maxY) maxY = y
        }
      }
    }
    if (maxX < minX || maxY < minY) {
      cropCache.set(key, null)
      return null
    }
    const x = Math.max(0, minX - 2)
    const y = Math.max(0, minY - 2)
    const w = Math.min(totalW, maxX + 3) - x
    const h = Math.min(totalH, maxY + 3) - y
    const crop: ContentCrop = { x, y, w, h, totalW, totalH, ar: w / h }
    cropCache.set(key, crop)
    return crop
  } catch {
    cropCache.set(key, null)
    return null
  }
}

/** 放大层：点图 / 行内缩略图共用（portal 到 body，Esc 收起） */
function Zoomable({
  source,
  caption,
  className,
  children,
}: {
  source: GuideImageSource
  caption: string
  className: string
  children: ReactNode
}) {
  const tr = useT()
  const { display } = useGuideImage(source)
  const btnRef = useRef<HTMLButtonElement>(null)
  const [zoom, setZoom] = useState<{ from: DOMRect; crop: ContentCrop | null } | null>(null)

  if (display.src === null) return null
  const src = display.src
  const open = () => {
    const from = btnRef.current?.getBoundingClientRect()
    if (from === undefined) return
    const img = btnRef.current?.querySelector('img')
    const crop = img instanceof HTMLImageElement ? contentCropOf(img, src) : null
    setZoom({ from, crop })
  }
  const crop = zoom?.crop ?? null
  return (
    <>
      <button
        ref={btnRef}
        type="button"
        className={className}
        aria-label={tr('guide.zoomAria', { alt: caption })}
        onClick={open}
      >
        {children}
      </button>
      {zoom !== null &&
        createPortal(
          <ZoomLayer
            from={zoom.from}
            returnTo={() => btnRef.current?.getBoundingClientRect() ?? zoom.from}
            onGone={() => setZoom(null)}
          >
            {crop === null ? (
              <img className={s.zoomImg} src={src} alt={caption} draggable={false} />
            ) : (
              <div
                className={s.zoomCrop}
                style={
                  {
                    '--zoom-ar': String(crop.ar),
                    '--zoom-left': `${(-crop.x / crop.w) * 100}%`,
                    '--zoom-top': `${(-crop.y / crop.h) * 100}%`,
                    '--zoom-width': `${(crop.totalW / crop.w) * 100}%`,
                  } as CSSProperties
                }
              >
                <img className={s.zoomCropImg} src={src} alt={caption} draggable={false} />
              </div>
            )}
          </ZoomLayer>,
          document.body,
        )}
    </>
  )
}

/** 行内小缩略图（高约一行字），显示名字，点了放大 */
function InlinePic({ source, caption }: { source: GuideImageSource; caption: string }) {
  return (
    <span className={s.inlineWrap}>
      <Zoomable source={source} caption={caption} className={s.inlineBtn}>
        <InlineThumb source={source} caption={caption} />
      </Zoomable>
    </span>
  )
}

function InlineThumb({ source, caption }: { source: GuideImageSource; caption: string }) {
  const { display } = useGuideImage(source)
  if (display.src === null) return <span className={s.inlineLabel}>{caption}</span>
  return (
    <>
      <img className={s.inlineThumb} src={display.src} alt="" draggable={false} />
      <span className={s.inlineLabel}>{caption}</span>
    </>
  )
}

/** 普通参考图（右侧栏） */
function AsidePic({ source, caption }: { source: GuideImageSource; caption: string }) {
  return (
    <figure className={s.figure}>
      <Zoomable source={source} caption={caption} className={s.shotBtn}>
        <AsideImg source={source} caption={caption} />
      </Zoomable>
      <figcaption className={s.caption}>{caption}</figcaption>
    </figure>
  )
}

function AsideImg({ source, caption }: { source: GuideImageSource; caption: string }) {
  const { display } = useGuideImage(source)
  if (display.src === null) return <></>
  return <img className={s.shot} src={display.src} alt={caption} draggable={false} />
}

/** 段落：把冒号前的短语加粗（写法 A：粗体短语领起） */
function boldLead(line: string): ReactNode {
  const m = line.match(/^(.*?(?:）：|\):))\s*(.*)$/)
  if (m === null) return line
  return (
    <>
      <strong className={s.strong}>{m[1]}</strong>
      {m[2]}
    </>
  )
}

/** 一个样式小节的参数表 */
function ItemTable({ items }: { items: readonly TutorialItemView[] }) {
  const tr = useT()
  return (
    <table className={s.table}>
      <thead>
        <tr>
          <th scope="col">{tr('bbs.guide.colParam')}</th>
          <th scope="col">{tr('bbs.guide.colValue')}</th>
        </tr>
      </thead>
      <tbody>
        {items.map((it) => (
          <tr key={it.key}>
            <td>
              <span className={s.pName}>{it.label}</span>
              {it.hint !== undefined && <span className={s.pHint}>{it.hint}</span>}
            </td>
            <td>
              {it.kind === 'check' ? (
                <span className={s.checkBox} role="img" aria-label={tr('bbs.guide.checkedAria')} />
              ) : (
                <span>{it.value}</span>
              )}
              {it.kind === 'check' && it.hint !== undefined && <span className={s.pHint}>{it.hint}</span>}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}

export default function ProcessGuide() {
  const tr = useT()
  const locale = useLocale()
  const catalog = useCatalog()
  const [profileId, setProfileId] = useState<string | null>(null)

  const tutorial = tutorialById(catalog.tutorials, GUIDE_TUTORIAL_ID)
  const view = tutorial === null ? null : localizeTutorial(tutorial, locale)
  const index = useMemo(
    () => buildGuideIndex(catalog.assets, catalog.catalogFiles, catalog.assetLqip),
    [catalog.assets, catalog.catalogFiles, catalog.assetLqip],
  )

  const title = view?.title ?? tr('bbs.guide.title')
  const lead = view?.lead ?? tr('bbs.guide.lead')
  const routes = (view?.note ?? tr('bbs.guide.routesBody')).split(/\r?\n/).filter((l) => l.trim() !== '')
  const steps = view !== null && view.steps.length > 0 ? view.steps.map((x) => x.text) : FALLBACK_STEPS.map((k) => tr(k))

  const profiles = useMemo<TutorialProfileView[]>(() => {
    if (view !== null && (view.profiles?.length ?? 0) > 0) return [...view.profiles!]
    return fallbackProfiles(tr)
  }, [view, tr])
  const showPicker = view?.profilesVisible !== false
  const active = showPicker ? (profiles.find((p) => p.id === profileId) ?? profiles[0]) : profiles[0]

  const figures = useMemo(() => {
    if (view !== null && view.pages.length > 0) {
      const out: { source: GuideImageSource; caption: string; inline: boolean }[] = []
      for (const pv of view.pages) {
        const source = guideImageSourceOf(index, pv.page.asset)
        if (source !== null) out.push({ source, caption: pv.caption, inline: pv.inline })
      }
      return out
    }
    const out: { source: GuideImageSource; caption: string; inline: boolean }[] = []
    for (const page of FALLBACK_PAGES) {
      const source = guideImageSourceOf(index, page.asset)
      if (source !== null) out.push({ source, caption: tr(page.caption), inline: page.inline })
    }
    return out
  }, [view, index, tr])
  const inlineFigs = figures.filter((f) => f.inline)
  const asideFigs = figures.filter((f) => !f.inline)

  return (
    <div className={s.guide}>
      <div className={s.layout}>
        <main className={s.main}>
          <header className={s.head}>
            <h2 className={s.title}>{title}</h2>
            <p className={s.lead}>{lead}</p>
          </header>

          <section className={s.noteBlock}>
            {inlineFigs.map((f, i) => (
              <InlinePic key={`${i}-${f.caption}`} source={f.source} caption={f.caption} />
            ))}
            {routes.map((line, i) => (
              <p key={i} className={s.noteP}>
                {boldLead(line)}
              </p>
            ))}
          </section>

          {showPicker && (
            <div className={s.picker}>
              <span className={s.pickLabel}>{tr('bbs.guide.nozzle')}</span>
              <SelectField
                label={tr('bbs.guide.nozzle')}
                size="sm"
                value={active?.id ?? ''}
                options={profiles.map((p) => ({ value: p.id, label: p.label }))}
                onChange={(next) => setProfileId(next)}
              />
            </div>
          )}

          {active?.sections.map((sec) => (
            <section key={sec.id} className={s.section}>
              <h3 className={s.h3}>{sec.label}</h3>
              <ItemTable items={sec.items} />
            </section>
          ))}

          <section className={s.section}>
            <h3 className={s.h3}>{tr('bbs.guide.stepsTitle')}</h3>
            <ol className={s.steps}>
              {steps.map((text, i) => (
                <li key={`${i}-${text}`} className={s.step}>
                  {text}
                </li>
              ))}
            </ol>
          </section>
        </main>

        {asideFigs.length > 0 && (
          <aside className={s.aside}>
            {asideFigs.map((f, i) => (
              <AsidePic key={`${i}-${f.caption}`} source={f.source} caption={f.caption} />
            ))}
          </aside>
        )}
      </div>
    </div>
  )
}
