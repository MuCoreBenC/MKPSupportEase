/**
 * 客户端适用范围格式化：后端给上下界，前端只转成读得懂的一句话。
 *
 * 边界按 SemVer 比，不做字符串排序；预览版按真实先后参与。
 * 无法安全简化时返回原始范围，不猜一个「差不多」的号。
 */
import type { Tr } from '../../i18n'

interface SemVer {
  major: number
  minor: number
  patch: number
  pre: { kind: string; seq: number } | null
}

function parse(version: string): SemVer | null {
  const raw = version.trim().replace(/^v/, '')
  if (!raw) return null
  const [core, suffix, ...rest] = raw.split('-')
  if (rest.length > 0) return null
  const parts = core.split('.')
  if (parts.length !== 3) return null
  const nums = parts.map((p) => (p.length > 0 && /^\d+$/.test(p) ? Number(p) : NaN))
  if (nums.some((n) => !Number.isFinite(n))) return null
  let pre: SemVer['pre'] = null
  if (suffix !== undefined) {
    if (!suffix) return null
    const match = suffix.match(/^([A-Za-z]+)\.?(\d*)$/)
    if (!match) return null
    const rank: Record<string, number> = {
      dev: 0, alpha: 1, beta: 2, preview: 3, pre: 3, rc: 4,
    }
    const kind = match[1].toLowerCase()
    if (!(kind in rank)) return null
    pre = { kind, seq: match[2] ? Number(match[2]) : 0 }
  }
  return { major: nums[0], minor: nums[1], patch: nums[2], pre }
}

function compare(a: SemVer, b: SemVer): number {
  const base = [a.major - b.major, a.minor - b.minor, a.patch - b.patch]
  for (const diff of base) if (diff !== 0) return diff > 0 ? 1 : -1
  if (a.pre === null && b.pre === null) return 0
  if (a.pre === null) return 1
  if (b.pre === null) return -1
  const rank: Record<string, number> = {
    dev: 0, alpha: 1, beta: 2, preview: 3, pre: 3, rc: 4,
  }
  const ra = rank[a.pre.kind] ?? 0
  const rb = rank[b.pre.kind] ?? 0
  if (ra !== rb) return ra > rb ? 1 : -1
  return a.pre.seq === b.pre.seq ? 0 : a.pre.seq > b.pre.seq ? 1 : -1
}

function semanticParts(raw: string): number[] | null {
  const core = raw.trim().replace(/^v/, '').split('-')[0]
  const parts = core.split('.')
  if (parts.length < 3 || parts.length > 4) return null
  const nums = parts.map((p) => (/^\d+$/.test(p) ? Number(p) : NaN))
  if (nums.some((n) => !Number.isFinite(n))) return null
  return nums
}

/** 旧切片器日期版本：`YYYYMMDD` 或 `YYYYMMDD.N` */
function legacyDateParts(raw: string): { date: string; rev: number } | null {
  const [date, revRaw] = raw.trim().split('.')
  if (date === undefined || !/^\d{8}$/.test(date)) return null
  const month = Number(date.slice(4, 6))
  const day = Number(date.slice(6, 8))
  if (month < 1 || month > 12 || day < 1 || day > 31) return null
  if (revRaw === undefined) return { date, rev: 1 }
  if (!/^\d+$/.test(revRaw)) return null
  return { date, rev: Number(revRaw) }
}

/**
 * 发布版本先后（0.0.20.6 < 0.0.20.8，0.0.20.x > 0.0.6.x）。
 *
 * 预设资产用四段语义数字，客户端版本用三段 + `-preview.N`；旧切片器日期版本
 * （`20261218[.N]`）保留原身份但排在语义系列之后，不混进新语义序列。
 * 认不出来返回 0，绝不猜一个方向。
 */
