/*
 * 预设页统一派生事务。
 *
 * 这里只把已经取回的**事实**变成视图要用的结论：状态、动作、能不能点、为什么不能点。
 * 一条业务结论只在这里产生一次；列表徽章、详情、操作列、右键菜单、handler 都读它，
 * 不再各自从 basedOn / presetState / localState / provenance 拼条件。
 *
 * 边界：
 *   · 版本/兼容/可下载事实来自后端统一解析与底账，这里不重新比较版本；
 *   · busy、展开、选中、草稿等瞬时 UI 状态不在这里，它们只读这里的结果。
 */

import type { Tr } from '../../i18n'
import type { AssetResolution, PresetAssetRelease } from '../../api/contract'
import type {
  PresetCloudRow,
  PresetLocalRow,
  PresetTableRow,
} from './presetTree'
import {
  LOCAL_NOT_PRESET_WHY,
  PRESET_UNTRUSTED_NOTE,
  UPDATE_STATE_TEXT,
  isDetachedCopy,
  localUnreadableWhy,
  slicerCloudActionOf,
  updateStateOf,
  updateStatusOf,
  deriveUpdateModelOf,
  type CloudRowState,
  type PresetUpdateState,
  type UpdateModel,
} from './presetTree'

export type PresetAction = 'download' | 'update' | 'none'

/** 不依赖翻译的动作事实：数据层统计与视图共用。 */
export interface PresetActionFacts {
  status: CloudRowState
  action: PresetAction
  updateState?: PresetUpdateState
  /** 三层更新模型：状态是真相，操作是派生，按钮只是呈现 */
  updateModel: UpdateModel
  needsUpdate: boolean
  gotIt: boolean
  cloudIsOlder: boolean
  detached: boolean
  untrusted: boolean
  /** Paused 旧版可发现的新版本提示（不改变暂停语义，不给自动更新） */
  pausedNewVersion: boolean
}

/** 动作事实出口：两表、菜单、统计、handler 都从这里取。 */
export function derivePresetActionOf(
  row: PresetTableRow,
  copiesFollow: boolean,
  clientVersion = '',
): PresetActionFacts {
  if (row.kind === 'mkp_preset') {
    const mkp = row.scope === 'cloud' && row.localState !== undefined
    const detached = isDetachedCopy(row, copiesFollow)
    const paused = row.updateBinding === 'paused'
    const input = {
      derivedState: row.derivedState,
      basedOn: row.basedOn,
      basedOnFacts: row.basedOnFacts,
      currentReleaseVersion: row.currentReleaseVersion,
      detached,
      paused,
      ownAttribution: row.ownAttribution,
      fallbackBlockedBy: row.fallbackBlockedBy,
      updateDecision: row.updateDecision,
      downloadableVersion: row.downloadableVersion,
      localState: mkp ? row.localState : row.origin === 'local' ? 'has' : undefined,
      localSituation: row.localSituation,
      latestVersion: row.latestVersion,
      lastCompatibleVersion: row.lastCompatibleVersion,
      latestCompat: row.latestCompat,
      blockedMinClient: row.blockedMinClient,
      blockedMaxClientExclusive: row.blockedMaxClientExclusive,
      blockedTargets: row.blockedTargets,
    }
    const status = updateStatusOf(input)
    const updateModel = deriveUpdateModelOf(input, clientVersion)
    const decisionsFromBackend = row.derivedState !== undefined
    const replaceLegacy =
      row.scope === 'local' &&
      (decisionsFromBackend
        ? row.derivedState?.primaryAction === 'rebuild'
        : row.updateDecision === 'replaceLegacy') &&
      !detached &&
      updateModel.state.kind !== 'blocked'
    const cannotLocateDecision =
      row.scope === 'local' &&
      (decisionsFromBackend
        ? row.derivedState?.status === 'cannotLocate'
        : row.updateDecision === 'cannotLocate') &&
      !detached &&
      updateModel.state.kind !== 'blocked'
    const pausedNewVersion =
      row.scope === 'local' &&
      (row.derivedState?.status === 'paused' || row.updateBinding === 'paused') &&
      !row.ownAttribution &&
      (row.derivedState?.status === 'outdated' ||
        row.derivedState?.status === 'unchanged' ||
        row.basedOn === 'outdated' ||
        row.basedOn === 'unchanged')
    return {
      status,
      action: status.action,
      updateModel,
      needsUpdate:
        updateModel.action.kind === 'update' || replaceLegacy || cannotLocateDecision,
      gotIt:
        row.scope === 'cloud' &&
        (row.localState !== undefined ? row.localState === 'has' : row.downloaded),
      cloudIsOlder: row.scope === 'cloud' && row.basedOn === 'newer',
      detached,
      untrusted: false,
      pausedNewVersion,
    }
  }
  const updateState = row.presetState === undefined ? undefined : updateStateOf(row.presetState)
  const sliced = slicerCloudActionOf(row)
  const status: CloudRowState = {
    text: updateState === undefined ? null : UPDATE_STATE_TEXT[updateState],
    action:
      sliced.action === 'update' ? 'update' : sliced.action === 'missing' ? 'download' : 'none',
    warn: row.presetState === 'tampered',
    hint: null,
  }
  return {
    status,
    action: status.action,
    updateState,
    updateModel: { state: { kind: 'none' }, action: { kind: 'none' } },
    needsUpdate: sliced.action === 'update',
    gotIt: sliced.gotIt,
    cloudIsOlder: sliced.older,
    detached: false,
    untrusted: row.presetState === 'tampered' && !(row.scope === 'cloud' && row.localState !== undefined),
    pausedNewVersion: false,
  }
}

