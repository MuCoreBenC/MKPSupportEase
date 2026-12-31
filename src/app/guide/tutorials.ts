/*
 * **图片教程的客户端读取层**（数据在 `presets/tutorials.toml` → catalog `tutorials`）。
 *
 * 文案四语言分别存在 catalog 里：中文打底，`En` / `Ja` / `Tw` 选当前语言、留空回落中文。
 * 这里只做两件事：
 *   ① 按 id 找到教程，把选中的语言摊成 `TutorialViewDef`（TutorialModal 直接渲染）；
 *   ② 把有序页面映射成 `GuideFigureSpec`（一页一张，图仍走资产 id → guideAsset）。
 */

import type {
  CatalogAsset,
  CatalogTutorial,
  CatalogTutorialPage,
  RuntimeCatalogFile,
} from '../../api/contract'
import type { Locale } from '../../i18n'
import { PLATFORM } from '../../hooks/usePlatform'
import { buildGuideIndex, guideImageSourceOf } from '../assets/guideAsset'
import type { GuideFigureSpec } from './GuideImage'

/** 一页：图 + 当前语言的说明 */
export interface TutorialPageView {
  page: CatalogTutorialPage
  /** 序号（1 起，与教程页脚「第 n 页，共 m 页」同一条） */
  no: number
  caption: string
  /** 行内小缩略图（不进右侧图栏） */
  inline: boolean
}

/** 「要改的项」一行（当前语言） */
export interface TutorialItemView {
  key: string
  kind: 'text' | 'check'
  label: string
  value: string
  hint?: string
}

/** 一个样式小节（混合树 / 普通支撑），当前语言 */
export interface TutorialSectionView {
  id: string
  label: string
  items: readonly TutorialItemView[]
}

/** 一个方案（下拉选项，如 0.2 喷嘴 / 0.4 喷嘴），当前语言 */
export interface TutorialProfileView {
  id: string
  label: string
  sections: readonly TutorialSectionView[]
}

/** 摊成当前语言之后的教程（TutorialModal 用标题/步骤/页；工艺页另用 profiles） */
export interface TutorialViewDef {
  title: string
  lead: string
  steps: readonly { text: string; note?: string }[]
  note?: string
  profiles?: readonly TutorialProfileView[]
  /** 工艺页顶部「喷嘴方案」下拉这一行是否显示（缺省显示） */
  profilesVisible: boolean
  pages: readonly TutorialPageView[]
}

type Trio = { en?: string; ja?: string; tw?: string }

function pickLang(locale: Locale, base: string, t: Trio): string {
  const cand =
    locale === 'en' ? t.en : locale === 'ja' ? t.ja : locale === 'zh-TW' ? t.tw : base
  return cand !== undefined && cand.trim() !== '' ? cand : base
}

/** 按 id 找教程（大小写不敏感）；找不到给 null，调用方自己决定怎么降级 */
export function tutorialById(
  tutorials: readonly CatalogTutorial[],
  id: string,
): CatalogTutorial | null {
  const want = id.toLowerCase()
  return tutorials.find((t) => t.id.toLowerCase() === want) ?? null
}

/** 一页的说明（已按当前语言挑好） */
export function tutorialPageCaption(page: CatalogTutorialPage, locale: Locale): string {
  return pickLang(locale, page.caption, {
    en: page.captionEn,
    ja: page.captionJa,
    tw: page.captionTw,
  })
}

/** 摊开一条教程（当前语言；缺译回落中文） */
export function localizeTutorial(t: CatalogTutorial, locale: Locale): TutorialViewDef {
  const steps = t.steps.map((s) => {
    const note = s.note === undefined
      ? undefined
      : pickLang(locale, s.note, { en: s.noteEn, ja: s.noteJa, tw: s.noteTw })
    return {
      text: pickLang(locale, s.text, { en: s.textEn, ja: s.textJa, tw: s.textTw }),
      ...(note !== undefined && note.trim() !== '' ? { note } : {}),
    }
  })
  const baseNote = t.note
  const note = baseNote === undefined
    ? undefined
    : pickLang(locale, baseNote, { en: t.noteEn, ja: t.noteJa, tw: t.noteTw })
  const profiles: TutorialProfileView[] = (t.profiles ?? []).map((pr) => ({
    id: pr.id,
    label: pickLang(locale, pr.label, { en: pr.labelEn, ja: pr.labelJa, tw: pr.labelTw }),
    sections: (pr.sections ?? []).map((sc) => ({
      id: sc.id,
      label: pickLang(locale, sc.label, { en: sc.labelEn, ja: sc.labelJa, tw: sc.labelTw }),
      items: (sc.items ?? [])
        .filter((it) => it.visible !== false)
        .map((it) => {
          const hint = it.hint === undefined
            ? undefined
            : pickLang(locale, it.hint, { en: it.hintEn, ja: it.hintJa, tw: it.hintTw })
          return {
            key: it.key,
            kind: it.kind === 'check' ? 'check' : 'text',
            label: pickLang(locale, it.label, { en: it.labelEn, ja: it.labelJa, tw: it.labelTw }),
            value: pickLang(locale, it.value ?? '', { en: it.valueEn, ja: it.valueJa, tw: it.valueTw }),
            ...(hint !== undefined && hint.trim() !== '' ? { hint } : {}),
          }
        }),
    })),
  }))
  return {
    title: pickLang(locale, t.title, { en: t.titleEn, ja: t.titleJa, tw: t.titleTw }),
    lead: pickLang(locale, t.lead, { en: t.leadEn, ja: t.leadJa, tw: t.leadTw }),
    steps,
    ...(note !== undefined && note.trim() !== '' ? { note } : {}),
    profiles,
    profilesVisible: t.profilesVisible !== false,
    pages: t.pages.map((page, i) => ({
      page,
      no: i + 1,
      caption: tutorialPageCaption(page, locale),
      inline: page.inline === true,
    })),
  }
}

/** 平台口径：缺省 = 所有平台；`macos` / `windows` 只在那一个平台露图 */
function platformAllows(platform: string | undefined): boolean {
  if (platform === 'macos') return PLATFORM === 'macos'
  if (platform === 'windows') return PLATFORM === 'windows'
  return true
}

/** 一页的图（资产 id → guideAsset 索引）；取不到的页跳过，整条都没有就返回空数组 */
const NO_FIGURES: readonly GuideFigureSpec[] = []

export function tutorialFigures(
  tutorial: CatalogTutorial,
  view: TutorialViewDef,
  assets: CatalogAsset[],
  files: RuntimeCatalogFile[],
  lqip: Record<string, string>,
): readonly GuideFigureSpec[] {
  if (view.pages.length === 0) return NO_FIGURES
  const index = buildGuideIndex(assets, files, lqip)
  const out: GuideFigureSpec[] = []
  for (const { page, caption } of view.pages) {
    /* 页级 platform 优先，缺省跟教程级（教程级缺省 = 所有平台） */
    if (!platformAllows(page.platform ?? tutorial.platform)) continue
    const image = guideImageSourceOf(index, page.asset)
    if (image === null) continue
    out.push({
      light: image,
      dark: image,
      alt: caption,
      marks: [],
      /* 台账那条 `path` 是成品图：框已经在像素里，不叠画 */
      rendered: true,
    })
  }
  return out
}
