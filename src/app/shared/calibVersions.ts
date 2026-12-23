/*
 * 校准模型 / 测试模型的选档清单（2026-12-24 统一版）。
 *
 * 「打开模型」那个弹窗在校准页（Z / XY / 测试模型三屏）与首页（同三个入口）共用
 * 同一份清单 —— 两处**必须**一模一样，否则同一份文件在不同入口会打开不同的 3mf。
 * 这一版把所有入口收成一张表：下拉里按**分组**区分「校准模型」与「测试模型」，
 * 打开后也能在框里跨组切换（不再只在各自那几版里选）。
 *
 * 2026-12-24 第二轮（作者）：
 *   · `combined` 的选项名改叫「推荐」（多合一那个名字留在副标题 `modelVersionTitle` 里）；
 *   · 「原版」（z / xy）标 `deprecated` + 备注「不推荐，已过时」——下拉里红字划线提醒。
 *
 * `id` 是契约：直接喂给 `api.openModel`，映射在 Rust 的 `MODEL_DEFS` 里
 * （`combined` / `z-ext` / `z` / `xy-ext` / `xy` / `test-models`）。
 * `note` 是下拉选项右侧那列小字 —— 名字保持短，说明放那里（触发器里是 `nowrap + ellipsis`）。
 */

import type { StringKey } from '../../i18n'

/** 下拉分组：校准模型（Z / XY / EASE）与测试模型 */
export type CalibVersionGroup = 'calibration' | 'test'

export type CalibVersion = {
  /** `api.openModel` 认的 id */
  id: string
  /** 短名（`推荐` / `Z · 改版` / `支撑测试模型` …） */
  label: StringKey
  /** 一句话说明；不写就是没有 */
  note?: StringKey
  /** 下拉分组标题（同组连续出现，标题只在组首画一次） */
  group: CalibVersionGroup
  /** 这一档不推荐 / 已过时（`SelectField` 里红字划线；只是提示，仍可点） */
  deprecated?: boolean
}

/** 分组标题文案键 */
export const MODEL_GROUPS: Record<CalibVersionGroup, StringKey> = {
  calibration: 'calib.modelGroup.calibration',
  test: 'calib.modelGroup.test',
}

/**
 * 全部可选模型（分组顺序：先校准模型，再测试模型）。
 *
 * Z / XY 入口默认选 `combined`（推荐 = 多合一）；测试模型入口默认选 `test-models`。
 * 旧版 `zoffset` / `xy` 的原版与改版仍各自保留（原版标为不推荐，红字划线）——
 * 选哪版只换要打开的那份 3mf（id → 交付文件名在 Rust 的 `MODEL_DEFS` 里），校准流程与读数不变。
 */
export const MODEL_VERSIONS: readonly CalibVersion[] = [
  {
    id: 'combined',
    label: 'calib.board.recommended',
    note: 'calib.board.combinedNote',
    group: 'calibration',
  },
  {
    id: 'z-ext',
    label: 'calib.board.zExt',
    note: 'calib.board.extNote',
    group: 'calibration',
  },
  {
    id: 'z',
    label: 'calib.board.zOrig',
    note: 'calib.board.origNote',
    group: 'calibration',
    deprecated: true,
  },
  {
    id: 'xy-ext',
    label: 'calib.board.xyExt',
    note: 'calib.board.extNote',
    group: 'calibration',
  },
  {
    id: 'xy',
    label: 'calib.board.xyOrig',
    note: 'calib.board.origNote',
    group: 'calibration',
    deprecated: true,
  },
  {
    id: 'test-models',
    label: 'calib.board.testModel',
    note: 'calib.testCaption',
    group: 'test',
  },
]

/** 默认选哪一档（推荐那一档打头）。 */
export const DEFAULT_VERSION_ID = 'combined'

/** 测试模型那一份的 id（与后端 `MODEL_DEFS` 对齐）。 */
export const TEST_MODEL_ID = 'test-models'

/** 某个模型 id 的选项短名（下拉里显示用；找不到就退回「模型版本」）。 */
export function modelVersionLabel(id: string): StringKey {
  return MODEL_VERSIONS.find((v) => v.id === id)?.label ?? 'calib.board.modelVersion'
}

/** 模态框副标题用的模型名（与选项短名分开：`combined` 在标题里仍叫「多合一」）。 */
export function modelVersionTitle(id: string): StringKey {
  switch (id) {
    case 'combined':
      return 'calib.board.combined'
    case 'z-ext':
      return 'calib.board.zExt'
    case 'z':
      return 'calib.board.zOrig'
    case 'xy-ext':
      return 'calib.board.xyExt'
    case 'xy':
      return 'calib.board.xyOrig'
    case 'test-models':
      return 'calib.board.testModel'
    default:
      return 'calib.board.modelVersion'
  }
}
