#!/usr/bin/env node
/**
 * 把一个**显式指定的隔离数据根**（开发/测试用）塞入几份管理元数据缺失的本地种子。
 *
 * - 不默认指向真实用户目录；缺失 --data-root 或命中系统默认 appDataDir 直接拒绝。
 * - 只写 `<data-root>/user/presets-local/**` 与 `<data-root>/run/download-records.json`；
 *   不建 identity 账（让客户端列表自行对账），不写真实用户数据。
 * - 与 development 历史样本（历史弹窗强制下载）互补：下载会写齐新布局/来源记录，
 *   管理元数据缺失只能靠本地种子复现。
 *
 * 真机验证：`--verify-name <名>` 用专门前缀命名测试根（见下），配合
 * `MKP_SUPPORT_EASE_DATA=<测试根>` 启动真 Tauri —— 所有账本（索引 / 下载记录 /
 * 身份账 / 回收站）都落在这一个根里。验证结束用 `--clean --data-root <测试根>`
 * 整根删除，物理隔离、不碰日常预设。
 */
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const args = process.argv.slice(2)
const argValue = (name) => {
  const i = args.indexOf(name)
  return i >= 0 && args[i + 1] ? args[i + 1] : null
}
const dataRootArg = argValue('--data-root')
const force = args.includes('--force')
const clean = args.includes('--clean')
if (!dataRootArg) {
  console.error('用法：node scripts/seed-legacy-samples.mjs --data-root <隔离数据根> [--force]')
  console.error('      node scripts/seed-legacy-samples.mjs --clean --data-root <验证根>')
  console.error('  注意：必须指定隔离目录（例如 .scratch/legacy-sample-root），不得指向真实用户数据根。')
  process.exit(2)
}
const dataRoot = resolve(dataRootArg)

function defaultAppDataRoots() {
  const home = homedir()
  if (process.platform === 'darwin') return [join(home, 'Library/Application Support/SupportEase')]
  if (process.platform === 'win32') {
    return [join(process.env.APPDATA ?? join(home, 'AppData/Roaming'), 'SupportEase')]
  }
  return [join(process.env.XDG_DATA_HOME ?? join(home, '.local/share'), 'SupportEase')]
}
const defaults = defaultAppDataRoots().map((p) => resolve(p))
for (const real of defaults) {
  if (dataRoot === real || dataRoot.startsWith(`${real}/`) || dataRoot.startsWith(`${real}\\`)) {
    console.error(`✗ 拒绝写入系统默认用户数据根：${dataRoot}`)
    console.error('  请用 MKP_SUPPORT_EASE_DATA 或自定义目录启动测试客户端，并指向那个隔离根。')
    process.exit(2)
  }
}
if (dataRoot === resolve(ROOT)) {
  console.error('✗ 数据根不能是仓库根')
  process.exit(2)
}

/* --clean：只删带专门前缀的验证根，整根删除（索引/下载记录/身份账/回收站一起走）。 */
if (clean) {
  const name = dataRoot.split(/[\\/]/).pop() ?? ''
  if (!name.startsWith('supportease-verify-')) {
    console.error(`✗ 拒绝清理：验证根名必须以 supportease-verify- 开头（收到：${name}）`)
    process.exit(2)
  }
  if (!existsSync(dataRoot)) {
    console.log(`· 验证根不存在，无需清理：${dataRoot}`)
    process.exit(0)
  }
  rmSync(dataRoot, { recursive: true, force: true })
  console.log(`✓ 已整根清理验证数据：${dataRoot}`)
  console.log('  索引 / 下载记录 / 身份账 / 回收站 / 预设副本均在该根内，已一并删除；日常预设未受影响。')
  process.exit(0)
}

const userRoot = join(dataRoot, 'user')
const localRoot = join(userRoot, 'presets-local')
if (existsSync(localRoot)) {
  const existing = readdirSync(localRoot)
  if (existing.length > 0 && !force) {
    console.error(`✗ 目标 presets-local 已有文件（${existing.length} 项）：${localRoot}`)
    console.error('  为避免改动已有数据，请换一个空的隔离根，或确认是测试目录后加 --force。')
    process.exit(2)
  }
}
for (const dir of [userRoot, localRoot, join(dataRoot, 'run')]) {
  mkdirSync(dir, { recursive: true })
}

const basePath = join(
  ROOT,
  'preset-data/development/delivery/mkp/presets/A1_MINI-standard.toml',
)
if (!existsSync(basePath)) {
  console.error(`✗ 找不到 development 基准预设：${basePath}`)
  console.error('  先跑一次 node scripts/make-development-snapshot.mjs')
  process.exit(1)
}
const baseText = readFileSync(basePath, 'utf8')
const sha256 = (text) => createHash('sha256').update(Buffer.from(text, 'utf8')).digest('hex')

