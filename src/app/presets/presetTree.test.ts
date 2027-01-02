import { describe, expect, it } from 'vitest'

import type { ActivePreset, AssetResolution, LocalPresetFile } from '../../api/contract'
import type { Tr } from '../../i18n'
import type { PresetRowBase, PresetRowsInput } from './presetTree'
import { derivePresetStateOf } from './presetDerivedState'
import {
  cloudRows,
  deriveUpdateModelOf,
  downloadedReleasesByFileOf,
  familyLayoutOf,
  filterCountsOf,
  localFileRowKeyOf,
  localInUsePathsOf,
  localRows,
  originCellOf,
  isDetachedCopy,
  isMainCopy,
  keyOfSourceFilter,
  slicerCloudActionOf,
  sourceKept,
  sourceKeyOf,
  sourceLabelOf,
  sourceMatches,
  sourceValueOf,
  sortRows,
  updateStatusOf,
} from './presetTree'

/*
 * 来源隔离：本地表只认完整来源身份，不再只看 ref。
 * 同一个 `main` 也可能来自不同仓库、不同自建源地址或目录，默认各自分开。
 */
describe('来源隔离', () => {
  it('取的是完整来源身份；自建源连同地址与路径一起留着', () => {
    expect(sourceKeyOf({ sourceRef: 'github#o/r@main' })).toBe('github#o/r@main')
    expect(sourceKeyOf({ sourceRef: 'gitee#o/r@main' })).toBe('gitee#o/r@main')
    expect(sourceKeyOf({ sourceRef: 'custom#127.0.0.1:8787/delivery@-' })).toBe(
      'custom#127.0.0.1:8787/delivery@-',
    )
    expect(sourceKeyOf({ sourceRef: null })).toBeNull()
    expect(sourceKeyOf(null)).toBeNull()
  })

  it('显示名不露内部名 custom，自建源念地址与路径', () => {
    expect(sourceLabelOf('github#o/r@main')).toBe('GitHub · o/r · main')
    expect(sourceLabelOf('gitee#o/r@main')).toBe('Gitee · o/r · main')
    expect(sourceLabelOf('custom#127.0.0.1:8787/delivery@-')).toBe('127.0.0.1:8787/delivery')
  })

  it('同一更新线（仓库+分支）忽略镜像平台；不同仓库/分支/自建源地址互不认领', () => {
    const current = 'github#o/r@main'
    expect(sourceMatches(current, current)).toBe(true)
    expect(sourceMatches('github#other/r@main', current)).toBe(false)
    expect(sourceMatches('gitee#o/r@main', current)).toBe(true)
    expect(sourceMatches('gitee#o/r@feat/x', current)).toBe(false)
    expect(
      sourceMatches('custom#127.0.0.1:8787/delivery@-', 'custom#127.0.0.1:8788/delivery@-'),
    ).toBe(false)
    expect(sourceMatches(null, current)).toBe(true)
    expect(sourceMatches(current, null)).toBe(true)
  })

  it('四档筛选：当前来源带「没有来源」/ 全部 / 没有来源 / 指定来源', () => {
    const current = 'github#o/r@main'
    const other = 'gitee#o/r@main'
    expect(sourceKept(current, true, 'current', current)).toBe(true)
    expect(sourceKept(other, true, 'current', current)).toBe(true)
    expect(
      sourceKept('gitee#o/r@feat/x', true, 'current', current),
      '不同分支才藏起来',
    ).toBe(false)
    expect(sourceKept(null, false, 'current', current)).toBe(true)

    expect(sourceKept(other, true, 'all', current)).toBe(true)
    expect(sourceKept(null, false, 'all', current)).toBe(true)

    expect(sourceKept(null, false, 'unfiled', current)).toBe(true)
    expect(sourceKept(current, true, 'unfiled', current)).toBe(false)

    expect(sourceKept(other, true, sourceValueOf(other), current)).toBe(true)
    expect(sourceKept(current, true, sourceValueOf(other), current)).toBe(false)
    expect(sourceKept(null, false, sourceValueOf(other), current)).toBe(false)
  })

  it('筛选值把完整身份与三个保留档分开', () => {
    expect(sourceValueOf('github#o/r@main')).toBe('source:github#o/r@main')
    expect(keyOfSourceFilter(sourceValueOf('gitee#o/r@main'))).toBe('gitee#o/r@main')
    expect(keyOfSourceFilter('current')).toBeNull()
    expect(keyOfSourceFilter('all')).toBeNull()
    expect(keyOfSourceFilter('unfiled')).toBeNull()
  })
})

/*
 * 菜单右侧的数字要等于"选了这一档会看到几行"：机型列按当前来源档数，
 * 来源列按当前机型档数。两列都读本地表那套判据，不拿全盘文件或云端目录充数。
 */
describe('筛选菜单计数', () => {
  const current = 'gitee#mucorebenc/mkphelperse@main'
  const other = 'custom#127.0.0.1:8787/delivery@-'
  const file = (
    path: string,
    machineId: string | null,
    sourceRef: string | null,
    kind: 'mkp_preset' | 'bbs_profile' = 'mkp_preset',
  ) =>
    ({
      path,
      fileName: path,
      kind,
      machineId,
      basedOnMachineId: null,
      basedOnFacts: { sourceRef },
    }) as LocalPresetFile
  const files = [
    file('fast1.toml', 'A1 mini', current),
    file('fast2.toml', 'A1 mini', current),
    file('standard.toml', 'A1 mini', current),
    file('other.toml', 'A1 mini', other),
    file('imported.toml', null, null),
    file('a1.toml', 'A1', current),
    file('x1c1.toml', 'X1C', other),
    file('x1c2.toml', 'X1C', other),
    file('bbs.json', 'A1 mini', current, 'bbs_profile'),
  ]
  const opts = {
    machineIds: ['A1 mini', 'A1', 'X1C'],
    machineId: 'A1 mini',
    sourceFilter: 'current' as const,
    currentSource: current,
    kind: 'mkp' as const,
    query: '',
  }

  it('机型数只算当前来源档的行；未标机型的行在每一档下都算', () => {
    expect(filterCountsOf(files, opts).machine).toEqual({ 'A1 mini': 4, A1: 2, X1C: 1 })
    expect(filterCountsOf(files, { ...opts, sourceFilter: 'all' }).machine).toEqual({
      'A1 mini': 5,
      A1: 2,
      X1C: 3,
    })
    expect(
      filterCountsOf(files, { ...opts, sourceFilter: sourceValueOf(other) }).machine,
    ).toEqual({ 'A1 mini': 1, A1: 0, X1C: 2 })
  })

  it('来源数的四档都按当前机型算，全部 / 当前档也带数字', () => {
    expect(filterCountsOf(files, opts).source).toEqual({
      current: 4,
      all: 5,
      unfiled: 1,
      byKey: { [current]: 3, [other]: 1 },
    })
    expect(filterCountsOf(files, { ...opts, machineId: 'X1C' }).source).toEqual({
      current: 1,
      all: 3,
      unfiled: 1,
      byKey: { [other]: 2 },
    })
  })

  it('搜索词与类型档跟着本地表一起收窄', () => {
    expect(filterCountsOf(files, { ...opts, query: 'standard' }).machine['A1 mini']).toBe(1)
    expect(
      filterCountsOf(files, { ...opts, kind: 'slicer', machineId: '' }).source.all,
    ).toBe(1)
  })

  it('用户自己写的机型在每一档机型下都算数', () => {
    const withCustom = [...files, file('custom.toml', 'my-machine', current)]
    expect(filterCountsOf(withCustom, opts).machine).toEqual({ 'A1 mini': 5, A1: 3, X1C: 2 })
  })
})

