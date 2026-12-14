/**
 * 文件真相源一致性闸。
 *
 * 规则：人工源只有 presets/**；三个新架构空间只放生成物。
 * 任一下载型静态资产的 `catalog.assets[]` 声明必须在同空间 `catalog.files[]` 有条目，
 * 并通过 remoteRoot='repo' + remotePath 指回唯一人工源；SHA/size 也必须来自那一份字节。
 * `manifest.assets[]` 按同一份字节对齐。bundled 资产不进下载管道。
 */

import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { basename, join } from 'node:path'
import { DATA_SPACES, registeredAssetPaths, sharedAssetDeclarations } from './lib/shared-assets.mjs'

const ROOT = process.cwd()
const results = []
const check = (name, ok, detail = '') => results.push({ name, ok: Boolean(ok), detail })
const sha256 = (buf) => createHash('sha256').update(buf).digest('hex')
const readJson = (p) => JSON.parse(readFileSync(p, 'utf8'))
const declarations = sharedAssetDeclarations(ROOT)

for (const d of declarations) {
  check(`人工源存在 ${d.path}`, existsSync(join(ROOT, 'presets', 'assets', d.path)))
}

const walk = (dir, out = []) => {
  if (!existsSync(dir)) return out
  for (const ent of readdirSync(dir)) {
    const p = join(dir, ent)
    if (statSync(p).isDirectory()) walk(p, out)
    else out.push(p)
  }
  return out
}

/* 未登记闸：交付目录里的字节必须在 assets.toml 有条目。
   允许三类非交付稿：.DS_Store、标注源稿（*.anno.json）、guides/source/** 原图。 */
const registered = registeredAssetPaths(ROOT)
for (const file of walk(join(ROOT, 'presets', 'assets'))) {
  const rel = file.slice(join(ROOT, 'presets', 'assets').length + 1)
  if (basename(file) === '.DS_Store' || rel.endsWith('.anno.json') || rel.startsWith('guides/source/')) continue
  check(`资产文件已登记 ${rel}`, registered.has(rel), '加进 presets/assets.toml')
}

for (const space of DATA_SPACES) {
  const root = join(ROOT, 'preset-data', space)
  const delivery = join(root, 'delivery')
  const catalog = readJson(join(delivery, 'catalog.json'))
  const manifest = readJson(join(delivery, 'manifest.json'))
  const files = Array.isArray(catalog.files) ? catalog.files : []

  check(`${space} manifest 是交付清单`, manifest.manifestVersion === 3 && Array.isArray(manifest.assets))
  check(`${space} catalog.files 登记 ${declarations.length} 项共享资产`, files.filter((f) => f.remoteRoot === 'repo').length === declarations.length, `${files.filter((f) => f.remoteRoot === 'repo').length}`)

  for (const d of declarations) {
    const catalogFile = files.find((f) => f.fileName === d.fileName && f.kind === d.kind)
    check(`${space} catalog.files 有 ${d.fileName}`, catalogFile?.path === d.relativePath)
    check(`${space} ${d.fileName} 指向唯一源`, catalogFile?.remoteRoot === 'repo' && catalogFile?.remotePath === `presets/assets/${d.path}`)
    if (catalogFile === undefined) continue
    check(`${space} ${d.fileName} SHA 与唯一源一致`, catalogFile.sha256 === d.sha256, catalogFile.sha256 ?? '')
    check(`${space} ${d.fileName} size 与唯一源一致`, catalogFile.size === d.size, `${catalogFile.size}`)
    const manifestEntry = (manifest.assets ?? []).find((a) => a.relativePath === d.relativePath)
    check(`${space} manifest 有 ${d.fileName}`, manifestEntry !== undefined)
    if (manifestEntry !== undefined) {
      check(`${space} ${d.fileName} manifest SHA 对齐`, manifestEntry.sha256 === d.sha256)
      check(`${space} ${d.fileName} manifest size 对齐`, manifestEntry.size === d.size)
    }
  }

  for (const file of files.filter((f) => f.remoteRoot !== 'repo')) {
    const target = join(root, file.path)
    check(`${space} catalog.files 路径存在 ${basename(file.path)}`, existsSync(target), file.path)
    if (!existsSync(target) || !file.sha256) continue
    check(`${space} catalog.files SHA 真实 ${basename(file.path)}`, sha256(readFileSync(target)) === file.sha256, file.path)
  }

  /* 唯一源纪律：下载型资产不许在数据空间里留下第二份字节 */
  const copied = walk(join(root, 'assets')).filter((p) => basename(p) !== '.gitkeep')
  check(`${space} assets 目录没有下载资产副本`, copied.length === 0, copied.join(','))

  const assetDeclarations = (catalog.assets ?? []).filter(
    (a) => a.delivery === 'download' && ['model', 'icon', 'guide', 'slicerProfile'].includes(a.type),
  )
  check(`${space} catalog.assets 声明 ${declarations.length} 项共享资产`, assetDeclarations.length === declarations.length, `${assetDeclarations.length}`)
  for (const asset of assetDeclarations) {
    const declaredFile = `assets/${asset.path}`
    check(`${space} 下载声明有字节 ${asset.path}`, files.some((f) => f.path === declaredFile), declaredFile)
  }
}

const failed = results.filter((r) => !r.ok)
if (failed.length > 0) {
  console.error(`✗ 文件真相源闸失败（${failed.length}）：`)
  for (const r of failed) console.error(`  - ${r.name}${r.detail === '' ? '' : `：${r.detail}`}`)
  if (failed.some((r) => r.name.includes('catalog.files') || r.name.includes('manifest'))) {
    console.error('')
    console.error('  资产库改了还没同步数据空间：跑 `npm run presets:sync-assets`，再重跑本闸。')
  }
  process.exit(1)
}
console.log(`✓ 文件真相源闸通过：${results.length} 项`)
