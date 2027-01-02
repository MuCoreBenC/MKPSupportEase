/*
 * 后处理提醒里的擦料塔参数编辑：把一组改动（样式本身和/或子参数）随当前本地预设保存，
 * 走 savePresetParams 的现成草稿链，并往该预设的修改历史账本追加一条已保存记录，
 * 这样以后在参数面板的修改历史里能看到这一笔。
 */
import { api } from '../../api'
import type { HistoryRecord, PresetHistory } from '../../api/contract'

export interface TowerParamEdit {
  key: string
  from: string
  to: string
  label: string
}

export interface SaveTowerParamsInput {
  presetPath: string
  edits: TowerParamEdit[]
  action: string
  tab: string
  section: string
}

export async function saveTowerParamsInPreset(input: SaveTowerParamsInput): Promise<void> {
  const path = input.presetPath.trim()
  if (!path.startsWith('presets-local/')) {
    throw new Error('not-local-preset')
  }
  const edits = input.edits.filter((e) => e.from !== e.to)
  if (edits.length === 0) return
  await api.savePresetParams(
    path,
    edits.map((e) => ({ paramKey: e.key, value: e.to })),
  )

  let history: PresetHistory = { batches: 0, prevSaved: {}, entries: [] }
  try {
    history = await api.getPresetHistory('local', path, null)
  } catch {
    /* 没有旧历史就从空本开始追加 */
  }
  const entries = history.entries ?? []
  let maxId = 0
  for (const e of entries) {
    if (e.id > maxId) maxId = e.id
  }
  const batch = (history.batches ?? 0) + 1
  const entry: HistoryRecord = {
    id: maxId + 1,
    no: maxId + 1,
    action: input.action,
    tsUnix: Math.floor(Date.now() / 1000),
    state: 'saved',
    batch,
    items: edits.map((e) => ({
      key: e.key,
      from: e.from,
      to: e.to,
      label: e.label,
      tab: input.tab,
      section: input.section,
      unit: null,
    })),
  }
  const prevSaved = { ...(history.prevSaved ?? {}) }
  for (const e of edits) {
    prevSaved[e.key] = e.from
  }
  const payload: PresetHistory = {
    batches: batch,
    prevSaved,
    entries: [...entries, entry],
  }
  await api.putPresetHistory('local', path, payload, null)
}