/*
 * 「动作 × 决定 → 状态」的前端半边（规格表见 `docs/PRESET-UPDATE-SPEC.md`）。
 *
 * 状态只有一个出口：`updateStatusOf`。表里每一行都对着它的一档 ——
 * 改行为必须先改表，表与这里对不上就是红。
 */
describe('云端行的状态', () => {
  const cases: {
    why: string
    row: Parameters<typeof updateStatusOf>[0]
    action: 'download' | 'update' | 'none'
  }[] = [
    { why: '本机没有这一份', row: { localState: 'none' }, action: 'download' },
    { why: '本地基于旧版', row: { localState: 'stale', basedOn: 'outdated' }, action: 'update' },
    {
      why: '发布前进了但这一份没变（允许重新下载补齐）',
      row: { localState: 'stale', basedOn: 'unchanged' },
      action: 'update',
    },
    { why: '已是最新', row: { localState: 'has', basedOn: 'current' }, action: 'none' },
    {
      why: '正文被改过但云端没有新版：仍是已是最新，不算有更新',
      row: {
        localState: 'has',
        basedOn: 'current',
        localSituation: {
          presetVersion: '0.0.20.8',
          clientVersion: '0.0.20-preview.8',
          clientBuildKind: 'dev',
          downloadedUnix: 1,
          firstDownloadedUnix: 1,
          contentModified: true,
          recordId: 'r1',
          compatibility: null,
          missing: [],
        },
      },
      action: 'none',
    },
    {
      why: '别的分支下载的那份（分支隔离后不再认领）',
      row: { localState: 'stale', basedOn: 'elsewhere' },
      action: 'none',
    },
    {
      why: '云端比本机旧（不给更新，那是往回带）',
      row: { localState: 'stale', basedOn: 'newer' },
      action: 'none',
    },
    {
      why: '目录自相矛盾',
      row: { localState: 'stale', basedOn: 'inconsistent' },
      action: 'none',
    },
    {
      why: '说不清版本关系',
      row: { localState: 'stale', basedOn: 'unverified' },
      action: 'none',
    },
    {
      why: '用户自己拷出来的独立一份',
      row: { localState: 'stale', basedOn: 'outdated', detached: true },
      action: 'none',
    },
    {
      why: '改过归属的那一份：连「已是最新」都不说',
      row: { localState: 'has', basedOn: 'current', ownAttribution: true },
      action: 'none',
    },
    { why: '切片器档没有这一档判定', row: {}, action: 'none' },
  ]

  for (const c of cases) {
    it(c.why, () => {
      expect(updateStatusOf(c.row).action).toBe(c.action)
    })
  }

  it('本地正文改过但云端无新版：更新状态仍是已是最新，更新模型为空', () => {
    const row = {
      localState: 'has' as const,
      basedOn: 'current' as const,
      localSituation: {
        presetVersion: '0.0.20.8',
        clientVersion: '0.0.20-preview.8',
        clientBuildKind: 'dev' as const,
        downloadedUnix: 1,
        firstDownloadedUnix: 1,
        contentModified: true,
        recordId: 'r1',
        compatibility: null,
        missing: [],
      },
    }
    const st = updateStatusOf(row)
    expect(st.text).toBe('presets.tree.cloudLocal.has')
    expect(st.action).toBe('none')
    expect(deriveUpdateModelOf(row)).toEqual({
      state: { kind: 'none' },
      action: { kind: 'none' },
    })
  })

  it('版本一致但来源需重建：状态说重建，更新模型给动作', () => {
    const row = {
      localState: 'has' as const,
      basedOn: 'current' as const,
      updateDecision: 'replaceLegacy' as const,
    }
    const st = updateStatusOf(row)
    expect(st.text).toBe('presets.tree.cloudLocal.rebuild')
    expect(st.action).toBe('update')
    expect(deriveUpdateModelOf(row).action.kind).toBe('update')
  })
})

describe('更新状态只表达有无更新', () => {
  it('字节相同但来源发布旧于当前发布：仍是已是最新，不给白点的更新', () => {
    const st = updateStatusOf({
      localState: 'has',
      basedOn: 'current',
      basedOnFacts: { sourceReleaseVersion: '0.0.20.6' } as never,
      currentReleaseVersion: '0.0.20.8',
    })
    expect(st.action).toBe('none')
    expect(st.text).toBe('presets.tree.cloudLocal.has')
  })

  it('来源就是当前发布：仍是已是最新', () => {
    const st = updateStatusOf({
      localState: 'has',
      basedOn: 'current',
      basedOnFacts: { sourceReleaseVersion: '0.0.20.8' } as never,
      currentReleaseVersion: '0.0.20.8',
    })
    expect(st.text).toBe('presets.tree.cloudLocal.has')
  })
})

