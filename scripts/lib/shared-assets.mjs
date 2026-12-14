/**
 * 共享交付资产的唯一生成出口。
 *
 * 人工源只有 `presets/assets.toml` + `presets/assets/**`；三个新架构空间
 * （production / development / testing）只写生成物，不反向读取彼此。
 * 下载型静态资产（模型 / 图标 / BBS 配置 / 引导图）只登记目录条目，字节从仓库唯一源取；
 * `bundled` 图片仍是随包资产，不进下载管道。
 */

import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { basename, dirname, join } from 'node:path'

export const DATA_SPACES = ['production', 'development', 'testing']

/** assets.toml type → catalog.files[].kind */
const FILE_KIND = {
  model: 'model',
  icon: 'icon',
  guide: 'guide',
  slicerProfile: 'bbs_config',
}

const sha256 = (buf) => createHash('sha256').update(buf).digest('hex')
const readJson = (p) => JSON.parse(readFileSync(p, 'utf8'))
const writeJson = (p, value) => {
  mkdirSync(dirname(p), { recursive: true })
  writeFileSync(p, `${JSON.stringify(value, null, 2)}\n`)
}

/** 停用机型的资产不进交付面 —— 与 Rust `Presets::delivery_assets` 同一口径。 */
function deliveryMachineIds(root) {
  const dir = join(root, 'presets', 'machines')
  const ids = new Set()
  for (const name of readdirSync(dir).filter((n) => n.endsWith('.toml'))) {
    const text = readFileSync(join(dir, name), 'utf8')
    const id = text.match(/^\s*id\s*=\s*'([^']+)'/m)?.[1]
    if (id === undefined || /^\s*enabled\s*=\s*false\s*$/m.test(text) === false) ids.add(id)
  }
  return ids
}

/** 启用机型和启用套餐仍在引用的资产 id（小写）。 */
function referencedAssetIds(root, enabledMachines) {
  const out = new Set()
  const pushRefs = (text) => {
    const line = text.match(/^\s*(?:icon|image|imageVariant)\s*=\s*'([^']+)'/gm) ?? []
    for (const ref of line) out.add(ref.match(/'([^']+)'/)?.[1]?.toLowerCase())
    for (const block of text.split('[[bundles]]').slice(1)) {
      const body = block.split('\n[[bundles]]')[0]
      const machine = body.match(/^\s*machineId\s*=\s*'([^']+)'/m)?.[1]
      if (machine !== undefined && !enabledMachines.has(machine)) continue
      const refs = body.match(/^\s*assetRefs\s*=\s*\[([^\]]*)\]/m)?.[1] ?? ''
      for (const ref of refs.match(/'([^']+)'/g) ?? []) {
        out.add(ref.slice(1, -1).toLowerCase())
      }
    }
  }
  for (const name of readdirSync(join(root, 'presets', 'machines')).filter((n) => n.endsWith('.toml'))) {
    const text = readFileSync(join(root, 'presets', 'machines', name), 'utf8')
    const id = text.match(/^\s*id\s*=\s*'([^']+)'/m)?.[1]
    if (id !== undefined && enabledMachines.has(id)) pushRefs(text)
  }
  return out
}

/**
 * assets.toml 里所有进交付面的下载型静态资产。SHA/size 一律按真实字节算；
 * bundled 资产不进这里 —— 它们随程序包走，不应被云端取回。
 */
/** `assets.toml` 登记过的资产路径（含 variants）；未登记文件由文件真相源闸拦。 */
export function registeredAssetPaths(root) {
  const text = readFileSync(join(root, 'presets', 'assets.toml'), 'utf8')
  const out = new Set()
  for (const block of text.split('[[assets]]').slice(1)) {
    const body = block.split('\n[[assets]]')[0]
    const path = body.match(/^\s*path\s*=\s*'([^']*)'/m)?.[1]
    if (path !== undefined) out.add(path)
    const variants = body.match(/^\s*variants\s*=\s*\[([^\]]*)\]/m)?.[1] ?? ''
    for (const ref of variants.match(/'([^']+)'/g) ?? []) {
      out.add(ref.slice(1, -1))
    }
  }
  /* 同一张引导图的压缩 / 渲染派生稿由登记的成品名派生；不在这里逐文件名白名单。
     没有登记的独立文件仍会被文件真相源闸拦下。 */
  for (const path of [...out]) {
    if (!path.startsWith('guides/')) continue
    const stem = path.replace(/(\.rendered(\.frame)?|\.compressed(\.rendered)?)\.webp$/, '')
    if (stem === path) continue
    out.add(`${stem}.rendered.webp`)
    out.add(`${stem}.compressed.webp`)
    out.add(`${stem}.compressed.rendered.webp`)
  }
  return out
}

