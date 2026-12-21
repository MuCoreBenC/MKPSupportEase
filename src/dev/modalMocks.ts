/*
 * 模态框开发预览用的最小假数据（只给 `/?modal=` 用）。
 *
 * `param-sync` 那些场景要看的是**版面**：三组怎么分、参数很多时怎么滚、0 项时那颗
 * 「应用本版」长什么样。数据从真实注册表快照摊出来（字段名 / 单位是真的），
 * 值是为了看清左右两栏造的，不落盘、不接后端。
 */
import type { ParamSyncEntry, PresetParamSync } from '../api/contract'
import { catalogRegistry } from '../api/mockServer/params'
import type { ParamDef } from '../app/params/useParams'
import type { FieldSchema } from '../components/field'

const defs = catalogRegistry().params

/** 与 ParamSyncModal 里同一组「不替用户勾」的键，mock 也照这个分组 */
const NEVER_KEYS = ['toolhead.offset.x', 'toolhead.offset.y', 'toolhead.offset.z', 'toolhead.speed_limit']

/** 只给 valueText 用得到的那几格；不伪造整份 ParamDef */
export const paramSyncDefOf = (key: string): ParamDef | undefined => {
  const d = defs.find((x) => x.key === key)
  if (d === undefined) return undefined
  return {
    key: d.key,
    label: d.label,
    unit: d.unit ?? undefined,
    field: { step: 0.05 } as unknown as FieldSchema,
  } as unknown as ParamDef
}

const row = (
  key: string,
  opts: { pending?: boolean; conflict?: boolean; decided?: ParamSyncEntry['decided'] },
): ParamSyncEntry => ({
  key,
  /* 每一行都给当前值：这样能看清"没冲突也显示本地值"，不是只有冲突项才露出来 */
  local: opts.conflict === true ? '15' : '10',
  baselineOld: '10',
  cloudNew: '12',
  origin: null,
  pending: opts.pending ?? false,
  conflict: opts.conflict ?? false,
  decided: opts.decided ?? null,
})

const base = {
  path: 'presets-local/A1/FAST260326/feat-preset-versioning-rework/A1-fast260326.toml',
  fileName: 'A1-fast260326.toml',
  machineId: 'A1',
  versionId: 'FAST260326',
  cloudFileName: 'A1-fast260326.toml',
  basedOnReleaseTime: '2026-12-14T14:32:00Z',
  basedOnReleaseVersion: '0.0.20.7',
  currentReleaseTime: '2026-12-16T14:52:00Z',
  currentReleaseVersion: '0.0.20.8',
  cloudReady: true,
  ownAttribution: false,
  versionAdvanced: true,
}

/** 参数很多：三组都在，列表自己滚，底栏两颗按钮 */
export const paramSyncMany: PresetParamSync = (() => {
  const pool = defs.filter((d) => !NEVER_KEYS.includes(d.key)).map((d) => d.key)
  const entries: ParamSyncEntry[] = [
    ...pool.slice(0, 18).map((key) => row(key, { pending: true })),
    ...pool.slice(18, 26).map((key) => row(key, { pending: true, conflict: true })),
    ...NEVER_KEYS.filter((key) => defs.some((d) => d.key === key)).map((key) =>
      row(key, { pending: true }),
    ),
    ...pool.slice(26, 32).map((key) => row(key, { decided: 'adopt' })),
  ]
  return { ...base, entries, pendingCount: entries.filter((e) => e.pending).length }
})()

/** 0 项待处理：看新文案 + 可点开的变化概览 + 只留一颗「应用本版」 */
export const paramSyncZero: PresetParamSync = {
  ...base,
  currentReleaseTime: '2026-11-30T21:36:00Z',
  entries: [],
  pendingCount: 0,
  /* 「说明与字段」展开要看什么：注释改动 + 新增字段各摆两条 */
  notes: {
    comments: [
      {
        key: defs[0]?.key ?? 'toolhead.offset.x',
        before: '挤出头相对喷嘴的距离',
        after: '挤出头到喷嘴的高度差（正值抬高）',
      },
      {
        key: defs[1]?.key ?? 'toolhead.offset.y',
        before: '回抽长度（旧说明）',
        after: '回抽长度（mm）',
      },
    ],
    addedFields: [defs[2]?.key ?? 'toolhead.speed_limit', defs[3]?.key ?? 'toolhead.offset.z'],
  },
}