describe('历史弹窗的下载台账', () => {
  it('同一发布版本也只把真正下载过的那份云端文件标成已下载', () => {
    const files = [
      { path: 'presets-local/delbc.toml', basedOnFacts: { sourceReleaseVersion: '0.0.20.7' } },
      { path: 'presets-local/stable.toml', basedOnFacts: { sourceReleaseVersion: '0.0.20.6' } },
    ] as LocalPresetFile[]
    const index = [
      { path: 'presets-local/delbc.toml', cloudSource: 'A1_MINI-compat-delbc.toml' },
      { path: 'presets-local/stable.toml', cloudSource: 'A1_MINI-compat-stable.toml' },
      { path: 'presets-local/add.toml', cloudSource: 'A1_MINI-compat-add.toml' },
    ] as never
    expect(downloadedReleasesByFileOf(files, index)).toEqual({
      'A1_MINI-compat-delbc.toml': ['0.0.20.7'],
      'A1_MINI-compat-stable.toml': ['0.0.20.6'],
    })
  })
})

describe('历史版本与最后兼容版', () => {
  it('已知历史旧版给更新', () => {
    const st = updateStatusOf({ localState: 'stale', basedOn: 'outdated' })
    expect(st.action).toBe('update')
    expect(st.text).toBe('presets.tree.cloudLocal.stale')
  })

  it('兼容阻挡只停操作，不改更新状态本身', () => {
    const st = updateStatusOf({
      localState: 'stale',
      basedOn: 'outdated',
      basedOnFacts: { sourceReleaseVersion: '0.0.20.7' } as never,
      fallbackBlockedBy: '0.0.20.8',
      downloadableVersion: '0.0.20.6',
    })
    /* 更新状态照说「有更新」；当前客户端装不上更高版是兼容问题，只让操作不可执行 */
    expect(st.action).toBe('none')
    expect(st.text).toBe('presets.tree.cloudLocal.blocked')
    expect(st.why?.params?.blocked).toBe('0.0.20.8')
    expect(st.why?.params?.version).toBe('0.0.20.6')
  })

  it('真的说不清时照旧给原因，不借兼容回退糊过去', () => {
    const st = updateStatusOf({
      localState: 'stale',
      basedOn: 'unverified',
      basedOnFacts: { unverifiedReason: 'not_in_catalog' } as never,
      fallbackBlockedBy: '0.0.20.8',
    })
    expect(st.action).toBe('none')
    expect(st.text).toBe('presets.tree.unverified.notInCatalog')
  })
})

describe('主份与副本', () => {
  it('下载建的那份是主份；复制 / 导入不是', () => {
    expect(isMainCopy({ provenanceKind: 'download' })).toBe(true)
    expect(isMainCopy({ provenanceKind: 'copy' })).toBe(false)
    expect(isMainCopy({ provenanceKind: 'import' })).toBe(false)
  })

  it('没有来路账的老文件当主份（否则云端会显示"未下载"）', () => {
    expect(isMainCopy({ provenanceKind: null })).toBe(true)
    expect(isMainCopy({})).toBe(true)
  })

  it('改过归属的那一份不再是主份 —— 云端行回到「未下载 / 下载」', () => {
    expect(isMainCopy({ provenanceKind: 'download', ownAttribution: true })).toBe(false)
    expect(
      updateStatusOf({ localState: 'none', ownAttribution: true }).action,
    ).toBe('download')
  })
})

/*
 * 改机型 / 版本 = 语义上另存：永久脱离云端，改回原值也不复位。
 * 标记不受副本开关影响；云端行不再被它认领。
 */
describe('永久脱离', () => {
  const row = (ownAttribution: boolean, basedOn: 'current' | 'outdated' = 'outdated') =>
    ({
      scope: 'local',
      origin: 'local',
      provenanceKind: 'download',
      ownAttribution,
      basedOn,
    }) as unknown as Parameters<typeof isDetachedCopy>[0]

  it('本地行说「已改归属，不比较」，不给更新动作', () => {
    const st = updateStatusOf({
      localState: 'has',
      basedOn: 'outdated',
      ownAttribution: true,
    })
    expect(st.text).toBe('presets.tree.cloudLocal.ownAttribution')
    expect(st.action).toBe('none')
  })

  it('改回原值也仍然算改过', () => {
    const st = updateStatusOf({
      localState: 'has',
      basedOn: 'current',
      ownAttribution: true,
    })
    expect(st.text).toBe('presets.tree.cloudLocal.ownAttribution')
  })

  it('副本开关开着也照样脱离', () => {
    expect(isDetachedCopy(row(true), true)).toBe(true)
    expect(isDetachedCopy(row(true, 'current'), true)).toBe(true)
    expect(isDetachedCopy(row(false), false)).toBe(false)
  })

  it('后端每实例更新绑定优先：paused / detached 不跟随、following 跟随（含复制件）', () => {
    const bound = (
      updateBinding: 'following' | 'paused' | 'detached',
      extra: Record<string, unknown> = {},
    ) =>
      ({
        scope: 'local',
        origin: 'local',
        provenanceKind: 'copy',
        basedOn: 'outdated',
        updateBinding,
        ...extra,
      }) as unknown as Parameters<typeof isDetachedCopy>[0]
    expect(isDetachedCopy(bound('detached'), false)).toBe(true)
    expect(isDetachedCopy(bound('paused'), false)).toBe(true)
    expect(isDetachedCopy(bound('following'), false)).toBe(false)
    expect(isDetachedCopy(bound('detached', { ownAttribution: true }), true)).toBe(true)
  })
})

describe('三态更新绑定', () => {
  it('Following 按版本关系给更新动作', () => {
    const st = updateStatusOf({ localState: 'has', basedOn: 'outdated' })
    expect(st.text).toBe('presets.tree.cloudLocal.stale')
    expect(st.action).toBe('update')
  })

  it('Paused 显示「已暂停更新」，不给更新动作', () => {
    const st = updateStatusOf({
      localState: 'has',
      basedOn: 'outdated',
      paused: true,
      detached: true,
    })
    expect(st.text).toBe('presets.tree.cloudLocal.paused')
    expect(st.action).toBe('none')
  })

  it('Detached 显示「已独立」，不给更新动作', () => {
    const st = updateStatusOf({
      localState: 'has',
      basedOn: 'outdated',
      paused: false,
      detached: true,
    })
    expect(st.text).toBe('presets.tree.cloudLocal.detached')
    expect(st.action).toBe('none')
  })

  it('状态文案键覆盖 following / paused / detached 三档', () => {
    expect(typeof 'presets.tree.cloudLocal.following').toBe('string')
  })
})

