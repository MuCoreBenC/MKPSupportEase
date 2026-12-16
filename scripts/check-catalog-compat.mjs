/**
 * 交付 catalog 的后向兼容闸（M1）。
 *
 * 0.0.18 的 Asset 结构体是 deny_unknown_fields；交付面不得出现它不认识的字段。
 * 源台账仍保留 variants，由生成器投影剔除；这里只检查产物，不改文件。
 *
 * 用法：node scripts/check-catalog-compat.mjs
 */
import { readFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'

const ROOT = process.cwd()
const OLD_ASSET_FIELDS = new Set([
  'id',
  'type',
  'machineId',
  'name',
  'path',
  'versionId',
  'slicer',
  'profile',
  'delivery',
  'calibration',
])

const targets = [
  'presets/delivery/catalog.json',
  'src-tauri/src/runtime/catalog.generated.json',
  ...['production', 'development', 'testing'].map((s) =>
    `preset-data/${s}/delivery/catalog.json`
  ),
]

const problems = []
for (const rel of targets) {
  const p = join(ROOT, rel)
  if (!existsSync(p)) {
    problems.push(`${rel}: 文件不存在`)
    continue
  }
  let catalog
  try {
    catalog = JSON.parse(readFileSync(p, 'utf8'))
  } catch (e) {
    problems.push(`${rel}: JSON 读不出来（${e.message}）`)
    continue
  }
  if ((catalog.catalogId != null) !== (catalog.publishSerial != null)) {
    problems.push(`${rel}: catalogId 与 publishSerial 必须同时存在或同时没有（旧端契约）`)
  }
  /* 随包目录是未投影的内核产物，variants 留着是设计；只有交付面要过旧端字段表。 */
  if (!rel.endsWith('catalog.generated.json')) {
    const assets = Array.isArray(catalog.assets) ? catalog.assets : []
    for (const [i, asset] of assets.entries()) {
      for (const key of Object.keys(asset)) {
        if (!OLD_ASSET_FIELDS.has(key)) {
          problems.push(`${rel}: assets[${i}] 含旧端未知字段 ${key}`)
        }
      }
    }
  }
  if (typeof catalog.structureSignature === 'string' && catalog.structureSignature !== '') {
    const rule = (Array.isArray(catalog.compatibilityRules) ? catalog.compatibilityRules : [])
      .find((r) => r.signature === catalog.structureSignature)
    if (rule === undefined) {
      problems.push(`${rel}: 当前结构签名没有 compatibilityRules 登记`)
    } else if (
      typeof rule.previewMinClient !== 'string' ||
      rule.previewMinClient === '' ||
      typeof rule.previewMaxClientExclusive !== 'string' ||
      rule.previewMaxClientExclusive === ''
    ) {
      problems.push(`${rel}: 当前结构签名缺 preview 范围，dev 客户端会回退显示正式范围`)
    }
  }
}

if (problems.length) {
  console.error('✗ catalog 后向兼容闸未通过')
  for (const p of problems) console.error(`  ${p}`)
  process.exit(1)
}
console.log(`✓ catalog 后向兼容闸通过（${targets.length} 份产物，旧端 Asset 字段表 ${OLD_ASSET_FIELDS.size} 项）`)
