/*
 * 首页联动：把「正在使用的那一条」（AppState 的 activePreset 格，唯一底账）
 * 翻成首页三级选择。
 *
 * 作者定的关系：**应用哪一份预设，首页就变成哪一台** —— 预设页「应用」之后，
 * 品牌 / 机型 / 打印件版本三级要跟过来；刷新后仍在（AppState 落盘，不是内存）。
 *
 * # 映射表没了，这就是一次「查得到就填」
 *
 * 首页原来还吃手编表（`a1mini` / `std`），底账里是契约 id（`A1_MINI` / `STANDARD`），
 * 于是写了一张映射表。现在两边是同一套 id：目录里查得到就用目录的显示名；
 * 用户自己改过归属（目录里没有这一台 / 这一版）就用写下来的 id 与名字，不退回旧值。
 *
 * # A3 的第一轮补丁在这里退役（2026-10-06）
 *
 * 第一轮加过 `useActivePresetOnTab`（回页签时对一次底账）—— 那是"每页一份快照 +
 * 回页签对账"的同步机制。读取/订阅收进唯一客户端（`../state/appState.ts`，
 * `docs/APP-STATE.md`）之后它就没用了：页面订阅 `useActivePreset()`，底账一变
 * （应用 / 撤销 / 改名 / 删除）所有页面同帧换账。这里只剩两个**纯翻译**：
 * 底账 → 三级选择（[`selectionFromActive`]）、底账 → 是否命中当前 combo
 * （[`activeForSelection`]）。
 */

import { useEffect, useRef, useState } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import type { ActivePreset, Machine } from '../../api/contract'
import type { Option, Selection } from './MachinePicker'

/** 没有选择 / 没有使用中的预设：三级全空 */
export const EMPTY_SELECTION: Selection = { brand: null, model: null, variant: null }

function sameSelection(a: Selection, b: Selection): boolean {
  return a.brand === b.brand && a.model === b.model && a.variant === b.variant
}

/**
 * 当前生效预设的**显示身份**：三个状态，一处派生。
 *
 * - `none`    没在用任何一份；
 * - `catalog` 机型与版本都能在目录里查到（显示目录里的名字）；
 * - `custom`  用户改过归属，目录里查不到 —— id 与名字都照文件头写下来的显示。
 *
 * 底账里的 `machineId / versionId` 由后端从文件头派生（见 `active_dto`），
 * 所以这里只做「查目录拿显示名」和「查不到就照原值」两件事，不再把旧 combo 顶回来。
 */
export interface ActiveIdentity {
  phase: 'none' | 'catalog' | 'custom'
  brandId: string | null
  machineId: string | null
  versionId: string | null
  machineName: string | null
  versionName: string | null
  fileName: string | null
  path: string | null
}

export function activeIdentityOf(
  machines: Machine[],
  entry: ActivePreset | null,
): ActiveIdentity {
  const empty: ActiveIdentity = {
    phase: 'none',
    brandId: null,
    machineId: null,
    versionId: null,
    machineName: null,
    versionName: null,
    fileName: null,
    path: null,
  }
  if (entry === null || entry.machineId === '' || entry.versionId === '') return empty

  const machine = machines.find((m) => m.id === entry.machineId)
  const version = machine?.versions.find((v) => v.id === entry.versionId)
  return {
    phase: machine !== undefined && version !== undefined ? 'catalog' : 'custom',
    brandId: machine?.brand ?? entry.machineId,
    machineId: entry.machineId,
    versionId: entry.versionId,
    machineName: machine?.display ?? entry.machineId,
    versionName: version?.name ?? entry.versionId,
    fileName: entry.fileName,
    path: entry.path ?? null,
  }
}

/** 把底账翻成首页的三级选择。自定义机型 / 版本也照样反填，不因为目录里没有就退回旧值。 */
export function selectionFromActive(
  machines: Machine[],
  entry: ActivePreset | null,
): Selection | null {
  const id = activeIdentityOf(machines, entry)
  if (id.phase === 'none') return null
  return { brand: id.brandId, model: id.machineId, variant: id.versionId }
}