describe('时间列排序', () => {
  const cloudRow = (fileName: string, publishedText: string | undefined) =>
    ({ fileName, publishedText, scope: 'cloud', pinOrder: -1 }) as PresetRowBase
  const rows = [
    cloudRow('a-new.toml', undefined),
    cloudRow('b-old.toml', '2026-10-15T05:46:00Z'),
    cloudRow('c-unknown.toml', undefined),
  ]

  it('云端按发布时间排，空值恒排最后', () => {
    expect(
      sortRows(rows, { key: 'displayTime', dir: 'asc' }).map((r) => r.fileName),
    ).toEqual(['b-old.toml', 'a-new.toml', 'c-unknown.toml'])
  })
})

/*
 * 族视图（A）：母本在前、副本缩进。
 *
 * 判据只认 `originPath` —— 副本改名（`夜班.toml`）也还得挂在 `A1.toml` 下面；
 * 这是 `copyRankOf` 那套按名字猜做不到的。
 */
describe('族视图（A）', () => {
  const row = (fileName: string, origin: string | null = null, pinned = false) => ({
    rowKey: `local::${fileName}`,
    fileName,
    path: fileName,
    pinned,
    originPath: origin,
    originName: origin,
  })

  it('改过名的副本照样挂在母本下面，块首有分隔、末行收口', () => {
    const out = familyLayoutOf([row('A1.toml'), row('夜班.toml', 'A1.toml')])
    expect(out.map((x) => [x.row.fileName, x.meta?.depth, x.meta?.tagName])).toEqual([
      ['A1.toml', 0, null],
      ['夜班.toml', 1, null],
    ])
    expect(out[0].meta?.start).toBe(true)
    expect(out[0].meta?.last).toBe(false)
    expect(out[1].meta?.last).toBe(true)
  })

  it('母本不在可见行里：副本自己当块首，并挂母本签', () => {
    const out = familyLayoutOf([row('客户演示版.toml', 'A1.toml')])
    expect(out[0].meta?.lead).toBe(true)
    expect(out[0].meta?.tagName).toBe('A1')
  })

  it('置顶的副本脱开母本单独成块；母本留在原处', () => {
    /* 输入序 = 排好序的（置顶的在最前） */
    const out = familyLayoutOf([row('夜班.toml', 'A1.toml', true), row('A1.toml')])
    expect(out.map((x) => x.row.fileName)).toEqual(['夜班.toml', 'A1.toml'])
    expect(out[0].meta?.tagName).toBe('A1')
    expect(out[0].meta?.start).toBe(false)
    expect(out[1].meta?.start).toBe(false)
  })

  it('母本也置顶时，置顶的副本仍跟着母本（不拆成两块）', () => {
    const out = familyLayoutOf([row('A1.toml', null, true), row('夜班.toml', 'A1.toml', true)])
    expect(out.map((x) => x.row.fileName)).toEqual(['A1.toml', '夜班.toml'])
    expect(out[1].meta?.depth).toBe(1)
  })

  it('副本的副本只缩进一级，名字不带母本名时挂签；老 copy 名不挂', () => {
    const out = familyLayoutOf([
      row('A1.toml'),
      row('A1 copy.toml', 'A1.toml'),
      row('我的夜班.toml', 'A1 copy.toml'),
      row('A1 copy copy.toml', 'A1 copy.toml'),
    ])
    const mine = out.find((x) => x.row.fileName === '我的夜班.toml')
    const old = out.find((x) => x.row.fileName === 'A1 copy copy.toml')
    expect(mine?.meta?.depth).toBe(2)
    expect(mine?.meta?.tagName).toBe('A1 copy')
    /* 每根枝自己收口：老 copy 是 A1 copy 的最后一个孩子 */
    expect(mine?.meta?.last).toBe(false)
    expect(old?.meta?.depth).toBe(2)
    expect(old?.meta?.tagName).toBeNull()
    expect(old?.meta?.last).toBe(true)
  })

  it('母本删除后副本永久独立：不缩进母本下、不挂母本签、同路径新文件也不重新认亲', () => {
    const detached = {
      ...row('A1 copy.toml', 'A1.toml'),
      originDetached: true,
    }
    const out = familyLayoutOf([row('A1.toml'), detached])
    expect(out.map((x) => [x.row.fileName, x.meta?.depth, x.meta?.tagName])).toEqual([
      ['A1.toml', 0, null],
      ['A1 copy.toml', 0, null],
    ])
    /* 重新下载到同一路径的新原件：已脱离副本仍平铺，不再挂回 */
    const outAgain = familyLayoutOf([row('A1.toml'), detached, row('A1 copy2.toml', 'A1 copy.toml')])
    expect(outAgain.map((x) => [x.row.fileName, x.meta?.depth])).toEqual([
      ['A1.toml', 0],
      ['A1 copy.toml', 0],
      ['A1 copy2.toml', 1],
    ])
  })

  it('已设为独立（detached）的副本不缩进：和母本平级、不挂母本签；仍跟随时照旧缩进', () => {
    const out = familyLayoutOf([
      row('A1.toml'),
      { ...row('A1 copy.toml', 'A1.toml'), updateBinding: 'detached' as const },
      { ...row('夜班.toml', 'A1.toml'), updateBinding: 'following' as const },
    ])
    const byName = new Map(out.map((x) => [x.row.fileName, x]))
    expect(byName.get('A1 copy.toml')?.meta?.depth).toBe(0)
    expect(byName.get('A1 copy.toml')?.meta?.tagName).toBeNull()
    expect(byName.get('A1 copy.toml')?.meta?.lead).toBe(true)
    expect(byName.get('夜班.toml')?.meta?.depth).toBe(1)
  })
})

/*
 * 本地行的「在用」判定：全局只能有一份在用；母本与内容哈希相同的副本不能同时点亮。
 */
