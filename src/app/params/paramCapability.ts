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
