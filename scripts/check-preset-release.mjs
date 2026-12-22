#!/usr/bin/env node
/**
 * 预设发布闸（Tag + 账本一致性，只读本地文件）。
 *
 * 口径（2026-12-18 普通同步 / 正式发布分离后）：
 * - 账本自身的结构、Tag 唯一性、条目身份始终检查；
 * - `--strict`（正式发布：`publish-tag.json` 同批变更时由 CI / 发布链路传入）：
 *   账本摘要 `catalogHash` 必须等于当前 `catalog.json` 的摘要；
 * - 不带 `--strict`（普通同步提交的「已生成、未发布」快照）：
 *   允许目录摘要领先账本，只校验账本内部一致（catalogHash 与最新条目摘要一致），
 *   并在输出里标注「目录为未发布生成快照」。不得要求修改 publish-tag / 建正式 Tag。
 *
 * 用法：node scripts/check-preset-release.mjs [--strict]
 *   --all 保留为兼容写法（与不带参数等价：总是执行检查）
 */

import { readFileSync, existsSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = fileURLToPath(new URL('.', import.meta.url))
const ROOT = join(HERE, '..')
const DELIVERY = join(ROOT, 'preset-data', 'production', 'delivery')
const PRODUCTION_ROOT = join(ROOT, 'preset-data', 'production')
const TAG_BOOK = join(PRODUCTION_ROOT, 'publish-tag.json')
const CATALOG = join(DELIVERY, 'catalog.json')
const LEGACY_BOOK = join(PRODUCTION_ROOT, 'publish-serial.json')

/** 变更里是否命中预设发布相关路径（供测试 / 其他脚本使用；CLI 不靠它决定跑不跑）。 */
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

/**
 * 纯函数：给定账本与目录文本，返回 [判据名, 是否通过, 说明] 列表。
 * opts: { catalogDigest, strict, allowEmpty }
 */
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

  const entries = Array.isArray(book.entries) ? book.entries : []
  const tags = entries.map((e) => e.tag)
  out.push(['账本 Tag 唯一', new Set(tags).size === tags.length])

  const releases = Array.isArray(catalog.assetReleases) ? catalog.assetReleases : []
  const releaseTags = releases.map((r) => r.tag).filter(Boolean)
  /* 一个预设批次 tag 下本来就有多份资产（每份一个 assetKey），tag 重复是正常形状；
   * 真正要防的是「同一 (tag, assetKey) 被写两遍」—— 那才是目录被生成坏了。 */
  const identities = releases
    .filter((r) => r.tag)
    .map((r) => `${r.tag}\u0000${r.assetKey ?? ''}`)
  out.push(['目录资产身份唯一', new Set(identities).size === identities.length])
  out.push(['目录有正式 Tag', releaseTags.length > 0 || opts.allowEmpty === true])

  for (const r of releases) {
    if (!r.tag || !r.sha256) {
      out.push([`资产 ${r.assetKey ?? '?'} 身份完整`, false, 'tag / sha256 缺一不可'])
    }
  }

  /*
   * 账本内部一致：catalogHash 应记的是最新一次发布的摘要 ——
   * 预设批次条目的 digest，或最近一条**资源修订**的 digest（资源发布不占预设 Tag）。
   */
  const latest = entries[entries.length - 1]
  const resourceRevisions = Array.isArray(book.resourceRevisions) ? book.resourceRevisions : []
  const latestResource = resourceRevisions[resourceRevisions.length - 1]
  const digests = [latest?.contentDigest, latestResource?.contentDigest].filter(Boolean)
  if (digests.length > 0 && book.catalogHash) {
    const ok = digests.includes(book.catalogHash)
    out.push([
      '账本摘要与最新条目一致',
      ok,
      ok
        ? ''
        : `账本 ${String(book.catalogHash).slice(0, 12)} ≠ 最新发布摘要 ${digests
            .map((d) => String(d).slice(0, 12))
            .join(' / ')}`,
    ])
  }

  /* 账本与当前目录：正式发布必须同代；普通同步允许目录领先账本（已生成未发布）。 */
  if (tags.length > 0 && book.catalogHash && opts.catalogDigest) {
    const same = book.catalogHash === opts.catalogDigest
    if (opts.strict) {
      out.push(['账本摘要与目录一致', same, same ? '' : '正式发布必须账本与目录同代'])
    } else if (same) {
      out.push(['账本摘要与目录一致', true])
    } else {
      out.push([
        '目录为未发布生成快照',
        true,
        `账本 ${String(book.catalogHash).slice(0, 12)} · 目录 ${String(opts.catalogDigest).slice(0, 12)}`,
      ])
    }
  }
  return out
}

function main() {
  const strict = process.argv.includes('--strict')
  const bad = []
  const check = (name, ok, detail) => {
    console.log(`  ${ok ? '✓' : '✗'} ${name}${detail ? ` —— ${detail}` : ''}`)
    if (!ok) bad.push(name)
  }
  console.log('\n预设发布闸（Tag + 账本一致性）\n')
  check('旧序号账本不存在', !existsSync(LEGACY_BOOK))
  check('Tag 账本存在', existsSync(TAG_BOOK))
  check('目录存在', existsSync(CATALOG))
  if (existsSync(TAG_BOOK) && existsSync(CATALOG)) {
    const bookText = readFileSync(TAG_BOOK, 'utf8')
    const catalogText = readFileSync(CATALOG, 'utf8')
    const digest = createHash('sha256').update(catalogText).digest('hex')
    const results = judgePresetRelease(bookText, catalogText, {
      catalogDigest: digest,
      strict,
      allowEmpty: true,
    })
    for (const [name, ok, detail] of results) check(name, ok, detail)
  }
  console.log(
    `\n${bad.length === 0 ? '✓ 预设发布闸通过' : `✗ 预设发布闸失败：${bad.length} 项`}${strict ? '（正式发布口径：账本与目录同代）' : ''}\n`,
  )
  process.exit(bad.length === 0 ? 0 : 1)
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  main()
}