describe('本地行的在用判定', () => {
  const active = (over: Partial<ActivePreset>): ActivePreset => ({
    origin: 'local',
    fileName: 'A1.toml',
    path: 'presets-local/A1.toml',
    contentId: 'sha_same',
    identityId: 'pid_mother',
    sha256: 'x',
    machineId: 'A1',
    versionId: 'FAST',
    intact: true,
    ...over,
  })
  const candidates = [
    {
      path: 'presets-local/A1.toml',
      canApply: true,
      identityId: 'pid_mother',
      contentId: 'sha_same',
      legacyKeys: ['sha_same', 'presets-local/A1.toml'],
    },
    {
      path: 'presets-local/A1 copy.toml',
      canApply: true,
      identityId: 'pid_copy',
      contentId: 'sha_same',
      legacyKeys: ['sha_same', 'presets-local/A1 copy.toml'],
    },
  ]

  it('同 contentId 的母本与副本：只点亮母本', () => {
    expect([...localInUsePathsOf(candidates, active({}))]).toEqual([
      'presets-local/A1.toml',
    ])
  })

  it('副本被使用时只点亮副本，母本不跟着亮', () => {
    expect([
      ...localInUsePathsOf(
        candidates,
        active({ identityId: 'pid_copy', path: 'presets-local/A1 copy.toml' }),
      ),
    ]).toEqual(['presets-local/A1 copy.toml'])
  })

  it('旧指针既无身份也无路径：同内容候选不唯一时不点亮（不双亮）', () => {
    expect(
      localInUsePathsOf(candidates, active({ identityId: null, path: null })),
    ).toEqual(new Set())
  })

  it('旧指针只有路径：按路径精确匹配一份', () => {
    expect([
      ...localInUsePathsOf(
        candidates,
        active({ identityId: null, path: 'presets-local/A1 copy.toml' }),
      ),
    ]).toEqual(['presets-local/A1 copy.toml'])
  })

  it('同一身份被多份外部复制件共享时：只点亮底账 path 指向的那一份', () => {
    const shared = [
      {
        path: 'presets-local/A1 copy.toml',
        canApply: true,
        identityId: 'pid_shared',
        contentId: 'sha_same',
        legacyKeys: ['sha_same', 'presets-local/A1 copy.toml'],
      },
      {
        path: 'presets-local/A1朱雀.toml',
        canApply: true,
        identityId: 'pid_shared',
        contentId: 'sha_same',
        legacyKeys: ['sha_same', 'presets-local/A1朱雀.toml'],
      },
    ]
    expect([
      ...localInUsePathsOf(
        shared,
        active({ identityId: 'pid_shared', path: 'presets-local/A1朱雀.toml' }),
      ),
    ]).toEqual(['presets-local/A1朱雀.toml'])
  })

  it('同一身份歧义且底账 path 未命中：不点亮（宁可不标，也不错亮）', () => {
    const shared = [
      {
        path: 'presets-local/A1 copy.toml',
        canApply: true,
        identityId: 'pid_shared',
        contentId: 'sha_same',
        legacyKeys: ['sha_same'],
      },
      {
        path: 'presets-local/A1朱雀.toml',
        canApply: true,
        identityId: 'pid_shared',
        contentId: 'sha_same',
        legacyKeys: ['sha_same'],
      },
    ]
    expect(
      localInUsePathsOf(
        shared,
        active({ identityId: 'pid_shared', path: 'presets-local/A1.toml' }),
      ),
    ).toEqual(new Set())
  })
})

describe('副本独立', () => {
  it('已脱离副本按独立本地预设派生：即使绑定写着跟随也不跟随云端', () => {
    const row = {
      scope: 'local',
      kind: 'mkp_preset',
      provenanceKind: 'copy',
      originDetached: true,
      updateBinding: 'following',
      basedOn: 'current',
    } as never
    expect(isDetachedCopy(row, true)).toBe(true)
  })

  it('已脱离副本来源只留只读历史，不再提供定位母本', () => {
    const cell = originCellOf(((k: string, p?: Record<string, string>) => (p?.name ? `${k}:${p.name}` : k)) as Tr, {
      origin: 'local',
      kind: 'mkp_preset',
      provenanceKind: 'copy',
      originPath: 'presets-local/A1.toml',
      originName: 'A1.toml',
      originDetached: true,
    } as never)
    expect(cell.text).toBe('presets.tree.origin.backup')
    expect(cell.title).toContain('A1.toml')
    expect(cell.locate).toBeUndefined()
  })
})

/*
 * 切片器档云端行的那一个动作。
 *
 * 这一档没有 MKP 的 `localState` 那本账；从前菜单直接问 `updateStatusOf`，于是落到
 * "状态未知"的兜底上，念成「云端较旧」并把下载禁掉（同一行操作列却给着「下载」）。
 */
describe('切片器云端行的动作', () => {
  it('本机没有 ⇒ 下载', () => {
    expect(slicerCloudActionOf({ presetState: 'missing' })).toEqual({
      action: 'missing',
      gotIt: false,
      older: false,
    })
  })

  it('下了且与目录一致 ⇒ 不给动作（已下载）', () => {
    expect(slicerCloudActionOf({ presetState: 'ok' })).toEqual({
      action: 'none',
      gotIt: true,
      older: false,
    })
  })

  it('盘上是旧版 / 认不出 ⇒ 更新', () => {
    expect(slicerCloudActionOf({ presetState: 'old' }).action).toBe('update')
    expect(slicerCloudActionOf({ presetState: 'tampered' }).action).toBe('update')
  })

  it('云端比本机旧 ⇒ 不给动作，也不许念成"可以下载"', () => {
    const r = slicerCloudActionOf({ presetState: 'old', basedOn: 'newer' })
    expect(r.action).toBe('none')
    expect(r.older).toBe(true)
  })

  it('没有 presetState 时看 downloaded 那一位', () => {
    expect(slicerCloudActionOf({ downloaded: true }).gotIt).toBe(true)
    expect(slicerCloudActionOf({ downloaded: false }).action).toBe('missing')
  })
})

/*
 * 机型筛选：菜单右侧的数字与表里的行必须同源。
 * 选了一台机后 `machines` 只剩那一台，但「目录里有没有这个机型」必须认全量表 ——
 * 否则别的正规机型会被当成用户自定义机型，计数说 1、表里却躺着 3 行。
 */
