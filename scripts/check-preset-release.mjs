#!/usr/bin/env node
/**
 * 预设发布闸（Tag 账本 + 发布索引完整性，只读）。
 *
 * 口径（2026-12-25 发布索引硬闸）：
 * - 账本自身的结构 / Tag 唯一性 / 条目身份始终检查；
 * - 账本记过发布历史时，目录 `assetReleases` **不得为空**、不得比已发布快照/基线少、
 *   同身份 SHA 不得变；索引相对基线变化时必须同笔改账本（发布事务）或恰好恢复为
 *   已发布快照（合法恢复）；
 * - `--strict`（正式发布：`publish-tag.json` 同批变更）：账本摘要 `catalogHash`
 *   必须等于当前 `catalog.json` 的摘要；非 strict 允许目录领先账本（已生成未发布快照）。
 * - 判据表与 Rust 内核 `src-tauri/src/workbench/app/release_index.rs` 一一对应，
 *   这是免编译镜像，供 Hook / CI 使用。
 *
 * 用法：node scripts/check-preset-release.mjs [--strict] [--base <ref>] [--base-missing]
 *        [--from-index | --rev <sha>]
 *   --from-index 读暂存区字节（pre-commit 用）；--rev <sha> 读被推提交字节（pre-push 用）；
 *   默认读工作树字节。
 *   --base <ref> 取基线提交里的 catalog.json / publish-tag.json 做"不收缩 / 写权限"比较。
 *   --base-missing 基线不可用（新分支等），跳过相对基线比较并明示。
 */

