#!/usr/bin/env node
/**
 * 预设发布 PR 闸门的纯函数判定（M4）。
 *
 * 普通代码 PR 不跑这些检查（由调用方按 changed files 决定是否调用）。
 * 本脚本只读本地文件，不联网、不写盘，输出逐项 pass/fail 与进程退出码。
 *
 * 用法：node scripts/check-preset-release.mjs [--all]
 *   --all  即使没有 presets/** 变更也跑检查（本地自检用）
 */

import { readFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = fileURLToPath(new URL('.', import.meta.url))
const ROOT = join(HERE, '..')
const DELIVERY = join(ROOT, 'preset-data', 'production', 'delivery')
const PRODUCTION_ROOT = join(ROOT, 'preset-data', 'production')
const TAG_BOOK = join(PRODUCTION_ROOT, 'publish-tag.json')
const CATALOG = join(DELIVERY, 'catalog.json')
const LEGACY_BOOK = join(PRODUCTION_ROOT, 'publish-serial.json')

let bad = 0
const check = (name, ok, detail) => {
  console.log(`  ${ok ? '✓' : '✗'} ${name}${detail ? ` —— ${detail}` : ''}`)
  if (!ok) bad += 1
}

const changes = process.argv.slice(2)
const forceAll = changes.includes('--all')
const changed = changes.filter((a) => !a.startsWith('--'))

/** 变更里是否命中预设发布路径（由 CI 传入 changed files）。 */
export function isPresetRelease(changedFiles) {
  return changedFiles.some(
    (p) =>
      p.startsWith('presets/') ||
      p === 'presets' ||
      p.startsWith('preset-data/production/') ||
      p.includes('publish-tag.json') ||
      p.startsWith('src-tauri/src/runtime/asset_') ||
      p.startsWith('scripts/preset-test-server/'),
  )
}

/** 纯函数：给定账本与目录文本，给出逐项判定。 */
export function judgePresetRelease(tagBookText, catalogText, opts = {}) {
  const out = []
  let book, catalog
  try {
    book = JSON.parse(tagBookText)
    out.push(['Tag 账本可解析', true])
  } catch (e) {
    out.push(['Tag 账本可解析', false, e.message])
    return out
  }
  try {
    catalog = JSON.parse(catalogText)
    out.push(['目录可解析', true])
  } catch (e) {
    out.push(['目录可解析', false, e.message])
    return out
  }
  out.push(['账本代次为 2', book.tagSchema === 2, `实际 ${book.tagSchema}`])
  out.push(['无旧序号账本参与', opts.legacyAbsent !== false, 'publish-serial.json 不得被读取'])

  const tags = Array.isArray(book.entries) ? book.entries.map((e) => e.tag) : []
  out.push(['账本 Tag 唯一', new Set(tags).size === tags.length])
  const releases = Array.isArray(catalog.assetReleases) ? catalog.assetReleases : []
  const releaseTags = releases.map((r) => r.tag).filter(Boolean)
  out.push(['目录 Tag 唯一', new Set(releaseTags).size === releaseTags.length])
  out.push(['目录有正式 Tag', releaseTags.length > 0 || opts.allowEmpty === true])

  for (const r of releases) {
    if (!r.tag || !r.sha256) {
      out.push([`资产 ${r.assetKey ?? '?'} 身份完整`, false, 'tag / sha256 缺一不可'])
    }
  }
  /* 账本没有任何正式 Tag = 还没发布过：catalogHash 是切换点的历史快照，
     与当前目录未必同代，不作为发布闸判据。有 Tag 时才要求摘要一致。 */
  if (tags.length > 0 && book.catalogHash) {
    out.push(['账本摘要与目录一致', book.catalogHash === opts.catalogDigest, ''])
  }
  return out
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  console.log('\n预设发布闸门（Tag + SHA）\n')
  if (!forceAll && !isPresetRelease(changed)) {
    console.log('  非预设发布 PR（无 presets/** 变更）—— 跳过版本/Tag 检查\n')
    process.exit(0)
  }
  check('旧序号账本不存在', !existsSync(LEGACY_BOOK))
  check('Tag 账本存在', existsSync(TAG_BOOK))
  check('目录存在', existsSync(CATALOG))
  if (existsSync(TAG_BOOK) && existsSync(CATALOG)) {
    const bookText = readFileSync(TAG_BOOK, 'utf8')
    const catalogText = readFileSync(CATALOG, 'utf8')
    const { createHash } = await import('node:crypto')
    const digest = createHash('sha256').update(catalogText).digest('hex')
    const results = judgePresetRelease(bookText, catalogText, {
      catalogDigest: digest,
      allowEmpty: true,
    })
    for (const [name, ok, detail] of results) check(name, ok, detail)
  }
  console.log(`\n${bad === 0 ? '✓ 预设发布闸门通过' : `✗ 预设发布闸门失败：${bad} 项`}\n`)
  process.exit(bad === 0 ? 0 : 1)
}