export function sharedAssetDeclarations(root) {
  const text = readFileSync(join(root, 'presets', 'assets.toml'), 'utf8')
  const enabledMachines = deliveryMachineIds(root)
  const referenced = referencedAssetIds(root, enabledMachines)
  const out = []
  for (const block of text.split('[[assets]]').slice(1)) {
    const body = block.split('\n[[assets]]')[0]
    const field = (name) => body.match(new RegExp(`^\\s*${name}\\s*=\\s*'([^']*)'`, 'm'))?.[1] ?? null
    const type = field('type')
    const kind = type === null ? null : FILE_KIND[type]
    if (kind === null) continue
    if (field('delivery') === 'bundled') continue
    const machineId = field('machineId')
    if (machineId !== null && !enabledMachines.has(machineId) && !referenced.has((field('id') ?? '').toLowerCase())) continue
    const path = field('path')
    if (path === null || path === '') continue
    const id = field('id')
    const name = field('name')
    if (id === null || name === null) throw new Error(`资产声明缺少 id/name: ${path}`)
    const source = join(root, 'presets', 'assets', path)
    if (!existsSync(source)) throw new Error(`资产人工源不存在: presets/assets/${path}`)
    const bytes = readFileSync(source)
    const relativePath = `assets/${path}`
    out.push({
      id,
      type,
      kind,
      name,
      path,
      machineId,
      slicer: field('slicer'),
      profile: field('profile'),
      calibration: field('calibration'),
      fileName: basename(path),
      relativePath,
      sha256: sha256(bytes),
      size: bytes.length,
    })
  }
  return out
}

const assetOf = (d) => ({
  id: d.id,
  type: d.type,
  ...(d.machineId === null ? {} : { machineId: d.machineId }),
  name: d.name,
  path: d.path,
  ...(d.slicer === null ? {} : { slicer: d.slicer }),
  ...(d.profile === null ? {} : { profile: d.profile }),
  ...(d.calibration === null ? {} : { calibration: d.calibration }),
  delivery: 'download',
})

const fileOf = (d) => ({
  kind: d.kind,
  fileName: d.fileName,
  path: d.relativePath,
  /* 字节只有一份：远端指向仓库源树，本机仍落到数据空间自己的 assets/… */
  remotePath: `presets/assets/${d.path}`,
  remoteRoot: 'repo',
  machineId: d.machineId ?? '',
  versionId: '',
  sha256: d.sha256,
  size: d.size,
})

const manifestAssetOf = (d) => ({
  id: d.id,
  resourceType: d.type,
  machineId: d.machineId ?? '',
  fileName: d.fileName,
  relativePath: d.relativePath,
  sha256: d.sha256,
  size: d.size,
})

/**
 * 从唯一人工源同步下载型资产到一个新架构空间。
 * 返回值只用于命令行摘要；调用方不要拿它做第二次判定。
 */
export function syncSharedAssets(root, space) {
  if (!DATA_SPACES.includes(space)) throw new Error(`未知数据空间: ${space}`)
  const spaceRoot = join(root, 'preset-data', space)
  const delivery = join(spaceRoot, 'delivery')
  const catalogPath = join(delivery, 'catalog.json')
  const manifestPath = join(delivery, 'manifest.json')
  const catalog = readJson(catalogPath)
  const manifest = readJson(manifestPath)
  const declarations = sharedAssetDeclarations(root)
  const kinds = new Set(Object.values(FILE_KIND))
  const types = new Set(Object.keys(FILE_KIND))

  catalog.assets = [
    ...(catalog.assets ?? []).filter((a) => !types.has(a?.type)),
    ...declarations.map(assetOf),
  ]
  catalog.files = [
    ...(catalog.files ?? []).filter((f) => !kinds.has(f?.kind)),
    ...declarations.map(fileOf),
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
    ...(baseManifest.assets ?? []).filter((a) => !types.has(a?.resourceType)),
    ...declarations.map(manifestAssetOf),
  ]
  writeJson(manifestPath, baseManifest)

  return {
    space,
    count: declarations.length,
    byKind: Object.fromEntries(
      Object.entries(FILE_KIND).map(([type, kind]) => [
        kind,
        declarations.filter((d) => d.type === type).length,
      ]),
    ),
  }
}
