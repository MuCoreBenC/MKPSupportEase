/**
 * 一次内存草稿改动 → 后端草稿 patch 的写入计划。
 *
 * 云端更新新增字段（`addedFields`）当前文件里还没有这个键，草稿里只能按白名单插入 / 撤回：
 *   · 有具体值 ⇒ 走普通编辑，但带上插入白名单；
 *   · 回退成「没有草稿值」（`undefined`）且文件里本来没有这个键 ⇒ 撤回刚插入的那一行，
 *     不能把 `savedValueOf` 的兜底值（机型配方值）当成用户改过的值写进草稿、盖住云端新值。
 *
 * 其余键保持原语义：`undefined` = 退回保存值，用 `savedValueOf` 回写草稿。
 */

export interface DraftEdit {
  paramKey: string
  value: string
}

export interface DraftWritePlan {
  edits: DraftEdit[]
  allowInsertKeys: string[]
  removeKeys: string[]
}

export function planDraftWrites(input: {
  patch: Record<string, string | undefined>
  addedFields: ReadonlySet<string>
  fileKeys: ReadonlySet<string> | null
  savedValueOf: (key: string) => string
}): DraftWritePlan {
  const { patch, addedFields, fileKeys, savedValueOf } = input
  const edits: DraftEdit[] = []
  const allowInsertKeys: string[] = []
  const removeKeys: string[] = []
  for (const [paramKey, value] of Object.entries(patch)) {
    const cloudAddedMissing =
      addedFields.has(paramKey) && fileKeys !== null && !fileKeys.has(paramKey)
    if (value === undefined) {
      if (cloudAddedMissing) {
        /* 撤回也要带同一份白名单：后端只放行云端新增字段的删除 */
        allowInsertKeys.push(paramKey)
        removeKeys.push(paramKey)
      } else {
        edits.push({ paramKey, value: savedValueOf(paramKey) })
      }
    } else {
      edits.push({ paramKey, value })
      if (cloudAddedMissing) allowInsertKeys.push(paramKey)
    }
  }
  return { edits, allowInsertKeys, removeKeys }
}
