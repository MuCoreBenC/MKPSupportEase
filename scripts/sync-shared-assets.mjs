/**
 * 从唯一人工源同步共享资产到正式交付空间。
 *
 * 交付空间只有 production 一个（分支即隔离）。同步两件事：
 *   1. 共享资产（模型 / 图标 / BBS 配置 / 引导图）的目录条目与清单；
 *   2. 完整交付 catalog + 它登记的预设字节 —— 客户端换源后从这一份读机型 / 参数 / 预设。
 *
 * 唯一人工源是 `presets/`：catalog 由 `presets generate` / `gen-catalog` 生成，
 * 预设字节是 `presets/delivery/mkp/presets/*.toml`。这里只同步，不生成。
 */
import { existsSync, copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { DATA_SPACES, syncSharedAssets } from './lib/shared-assets.mjs'

const root = process.cwd()

const SHARED_KINDS = new Set(['model', 'icon', 'guide', 'bbs_config'])

/**
 * 把完整交付 catalog 的「非共享资产」部分（预设 / 机型 / 参数 / 规则）并入 production，
 * 并复制预设字节。共享资产条目由 syncSharedAssets 写（remoteRoot=repo），这里不碰。
 * 全流程一次读、一次写，不依赖 production catalog 的当前状态。
 */
function syncDelivery() {
  const source = join(root, 'presets', 'delivery')
  const target = join(root, 'preset-data', 'production', 'delivery')
  const fullRel = join(source, 'catalog.json')
  const targetRel = join(target, 'catalog.json')
  if (!existsSync(fullRel)) throw new Error(`完整交付 catalog 不存在：${fullRel}`)
  const full = JSON.parse(readFileSync(fullRel, 'utf8'))
  const current = existsSync(targetRel) ? JSON.parse(readFileSync(targetRel, 'utf8')) : {}

  /* 共享资产条目：优先用当前 catalog 里 syncSharedAssets 写的 remoteRoot=repo 版本；
     没有就用完整 catalog 的（首次迁移时）——这两种都满足闸的判据。 */
  const shared = (current.files ?? []).filter((f) => f?.remoteRoot === 'repo' && SHARED_KINDS.has(f?.kind))
  const sharedFromFull = (full.files ?? []).filter((f) => SHARED_KINDS.has(f?.kind))
  const sharedFiles = shared.length > 0 ? shared : sharedFromFull
  const presetFiles = (full.files ?? []).filter((f) => f?.kind === 'mkp_preset')

  const catalog = {
    ...current,
    ...Object.fromEntries(
      Object.entries(full).filter(([k]) => k !== 'files' && k !== 'sourceChannel'),
    ),
    files: [...sharedFiles, ...presetFiles],
    sourceChannel: 'official',
  }
  writeFileSync(targetRel, `${JSON.stringify(catalog, null, 2)}\n`)

  let copied = 0
  for (const f of presetFiles) {
    const rel = String(f.path ?? '').replace(/^delivery\//, '')
    const from = join(source, rel)
    const to = join(target, rel)
    if (!existsSync(from)) throw new Error(`catalog 登记的预设文件不存在：${from}`)
    mkdirSync(dirname(to), { recursive: true })
    copyFileSync(from, to)
    copied += 1
  }
  return copied
}

for (const space of DATA_SPACES) {
  const result = syncSharedAssets(root, space)
  const summary = Object.entries(result.byKind)
    .filter(([, n]) => n > 0)
    .map(([kind, n]) => `${kind} ${n}`)
    .join('、')
  console.log(`✓ ${space}: 同步 ${result.count} 项（${summary}）`)
}
const presets = syncDelivery()
console.log(`✓ production: 同步完整 catalog + ${presets} 份预设`)
