/**
 * 参数字段的客户端能力锁（2026-12-13）。
 *
 * 新增字段不等于不兼容：旧字段没删时旧客户端照常读，只是看不到新字段。
 * 定义侧用 `requiresClientVersion` 标出"哪个客户端起能查看/编辑"，这里把它翻成锁定提示。
 * 版本未知的现场一律不锁，避免误伤老数据。
 */

type ParsedVersion = {
  parts: [number, number, number]
  preview: number | null
}

function parseVersion(raw: string): ParsedVersion | null {
  const text = raw.trim()
  if (text === '') return null
  const [core, ...suffix] = text.split('-')
  const nums = core.split('.').map((part) => Number(part))
  if (nums.length !== 3 || nums.some((n) => !Number.isFinite(n))) return null
  const previewText = suffix.join('-').match(/preview\.?(\d+)/i)?.[1]
  return {
    parts: [nums[0], nums[1], nums[2]],
    preview: previewText === undefined ? null : Number(previewText),
  }
}

/** actual >= required；preview 按同基础版的先后比较，stable > preview。 */
export function clientVersionAtLeast(actual: string, required: string): boolean {
  const a = parseVersion(actual)
  const r = parseVersion(required)
  if (a === null || r === null) return false
  for (let i = 0; i < 3; i += 1) {
    if (a.parts[i] !== r.parts[i]) return a.parts[i] > r.parts[i]
  }
  if (a.preview === null && r.preview === null) return true
  if (a.preview === null) return true
  if (r.preview === null) return false
  return a.preview >= r.preview
}

/** 当前发布是否包含这一项；manifestPaths 为 undefined = 不知道，保持旧行为。 */
export function fieldInRelease(key: string, manifestPaths: string[] | null | undefined): boolean {
  if (manifestPaths === undefined || manifestPaths === null) return true
  const name = key.split('.').at(-1) ?? key
  return manifestPaths.some((path) => (path.split('.').at(-1) ?? path) === name)
}

/**
 * 一个字段的客户端能力事实。
 *
 * 三个问题一次答完：发布里有没有、当前客户端认不认、需不需要更新客户端。
 * 视图只消费这一份结果，不再各自用 manifest / clientKnownFields / version 拼条件。
 */
export interface ParamFieldCapability {
  inRelease: boolean
  knownByClient: boolean
  requiresClientVersion: string | undefined
  clientLocked: string | undefined
  legacyField: boolean
}

export function paramFieldCapabilityOf(input: {
  key: string
  requiresClientVersion?: string
  currentVersion: string
  manifestPaths: string[] | null | undefined
  clientKnownFields: string[] | null | undefined
}): ParamFieldCapability {
  const name = input.key.split('.').at(-1) ?? input.key
  const inRelease = fieldInRelease(input.key, input.manifestPaths)
  const knownByClient = input.clientKnownFields === undefined || input.clientKnownFields === null
    ? true
    : input.clientKnownFields.includes(name)
  const clientLocked = clientLockFor(input.requiresClientVersion, input.currentVersion)
  return {
    inRelease,
    knownByClient,
    requiresClientVersion: input.requiresClientVersion,
    clientLocked,
    /* 发布里有值、但当前客户端不再认识的测试字段 —— 与“发布里没有”不是一回事 */
    legacyField: input.key.startsWith('toolhead.compatProbe') && !knownByClient,
  }
}

/** 当前版本看不到这个字段时返回要求版本；否则 undefined。 */
export function clientLockFor(
  requiresClientVersion: string | undefined,
  currentVersion: string,
): string | undefined {
  if (!requiresClientVersion || !currentVersion) return undefined
  return clientVersionAtLeast(currentVersion, requiresClientVersion)
    ? undefined
    : requiresClientVersion
}

/**
 * 一行参数只能有一个「状态」。
 *
 * 这些判据会叠在同一字段上：p6 打开 v7 预设时，字段既要 p7 客户端（新字段），
 * 又不在 p6 的字段表里（旧版字段）——其实是同一件事的两种说法，不是两条状态。
 * 出口按「先处理刚才失败的动作，再解释字段为什么不能编辑」排序，徽章和详情都读它。
 */
export type ParamRowStatusKind =
  | 'writeFailed'
  | 'deprecated'
  | 'clientLocked'
  | 'legacyField'
  | 'valueMissing'

export interface ParamRowStatus {
  kind: ParamRowStatusKind
  version?: string
}

export function paramRowStatusOf(input: {
  writeFailed?: boolean
  deprecated?: boolean
  clientLocked?: string
  legacyField?: boolean
  valueMissing?: boolean
}): ParamRowStatus | null {
  if (input.writeFailed === true) return { kind: 'writeFailed' }
  if (input.deprecated === true) return { kind: 'deprecated' }
  if (input.clientLocked !== undefined && input.clientLocked !== '') {
    return { kind: 'clientLocked', version: input.clientLocked }
  }
  if (input.legacyField === true) return { kind: 'legacyField' }
  if (input.valueMissing === true) return { kind: 'valueMissing' }
  return null
}