/** 一行预设对外唯一的状态出口。视图只读，不重判。 */
export interface PresetDerivedState {
  /** 徽章 / 详情头 / 操作列共用的状态文案与原因 */
  status: CloudRowState
  /** 当前真正可用的动作；`none` = 不给按钮 */
  action: PresetAction
  /** 三层更新模型（none/available/blocked + 派生操作） */
  updateModel: UpdateModel
  /** 切片器 / BBS 档的四态翻译；MKP 档没有这一档 */
  updateState?: PresetUpdateState
  /** 操作列「更新」与更新入口共用，避免 status 文案和按钮各说一套 */
  needsUpdate: boolean
  /** 这一份在本机有没有（云端表操作列的「已下载」） */
  gotIt: boolean
  /** 云端比本机旧 —— 任何入口都不许反向更新 */
  cloudIsOlder: boolean
  /** 复制 / 导入出来的独立一份，不跟云端算账 */
  detached: boolean
  /** 内容身份认不出的注记（只有切片器 tampered） */
  untrusted: boolean
  /** Paused 旧版可发现的新版本提示（展示用；不给自动更新） */
  pausedNewVersion: boolean
  /** 能不能改参数；有值 = 为什么不能 */
  paramsWhyNot: string | undefined
  /** 与 paramsWhyNot 同源的布尔位，给只需判断的菜单/按钮用 */
  canParams: boolean
  /** 能不能进参数对比 / 改参数草稿；有值 = 为什么不能 */
  editWhyNot: string | undefined
  /** 能不能进对比台 / 改正文 */
  canEdit: boolean
  /** 能不能设为使用中 */
  canUse: boolean
  /** 能不能复制后处理脚本 */
  canScript: boolean
  /** 「使用」为什么不能点 */
  useWhyNot: string | undefined
  /** 「复制后处理脚本」为什么不能点 */
  scriptWhyNot: string | undefined
  /** 认不出的那句完整说明（给详情注记用） */
  untrustedNote: string | null
}

function emptyState(status: CloudRowState): PresetDerivedState {
  return {
    status,
    action: status.action,
    updateModel: { state: { kind: 'none' }, action: { kind: 'none' } },
    needsUpdate: status.action === 'update',
    gotIt: false,
    cloudIsOlder: false,
    detached: false,
    untrusted: false,
    pausedNewVersion: false,
    paramsWhyNot: undefined,
    canParams: false,
    editWhyNot: undefined,
    canEdit: false,
    canUse: false,
    canScript: false,
    useWhyNot: undefined,
    scriptWhyNot: undefined,
    untrustedNote: null,
  }
}

function localWhyNot(tr: Tr, row: PresetTableRow): string | undefined {
  if (row.origin !== 'local') return undefined
  if (row.kind !== 'mkp_preset') return tr(LOCAL_NOT_PRESET_WHY)
  if (row.localState === 'unreadable') return localUnreadableWhy(tr, row.localStateDetail)
  return undefined
}

function paramsWhyNotOf(tr: Tr, row: PresetTableRow): string | undefined {
  const why = localWhyNot(tr, row)
  if (why !== undefined) return why
  if (row.scope !== 'local') return tr('presets.page.why.paramsNotLocal')
  if (row.ownMachineId === null || row.ownMachineId === undefined) {
    return tr('presets.page.why.noMachine')
  }
  if (row.ownVersionId === null || row.ownVersionId === undefined) {
    return tr('presets.page.why.noVersion')
  }
  return undefined
}

function scriptWhyNotOf(tr: Tr, row: PresetTableRow): string | undefined {
  if (row.kind !== 'mkp_preset') return tr(LOCAL_NOT_PRESET_WHY)
  if (row.localState === 'unreadable') return localUnreadableWhy(tr, row.localStateDetail)
  return undefined
}

