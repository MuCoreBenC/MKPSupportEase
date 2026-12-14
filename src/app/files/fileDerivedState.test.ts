import { describe, expect, it } from 'vitest'
import type { CatalogAsset, RuntimeCatalogFile } from '../../api/contract'
import { deriveManagedFileRow, sizeTextOf } from './fileDerivedState'

const file = (extra: Partial<RuntimeCatalogFile> = {}): RuntimeCatalogFile => ({
  kind: 'model',
  fileName: 'MKP_support_test_models.3mf',
  path: 'assets/models/MKP_support_test_models.3mf',
  machineId: '',
  versionId: '',
  sha256: 'abc',
  size: 1024,
  ...extra,
})

const assets: CatalogAsset[] = [
  { id: 'test', type: 'model', name: '测试模型', path: 'models/MKP_support_test_models.3mf', delivery: 'download' },
]

describe('文件管理派生', () => {
  it('模型没下载时给出下载动作，不显示开发/正式差别', () => {
    const row = deriveManagedFileRow({
      file: file(),
      assets,
      downloaded: new Set(),
      stale: new Set(),
      readyModels: new Set(),
      sourceVersionOf: () => null,
    })
    expect(row.kind).toBe('model')
    expect(row.localState).toBe('missing')
    expect(row.action).toBe('download')
    expect(row.stateKey).toBe('files.state.missing')
  })

  it('模型已有缓存时给出打开动作', () => {
    const row = deriveManagedFileRow({
      file: file(),
      assets,
      downloaded: new Set([file().fileName]),
      stale: new Set(),
      readyModels: new Set([file().fileName]),
      sourceVersionOf: () => null,
    })
    expect(row.localState).toBe('present')
    expect(row.action).toBe('open')
    expect(row.assetName).toBe('测试模型')
  })

  it('预设文件不一致时给出更新动作', () => {
    const preset = file({ kind: 'mkp_preset', fileName: 'A1-standard.toml', path: 'delivery/mkp/presets/A1-standard.toml' })
    const row = deriveManagedFileRow({
      file: preset,
      assets: [],
      downloaded: new Set(),
      stale: new Set([preset.fileName]),
      readyModels: new Set(),
      sourceVersionOf: () => '0.0.20.8',
    })
    expect(row.kind).toBe('preset')
    expect(row.localState).toBe('stale')
    expect(row.action).toBe('download')
    expect(row.sourceVersion).toBe('0.0.20.8')
  })

  it('字节大小按人读单位显示', () => {
    expect(sizeTextOf(512)).toBe('512 B')
    expect(sizeTextOf(1536)).toBe('1.5 KB')
  })
})
