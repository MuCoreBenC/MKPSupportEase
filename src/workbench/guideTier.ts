/*
 * 引导图成员分的「档」（2026-12-06 作者：「你要按照深色，浅色，序号分，
 * 这样就不会把深色浅色拍成 1234 这种」）。
 *
 * 档是**内容属性**，就写在各组员的 `role` 上 —— 客户端挑图用的也是它，
 * 不另开一套口径（`open-with` 那组就是这么用的：`light` / `dark`）。
 *
 * 允许带平台后缀（`light-mac` / `dark-win`）：「一张图可能有深色浅色，win，mac」——
 * 档只看 role 里的主题词，平台那截不参与分档，于是四张会排成两排：
 * 深色一排 1、2，浅色一排 1、2，而不是 1、2、3、4。
 *
 * 分成几档、谁在前、角标写什么字，**只有这一处**判。
 */

/** 三档：深色 → 浅色 → 其他（分不出深浅的排最后） */
export type Tier = 'dark' | 'light' | 'other'

export const TIERS: readonly Tier[] = ['dark', 'light', 'other']

export const tierOf = (role: string): Tier => {
  const r = role.trim().toLowerCase()
  if (r.includes('dark') || r.includes('深')) return 'dark'
  if (r.includes('light') || r.includes('浅')) return 'light'
  return 'other'
}

/** 排序用：深色 0 / 浅色 1 / 其他 2 */
export const tierRank = (role: string): number => TIERS.indexOf(tierOf(role))

/**
 * 块头上那个词：**用原始的英文（`dark` / `light` / `mac` / `win`）**。
 *
 * 作者 2026-12-07：「还是用原本的英文显示属性吧，避免误会」—— 台账里存的是 `light-mac`，
 * 界面再译成「浅色」「macOS」，两边一对不上就以为改错了。`其他` / `通用` 是"没写"，
 * 没有原始 token 可显示，仍旧用中文。
 */
export const tierLabel = (tier: Tier): string =>
  tier === 'dark' ? 'dark' : tier === 'light' ? 'light' : '其他'

/** 卡片角上那个字：深 / 浅；其他档不写字（只剩数字） */
export const tierTag = (role: string): string => {
  const t = tierOf(role)
  return t === 'dark' ? '深' : t === 'light' ? '浅' : ''
}

/*
 * **平台**：同一组里可能 mac / win 各一套（作者 2026-12-06：「一组里面再分 mac，win，深浅，排序」）。
 *
 * 平台也只写在 `role` 上（`light-mac` / `dark-win`），与深浅同一格 —— 不另开字段：
 * 台账 `Asset` 带 `deny_unknown_fields`，加字段老客户端读不了新目录。
 */
export type Platform = 'mac' | 'win' | 'other'

/** 平台的面：macOS → Windows → 通用（没写平台的） */
export const PLATFORMS: readonly Platform[] = ['mac', 'win', 'other']

export const platformOf = (role: string): Platform => {
  const r = role.trim().toLowerCase()
  if (r.includes('mac') || r.includes('darwin') || r.includes('osx')) return 'mac'
  if (r.includes('win')) return 'win'
  return 'other'
}

export const platformRank = (role: string): number => PLATFORMS.indexOf(platformOf(role))

/** 平台块头上那个词 */
export const platformLabel = (p: Platform): string =>
  p === 'mac' ? 'mac' : p === 'win' ? 'win' : '通用'
