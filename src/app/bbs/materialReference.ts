/*
 * 耗材对照表的静态资料（开发核对用，不是交付预设）。
 *
 * 这里只放字典键与公开链接：所有用户读得到的文字都在 `src/i18n`，参数取值来自
 * Bambu Lab Wiki 与官方耗材手册，页面顶部注明仅供参考。链接点击走 `api.openUrl`。
 */

import type { StringKey } from '../../i18n'

/** 一条资料链接：文字走字典，URL 是公开资料地址 */
export interface MaterialLink {
  readonly label: StringKey
  readonly url: string
}

/** 一行耗材对照：所有可见文字都是字典键，渲染时再翻 */
export interface MaterialReferenceRow {
  readonly id: string
  readonly name: StringKey
  readonly trait: StringKey
  readonly nozzle: StringKey
  readonly bed: StringKey
  readonly speed: StringKey
  readonly dry: StringKey
  readonly enclosure: StringKey
  readonly ams: StringKey
  readonly links: readonly MaterialLink[]
}

const WIKI = 'https://wiki.bambulab.com'

const LINKS = {
  table: {
    label: 'bbs.material.link.table',
    url: `${WIKI}/zh/general/filament-guide-material-table`,
  },
  pla: { label: 'bbs.material.link.pla', url: `${WIKI}/zh/filament/pla` },
  petg: { label: 'bbs.material.link.petg', url: `${WIKI}/zh/filament/petg` },
  absAsaPc: {
    label: 'bbs.material.link.absAsaPc',
    url: `${WIKI}/zh/filament/abs_asa_pc`,
  },
  tpu: { label: 'bbs.material.link.tpu', url: `${WIKI}/i/880` },
  cf: { label: 'bbs.material.link.cf', url: `${WIKI}/zh/filament/petcf_ppacf` },
} as const satisfies Record<string, MaterialLink>

/** 表下方的通用资料链接，只收中文资料 */
export const MATERIAL_GENERAL_LINKS: readonly MaterialLink[] = [
  { label: 'bbs.material.link.beginner', url: `${WIKI}/zh/filament/beginner` },
]

/** 对照表的行：温度区间取官方资料常见档位，实际以耗材包装与切片器预设为准 */
export const MATERIAL_REFERENCE_ROWS: readonly MaterialReferenceRow[] = [
  {
    id: 'pla',
    name: 'bbs.material.pla.name',
    trait: 'bbs.material.pla.trait',
    nozzle: 'bbs.material.pla.nozzle',
    bed: 'bbs.material.pla.bed',
    speed: 'bbs.material.pla.speed',
    dry: 'bbs.material.pla.dry',
    enclosure: 'bbs.material.enclosure.no',
    ams: 'bbs.material.ams.ok',
    links: [LINKS.pla, LINKS.table],
  },
  {
    id: 'glow',
    name: 'bbs.material.glow.name',
    trait: 'bbs.material.glow.trait',
    nozzle: 'bbs.material.glow.nozzle',
    bed: 'bbs.material.glow.bed',
    speed: 'bbs.material.glow.speed',
    dry: 'bbs.material.glow.dry',
    enclosure: 'bbs.material.enclosure.no',
    ams: 'bbs.material.ams.warn',
    links: [LINKS.pla, LINKS.table],
  },
  {
    id: 'petg',
    name: 'bbs.material.petg.name',
    trait: 'bbs.material.petg.trait',
    nozzle: 'bbs.material.petg.nozzle',
    bed: 'bbs.material.petg.bed',
    speed: 'bbs.material.petg.speed',
    dry: 'bbs.material.petg.dry',
    enclosure: 'bbs.material.enclosure.no',
    ams: 'bbs.material.ams.ok',
    links: [LINKS.petg, LINKS.table],
  },
  {
    id: 'abs',
    name: 'bbs.material.abs.name',
    trait: 'bbs.material.abs.trait',
    nozzle: 'bbs.material.abs.nozzle',
    bed: 'bbs.material.abs.bed',
    speed: 'bbs.material.abs.speed',
    dry: 'bbs.material.abs.dry',
    enclosure: 'bbs.material.enclosure.yes',
    ams: 'bbs.material.ams.ok',
    links: [LINKS.absAsaPc, LINKS.table],
  },
  {
    id: 'asa',
    name: 'bbs.material.asa.name',
    trait: 'bbs.material.asa.trait',
    nozzle: 'bbs.material.asa.nozzle',
    bed: 'bbs.material.asa.bed',
    speed: 'bbs.material.asa.speed',
    dry: 'bbs.material.asa.dry',
    enclosure: 'bbs.material.enclosure.yes',
    ams: 'bbs.material.ams.ok',
    links: [LINKS.absAsaPc],
  },
  {
    id: 'tpu',
    name: 'bbs.material.tpu.name',
    trait: 'bbs.material.tpu.trait',
    nozzle: 'bbs.material.tpu.nozzle',
    bed: 'bbs.material.tpu.bed',
    speed: 'bbs.material.tpu.speed',
    dry: 'bbs.material.tpu.dry',
    enclosure: 'bbs.material.enclosure.no',
    ams: 'bbs.material.ams.tpuOnly',
    links: [LINKS.tpu, LINKS.table],
  },
  {
    id: 'pa-cf',
    name: 'bbs.material.paCF.name',
    trait: 'bbs.material.paCF.trait',
    nozzle: 'bbs.material.paCF.nozzle',
    bed: 'bbs.material.paCF.bed',
    speed: 'bbs.material.paCF.speed',
    dry: 'bbs.material.paCF.dry',
    enclosure: 'bbs.material.enclosure.recommend',
    ams: 'bbs.material.ams.warn',
    links: [LINKS.cf, LINKS.table],
  },
]