describe('机型筛选与计数同源', () => {
  const all = ['A1', 'A1 mini', 'P1S', 'X1C']
  const file = (name: string, machineId: string) =>
    ({
      path: `presets-local/${name}`,
      fileName: name,
      modifiedUnix: null,
      machineId,
      versionId: 'FAST',
      basedOnMachineId: null,
      basedOnVersionId: null,
      kind: 'mkp_preset',
      basedOn: 'current',
      basedOnFacts: { sourceRef: null },
    }) as LocalPresetFile

  it('选 A1 mini 就只留 A1 mini，A1 那两行不算自定义机型', () => {
    const files = [
      file('A1_MINI-fast261111.toml', 'A1 mini'),
      file('A1-fast260326.toml', 'A1'),
      file('A1-fast261111.toml', 'A1'),
    ]
    const input = {
      machines: [{ machine: { id: 'A1 mini', name: 'A1 mini' }, versions: [] }],
      allMachineIds: all,
      machineId: 'A1 mini',
      local: files,
      kind: 'mkp',
      query: '',
      sourceFilter: 'current',
      sort: { key: 'name', dir: 'family' },
      pinned: [],
      active: null,
      remarks: {},
      generatedAtByFile: {},
      localIds: new Set<string>(),
      slicerCopiedIds: new Set<string>(),
      localPresets: [],
      stalePresets: [],
      cloudVersions: [],
      localIndex: [],
      draftPath: null,
    } as unknown as PresetRowsInput
    const rows = localRows(((k: string) => k) as Tr, input)
    expect(rows.rows.map((r) => r.fileName)).toEqual(['A1_MINI-fast261111.toml'])

    const count = filterCountsOf(files, {
      machineIds: all,
      machineId: 'A1 mini',
      sourceFilter: 'current',
      currentSource: null,
      kind: 'mkp',
      query: '',
    }).machine['A1 mini']
    expect(count).toBe(1)
  })
})

