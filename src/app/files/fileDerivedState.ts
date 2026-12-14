import type { StringKey } from '../../i18n'
import type { CatalogAsset, RuntimeCatalogFile } from '../../api/contract'

export type ManagedFileKind = 'model' | 'preset' | 'asset'
export type ManagedLocalState = 'missing' | 'present' | 'stale' | 'unknown'
export type ManagedFileAction = 'download' | 'open' | 'reveal' | 'none'

/** 文件管理一行的事实与结论：视图只读它，不自己拼状态。 */
export interface ManagedFileRow {
  key: string
  name: string
  assetName: string
  kind: ManagedFileKind
  kindKey: StringKey
  sourceVersion: string | null
  localState: ManagedLocalState
  stateKey: StringKey
  action: ManagedFileAction
  actionKey: StringKey | null
  cloudPath: string
  localPath: string
  sha256: string | null
  size: number
  sizeText: string
  why: { text: StringKey; params?: Record<string, string> } | null
}

export interface ManagedFileInput {
  file: RuntimeCatalogFile
  assets: CatalogAsset[]
  downloaded: Set<string>
  stale: Set<string>
  readyModels: Set<string>
  sourceVersionOf: (file: RuntimeCatalogFile) => string | null
}

const kindOf = (file: RuntimeCatalogFile): ManagedFileKind => {
  if (file.kind === 'model') return 'model'
  if (file.kind === 'mkp_preset' || file.kind === 'slicer_profile' || file.kind === 'bbs_config') return 'preset'
  return 'asset'
}

const KIND_KEY: Record<ManagedFileKind, StringKey> = {
  model: 'files.kind.model',
  preset: 'files.kind.preset',
  asset: 'files.kind.asset',
}

const STATE_KEY: Record<ManagedLocalState, StringKey> = {
  missing: 'files.state.missing',
  present: 'files.state.present',
  stale: 'files.state.stale',
  unknown: 'files.state.unknown',
}

export function sizeTextOf(size: number): string {
  if (size < 1024) return `${size} B`
  if (size < 1024 * 1024) return `${(size / 1024).toFixed(1)} KB`
  return `${(size / 1024 / 1024).toFixed(1)} MB`
}

/** 一行只派生一次：本机状态、动作、说明都从这里出。 */
export function deriveManagedFileRow(input: ManagedFileInput): ManagedFileRow {
  const { file, assets, downloaded, stale, readyModels, sourceVersionOf } = input
  const kind = kindOf(file)
  const asset = assets.find((a) => a.type === 'model' && a.path === `models/${file.fileName}`)
  const localState: ManagedLocalState = (() => {
    if (kind === 'model') {
      if (readyModels.has(file.fileName)) return 'present'
      return downloaded.has(file.fileName) ? 'present' : 'missing'
    }
    if (stale.has(file.fileName)) return 'stale'
    if (downloaded.has(file.fileName)) return 'present'
    return 'missing'
  })()
  const action: ManagedFileAction = (() => {
    if (localState === 'missing' || localState === 'stale') return 'download'
    if (kind === 'model') return 'open'
    if (kind === 'asset') return 'none'
    return 'reveal'
  })()
  const actionKey: StringKey | null = (() => {
    if (action === 'download') return localState === 'stale' ? 'files.action.update' : 'files.action.download'
    if (action === 'open') return 'files.action.open'
    if (action === 'reveal') return 'files.action.reveal'
    return null
  })()
  return {
    key: file.path,
    name: file.fileName,
    assetName: asset?.name ?? (file.machineId || file.versionId || file.kind),
    kind,
    kindKey: KIND_KEY[kind],
    sourceVersion: sourceVersionOf(file),
    localState,
    stateKey: STATE_KEY[localState],
    action,
    actionKey,
    cloudPath: file.remotePath ?? file.path,
    localPath: file.path,
    sha256: file.sha256,
    size: file.size,
    sizeText: sizeTextOf(file.size),
    why:
      localState === 'stale'
        ? { text: 'files.state.staleWhy' }
        : localState === 'missing'
          ? { text: 'files.state.missingWhy' }
          : null,
  }
}