import { execFileSync } from 'node:child_process'
import { readFileSync, existsSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = fileURLToPath(new URL('.', import.meta.url))
const ROOT = join(HERE, '..')
const CATALOG_REL = 'preset-data/production/delivery/catalog.json'
const BOOK_REL = 'preset-data/production/publish-tag.json'
const LEGACY_BOOK_REL = 'preset-data/production/publish-serial.json'
const RELEASE_INDEX_REL = 'preset-data/production/release-index.jsonl'
export const E_RELEASE_INDEX_FILE_001 = 'E_RELEASE_INDEX_FILE_001'
export const E_RELEASE_INDEX_CONFLICT_001 = 'E_RELEASE_INDEX_CONFLICT_001'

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

/* ---------------- 判据辅助（与 Rust release_index.rs 同口径） ---------------- */

function canonical(releases) {
  return (Array.isArray(releases) ? releases : []).filter(
    (r) => !(r && r.assetKind === 'slicer' && String(r.tag ?? '').startsWith('slicer-v')),
  )
}

function keyOf(r) {
  return `${r.tag ?? ''}\u0000${r.assetKey ?? ''}`
}

function labelOf(r) {
  return `${r.tag ?? ''} @ ${r.assetKey ?? ''}`
}

function mapOf(releases) {
  const m = new Map()
  for (const r of releases) m.set(keyOf(r), r)
  return m
}

function statusOf(r) {
  return r?.status ?? 'active'
}

function statusTransitionOk(from, to) {
  if (from === 'active') return to === 'active' || to === 'withdrawn'
  if (from === 'withdrawn') return to === 'withdrawn'
  if (from === 'invalid') return to === 'invalid'
  return true
}

function shortSha(s) {
  return String(s ?? '').slice(0, 12)
}


/* ---------------- release-index.jsonl 真源（与 Rust release_index.rs 同口径） ---------------- */

function stableStringify(value) {
  if (value === null || typeof value !== 'object') return JSON.stringify(value)
  if (Array.isArray(value)) return `[${value.map(stableStringify).join(',')}]`
  const keys = Object.keys(value).sort()
  return `{${keys.map((k) => `${JSON.stringify(k)}:${stableStringify(value[k])}`).join(',')}}`
}

function indexLineError(msg, raw) {
  const err = new Error(msg)
  err.code = E_RELEASE_INDEX_FILE_001
  err.raw = raw
  return err
}

function validateIndexLine(line) {
  if (!line || typeof line !== 'object') return '不是 JSON 对象'
  if (line.schema !== 1) return `不认识的 schema ${line.schema}（只支持 1）`
  if (line.kind !== 'params' && line.kind !== 'resources')
    return `kind 必须是 params / resources，实际 ${line.kind}`
  if (typeof line.publishedAt !== 'string' || !line.publishedAt.trim()) return '缺 publishedAt'
  if (typeof line.commitSha !== 'string') return '缺 commitSha'
  if (line.tag !== undefined && line.tag !== null) {
    if (typeof line.tag !== 'string' || !line.tag.trim()) return 'tag 为空字符串'
  }
  if (!Array.isArray(line.releases)) return 'releases 必须是数组'
  const seen = new Set()
  for (const r of line.releases) {
    if (!r || typeof r !== 'object') return 'releases 里有非对象条目'
    if (typeof r.tag !== 'string' || !r.tag.trim()) return `${r.assetKey ?? '?'} 缺 tag`
    if (typeof r.sha256 !== 'string' || !r.sha256.trim()) return `${labelOf(r)} 缺 sha256`
    const k = keyOf(r)
    if (seen.has(k)) return `行内同一身份重复：${labelOf(r)}`
    seen.add(k)
  }
  return null
}

/** 解析整份 jsonl 文本；空行忽略，坏行带行号与原行抛错。 */
export function parseReleaseIndexLines(text) {
  const out = []
  const rows = String(text ?? '').split(/\r?\n/)
  for (let i = 0; i < rows.length; i += 1) {
    const raw = rows[i]
    if (!raw.trim()) continue
    let line
    try {
      line = JSON.parse(raw.trim())
    } catch (e) {
      throw indexLineError(`release-index.jsonl 第 ${i + 1} 行解析失败：${e.message}`, raw)
    }
    const bad = validateIndexLine(line)
    if (bad) throw indexLineError(`release-index.jsonl 第 ${i + 1} 行解析失败：${bad}`, raw)
    out.push(line)
  }
  return out
}

function indexLineKey(line) {
  return `${line.publishedAt}\u0000${line.tag ?? ''}\u0000${line.kind}\u0000${line.commitSha}\u0000${stableStringify(line)}`
}

function canonicalIndexLines(lines) {
  return [...lines].sort((a, b) => (indexLineKey(a) < indexLineKey(b) ? -1 : indexLineKey(a) > indexLineKey(b) ? 1 : 0))
}

/** 单一派生函数：解析 → canonical 排序 → 同身份合并（同 SHA 取最新行）→ 冲突报错 → 过滤 slicer-v*。 */
export function deriveReleaseIndex(text) {
  const lines = parseReleaseIndexLines(text)
  const sorted = canonicalIndexLines(lines)
  const order = []
  const map = new Map()
  const conflicts = []
  for (const line of sorted) {
    for (const r of canonical(line.releases)) {
      const k = keyOf(r)
      const old = map.get(k)
      if (!old) {
        order.push(k)
        map.set(k, r)
      } else if (old.sha256 !== r.sha256) {
        conflicts.push(
          `${labelOf(r)}：${shortSha(old.sha256)} ↔ ${shortSha(r.sha256)}（${line.commitSha}，publishedAt ${line.publishedAt}）`,
        )
      } else {
        map.set(k, r)
      }
    }
  }
  if (conflicts.length) {
    conflicts.sort()
    const err = new Error(`发布索引文件里同一身份出现不同 SHA（${conflicts.length} 处）`)
    err.code = E_RELEASE_INDEX_CONFLICT_001
    err.detail = [...new Set(conflicts)].join('；')
    throw err
  }
  return order.map((k) => map.get(k))
}

function derivedDiffDetail(derived, current) {
  if (
    derived.length === current.length &&
    derived.every((r, i) => stableStringify(r) === stableStringify(current[i]))
  ) {
    return null
  }
  if (derived.length !== current.length) {
    return `派生 ${derived.length} 条 / 目录现记 ${current.length} 条`
  }
  for (let i = 0; i < derived.length; i += 1) {
    const a = derived[i]
    const b = current[i]
    if (stableStringify(a) === stableStringify(b)) continue
    if (keyOf(a) !== keyOf(b)) return `第 ${i + 1} 条身份不同：派生 ${labelOf(a)} / 目录 ${labelOf(b)}`
    if (a.sha256 !== b.sha256)
      return `${labelOf(a)} 的 SHA 不同：派生 ${shortSha(a.sha256)} / 目录 ${shortSha(b.sha256)}`
    if (statusOf(a) !== statusOf(b))
      return `${labelOf(a)} 的状态不同：派生 ${statusOf(a)} / 目录 ${statusOf(b)}`
    return `第 ${i + 1} 条 ${labelOf(a)} 的其他字段与派生结果不同`
  }
  return '派生结果与目录不同（顺序）'
}

function historyKind(book) {
  return (
    (Array.isArray(book.entries) && book.entries.length > 0) ||
    (Array.isArray(book.resourceRevisions) && book.resourceRevisions.length > 0) ||
    String(book.catalogHash ?? '').trim().length > 0
  )
}

function relevantBookEqual(a, b) {
  return JSON.stringify({
    catalogHash: a?.catalogHash ?? '',
    latestTag: a?.latestTag ?? null,
    entries: a?.entries ?? [],
    resourceRevisions: a?.resourceRevisions ?? [],
  }) ===
    JSON.stringify({
      catalogHash: b?.catalogHash ?? '',
      latestTag: b?.latestTag ?? null,
      entries: b?.entries ?? [],
      resourceRevisions: b?.resourceRevisions ?? [],
    })
}

/**
 * 纯函数：给定账本与目录文本，返回 [判据名, 是否通过, 说明] 列表。
 * opts:
 *   catalogDigest, strict, allowEmpty（兼容保留，已不生效）,
 *   publishedSnapshotReleases: 已发布快照的资产数组；账本有历史时必须提供（null = 定位失败）
 *   historyUnionReleases: 历史各路索引并集；historyConflicts: 历史同身份异 SHA 文本数组
 *   baseCatalogText, baseBookText: 基线提交的文件文本；baseMissing: 跳过基线比较
 */
export function judgePresetRelease(tagBookText, catalogText, opts = {}) {
  const out = []
  const push = (name, ok, detail) => {
    out.push([name, Boolean(ok), ok ? undefined : detail ?? ''])
  }
  let book, catalog
  try {
    book = JSON.parse(tagBookText)
    push('Tag 账本可解析', true)
  } catch (e) {
    push('Tag 账本可解析', false, e.message)
    return out
  }
  try {
    catalog = JSON.parse(catalogText)
    push('目录可解析', true)
  } catch (e) {
    push('目录可解析', false, e.message)
    return out
  }
  push('账本代次为 2', book.tagSchema === 2, `实际 ${book.tagSchema}`)
  push('无旧序号账本参与', opts.legacyAbsent !== false, 'publish-serial.json 不得被读取')

  const entries = Array.isArray(book.entries) ? book.entries : []
  const tags = entries.map((e) => e.tag)
  push('账本 Tag 唯一', new Set(tags).size === tags.length)

  const releases = Array.isArray(catalog.assetReleases) ? catalog.assetReleases : []
  const releaseTags = releases.map((r) => r.tag).filter(Boolean)
  const history = historyKind(book)
  push(
    '索引非空',
    releaseTags.length > 0 || !history,
    `账本已有发布历史（${entries.length} 条 Tag），但目录 assetReleases 为空 —— 发布索引被清掉；运行 presets rebuild-index --check 查看可恢复内容`,
  )

  /* 一个预设批次 tag 下本来就有多份资产（每份一个 assetKey），tag 重复是正常形状；
   * 真正要防的是「同一 (tag, assetKey) 被写两遍」—— 那才是目录被生成坏了。 */
  const identities = releases
    .filter((r) => r.tag)
    .map((r) => `${r.tag}\u0000${r.assetKey ?? ''}`)
  push(
    '目录资产身份唯一',
    new Set(identities).size === identities.length,
    '同一 (tag, assetKey) 写了多次',
  )

  const incomplete = releases
    .filter((r) => !r.tag || !r.sha256)
    .map((r) => `${r.assetKey ?? '?'} ${!r.tag ? '缺 tag' : '缺 sha256'}`)
  push('索引条目完整', incomplete.length === 0, incomplete.join('、'))

  const latestTagOk =
    !history ||
    !book.latestTag ||
    releases.some((r) => r.tag === book.latestTag)
  push(
    'latestTag 有索引条目',
    latestTagOk,
    `账本 latestTag = ${book.latestTag ?? ''}，但资产索引里没有这个 Tag 的条目`,
  )

  const curCanon = canonical(releases)
  const curMap = mapOf(curCanon)

  /* JSONL 真源判据（opts 带 releaseIndexText 时启用；CLI 总是传，纯函数测试可显式传）：
     可解析 / 无冲突 / 派生一致 / 批次 Tag 已入账。 */
  const jsonlProvided = Object.prototype.hasOwnProperty.call(opts, 'releaseIndexText')
  let jsonlLines = null
  let jsonlParseError = null
  let jsonlDerived = null
  let jsonlChanged = false
  if (jsonlProvided) {
    const missingHint =
      '账本已有发布历史，但 release-index.jsonl 缺失或为空 —— 运行 presets rebuild-index --check 查看可恢复内容'
    if (typeof opts.releaseIndexText === 'string') {
      try {
        const parsed = parseReleaseIndexLines(opts.releaseIndexText)
        jsonlLines = parsed
      } catch (e) {
        jsonlParseError = e.raw ? `${e.message}（原行：${e.raw}）` : e.message
      }
    }
    if (jsonlParseError) {
      push('索引文件可解析', false, jsonlParseError)
      push('索引文件无冲突', false, '索引文件解析失败，无法合并')
      push('索引派生一致', false, '索引文件解析失败，无法派生')
    } else if (!jsonlLines) {
      push('索引文件可解析', !history, missingHint)
      push('索引文件无冲突', !history, '缺少 release-index.jsonl')
      push(
        '索引派生一致',
        !history && curCanon.length === 0,
        history ? missingHint : '目录 assetReleases 非空但缺少 release-index.jsonl 真源',
      )
    } else {
      push('索引文件可解析', !(history && jsonlLines.length === 0), missingHint)
      try {
        jsonlDerived = deriveReleaseIndex(opts.releaseIndexText)
        push('索引文件无冲突', true)
        const diff = derivedDiffDetail(jsonlDerived, curCanon)
        push(
          '索引派生一致',
          diff === null,
          diff === null
            ? ''
            : `${diff}；目录必须等于由 release-index.jsonl 派生的结果，运行 presets generate 重算`,
        )
      } catch (e) {
        const detail = e.detail ? `${e.message}（${e.detail}）` : e.message
        push('索引文件无冲突', false, detail)
        push('索引派生一致', false, '索引文件无法派生（先解决冲突/解析失败）')
      }
      const entryTags = new Set((book.entries || []).map((e) => e.tag))
      const missingTags = []
      for (const line of jsonlLines) {
        if (line.kind !== 'params' || !line.tag) continue
        if (!entryTags.has(line.tag)) missingTags.push(line.tag)
      }
      push(
        '索引批次 Tag 已入账',
        missingTags.length === 0,
        `release-index.jsonl 里有账本未记录的批次 Tag：${missingTags.join('、')}（上次发布可能中断，先核对/恢复再发布）`,
      )
    }
  }

  /* 覆盖已发布快照：账本摘要（catalogHash / 条目倒序 / 资源修订倒序）在 git 历史定位到的快照。 */
  if (history) {
    if (!Array.isArray(opts.publishedSnapshotReleases)) {
      push(
        '索引覆盖已发布快照',
        false,
        '账本摘要无法在 git 历史中定位到已发布目录快照（浅克隆请先 fetch 完整历史）',
      )
    } else {
      const snapCanon = canonical(opts.publishedSnapshotReleases)
      const missing = []
      const changed = []
      for (const r of snapCanon) {
        const c = curMap.get(keyOf(r))
        if (!c) missing.push(labelOf(r))
        else if (c.sha256 !== r.sha256)
          changed.push(`${labelOf(r)}：已发布 ${shortSha(r.sha256)} / 当前 ${shortSha(c.sha256)}`)
      }
      const detail = []
      if (missing.length)
        detail.push(`缺少 ${missing.length} 条：${missing.slice(0, 5).join('、')}`)
      if (changed.length)
        detail.push(`${changed.length} 条 SHA 与已发布快照不同：${changed.slice(0, 5).join('、')}`)
      push(
        '索引覆盖已发布快照',
        missing.length === 0 && changed.length === 0,
        detail.join('；'),
      )
    }
  }

  /* 与历史并集无 SHA 冲突（历史同身份异 SHA / 当前改了历史 SHA）。 */
  if (Array.isArray(opts.historyConflicts) && opts.historyConflicts.length > 0) {
    push(
      '索引与历史无 SHA 冲突',
      false,
      `历史各代目录存在同身份不同 SHA：${opts.historyConflicts.slice(0, 3).join('；')}`,
    )
  } else if (Array.isArray(opts.historyUnionReleases)) {
    const unionMap = mapOf(canonical(opts.historyUnionReleases))
    const bad = []
    for (const r of curCanon) {
      const u = unionMap.get(keyOf(r))
      if (u && u.sha256 !== r.sha256)
        bad.push(`${labelOf(r)}：历史 ${shortSha(u.sha256)} / 当前 ${shortSha(r.sha256)}`)
    }
    push(
      '索引与历史无 SHA 冲突',
      bad.length === 0,
      bad.slice(0, 5).join('、'),
    )
  }

  /* 相对基线：不收缩 / 账本不自减 / 写权限。 */
  if (opts.baseMissing === true) {
    push('基线可读', true, undefined)
  } else if (typeof opts.baseCatalogText === 'string') {
    let baseCatalog = null
    try {
      baseCatalog = JSON.parse(opts.baseCatalogText)
    } catch (e) {
      push('基线可读', false, `基线 catalog.json 不可解析：${e.message}`)
    }
    if (baseCatalog) {
      const baseReleases = canonical(baseCatalog.assetReleases)
      const baseMap = mapOf(baseReleases)
      const missing = []
      const shaChanged = []
      const statusBad = []
      for (const r of baseReleases) {
        const c = curMap.get(keyOf(r))
        if (!c) missing.push(labelOf(r))
        else if (c.sha256 !== r.sha256)
          shaChanged.push(`${labelOf(r)}：${shortSha(r.sha256)} → ${shortSha(c.sha256)}`)
        else if (!statusTransitionOk(statusOf(r), statusOf(c)))
          statusBad.push(`${labelOf(r)}：${statusOf(r)} → ${statusOf(c)}`)
      }
      const detail = []
      if (missing.length) detail.push(`比基线少 ${missing.length} 条：${missing.slice(0, 5).join('、')}`)
      if (shaChanged.length)
        detail.push(`${shaChanged.length} 条 SHA 被改：${shaChanged.slice(0, 5).join('、')}`)
      if (statusBad.length)
        detail.push(`${statusBad.length} 条状态被改：${statusBad.slice(0, 5).join('、')}`)
      push(
        '索引相对基线不收缩',
        missing.length === 0 && shaChanged.length === 0 && statusBad.length === 0,
        detail.join('；'),
      )

      /* 账本相对基线不自减 + publishSerial 不回退 */
      if (typeof opts.baseBookText === 'string') {
        let baseBook = null
        try {
          baseBook = JSON.parse(opts.baseBookText)
        } catch (e) {
          push('账本相对基线不自减', false, `基线 publish-tag.json 不可解析：${e.message}`)
        }
        if (baseBook) {
          const problems = []
          const curEntries = Array.isArray(book.entries) ? book.entries : []
          for (const e of baseBook.entries || []) {
            const hit = curEntries.find((x) => x.tag === e.tag)
            if (!hit) problems.push(`Tag ${e.tag} 从账本消失`)
            else if (hit.contentDigest !== e.contentDigest) problems.push(`Tag ${e.tag} 的摘要被改`)
          }
          for (const r of baseBook.resourceRevisions || []) {
            if (!(book.resourceRevisions || []).some((x) => x.contentDigest === r.contentDigest))
              problems.push(`资源修订 ${shortSha(r.contentDigest)} 从账本消失`)
          }
          if (baseBook.latestTag && !curEntries.some((e) => e.tag === baseBook.latestTag))
            problems.push(`latestTag ${baseBook.latestTag} 回退/消失`)
          const bs = baseCatalog.publishSerial
          const cs = catalog.publishSerial
          if (typeof bs === 'number' && typeof cs === 'number' && cs < bs)
            problems.push(`publishSerial 从 ${bs} 回退到 ${cs}`)
          push('账本相对基线不自减', problems.length === 0, problems.join('；'))
        }
      }

      /* jsonl 真源相对基线不收缩（基线没有 jsonl 文件则跳过，旧基线回退靠目录判据）。 */
      if (jsonlProvided && typeof opts.baseReleaseIndexText === 'string') {
        try {
          const baseDerived = deriveReleaseIndex(opts.baseReleaseIndexText)
          const curForJsonl = jsonlDerived || curCanon
          const curJsonlMap = mapOf(curForJsonl)
          const baseJsonlCanon = canonical(baseDerived)
          const baseJsonlMap = mapOf(baseJsonlCanon)
          const missingJ = []
          const shaBadJ = []
          const statusBadJ = []
          for (const r of baseJsonlCanon) {
            const c = curJsonlMap.get(keyOf(r))
            if (!c) missingJ.push(labelOf(r))
            else if (c.sha256 !== r.sha256)
              shaBadJ.push(`${labelOf(r)}：${shortSha(r.sha256)} → ${shortSha(c.sha256)}`)
            else if (!statusTransitionOk(statusOf(r), statusOf(c)))
              statusBadJ.push(`${labelOf(r)}：${statusOf(r)} → ${statusOf(c)}`)
          }
          const detailJ = []
          if (missingJ.length) detailJ.push(`比基线少 ${missingJ.length} 条：${missingJ.slice(0, 5).join('、')}`)
          if (shaBadJ.length) detailJ.push(`${shaBadJ.length} 条 SHA 被改：${shaBadJ.slice(0, 5).join('、')}`)
          if (statusBadJ.length)
            detailJ.push(`${statusBadJ.length} 条状态被改：${statusBadJ.slice(0, 5).join('、')}`)
          push(
            '索引文件相对基线不收缩',
            missingJ.length === 0 && shaBadJ.length === 0 && statusBadJ.length === 0,
            detailJ.join('；'),
          )
          jsonlChanged =
            baseJsonlMap.size !== curJsonlMap.size ||
            [...baseJsonlMap.entries()].some(([k, b]) => {
              const c = curJsonlMap.get(k)
              return !c || c.sha256 !== b.sha256 || statusOf(c) !== statusOf(b)
            })
        } catch (e) {
          push(
            '索引文件相对基线不收缩',
            false,
            `基线 jsonl 无法派生：${e.detail ? `${e.message}（${e.detail}）` : e.message}`,
          )
          jsonlChanged = true
        }
      }

      /* 写权限：索引相对基线变了，必须同笔改账本，或恰好等于已发布快照（合法恢复）。 */
      const curStatusMap = curMap
      const changed =
        baseMap.size !== curStatusMap.size ||
        [...curMap.keys()].some((k) => {
          const b = baseMap.get(k)
          const c = curStatusMap.get(k)
          return !b || b.sha256 !== c.sha256 || statusOf(b) !== statusOf(c)
        }) ||
        [...baseMap.keys()].some((k) => !curMap.has(k)) ||
        jsonlChanged
      if (changed) {
        let baseBook = null
        try {
          baseBook = typeof opts.baseBookText === 'string' ? JSON.parse(opts.baseBookText) : null
        } catch {
          baseBook = null
        }
        const bookChanged = !baseBook || !relevantBookEqual(baseBook, book)
        const catalogEqualsSnapshot = Array.isArray(opts.publishedSnapshotReleases)
          ? (() => {
              const sMap = mapOf(canonical(opts.publishedSnapshotReleases))
              return (
                sMap.size === curStatusMap.size &&
                [...sMap.entries()].every(([k, s]) => {
                  const c = curStatusMap.get(k)
                  return c && c.sha256 === s.sha256 && statusOf(c) === statusOf(s)
                })
              )
            })()
          : false
        const jsonlEqualsSnapshot = !jsonlProvided
          ? true
          : jsonlDerived && Array.isArray(opts.publishedSnapshotReleases)
            ? (() => {
                const sMap = mapOf(canonical(opts.publishedSnapshotReleases))
                const dMap = mapOf(canonical(jsonlDerived))
                return (
                  dMap.size === sMap.size &&
                  [...sMap.entries()].every(([k, s]) => {
                    const d = dMap.get(k)
                    return d && d.sha256 === s.sha256 && statusOf(d) === statusOf(s)
                  })
                )
              })()
            : false
        const equalsSnapshot = catalogEqualsSnapshot && jsonlEqualsSnapshot
        push(
          '索引改动须经发布或合法恢复',
          bookChanged || equalsSnapshot,
          bookChanged
            ? ''
            : '索引相对基线变化，但同笔未改 publish-tag.json、也不等于已发布快照（疑似手改发布索引）',
        )
      }
    }
  } else if (opts.baseMissing !== false) {
    /* 未提供基线：明示跳过（不是通过也不是失败，由调用方保证 hook/CI 会传 --base）。 */
    push('基线可读', true, undefined)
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
    push(
      '账本摘要与最新条目一致',
      ok,
      `账本 ${shortSha(book.catalogHash)} ≠ 最新发布摘要 ${digests.map(shortSha).join(' / ')}`,
    )
  }

  /* 账本与当前目录：正式发布必须同代；普通同步允许目录领先账本（已生成未发布）。 */
  if (tags.length > 0 && book.catalogHash && opts.catalogDigest) {
    const same = book.catalogHash === opts.catalogDigest
    if (opts.strict) {
      push('账本摘要与目录一致', same, same ? '' : '正式发布必须账本与目录同代')
    } else if (same) {
      push('账本摘要与目录一致', true)
    } else {
      push(
        '目录为未发布生成快照',
        true,
        `账本 ${shortSha(book.catalogHash)} · 目录 ${shortSha(opts.catalogDigest)}`,
      )
    }
  }
  return out
}

/* ---------------- CLI：读目标字节 + 收集 git 历史证据 ---------------- */

function git(args, opts = {}) {
  try {
    return execFileSync('git', args, {
      cwd: ROOT,
      encoding: 'utf8',
      maxBuffer: 64 * 1024 * 1024,
      stdio: ['ignore', 'pipe', 'pipe'],
      ...opts,
    })
  } catch {
    return null
  }
}

function sha256(text) {
  return createHash('sha256').update(text).digest('hex')
}

function readTarget(rel, { fromIndex, rev }) {
  if (fromIndex) {
    const out = git(['show', `:${rel}`])
    return out === null ? null : out
  }
  if (rev) {
    const out = git(['show', `${rev}:${rel}`])
    return out === null ? null : out
  }
  const file = join(ROOT, rel)
  return existsSync(file) ? readFileSync(file, 'utf8') : null
}

function isShallow() {
  return (git(['rev-parse', '--is-shallow-repository']) ?? 'false').trim() === 'true'
}

/** 历史各代 catalog.json 快照 → [{ commit, digest, releases }]，按（时间, SHA）升序。 */
function historySnapshots() {
  const log = git(['log', '--all', '--format=%H%x09%ct', '--', CATALOG_REL])
  if (!log) return []
  const commits = []
  for (const line of log.split(/\r?\n/)) {
    const t = line.trim()
    if (!t) continue
    const [sha, ct] = t.split('\t')
    if (sha && sha.length === 40) commits.push({ sha, ct: Number(ct) || 0 })
  }
  commits.sort((a, b) => a.ct - b.ct || a.sha.localeCompare(b.sha))
  const snaps = []
  const seen = new Set()
  for (const { sha } of commits) {
    if (seen.has(sha)) continue
    seen.add(sha)
    const text = git(['show', `${sha}:${CATALOG_REL}`])
    if (text === null) continue
    let catalog
    try {
      catalog = JSON.parse(text)
    } catch {
      continue
    }
    snaps.push({
      commit: sha,
      digest: sha256(text),
      releases: Array.isArray(catalog.assetReleases) ? catalog.assetReleases : [],
    })
  }
  return snaps
}

function mergeHistory(snaps) {
  const order = []
  const map = new Map()
  const conflicts = []
  for (const s of snaps) {
    for (const r of canonical(s.releases)) {
      const k = keyOf(r)
      const old = map.get(k)
      if (!old) {
        order.push(k)
        map.set(k, r)
      } else if (old.sha256 !== r.sha256) {
        conflicts.push(
          `${labelOf(r)}：${shortSha(old.sha256)}（${old.commit_sha ?? ''}） ↔ ${shortSha(r.sha256)}（${s.commit.slice(0, 8)}）`,
        )
      } else {
        map.set(k, r)
      }
    }
  }
  return { releases: order.map((k) => map.get(k)), conflicts }
}

function locatePublished(book, snaps) {
  const byDigest = new Map()
  for (const s of snaps) if (!byDigest.has(s.digest)) byDigest.set(s.digest, s)
  const digests = []
  const add = (d) => {
    const t = String(d ?? '').trim()
    if (t && !digests.includes(t)) digests.push(t)
  }
  add(book.catalogHash)
  for (const e of [...(book.entries || [])].reverse()) add(e.contentDigest)
  for (const r of [...(book.resourceRevisions || [])].reverse()) add(r.contentDigest)
  for (const d of digests) {
    const s = byDigest.get(d)
    if (!s) continue
    if (canonical(s.releases).length === 0) continue
    return { releases: s.releases, digest: d, commit: s.commit }
  }
  return { releases: null, digests, missing: digests.filter((d) => !byDigest.has(d)) }
}

function parseArgs(argv) {
  const out = {
    strict: argv.includes('--strict'),
    fromIndex: argv.includes('--from-index'),
    baseMissing: argv.includes('--base-missing'),
    base: null,
    rev: null,
  }
  const bi = argv.indexOf('--base')
  if (bi >= 0 && argv[bi + 1]) out.base = argv[bi + 1]
  const ri = argv.indexOf('--rev')
  if (ri >= 0 && argv[ri + 1]) out.rev = argv[ri + 1]
  return out
}

function main() {
  const args = parseArgs(process.argv.slice(2))
  const strict = args.strict
  const bad = []
  const check = (name, ok, detail) => {
    console.log(`  ${ok ? '✓' : '✗'} ${name}${detail ? ` —— ${detail}` : ''}`)
    if (!ok) bad.push(name)
  }
  console.log('\n预设发布闸（Tag 账本 + 发布索引完整性）\n')

  const legacyExists = readTarget(LEGACY_BOOK_REL, args) !== null
  check('旧序号账本不存在', !legacyExists)
  const bookText = readTarget(BOOK_REL, args)
  const catalogText = readTarget(CATALOG_REL, args)
  check('Tag 账本存在', bookText !== null)
  check('目录存在', catalogText !== null)

  if (bookText !== null && catalogText !== null) {
    const digest = sha256(catalogText)
    let book = null
    try {
      book = JSON.parse(bookText)
    } catch {
      /* 判据里会报 */
    }
    const releaseIndexText = readTarget(RELEASE_INDEX_REL, args)

    const opts = {
      catalogDigest: digest,
      strict,
      baseMissing: args.baseMissing || !args.base,
      releaseIndexText,
    }
    if (args.base && !args.baseMissing) {
      const baseCatalogText = git(['show', `${args.base}:${CATALOG_REL}`])
      const baseBookText = git(['show', `${args.base}:${BOOK_REL}`])
      const baseReleaseIndexText = git(['show', `${args.base}:${RELEASE_INDEX_REL}`])
      if (baseCatalogText === null) {
        opts.baseMissing = true
      } else {
        opts.baseCatalogText = baseCatalogText
        if (baseBookText !== null) opts.baseBookText = baseBookText
        if (baseReleaseIndexText !== null) opts.baseReleaseIndexText = baseReleaseIndexText
      }
    }

    if (book && historyKind(book)) {
      if (isShallow()) {
        opts.publishedSnapshotReleases = null
        opts.historyUnionReleases = undefined
      } else {
        const snaps = historySnapshots()
        const merged = mergeHistory(snaps)
        const found = locatePublished(book, snaps)
        opts.publishedSnapshotReleases = found.releases
        opts.historyUnionReleases = merged.releases
        opts.historyConflicts = merged.conflicts
      }
    }

    const results = judgePresetRelease(bookText, catalogText, opts)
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