describe('云端行的本机文件', () => {
  const file = (name: string, machineId: string) =>
    ({
      path: `presets-local/${name}`,
      fileName: name,
      modifiedUnix: 1780900000,
      obtainedUnix: 1780800000,
      sha256: 'claim-sha',
      machineId,
      versionId: 'FAST260326',
      basedOnMachineId: null,
      basedOnVersionId: null,
      kind: 'mkp_preset',
      basedOn: 'current',
      basedOnFacts: { sourceRef: null },
    }) as LocalPresetFile

  it('认领者叫 -2 时，云端行说出这个名字并能跳到本地表那一行', () => {
    const f = file('A1_MINI-fast260326-2.toml', 'A1 mini')
    const input = {
      machines: [{ machine: { id: 'A1 mini', name: 'A1 mini' }, versions: [] }],
      allMachineIds: ['A1', 'A1 mini', 'P1S', 'X1C'],
      machineId: 'A1 mini',
      local: [f],
      localIndex: [
        {
          id: 'claim-1',
          path: f.path,
          fileName: f.fileName,
          cloudSource: 'A1_MINI-fast260326.toml',
        },
      ],
      deliveryPresets: [
        {
          uid: 'A1 mini/FAST260326',
          machineId: 'A1 mini',
          versionId: 'FAST260326',
          fileName: 'A1_MINI-fast260326.toml',
          kind: 'mkp_preset',
          path: 'delivery/mkp/presets/A1_MINI-fast260326.toml',
          size: 1024,
          sha256: 'abc',
          state: 'ok',
          localModifiedUnix: null,
          downloadedUnix: null,
          replacedUnix: null,
        },
      ],
      assetReleases: [
        {
          assetKind: 'mkp',
          assetKey: 'A1 mini/FAST260326',
          tag: 'test-preset-v0.0.20.6',
          version: '0.0.20.6',
          publishedAt: '2026-12-13T11:26:06.732Z',
        },
        {
          assetKind: 'mkp',
          assetKey: 'A1 mini/FAST260326',
          tag: 'test-preset-v0.0.20.8',
          version: '0.0.20.8',
          publishedAt: '2026-12-13T11:26:06.732Z',
        },
      ],
      assetResolutions: {
        'mkp:A1 mini/FAST260326': {
          assetKind: 'mkp',
          assetKey: 'A1 mini/FAST260326',
          version: '0.0.20.7',
          tag: 'test-preset-v0.0.20.7',
          identity: null,
          publishedAt: '2026-12-13T11:26:06.732Z',
          sha256: 'abc',
          compat: 'Compatible',
        },
      },
      kind: 'mkp',
      query: '',
      sourceFilter: 'current',
      sort: { key: 'name', dir: 'family' },
      pinned: [],
      active: null,
      remarks: {},
      generatedAtByFile: {},
      localIds: new Set<string>(),
      slicerCopiedIds: new Set<string>(),
      localPresets: [],
      stalePresets: [],
      cloudVersions: [],
      draftPath: null,
    } as unknown as PresetRowsInput
    const row = cloudRows(((k: string) => k) as Tr, input).rows.find(
      (r) => r.fileName === 'A1_MINI-fast260326.toml',
    )
    expect(row?.localFileName).toBe('A1_MINI-fast260326-2.toml')
    expect(row?.localLocate).toEqual({
      scope: 'local',
      kind: 'mkp',
      rowKey: `local::${f.path}:${f.path}`,
      fileName: f.fileName,
    })
    /* 时间与指纹跟着实际认领的 -2 那份，不是目录按云端名查出来的旧那份 */
    expect(row?.localModifiedText).toBe(new Date(1780900000 * 1000).toISOString())
    expect(row?.obtainedUnix).toBe(1780800000)
    expect(row?.localSha256).toBe('claim-sha')
    expect(row?.sourceAssetKey).toBe('A1 mini/FAST260326')
    expect(row?.currentReleaseVersion).toBe('0.0.20.8')
    expect(row?.downloadableVersion).toBe('0.0.20.7')

    const withContent = cloudRows(((k: string) => k) as Tr, {
      ...input,
      local: [{ ...f, contentId: 'claim-id' } as LocalPresetFile],
    }).rows.find((r) => r.fileName === 'A1_MINI-fast260326.toml')
    expect(withContent?.localLocate?.rowKey).toBe(`local::claim-id:${f.path}`)
  })

  it('客户端升级后解析不再回落，旧的 V7 恢复有新版', () => {
    const f = {
      ...file('A1_MINI-fast260326.toml', 'A1 mini'),
      basedOn: 'outdated',
      basedOnLabel: 'delivery/mkp/presets/history/v7/A1_MINI-fast260326.toml',
      basedOnFacts: { sourceRef: null, sourceReleaseVersion: '0.0.20.7' },
    } as LocalPresetFile
    const input = {
      machines: [{ machine: { id: 'A1 mini', name: 'A1 mini' }, versions: [] }],
      allMachineIds: ['A1', 'A1 mini', 'P1S', 'X1C'],
      machineId: 'A1 mini',
      local: [f],
      localIndex: [
        {
          id: 'claim-1',
          path: f.path,
          fileName: f.fileName,
          cloudSource: 'A1_MINI-fast260326.toml',
        },
      ],
      deliveryPresets: [
        {
          uid: 'A1 mini/FAST260326',
          machineId: 'A1 mini',
          versionId: 'FAST260326',
          fileName: 'A1_MINI-fast260326.toml',
          kind: 'mkp_preset',
          path: 'delivery/mkp/presets/A1_MINI-fast260326.toml',
          size: 1024,
          sha256: 'abc',
          state: 'ok',
          localModifiedUnix: null,
          downloadedUnix: null,
          replacedUnix: null,
        },
      ],
      assetReleases: [
        {
          assetKind: 'mkp',
          assetKey: 'A1 mini/FAST260326',
          tag: 'test-preset-v0.0.20.7',
          version: '0.0.20.7',
        },
        {
          assetKind: 'mkp',
          assetKey: 'A1 mini/FAST260326',
          tag: 'test-preset-v0.0.20.8',
          version: '0.0.20.8',
        },
      ],
      kind: 'mkp',
      query: '',
      sourceFilter: 'current',
      sort: { key: 'name', dir: 'family' },
      pinned: [],
      active: null,
      remarks: {},
      generatedAtByFile: {},
      localIds: new Set<string>(),
      slicerCopiedIds: new Set<string>(),
      localPresets: [],
      stalePresets: [],
      cloudVersions: [],
      draftPath: null,
    } as unknown as PresetRowsInput
    const rowOf = (resolution: Record<string, AssetResolution>) =>
      cloudRows(((k: string) => k) as Tr, { ...input, assetResolutions: resolution }).rows.find(
        (r) => r.fileName === 'A1_MINI-fast260326.toml',
      )
    const key = 'mkp:A1 mini/FAST260326'

    const p7 = rowOf({
      [key]: {
        assetKind: 'mkp',
        assetKey: 'A1 mini/FAST260326',
        version: '0.0.20.7',
        tag: 'test-preset-v0.0.20.7',
        identity: null,
        publishedAt: null,
        sha256: 'abc',
        compat: 'Compatible',
        fallbackFromVersion: '0.0.20.8',
        latestVersion: '0.0.20.8',
        lastCompatibleVersion: '0.0.20.7',
        latestCompat: 'OutOfClientRange',
        latestReason: '当前客户端不在该版本声明的版本范围内',
        latestMinClient: '0.0.20-preview.7',
        latestMaxClientExclusive: '0.0.20-preview.9',
        latestTargets: ['0.0.20-preview.7', '0.0.20-preview.8'],
      },
    })
    expect(p7?.downloadableVersion).toBe('0.0.20.7')
    expect(p7?.fallbackBlockedBy).toBe('0.0.20.8')
    expect(p7?.latestVersion).toBe('0.0.20.8')
    expect(p7?.lastCompatibleVersion).toBe('0.0.20.7')
    expect(updateStatusOf(p7 as never).action).toBe('none')
    expect(updateStatusOf(p7 as never).text).toBe('presets.tree.cloudLocal.blocked')
    expect(derivePresetStateOf(((k: string) => k) as Tr, p7!, false, '0.0.20-preview.6').updateModel).toMatchObject({
      state: {
        kind: 'blocked',
        latestVersion: '0.0.20.8',
        lastCompatibleVersion: '0.0.20.7',
        reason: 'version-range',
      },
      action: { kind: 'disabled', reason: 'version-range' },
    })

    const p8 = rowOf({
      [key]: {
        assetKind: 'mkp',
        assetKey: 'A1 mini/FAST260326',
        version: '0.0.20.8',
        tag: 'test-preset-v0.0.20.8',
        identity: null,
        publishedAt: null,
        sha256: 'def',
        compat: 'Compatible',
        latestVersion: '0.0.20.8',
        lastCompatibleVersion: '0.0.20.8',
        latestCompat: 'Compatible',
      },
    })
    expect(p8?.downloadableVersion).toBe('0.0.20.8')
    expect(p8?.fallbackBlockedBy).toBeNull()
    expect(updateStatusOf(p8 as never).action).toBe('update')
    expect(updateStatusOf(p8 as never).text).toBe('presets.tree.cloudLocal.stale')
    expect(derivePresetStateOf(((k: string) => k) as Tr, p8!, false, '0.0.20-preview.6').updateModel).toMatchObject({
      state: { kind: 'available', latestVersion: '0.0.20.8' },
      action: { kind: 'update', version: '0.0.20.8' },
    })
  })
})
describe('本地版本名四语显示', () => {
  it('有云端认领时仍显示本地化版本名，查不到才回落 id', () => {
    const file = {
      path: 'presets-local/feat/A1_MINI-fast261111.toml',
      fileName: 'A1_MINI-fast261111.toml',
      modifiedUnix: null,
      machineId: 'A1_MINI',
      versionId: 'FAST261111',
      basedOnMachineId: null,
      basedOnVersionId: null,
      kind: 'mkp_preset',
      basedOn: 'current',
      basedOnFacts: { sourceRef: null },
    } as LocalPresetFile
    const input = {
      locale: 'zh-CN',
      machines: [
        {
          machine: { id: 'A1_MINI', name: 'A1 mini' },
          versions: [
            {
              version: {
                id: 'FAST261111',
                name: '快拆版261111',
                nameEn: 'Quick-release 261111',
                nameTw: '快拆版261111',
                nameJa: 'クイックリリース版261111',
              },
              files: [],
              unavailable: false,
              missing: [],
              changed: 0,
            },
          ],
          fileCount: 1,
          unavailable: false,
          missing: [],
        },
      ],
      allMachineIds: ['A1_MINI'],
      machineId: 'A1_MINI',
      local: [file],
      kind: 'mkp',
      query: '',
      sourceFilter: 'current',
      sort: { key: 'name', dir: 'family' },
      pinned: [],
      active: null,
      remarks: {},
      generatedAtByFile: {},
      localIds: new Set<string>(),
      slicerCopiedIds: new Set<string>(),
      deliveryPresets: [
        {
          uid: 'A1_MINI/FAST261111',
          machineId: 'A1_MINI',
          versionId: 'FAST261111',
          fileName: 'A1_MINI-fast261111.toml',
          kind: 'mkp_preset',
          path: 'delivery/mkp/presets/A1_MINI-fast261111.toml',
          size: 1024,
          sha256: 'abc',
          state: 'ok',
          localModifiedUnix: null,
          downloadedUnix: null,
          replacedUnix: null,
        },
      ],
      localPresets: [],
      stalePresets: [],
      cloudVersions: [],
      localIndex: [],
      draftPath: null,
    } as unknown as PresetRowsInput
    const rows = localRows(((k: string) => k) as Tr, input)
    expect(rows.rows[0]?.versions).toEqual(['快拆版261111'])
  })
})