/** MKP 行：`updateStatusOf` 是唯一状态出口，这里只补与它同源的能力位。 */
function mkpStateOf(
  tr: Tr,
  row: PresetTableRow,
  copiesFollow: boolean,
  clientVersion = '',
): PresetDerivedState {
  const mkpCloudStatus = row.scope === 'cloud' && row.localState !== undefined
  const facts = derivePresetActionOf(row, copiesFollow, clientVersion)
  const state = { ...emptyState(facts.status), ...facts }
  const why = localWhyNot(tr, row)
  const canEdit =
    row.origin === 'local' && row.kind === 'mkp_preset' && row.localState !== 'unreadable'
  const paramsWhyNot = paramsWhyNotOf(tr, row)
  const scriptWhyNot = scriptWhyNotOf(tr, row)
  return {
    ...state,
    paramsWhyNot,
    canParams: row.origin === 'local' && paramsWhyNot === undefined,
    editWhyNot: why,
    canEdit,
    canUse: canEdit,
    canScript: row.scope === 'local' && scriptWhyNot === undefined,
    useWhyNot: why,
    scriptWhyNot,
    untrustedNote:
      row.presetState === 'tampered' && !mkpCloudStatus ? tr(PRESET_UNTRUSTED_NOTE) : null,
  }
}

/** 切片器 / BBS 行：`slicerCloudActionOf` 是唯一动作出口。 */
function slicerStateOf(tr: Tr, row: PresetTableRow): PresetDerivedState {
  const facts = derivePresetActionOf(row, false)
  const state = { ...emptyState(facts.status), ...facts }
  const why = localWhyNot(tr, row)
  const paramsWhyNot = paramsWhyNotOf(tr, row)
  const scriptWhyNot = scriptWhyNotOf(tr, row)
  return {
    ...state,
    paramsWhyNot,
    canParams: row.origin === 'local' && paramsWhyNot === undefined,
    editWhyNot: why,
    canEdit: false,
    canUse: false,
    canScript: row.scope === 'local' && scriptWhyNot === undefined,
    useWhyNot: why,
    scriptWhyNot,
    untrusted: row.presetState === 'tampered' && !(row.scope === 'cloud' && row.localState !== undefined),
    untrustedNote:
      row.presetState === 'tampered' && !(row.scope === 'cloud' && row.localState !== undefined)
        ? tr(PRESET_UNTRUSTED_NOTE)
        : null,
  }
}

/**
 * 每一行的状态出口。调用方只传行与「复制件是否跟云端」这个开关，
 * 不传当前页是本地还是云端 —— 两表的同一份文件必须得到同一结论。
 */
export function derivePresetStateOf(
  tr: Tr,
  row: PresetTableRow,
  copiesFollow: boolean,
  clientVersion = '',
): PresetDerivedState {
  return row.kind === 'mkp_preset'
    ? mkpStateOf(tr, row, copiesFollow, clientVersion)
    : slicerStateOf(tr, row)
}

/** 历史弹窗一行的派生结果：兼容与下载状态不归组件自己算。 */
export interface HistoryReleaseState {
  version: string
  changed: boolean
  downloaded: boolean
  compatible: boolean
}

/**
 * 历史发布兼容状态：当前解析结果优先。
 *
 * 解析器选中的版本就是当前客户端能用的版本；`fallbackFromVersion` 是明确被挡住的更高版。
 * 没有解析结果时才退回发布登记的目标客户端列表 —— 那是后端事实，不是前端比较版本。
 */
export function deriveHistoryReleaseStateOf(input: {
  release: PresetAssetRelease | undefined
  picked: string
  resolution: AssetResolution | null
  clientVersion: string
  downloaded: boolean
}): HistoryReleaseState {
  const { release, picked, resolution, clientVersion, downloaded } = input
  const version = release?.version ?? picked
  const compatible = (() => {
    if (release === undefined) return true
    if (resolution !== null) {
      if (version === resolution.version) {
        return resolution.compat === 'Compatible' || resolution.compat === 'CompatibleWithMigration'
      }
      if (version === resolution.fallbackFromVersion) return false
    }
    if (release.compatibility !== undefined && release.compatibility.schemaVersion > 2) return false
    const targets = release.targetClientVersions
    return targets === undefined || targets.length === 0 || targets.includes(clientVersion)
  })()
  return { version, changed: release !== undefined, downloaded, compatible }
}

/** 云端 MKP 行的徽章：只读派生状态，不再另算一次。有文案才画。 */
export function cloudBadgeOf(state: PresetDerivedState): {
  text: Exclude<CloudRowState['text'], null>
  params?: Record<string, string>
  state: string
} | null {
  if (state.status.text === null) return null
  return { text: state.status.text, params: state.status.params, state: state.action }
}

export type { PresetCloudRow, PresetLocalRow }
