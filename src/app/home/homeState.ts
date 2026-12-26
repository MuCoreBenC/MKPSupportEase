/*
 * 首页主按钮与套餐各行的**唯一状态机**。
 *
 * 事实只有两类：
 *   ① 真值（盘上 / 套餐 / 底账 / 选择）——由各自 IPC 提供，这里只读；
 *   ② 本次尝试的瞬时结果（`failedNames`）——页面内存，换 combo / 重进即失，不落账。
 *
 * 按钮文案、禁用、点击动作、行标签、待下清单**全部从这里派生**，页面不再另判一套。
 * 判定表按序、互斥：
 *
 *   下载进行中                → 「下载中…」        禁用
 *   应用进行中                → 「使用中…」        禁用
 *   选中的副本正在用          → 「使用中」          禁用
 *   选了另一份副本            → 「使用」            目标 = 那份副本
 *   底账正指这个 combo        → 「正在使用」        禁用
 *   判不了 / 套餐没配齐       → 「读取中…」/「预设未配置」 禁用
 *   MKP 这份取回失败          → 「失败」            禁用（没正文就不能用）
 *   套餐里还有没下下来的      → 「下载并使用」      目标 = 缺 ∪ 漂（去重）
 *   只在漂                    → 「更新并使用」      同上
 *   全齐且全新                → 「使用」            本机有副本就只设为使用，否则取回再使用
 *
 * ★ 「下载失败」只标那一行，不改变按钮动词：文件仍不在盘上，按钮就还是「下载并使用」。
 *   失败不常驻：只在本次尝试的内存里，重进页面就没有了。
 */

import type { StringKey } from '../../i18n'

export type FileState = 'ready' | 'stale' | 'missing' | 'failed' | 'unknown'

/** 点主按钮要做什么。只有这三种，页面据此调用，不再自己拼条件 */
export type HomeActionMode = 'none' | 'copy' | 'current' | 'picked'

export interface HomeAction {
  /** 文案键，页面直接 tr() */
  key: StringKey
  disabled: boolean
  mode: HomeActionMode
}

export interface HomeFacts {
  /** 套餐清单。null = 还没拿到；problems 非空 = 套餐事实不完整 */
  files: readonly { kind: string; fileName: string }[] | null
  problems: readonly string[]
  presetFileName: string | null
  /** 已下载 / 漂移两张单子；null = 还没读回来 */
  downloaded: ReadonlySet<string> | null
  stale: ReadonlySet<string> | null
  /** 本机有同名工作副本 */
  localTwin: boolean
  /** 底账正指这个 combo */
  comboApplied: boolean
  /** 用户选了某份本地副本 */
  selectedCustom: boolean
  /** 有选中的副本 */
  hasPicked: boolean
  /** 选中的本地副本正是底账那份（只报状态，不摆能点的「使用」） */
  inUseStatus: boolean
  applying: boolean
  /** 进行中时在做什么：取文件 / 应用（缺省按应用算） */
  applyingStage?: 'download' | 'use'
  /** 本次尝试里取回失败的文件名；不落账、不参与持久状态 */
  failedNames: ReadonlySet<string>
}

export interface HomeView {
  /** 按文件名查任意一份套餐文件的状态（含 MKP 与配套） */
  fileState: (fileName: string) => FileState
  /** 套餐里那份 MKP 的状态 */
  presetFileState: FileState
  /** 配套文件（非 MKP）的行，顺序同套餐清单 */
  companions: { fileName: string; state: FileState }[]
  /** 主按钮：文案键 + 禁用 + 点击动作，三件事一处给全 */
  action: HomeAction
  /** 待下清单：缺 ∪ 漂，按文件名去重（失败仍算缺，所以仍在清单里） */
  todo: string[]
}

/** 已知事实是否够判：套餐 / 两张单子都到齐，且套餐没报不完整 */
function known(facts: HomeFacts): boolean {
  return (
    facts.files !== null &&
    facts.problems.length === 0 &&
    facts.downloaded !== null &&
    facts.stale !== null
  )
}

/**
 * 唯一派生入口。纯函数：同样的事实必得同样的按钮与行状态。
 * 失败只写进 `fileState`，不单独改按钮动词（那正是之前反复出错的地方）。
 */
export function deriveHomeView(facts: HomeFacts): HomeView {
  const ready = known(facts)
  const files = facts.files ?? []
  const downloaded = facts.downloaded ?? new Set<string>()
  const stale = facts.stale ?? new Set<string>()
  const presetFile =
    files.find((file) => file.kind === 'mkp_preset')?.fileName ?? facts.presetFileName

  const fileState = (fileName: string): FileState => {
    if (!ready) return 'unknown'
    if (facts.failedNames.has(fileName)) return 'failed'
    /*
     * MKP 那份的「已下载」= 用户实际拥有的本地预设存在（`localTwin`），
     * 不再拿交付区缓存冒充：删掉本地预设后即使缓存还在，也回到待下载。
     * 缓存只负责让下一次下载 / 使用时少走网络（后端按有效 SHA 复用）。
     */
    if (fileName === presetFile) {
      if (!facts.localTwin) return 'missing'
      if (stale.has(fileName)) return 'stale'
      return 'ready'
    }
    if (stale.has(fileName)) return 'stale'
    if (downloaded.has(fileName)) return 'ready'
    return 'missing'
  }

  const rows = files.map((file) => ({ fileName: file.fileName, state: fileState(file.fileName) }))
  const presetFileState = presetFile === null ? 'unknown' : fileState(presetFile)
  const companions = files
    .filter((file) => file.kind !== 'mkp_preset')
    .map((file) => ({ fileName: file.fileName, state: fileState(file.fileName) }))

  /* 失败的那份仍不在盘上 ⇒ 仍算缺、仍在待下清单里，按钮因此保持「下载并使用」 */
  const todo = [
    ...new Set(
      rows
        .filter((row) => row.state === 'missing' || row.state === 'stale' || row.state === 'failed')
        .map((row) => row.fileName),
    ),
  ]
  const anyMissing = rows.some(
    (row) => row.state === 'missing' || row.state === 'failed',
  )
  const anyStale = rows.some((row) => row.state === 'stale')
  const mkpFailed = presetFile !== null && facts.failedNames.has(presetFile)

  let action: HomeAction
  if (facts.applying) {
    action = {
      key: facts.applyingStage === 'download' ? 'home.action.downloading' : 'home.action.applying',
      disabled: true,
      mode: 'none',
    }
  } else if (facts.inUseStatus) {
    action = { key: 'home.action.inUseStatus', disabled: true, mode: 'none' }
  } else if (facts.selectedCustom) {
    action = { key: 'home.action.use', disabled: !facts.hasPicked, mode: 'picked' }
  } else if (facts.comboApplied) {
    action = { key: 'home.action.inUse', disabled: true, mode: 'none' }
  } else if (!ready && facts.problems.length > 0) {
    action = { key: 'home.action.planMissing', disabled: true, mode: 'none' }
  } else if (!ready) {
    action = { key: 'home.action.loading', disabled: true, mode: 'none' }
  } else if (mkpFailed) {
    action = { key: 'home.action.failed', disabled: true, mode: 'none' }
  } else if (anyMissing) {
    action = { key: 'home.action.downloadUse', disabled: false, mode: 'current' }
  } else if (anyStale) {
    action = { key: 'home.action.updateUse', disabled: false, mode: 'current' }
  } else {
    action = {
      key: 'home.action.use',
      disabled: false,
      mode: facts.localTwin ? 'copy' : 'current',
    }
  }

  return { fileState, presetFileState, companions, action, todo }
}