function provenanceBlock(body) {
  const sha = sha256(body)
  const ref = [
    'kind = "download"',
    'file = "delivery/mkp/presets/A1_MINI-standard.toml"',
    'platform = "github"',
    'repo = "MuCoreBenC/MKPSupportEase"',
    'branch = "feat/preset-versioning-rework"',
    'at = "2026-12-10T00:00:00Z"',
    `sha256 = "${sha}"`,
    'catalog = "support-ease"',
    'channel = "development"',
    'asset_kind = "mkp"',
    'asset_key = "A1_MINI/STANDARD"',
    `release_tag = "test-preset-v0.0.20.6"`,
    `release_version = "0.0.20.6"`,
  ].join('\n')
  return `\n# ===== 来源记录（程序维护；用户编辑不会改动它） =====\n[mkp_source]\nschema = 1\n\n[mkp_source.origin]\n${ref}\n\n[[mkp_source.history]]\n${ref}\n`
}

function writeSeed(rel, text) {
  const abs = join(userRoot, rel)
  mkdirSync(dirname(abs), { recursive: true })
  writeFileSync(abs, text, 'utf8')
  return abs
}

const newDir = 'presets-local/A1_MINI/STANDARD/feat-preset-versioning-rework'
const seeds = [
  {
    key: 'new-layout-no-source',
    rel: `${newDir}/A1_MINI-seed-no-source.toml`,
    text: baseText,
    expect: '无法定位（无来源记录/无身份、无下载记录，不能猜云端对应）',
  },
  {
    key: 'new-layout-ledger-only',
    rel: `${newDir}/A1_MINI-seed-ledger-only.toml`,
    text: baseText,
    record: {
      cloud_file: 'A1_MINI-standard.toml',
      preset_id: 'A1_MINI/STANDARD',
    },
    expect: '替换（可由下载记录恢复云端对应；来源不完整仍走移入回收站并更新）',
  },
  {
    key: 'old-flat-layout',
    rel: 'presets-local/A1_MINI-seed-old-flat.toml',
    text: `${baseText}${provenanceBlock(baseText)}`,
    expect: '替换（旧平铺目录布局；内容兼容也换新目录/新身份）',
  },
  {
    key: 'repairable-metadata',
    rel: `${newDir}/A1_MINI-seed-repairable.toml`,
    text: `${baseText}${provenanceBlock(baseText)}`,
    expect: '普通更新（新布局 + 完整来源；缺下载时间/下载记录/基线在更新时补齐，不替换）',
  },
]

const written = []
for (const seed of seeds) {
  written.push({ key: seed.key, path: writeSeed(seed.rel, seed.text), expect: seed.expect })
}

/* 只给 ledger-only / old-flat / repairable 需要记录映射的种子写下载记录；按 id 幂等。 */
const recordsPath = join(dataRoot, 'run/download-records.json')
let ledger = { schema: 1, records: [] }
if (existsSync(recordsPath)) {
  try {
    ledger = JSON.parse(readFileSync(recordsPath, 'utf8'))
    if (!Array.isArray(ledger.records)) ledger.records = []
  } catch {
    ledger = { schema: 1, records: [] }
  }
}
const ensureRecord = (seedKey, rel, text, cloudFile, presetId, at) => {
  const id = `seed-${seedKey}`
  if (ledger.records.some((r) => r.id === id)) return
  ledger.records.push({
    id,
    kind: 'transaction',
    at,
    path: rel,
    cloud_file: cloudFile,
    preset_id: presetId,
    preset_version: '0.0.20.6',
    release_tag: 'test-preset-v0.0.20.6',
    catalog_id: 'support-ease',
    revision: 'seed',
    published_at: '2026-12-10T00:00:00Z',
    source_channel: 'development',
    source_ref: 'github#MuCoreBenC/MKPSupportEase@feat/preset-versioning-rework',
    content_sha256: sha256(text),
    client_version: '0.0.20-preview.6',
    client_build_kind: 'dev',
    build_fingerprint: null,
    compatibility: null,
    via: 'preset',
    derived_from: null,
  })
}
ensureRecord(
  'new-layout-ledger-only',
  seeds[1].rel,
  baseText,
  'A1_MINI-standard.toml',
  'A1_MINI/STANDARD',
  1796000000,
)
writeFileSync(recordsPath, `${JSON.stringify(ledger, null, 1)}\n`, 'utf8')

console.log(`✓ 已写入隔离数据根：${dataRoot}`)
for (const item of written) {
  console.log(`  - ${item.key}: ${item.path.replace(`${dataRoot}/`, '')} → 预期：${item.expect}`)
}
console.log('启动客户端时请设置 MKP_SUPPORT_EASE_DATA 到同一个隔离数据根；不要在真实用户数据根上运行本脚本。')