/** 选择器里补上当前这一项：目录查不到的自定义值也要看得见、重新点得中 */
export function withCurrentOption(
  options: Option[],
  id: string | null,
  label: string | null,
): Option[] {
  if (id === null || label === null || options.some((o) => o.id === id)) return options
  return [...options, { id, label }]
}

/**
 * 底账是否正指着这台机型的这个版本。是 → 显示层用底账的 fileName（与预设页同源）；
 * 不是 → 维持"选中 combo 的目录文件"。
 */
export function activeForSelection(
  entry: ActivePreset | null,
  model: string | null,
  variant: string | null,
): ActivePreset | null {
  if (entry === null || model === null || variant === null) return null
  return entry.machineId === model && entry.versionId === variant ? entry : null
}

/**
 * **校准的基准**：底账正指着这一版，而且那一份是**本机文件**（`origin === 'local'`）。
 *
 * 为什么比 [`activeForSelection`] 更严（2026-10-30，作者截图：没下载也没使用，第三步
 * 已经有 X -0.70 / Y 26.30 / Z 4.00，右上角还写着抽屉里根本没有的 `A1-standard.toml`）：
 *
 * - 校准读写的对象是 `presets-local/` 里那份**工作副本**。没有本机副本时
 *   `usePreset` 只能回落到注册表的**云端默认值** —— 那是出厂值，不是"你的"校准值，
 *   把它摆在读数位上就等于替用户编了一个基准。
 * - 云端原件（`origin === 'preset'`）即便当时在盘上有字节，`getLocalCopyFor` 也读不到它，
 *   照样只会给出上面那套默认值；名字又来自目录，抽屉（只列本机文件）里自然查不到。
 *
 * 于是"名字"与"数值"共用这一个判据：没有基准时卡片只摆「选择预设」，一个数都不露。
 */
export function localActiveForSelection(
  entry: ActivePreset | null,
  model: string | null,
  variant: string | null,
): ActivePreset | null {
  const hit = activeForSelection(entry, model, variant)
  return hit !== null && hit.origin === 'local' ? hit : null
}

/** 底账 → 页面三级选择：没有使用中的预设就是空选择（删了就没有使用了）。 */
export function selectionForActive(machines: Machine[], entry: ActivePreset | null): Selection {
  return selectionFromActive(machines, entry) ?? EMPTY_SELECTION
}

export interface ActiveSelectionSync {
  selection: Selection
  setSelection: Dispatch<SetStateAction<Selection>>
  /** 同步闸门满足过一次（首屏骨架据此放行；此前不把"还没读到"当"没有使用"） */
  synced: boolean
}

/**
 * 首页 / 校准页共用：把「使用中」底账同步成页面三级选择。
 *
 * - 底账有值 → 反填机型 / 版本；
 * - 底账从有到无（删除 / 撤销使用中那份）→ 清空残留选择，页面回到"没有使用"；
 * - 用户自己浏览出来、底账本来就没有值的选择不动（浏览不等于使用）。
 */
export function useActiveSelection(
  machines: Machine[],
  entry: ActivePreset | null,
  gate: boolean,
): ActiveSelectionSync {
  const [selection, setSelection] = useState<Selection>(EMPTY_SELECTION)
  const [synced, setSynced] = useState(false)
  const hadActive = useRef(false)
  useEffect(() => {
    if (!gate) return
    if (entry === null) {
      if (hadActive.current) {
        setSelection((prev) => (sameSelection(prev, EMPTY_SELECTION) ? prev : EMPTY_SELECTION))
      }
      hadActive.current = false
      setSynced(true)
      return
    }
    hadActive.current = true
    const next = selectionForActive(machines, entry)
    setSelection((prev) => (sameSelection(prev, next) ? prev : next))
    setSynced(true)
  }, [gate, machines, entry])
  return { selection, setSelection, synced }
}