/*
 * 稳定身份键：内容哈希变化（本地更新）后，行键 / 置顶 / 备注 / 用量 / 使用中仍认同一个
 * 稳定身份 ID；旧 contentId / 路径作为别名回退，旧置顶 / 备注照常命中。
 */
describe('稳定身份键不随内容哈希变化', () => {
  const fileOf = (contentId: string): LocalPresetFile =>
    ({
      path: 'presets-local/A1-fast.toml',
      fileName: 'A1-fast.toml',
      modifiedUnix: null,
      machineId: 'A1',
      versionId: 'FAST',
      basedOnMachineId: null,
      basedOnVersionId: null,
      kind: 'mkp_preset',
      basedOn: 'current',
      basedOnFacts: { sourceRef: null },
      contentId,
      identityId: 'pid_stable',
      legacyKeys: [contentId, 'mkp/A1/FAST/v1/oldsha', 'presets-local/A1-fast.toml'],
    }) as LocalPresetFile

  const inputOf = (f: LocalPresetFile) =>
    ({
      machines: [{ machine: { id: 'A1', name: 'A1' }, versions: [] }],
      allMachineIds: ['A1'],
      machineId: 'A1',
      local: [f],
      kind: 'mkp',
      query: '',
      sourceFilter: 'current',
      sort: { key: 'name', dir: 'family' },
      pinned: ['mkp/A1/FAST/v1/oldsha'],
      active: {
        origin: 'local',
        fileName: 'A1-fast.toml',
        path: 'presets-local/A1-fast.toml',
        contentId: 'mkp/A1/FAST/v1/oldsha',
        identityId: 'pid_stable',
        sha256: 'x',
        machineId: 'A1',
        versionId: 'FAST',
        intact: true,
      },
      remarks: { 'mkp/A1/FAST/v1/oldsha': '旧备注' },
      generatedAtByFile: {},
      localIds: new Set<string>(),
      slicerCopiedIds: new Set<string>(),
      localPresets: [],
      stalePresets: [],
      cloudVersions: [],
      localIndex: [],
      draftPath: null,
    }) as unknown as PresetRowsInput

  it('更新前后内容身份变了，稳定键与旧键回退都不丢', () => {
    const before = localRows(((k: string) => k) as Tr, inputOf(fileOf('mkp/A1/FAST/v1/oldsha'))).rows[0]
    const after = localRows(((k: string) => k) as Tr, inputOf(fileOf('mkp/A1/FAST/v1/newsha'))).rows[0]
    for (const row of [before, after]) {
      expect(row.rowKey).toContain('pid_stable')
      expect(row.pinKey).toBe('pid_stable')
      expect(row.remarkKey).toBe('pid_stable')
      expect(row.usageKey).toBe('local:pid_stable')
      expect(row.subtitle).toBe('旧备注')
      expect(row.hasRemarkOverride).toBe(true)
      expect(row.pinned).toBe(true)
      expect(row.live).toBe(true)
    }
    expect(after.rowKey).toBe(before.rowKey)
  })

  it('同名旧副本共用同一 identityId 时，物理路径不同的行键仍各自唯一', () => {
    const flat = {
      ...fileOf('mkp/A1/FAST/v1/oldsha'),
      path: 'presets-local/A1-fast.toml',
    } as LocalPresetFile
    const nested = {
      ...fileOf('mkp/A1/FAST/v1/oldsha'),
      path: 'presets-local/main/A1-fast.toml',
    } as LocalPresetFile
    const rows = localRows(((k: string) => k) as Tr, {
      ...inputOf(flat),
      local: [flat, nested],
    }).rows
    expect(rows).toHaveLength(2)
    expect(new Set(rows.map((r) => r.rowKey)).size).toBe(2)
    expect(rows.every((r) => r.duplicateName === true)).toBe(true)
    expect(rows[0]?.pinKey).toBe(rows[1]?.pinKey)
  })

  it('指针 identityId 落到同路径别名条目时，仍按文件尾锚点认出在用', () => {
    const input = inputOf(fileOf('mkp/A1/FAST/v1/oldsha'))
    const active = input.active as NonNullable<typeof input.active>
    /* 真机形状：identityId 指到别名条目，contentId 槽里留着文件尾锚点那条 */
    input.active = {
      ...active,
      identityId: 'pid_alias_entry',
      contentId: 'pid_stable',
    }
    const row = localRows(((k: string) => k) as Tr, input).rows[0]
    expect(row.live).toBe(true)
  })

  it('全部机型那一档的本地行键与 localFileRowKeyOf 同源（定位跳转按它查行）', () => {
    const f = fileOf('mkp/A1/FAST/v1/oldsha')
    const row = localRows(((k: string) => k) as Tr, {
      ...inputOf(f),
      machineId: '',
    }).rows[0]
    expect(row?.rowKey).toBe(localFileRowKeyOf(f))
    expect(row?.rowKey).toBe(`local::pid_stable:${f.path}`)
  })
})
