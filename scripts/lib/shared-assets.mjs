/**
 * 共享交付资产的唯一生成出口。
 *
 * 人工源只有 `presets/assets.toml` + `presets/assets/**`；三个新架构空间
 * （production / development / testing）只写生成物，不反向读取彼此。
 * 当前共享资产是模型：它们走 catalog.files 的固定交付件管道，不进 assetReleases。
 */

import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { basename, dirname, join } from 'node:path'

export const DATA_SPACES = ['production', 'development', 'testing']

const sha256 = (buf) => createHash('sha256').update(buf).digest('hex')
const readJson = (p) => JSON.parse(readFileSync(p, 'utf8'))
const writeJson = (p, value) => {
  mkdirSync(dirname(p), { recursive: true })
  writeFileSync(p, `${JSON.stringify(value, null, 2)}\n`)
}

/** assets.toml 里 type='model' 的人工声明；SHA/size 一律按真实字节算。 */
function modelDeclarations(root) {
  const text = readFileSync(join(root, 'presets', 'assets.toml'), 'utf8')
  const out = []
  for (const block of text.split('[[assets]]').slice(1)) {
    const body = block.split('\n[[assets]]')[0]
    const field = (name) => body.match(new RegExp(`^\\s*${name}\\s*=\\s*'([^']*)'`, 'm'))?.[1] ?? null
    if (field('type') !== 'model') continue
    const path = field('path')
    if (path === null || !path.startsWith('models/')) continue
    const id = field('id')
    const name = field('name')
    if (id === null || name === null) throw new Error(`模型声明缺少 id/name: ${path}`)
    out.push({ id, name, path, calibration: field('calibration') })
  }
  return out
}

/**
 * 从唯一人工源同步模型到一个新架构空间。
 * 返回值只用于命令行摘要；调用方不要拿它做第二次判定。
 */
export function syncSharedAssets(root, space) {
  if (!DATA_SPACES.includes(space)) throw new Error(`未知数据空间: ${space}`)
  const sourceDir = join(root, 'presets', 'assets', 'models')
  const spaceRoot = join(root, 'preset-data', space)
  const delivery = join(spaceRoot, 'delivery')
  const catalogPath = join(delivery, 'catalog.json')
  const manifestPath = join(delivery, 'manifest.json')
  const catalog = readJson(catalogPath)
  const manifest = readJson(manifestPath)

  const generated = modelDeclarations(root).map((decl) => {
    const fileName = basename(decl.path)
    const source = join(sourceDir, fileName)
    if (!existsSync(source)) throw new Error(`模型人工源不存在: presets/assets/models/${fileName}`)
    const bytes = readFileSync(source)
    const relativePath = `assets/models/${fileName}`
    return {
      decl,
      fileName,
      relativePath,
      sha256: sha256(bytes),
      size: bytes.length,
      asset: {
        id: decl.id,
        type: 'model',
        name: decl.name,
        path: decl.path,
        delivery: 'download',
        ...(decl.calibration === null ? {} : { calibration: decl.calibration }),
      },
      file: {
        kind: 'model',
        fileName,
        path: relativePath,
        /* 字节只有一份：远端指向仓库源树，本机仍落到数据空间自己的 assets/models/ */
        remotePath: `presets/assets/models/${fileName}`,
        remoteRoot: 'repo',
        machineId: '',
        versionId: '',
        sha256: sha256(bytes),
        size: bytes.length,
      },
      manifestAsset: {
        id: decl.id,
        resourceType: 'model',
        machineId: '',
        fileName,
        relativePath,
        sha256: sha256(bytes),
        size: bytes.length,
      },
    }
  })

  catalog.assets = [
    ...(catalog.assets ?? []).filter((a) => !(a?.type === 'model' && String(a.path ?? '').startsWith('models/'))),
    ...generated.map((g) => g.asset),
  ]
  catalog.files = [
    ...(catalog.files ?? []).filter((f) => f?.kind !== 'model'),
    ...generated.map((g) => g.file),
  ]
  writeJson(catalogPath, catalog)

  const baseManifest = manifest.manifestVersion === 3
    ? manifest
    : {
        manifestVersion: 3,
        channel: space,
        updated: catalog.sourceUpdatedAt ?? null,
        minimumClient: '0.0.6',
        version: '',
        assets: [],
      }
  baseManifest.assets = [
    ...(baseManifest.assets ?? []).filter(
      (a) => a?.resourceType !== 'model' && !String(a?.relativePath ?? '').startsWith('assets/models/'),
    ),
    ...generated.map((g) => g.manifestAsset),
  ]
  writeJson(manifestPath, baseManifest)

  return { space, models: generated.length, fileNames: generated.map((g) => g.fileName) }
}

