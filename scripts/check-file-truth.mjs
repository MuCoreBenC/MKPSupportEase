/**
 * 文件真相源一致性闸。
 *
 * 规则：人工源只有 presets/**；三个新架构空间只放生成物。
 * 任一 catalog.assets[].delivery='download' 的模型必须在同空间 catalog.files[] 有
 * 真实文件、SHA、size；manifest.assets[] 也要按 catalog.files[] 对齐。
 */

import { existsSync, readFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { basename, join } from 'node:path'
import { DATA_SPACES } from './lib/shared-assets.mjs'

const ROOT = process.cwd()
const results = []
const check = (name, ok, detail = '') => results.push({ name, ok: Boolean(ok), detail })
const sha256 = (buf) => createHash('sha256').update(buf).digest('hex')
const readJson = (p) => JSON.parse(readFileSync(p, 'utf8'))
const sourceModels = ['MKP_support_test_models.3mf', 'Precise_Calibration.3mf', 'Precise_Calibration_ext.3mf', 'ZOffset_Calibration.3mf', 'ZOffset_Calibration_ext.3mf', 'Calibration_Combined.3mf']

for (const name of sourceModels) {
  check(`人工源存在 ${name}`, existsSync(join(ROOT, 'presets', 'assets', 'models', name)))
}

for (const space of DATA_SPACES) {
  const root = join(ROOT, 'preset-data', space)
  const delivery = join(root, 'delivery')
  const catalog = readJson(join(delivery, 'catalog.json'))
  const manifest = readJson(join(delivery, 'manifest.json'))

  check(`${space} manifest 是交付清单`, manifest.manifestVersion === 3 && Array.isArray(manifest.assets))
  const files = Array.isArray(catalog.files) ? catalog.files : []
  const modelFiles = files.filter((f) => f.kind === 'model')
  check(`${space} catalog.files 登记 6 个模型`, modelFiles.length === sourceModels.length, `${modelFiles.length}`)

  const modelAssets = (catalog.assets ?? []).filter((a) => a.type === 'model' && a.delivery === 'download')
  check(`${space} catalog.assets 声明 6 个模型`, modelAssets.length === sourceModels.length, `${modelAssets.length}`)

  for (const name of sourceModels) {
    const relative = `assets/models/${name}`
    const source = join(ROOT, 'presets', 'assets', 'models', name)
    const catalogFile = modelFiles.find((f) => f.fileName === name)
    check(`${space} catalog.files 有 ${name}`, catalogFile?.path === relative)
    check(`${space} ${name} 指向唯一源`, catalogFile?.remoteRoot === 'repo' && catalogFile?.remotePath === `presets/assets/models/${name}`)
    if (catalogFile === undefined || !existsSync(source)) continue
    const bytes = readFileSync(source)
    check(`${space} ${name} SHA 与唯一源一致`, catalogFile.sha256 === sha256(bytes), catalogFile.sha256 ?? '')
    check(`${space} ${name} size 与唯一源一致`, catalogFile.size === bytes.length, `${catalogFile.size}`)
    const manifestEntry = (manifest.assets ?? []).find((a) => a.relativePath === relative)
    check(`${space} manifest 有 ${name}`, manifestEntry !== undefined)
    if (manifestEntry !== undefined) {
      check(`${space} ${name} manifest SHA 对齐`, manifestEntry.sha256 === catalogFile.sha256)
      check(`${space} ${name} manifest size 对齐`, manifestEntry.size === bytes.length)
    }
  }

  for (const file of files.filter((f) => f.remoteRoot !== 'repo')) {
    const target = join(root, file.path)
    check(`${space} catalog.files 路径存在 ${basename(file.path)}`, existsSync(target), file.path)
    if (!existsSync(target) || !file.sha256) continue
    check(`${space} catalog.files SHA 真实 ${basename(file.path)}`, sha256(readFileSync(target)) === file.sha256, file.path)
  }

  const assetDeclarations = (catalog.assets ?? []).filter((a) => a.type === 'model' && a.delivery === 'download')
  for (const asset of assetDeclarations) {
    const declaredFile = `assets/${asset.path}`
    check(`${space} 下载声明有字节 ${asset.path}`, files.some((f) => f.path === declaredFile), declaredFile)
  }
}

const failed = results.filter((r) => !r.ok)
if (failed.length > 0) {
  console.error(`✗ 文件真相源闸失败（${failed.length}）：`)
  for (const r of failed) console.error(`  - ${r.name}${r.detail === '' ? '' : `：${r.detail}`}`)
  process.exit(1)
}
console.log(`✓ 文件真相源闸通过：${results.length} 项`)