/*
 * 单场景预览里那些住在真页面流程中的框：这里只摆一版有代表性的版面，
 * 路径、文件名、数值都是假数据，不接后端、不落盘。
 */
export interface MockSceneRow {
  label: string
  value?: string
  note?: string
  badge?: string
  tone?: 'accent' | 'warn' | 'danger' | 'muted'
}

export interface MockSceneBlock {
  title?: string
  note?: string
  rows?: MockSceneRow[]
  code?: string
}

export interface MockSceneSpec {
  title: string
  subtitle?: string
  size?: 'sm' | 'md' | 'lg'
  lead?: string
  blocks: MockSceneBlock[]
  footer?: string[]
}

const MOCK_SCENES: Record<string, MockSceneSpec> = {
  'export-report': {
    title: '导出执行报告',
    subtitle: '帕姆_20261011142431',
    lead: '三件套原样复制出去；归档里缺的那份照实标出。',
    blocks: [
      {
        title: '文件清单',
        rows: [
          { label: '原始 3MF', value: '帕姆.3mf', badge: '在盘上', tone: 'accent' },
          { label: '处理后文件', value: '帕姆.gcode', badge: '在盘上', tone: 'accent' },
          { label: '执行元数据', value: '帕姆_meta.json', badge: '在盘上', tone: 'accent' },
          { label: '网页报告', value: 'report.html', badge: '不导出', tone: 'muted' },
        ],
      },
      { title: '保存位置', note: '/Users/wzy/Desktop/帕姆_20261011142431.zip' },
    ],
    footer: ['取消', '确认导出'],
  },
  'snapshot-params': {
    title: '快照参数',
    subtitle: 'A1_MINI-fast.toml · 2026-12-16 14:52',
    lead: '切片那一刻的两份原文：预设参数与 IR 终态。',
    blocks: [
      {
        title: '预设参数',
        rows: [
          { label: 'toolhead.offset.z', value: '0.20 mm' },
          { label: 'toolhead.speed_limit', value: '180 mm/s' },
          { label: 'temperature.nozzle', value: '220 °C' },
        ],
      },
      {
        title: 'IR 终态',
        code: '{\n  "Nozzle": { "Temperature": 220, "OffsetZ": 0.2 },\n  "Travel": { "Speed": 180 }\n}',
      },
    ],
    footer: ['关闭'],
  },
  'write-back-preset': {
    title: '写回预设',
    subtitle: '调试值 → 本机预设',
    blocks: [
      {
        rows: [
          { label: '目标文件', value: 'A1_MINI-fast.toml' },
          { label: '机型 / 版本', value: 'A1 MINI · FAST261111' },
          { label: '写回项', value: '3 项', badge: '待确认', tone: 'warn' },
        ],
      },
      { note: '写回只会改这几个键，其余原文保持不动。' },
    ],
    footer: ['取消', '写回'],
  },
  'clear-data': {
    title: '清理数据',
    subtitle: '按日期清理执行记录，可保留最近 3 天',
    lead: '不清预设与偏好；清理整个软件的数据在框底二级入口。',
    blocks: [
      {
        rows: [
          { label: '执行记录占用', value: '471.2 MB · 29 条' },
          { label: '保留最近 3 天', value: '开', note: '保留最近 3 个日期目录' },
          { label: '2026-12-20', value: '32.4 MB · 8 条' },
          { label: '2026-12-17', value: '91.8 MB · 9 条' },
        ],
      },
    ],
    footer: ['取消', '清理执行记录'],
  },
  uninstall: {
    title: '卸载 SupportEase',
    lead: '卸载程序本身；用户数据默认保留。',
    blocks: [
      {
        rows: [
          { label: '一并删除用户数据', value: '不勾选', note: '保留预设与日志' },
          { label: '安装目录', value: '/Applications/SupportEase.app' },
        ],
      },
    ],
    footer: ['取消', '卸载'],
  },
  'picker-drawer': {
    title: '选择预设',
    subtitle: '按机型分组 · 当前 A1 MINI',
    size: 'lg',
    blocks: [
      {
        title: 'A1 MINI',
        rows: [
          { label: 'FAST261111', value: 'A1_MINI-fast.toml', badge: '使用中', tone: 'accent' },
          { label: 'BALANCED261011', value: 'A1_MINI-balanced.toml' },
          { label: 'FAST260326', value: 'A1_MINI-old.toml', badge: '旧版', tone: 'warn' },
        ],
      },
      {
        title: 'P1S',
        rows: [{ label: 'STANDARD261101', value: 'P1S-standard.toml' }],
      },
    ],
    footer: ['关闭'],
  },
  'history-drawer': {
    title: '历史版本',
    subtitle: 'A1_MINI-fast.toml · 5 条',
    size: 'lg',
    blocks: [
      {
        rows: [
          { label: '12-16 14:52', value: '云端 FAST261111', badge: '可回退', tone: 'accent' },
          { label: '12-14 09:31', value: '本地草稿', note: '3 项改动' },
          { label: '12-11 18:04', value: '初始下载' },
        ],
      },
    ],
    footer: ['关闭'],
  },
  'bbs-drawer': {
    title: 'BBS 预设',
    subtitle: '来源：MKP 仓库 · 切片器',
    size: 'lg',
    blocks: [
      {
        rows: [
          { label: '高速 0.2', value: 'MKP · A1 MINI', badge: '已放入', tone: 'accent' },
          { label: '静音 0.12', value: 'Bambu Studio', badge: '可放入', tone: 'muted' },
          { label: '浮雕 0.08', value: 'OrcaSlicer' },
        ],
      },
    ],
    footer: ['关闭'],
  },
  'preset-params': {
    title: '预设内参数页',
    subtitle: 'A1_MINI-fast.toml · 草稿 2 项',
    size: 'lg',
    blocks: [
      {
        title: '挤出头',
        rows: [
          { label: '喷嘴温度', value: '220 °C' },
          { label: 'Offset Z', value: '0.20 mm', badge: '已改', tone: 'warn' },
        ],
      },
      {
        title: '速度',
        rows: [
          { label: '外壁', value: '60 mm/s' },
          { label: '首层', value: '30 mm/s', badge: '已改', tone: 'warn' },
        ],
      },
    ],
    footer: ['放弃', '保存'],
  },
  compare: {
    title: '参数对比',
    subtitle: '旧版 · 云端 · 本地草稿',
    size: 'lg',
    blocks: [
      {
        rows: [
          { label: 'toolhead.offset.z', value: '0.10 → 0.20 mm', badge: '不同', tone: 'warn' },
          { label: 'toolhead.speed_limit', value: '150 → 180 mm/s', badge: '不同', tone: 'warn' },
          { label: 'temperature.nozzle', value: '220 °C', badge: '相同', tone: 'muted' },
        ],
      },
      { note: '勾选要采用的行，取消勾选表示保持本地值。' },
    ],
    footer: ['取消', '应用所选'],
  },
  backup: {
    title: '备份与恢复',
    subtitle: '整库备份',
    blocks: [
      {
        rows: [
          { label: '当前预设', value: '12 份', badge: '会备份', tone: 'accent' },
          { label: '回收站', value: '3 份', badge: '会备份', tone: 'accent' },
          { label: '发布凭据', value: '1 份' },
        ],
      },
      { note: '备份写成一份压缩包，恢复时按整库替换。' },
    ],
    footer: ['取消', '开始备份'],
  },
  editor: {
    title: '编辑预设文件',
    subtitle: 'A1_MINI-fast.toml · 未保存',
    size: 'lg',
    blocks: [
      {
        code: '[toolhead]\noffset_z = 0.20\nspeed_limit = 180\n\n[temperature]\nnozzle = 220',
      },
      { note: '改动只在保存后才写回本机预设。' },
    ],
    footer: ['取消', '保存'],
  },
  'delete-confirm': {
    title: '删除这份预设？',
    lead: '移入回收站后可恢复；参数与历史保留。',
    blocks: [
      { rows: [{ label: 'A1_MINI-fast.toml', value: 'A1 MINI · FAST261111' }] },
    ],
    footer: ['取消', '删除'],
  },
  rename: {
    title: '重命名',
    blocks: [
      {
        rows: [
          { label: '原文件名', value: 'A1_MINI-fast.toml' },
          { label: '新文件名', value: 'A1_MINI-super-fast.toml' },
        ],
      },
    ],
    footer: ['取消', '确定'],
  },
  'import-result': {
    title: '导入完成',
    blocks: [
      {
        rows: [
          { label: '成功', value: '4 份', badge: '完成', tone: 'accent' },
          { label: '跳过', value: '1 份', note: '同名且内容一致' },
          { label: '失败', value: '0 份' },
        ],
      },
    ],
    footer: ['知道了'],
  },
  'import-collision': {
    title: '文件名冲突',
    lead: '本地已有同名预设，选择要保留的那一份。',
    blocks: [
      {
        rows: [
          { label: 'A1_MINI-fast.toml', value: '覆盖本地', badge: '已选', tone: 'accent' },
          { label: 'P1S-standard.toml', value: '跳过这份', badge: '已选', tone: 'muted' },
          { label: 'P1S-silent.toml', value: '两个都留' },
        ],
      },
    ],
    footer: ['取消', '继续导入'],
  },
  viewer: {
    title: '正文查看',
    subtitle: '本地正文 · A1_MINI-fast.toml',
    size: 'lg',
    blocks: [
      {
        code: '# generated by SupportEase\n[toolhead]\noffset_z = 0.20\nspeed_limit = 180\n\n[temperature]\nnozzle = 220\n',
      },
    ],
    footer: ['关闭'],
  },
  rebind: {
    title: '重新绑定上游',
    lead: '把脱离的本地预设重新指向一份云端文件。',
    blocks: [
      {
        rows: [
          { label: '当前来源', value: '无', badge: '已脱离', tone: 'warn' },
          { label: '新来源', value: 'FAST261111 · A1_MINI-fast.toml' },
        ],
      },
    ],
    footer: ['取消', '重新绑定'],
  },
  'taken-import': {
    title: '本地已有同名预设',
    lead: '继续下载会在新目录里安装一份，原文件不动。',
    blocks: [
      { rows: [{ label: '文件名', value: 'A1_MINI-fast.toml' }, { label: '本地路径', value: 'presets-local/A1_MINI/FAST261111/' }] },
    ],
    footer: ['取消', '仍然下载'],
  },
  recovery: {
    title: '回收站',
    subtitle: '3 份可恢复',
    size: 'lg',
    blocks: [
      {
        rows: [
          { label: 'A1_MINI-fast.toml', value: '12-16 14:52', badge: '可恢复', tone: 'accent' },
          { label: 'P1S-standard.toml', value: '12-09 11:20', badge: '可恢复', tone: 'accent' },
          { label: '旧版备份.toml', value: '11-28 17:06', badge: '30 天', tone: 'warn' },
        ],
      },
    ],
    footer: ['关闭'],
  },
  'open-model': {
    title: '打开机型',
    subtitle: 'A1 MINI',
    blocks: [
      {
        rows: [
          { label: 'FAST261111', value: '快速 · 0.20', badge: '使用中', tone: 'accent' },
          { label: 'BALANCED261011', value: '均衡 · 0.16' },
          { label: 'SILENT260901', value: '静音 · 0.12' },
        ],
      },
    ],
    footer: ['取消', '打开'],
  },
  'unsaved-leave': {
    title: '有未保存的改动',
    lead: '离开这一页会丢掉 3 处改动。',
    blocks: [
      {
        rows: [
          { label: 'toolhead.offset.z', value: '0.10 → 0.20 mm' },
          { label: 'toolhead.speed_limit', value: '150 → 180 mm/s' },
          { label: 'temperature.nozzle', value: '215 → 220 °C' },
        ],
      },
    ],
    footer: ['留下', '仍然离开'],
  },
  'preset-switch': {
    title: '切换到另一份预设？',
    lead: '当前预设的改动还没保存。',
    blocks: [
      {
        rows: [
          { label: '当前', value: 'A1_MINI-fast.toml', badge: '草稿 3 项', tone: 'warn' },
          { label: '下一份', value: 'A1_MINI-balanced.toml' },
        ],
      },
    ],
    footer: ['取消', '切换'],
  },
  'tour-layer': {
    title: '新手引导',
    subtitle: '第 2 / 5 步',
    blocks: [
      {
        rows: [
          { label: '1 选择机型', value: '已完成', badge: '完成', tone: 'accent' },
          { label: '2 下载预设', value: '点左侧列表', badge: '当前', tone: 'accent' },
          { label: '3 开始使用', value: '参数页' },
        ],
      },
    ],
    footer: ['上一步', '下一步'],
  },
  'reset-postproc': {
    title: '恢复后处理默认',
    lead: '只重置后处理里的这三项，不动预设参数。',
    blocks: [
      {
        rows: [
          { label: '挤出量系数', value: '1.000', badge: '已改', tone: 'warn' },
          { label: '回抽长度', value: '0.8 mm' },
          { label: '擦料塔', value: '20 mm', badge: '已改', tone: 'warn' },
        ],
      },
    ],
    footer: ['取消', '恢复'],
  },
  'preset-transactions': {
    title: '文件记录',
    subtitle: 'A1_MINI-fast.toml · 共 5 条',
    blocks: [
      {
        title: '2026-12-21 · 3 条',
        rows: [
          { label: '09:40', value: '复制自 A1_MINI-fast261111.toml', badge: '复制', tone: 'accent' },
          { label: '09:10', value: '已采用 2 · 保持 1 · 0.0.20.4 → 0.0.20.6', badge: '更新', tone: 'accent' },
          { label: '08:55', value: '跟随更新 → 暂停云端更新', badge: '暂停更新', tone: 'warn' },
        ],
      },
      {
        title: '2026-12-20 · 2 条',
        rows: [
          { label: '18:30', value: '跟随更新 ← 独立预设', badge: '恢复更新', tone: 'accent' },
          { label: '17:21', value: 'gitee#mu/mkpsupportease@feat/x → github#mu/mkpsupportease@feat/x', badge: '切换来源', tone: 'accent' },
        ],
      },
      { note: '点记录展开详情：更新显示逐项采用/保持，复制与绑定显示来源、上游与 Git 分支。' },
    ],
    footer: ['关闭'],
  },
  'history-snapshots': {
    title: '历史版本',
    subtitle: '云端快照 · 按发布批次',
    size: 'lg',
    blocks: [
      {
        title: '0.0.20-preview.7',
        rows: [
          { label: 'A1_MINI-fast.toml', value: '12-16 14:52', badge: '可下载', tone: 'accent' },
          { label: 'P1S-standard.toml', value: '12-16 14:52', badge: '可下载', tone: 'accent' },
        ],
      },
      {
        title: '0.0.19',
        rows: [
          { label: 'A1_MINI-fast.toml', value: '12-02 10:11', badge: '本机已有', tone: 'muted' },
          { label: 'P1S-standard.toml', value: '12-02 10:11', badge: '本机已有', tone: 'muted' },
        ],
      },
    ],
    footer: ['关闭'],
  },
}

export const mockSceneOf = (id: string): MockSceneSpec | undefined => MOCK_SCENES[id]