export function compareReleaseVersions(a: string, b: string): number {
  const semL = semanticParts(a)
  const semR = semanticParts(b)
  if (semL !== null && semR !== null) {
    for (let i = 0; i < Math.max(semL.length, semR.length); i++) {
      const diff = (semL[i] ?? 0) - (semR[i] ?? 0)
      if (diff !== 0) return diff > 0 ? 1 : -1
    }
    return 0
  }
  if (semL !== null && semR === null) return legacyDateParts(b) === null ? 0 : 1
  if (semL === null && semR !== null) return legacyDateParts(a) === null ? 0 : -1
  const dateL = legacyDateParts(a)
  const dateR = legacyDateParts(b)
  if (dateL !== null && dateR !== null) {
    if (dateL.date !== dateR.date) return dateL.date > dateR.date ? 1 : -1
    return dateL.rev === dateR.rev ? 0 : dateL.rev > dateR.rev ? 1 : -1
  }
  const numsL = a.trim().replace(/^v/, '').split('.').map((p) => (/^\d+$/.test(p) ? Number(p) : NaN))
  const numsR = b.trim().replace(/^v/, '').split('.').map((p) => (/^\d+$/.test(p) ? Number(p) : NaN))
  if (numsL.some((n) => !Number.isFinite(n)) || numsR.some((n) => !Number.isFinite(n))) return 0
  for (let i = 0; i < Math.max(numsL.length, numsR.length); i++) {
    const diff = (numsL[i] ?? 0) - (numsR[i] ?? 0)
    if (diff !== 0) return diff > 0 ? 1 : -1
  }
  return 0
}

/** 上界减一（仅用于 `[min, max)` 展示成闭区间）；预览版不这样简化。 */
function previousStable(max: string): string | null {
  const v = parse(max)
  if (!v || v.pre !== null) return null
  if (v.patch > 0) return `${v.major}.${v.minor}.${v.patch - 1}`
  if (v.minor > 0) return `${v.major}.${v.minor - 1}.0`
  if (v.major > 0) return `${v.major - 1}.0.0`
  return null
}

export interface VersionRange {
  min: string | null
  maxExclusive: string | null
}

/** 从当前结构签名对应的规则取适用范围文本；缺签名/规则就如实没有。 */
export function clientRangeTextOf(
  tr: Tr,
  catalog: {
    structureSignature?: string
    compatibilityRules?: Array<{
      signature: string
      minClient: string
      maxClientExclusive?: string | null
    }>
  },
): string | null {
  const signature = catalog.structureSignature
  if (signature === undefined || signature === '') return null
  const rule = (catalog.compatibilityRules ?? []).find((r) => r.signature === signature)
  return rule === undefined
    ? null
    : formatVersionRange(tr, {
        min: rule.minClient,
        maxExclusive: rule.maxClientExclusive ?? null,
      })
}

/** 测试版 / dev 客户端展示的适用范围文本；规则没登记 preview 范围时如实没有。 */
export function clientPreviewRangeTextOf(
  tr: Tr,
  catalog: {
    structureSignature?: string
    compatibilityRules?: Array<{
      signature: string
      previewMinClient?: string | null
      previewMaxClientExclusive?: string | null
    }>
  },
): string | null {
  const signature = catalog.structureSignature
  if (signature === undefined || signature === '') return null
  const rule = (catalog.compatibilityRules ?? []).find((r) => r.signature === signature)
  const min = rule?.previewMinClient ?? null
  const max = rule?.previewMaxClientExclusive ?? null
  if (min === null || min === '') return null
  return formatVersionRange(tr, { min, maxExclusive: max === '' ? null : max })
}

/**
 * `>=min <max` → `min ～ max-1`；只有下限 → `≥ min`；
 * 不含下界 / 预览边界 / 无法解析 → 返回原始范围字符串。
 */
export function formatVersionRange(tr: Tr, range: VersionRange): string {
  const { min, maxExclusive } = range
  if (!min) return maxExclusive ? `< ${maxExclusive}` : tr('presets.version.unbounded')
  const minV = parse(min)
  if (!minV) {
    return maxExclusive ? `${min} ≤ v < ${maxExclusive}` : tr('presets.version.minOnly', { v: min })
  }
  if (!maxExclusive) return `≥ ${min}`
  const maxV = parse(maxExclusive)
  if (!maxV) return `${min} ≤ v < ${maxExclusive}`
  if (compare(minV, maxV) >= 0) return `${min} ≤ v < ${maxExclusive}`
  const upper = previousStable(maxExclusive)
  /* 预览版上界保留完整 SemVer，不硬减成更旧正式版 */
  if (upper === null) return `${min} ～ ${maxExclusive}`
  const upperV = parse(upper)
  if (!upperV || compare(minV, upperV) === 0) return min
  if (compare(minV, upperV) > 0) return `${min} ≤ v < ${maxExclusive}`
  return `${min} ～ ${upper}`
}
