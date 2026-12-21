/*
 * 「这一版改了什么」的分组口径：去选择弹窗与更新记录详情共用这一份。
 *
 * 分组顺序固定：没冲突 → 有冲突 → 这台机器专属的（不替用户勾）；
 * 机器专属项来自 NEVER_PRESET_KEYS，冲突标记由后端算好放在 `conflict` 上。
 */

import type { StringKey } from '../../i18n'

/** 不替用户默认勾选的项：Z 轴偏移 + 涂胶速度限制（机器自己的数）。 */
export const NEVER_PRESET_KEYS: readonly string[] = [
  'toolhead.offset.x',
  'toolhead.offset.y',
  'toolhead.offset.z',
  'toolhead.speed_limit',
]

/** 这一组的小标题（单独分组排末尾） */
export const NEVER_GROUP_LABEL: StringKey = 'params.sync.neverGroup'
/** 「没冲突」那一组的小标题 */
export const CLEAN_GROUP_LABEL: StringKey = 'params.sync.cleanGroup'
/** 「有冲突」那一组的小标题 */
export const CONFLICT_GROUP_LABEL: StringKey = 'params.sync.conflictGroup'

export type ParamChangeGroupKey = 'clean' | 'conflict' | 'machine'

export interface ParamChangeGroup<T> {
  key: ParamChangeGroupKey
  label: StringKey
  items: T[]
}

/** 这一项是不是"不替用户勾"的那一类 */
export function neverPreset(key: string): boolean {
  return NEVER_PRESET_KEYS.includes(key)
}

/** 一批待处理项分三组（顺序就是界面顺序）。 */
export function groupOf<T extends { key: string; conflict: boolean }>(
  pending: T[],
): ParamChangeGroup<T>[] {
  const machine = pending.filter((e) => neverPreset(e.key))
  const rest = pending.filter((e) => !neverPreset(e.key))
  const clean = rest.filter((e) => !e.conflict)
  const conflict = rest.filter((e) => e.conflict)
  const groups: ParamChangeGroup<T>[] = []
  if (clean.length > 0) groups.push({ key: 'clean', label: CLEAN_GROUP_LABEL, items: clean })
  if (conflict.length > 0) {
    groups.push({ key: 'conflict', label: CONFLICT_GROUP_LABEL, items: conflict })
  }
  if (machine.length > 0) groups.push({ key: 'machine', label: NEVER_GROUP_LABEL, items: machine })
  return groups
}
