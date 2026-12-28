#!/usr/bin/env node
/*
 * 校验一条后处理执行记录（五件套）能否复现：
 *   node scripts/kernel-snapshot-verify.mjs <记录目录或 _meta.json 路径或记录 id>
 *
 * 只读：核对 `_meta.json` 里的 SHA-256、内核源码快照包内逐文件哈希、诊断 JSON 哈希与
 * 输入/输出/原件是否逐字节一致。任何一项对不上退出码 1，不猜、不跳过。
 */
import { createHash } from 'node:crypto'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { gunzipSync } from 'node:zlib'

const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex')

function fail(msg) {
  console.error(`✗ ${msg}`)
  process.exitCode = 1
}

function resolveMeta(arg) {
  if (!arg) {
    console.error('用法：node scripts/kernel-snapshot-verify.mjs <记录目录 | _meta.json | 记录 id>')
    process.exit(2)
  }
  const p = resolve(arg)
  if (existsSync(p) && statSync(p).isDirectory()) {
    const metas = readdirSync(p).filter((n) => n.endsWith('_meta.json'))
    if (metas.length === 1) return join(p, metas[0])
    const hit = metas.find((n) => statSync(join(p, n)).isFile())
    return hit ? join(p, hit) : null
  }
  if (existsSync(p)) return p
  /* 记录 id：在仓库根的 gcode_history 镜像或用户目录里找 */
  const roots = [
    join(process.env.HOME ?? '', 'Library/Application Support/SupportEase/user/gcode_history'),
  ]
  for (const root of roots) {
    if (!existsSync(root)) continue
    for (const day of readdirSync(root)) {
      const candidate = join(root, day, `${arg}_meta.json`)
      if (existsSync(candidate)) return candidate
    }
  }
  return null
}

function decodeBundle(gzBytes) {
  const raw = gunzipSync(gzBytes)
  const magic = Buffer.from('MKPSEKSRC1\n')
  if (raw.length < magic.length + 8 || !raw.subarray(0, magic.length).equals(magic)) {
    throw new Error('内核源码快照魔数不符')
  }
  const headerLen = Number(raw.readBigUInt64LE(magic.length))
  const start = magic.length + 8
  const header = JSON.parse(raw.subarray(start, start + headerLen).toString('utf8'))
  const payload = raw.subarray(start + headerLen)
  for (const f of header.files) {
    const bytes = payload.subarray(f.offset, f.offset + f.size)
    const got = sha256(bytes)
    if (got !== f.sha256) throw new Error(`快照文件 ${f.path} 哈希不符（期望 ${f.sha256}，实际 ${got}）`)
  }
  return { header, payload }
}

const metaPath = resolveMeta(process.argv[2])
if (!metaPath) {
  fail('找不到记录')
  process.exit(1)
}
const metaText = readFileSync(metaPath)
const meta = JSON.parse(metaText.toString('utf8'))
const dir = dirname(metaPath)
const recordId = basename(metaPath).replace(/_meta\.json$/, '')

let ok = true
const check = (cond, msg) => {
  if (!cond) {
    ok = false
    fail(msg)
  } else {
    console.log(`✓ ${msg}`)
  }
}

/* 1) 原生三件套（旧记录也有） */
const inFile = meta?.detail?.inputFile
if (inFile?.sha256) {
  const p = join(dir, `${recordId}_original.gcode`)
  check(existsSync(p), `原件存在: ${basename(p)}`)
  if (existsSync(p)) check(sha256(readFileSync(p)) === inFile.sha256, '原件 SHA-256 与记录一致')
}
const outFile = meta?.detail?.outputFile
if (outFile?.sha256) {
  const p = join(dir, `${recordId}.gcode`)
  check(existsSync(p), `产物存在: ${basename(p)}`)
  if (existsSync(p)) check(sha256(readFileSync(p)) === outFile.sha256, '产物 SHA-256 与记录一致')
}

/* 2) 内核源码快照 */
const ks = meta.kernelSnapshot
if (ks?.available && ks.file) {
  const p = join(dir, ks.file)
  check(existsSync(p), `内核源码快照存在: ${ks.file}`)
  if (existsSync(p)) {
    const bytes = readFileSync(p)
    check(sha256(bytes) === ks.sha256, '内核源码快照包 SHA-256 与记录一致')
    try {
      const { header, payload } = decodeBundle(bytes)
      check(header.snapshotId === ks.id, `快照 id 一致: ${ks.id}`)
      check(header.files.length === ks.fileCount, `快照文件数一致: ${ks.fileCount}`)
      check(header.diffSha256 === (ks.diffSha256 ?? ''), '未提交补丁哈希与记录一致')
      const patch = header.uncommittedPatch
      if (patch?.size > 0) {
        const bytesPatch = payload.subarray(patch.offset, patch.offset + patch.size)
        check(sha256(bytesPatch) === patch.sha256, '未提交补丁正文哈希一致')
      }
    } catch (e) {
      fail(`内核源码快照校验失败：${e.message}`)
    }
  }
} else if (ks) {
  console.log(`· 内核源码快照不可用：${ks.unavailableReason ?? '旧记录未记录'}`)
} else {
  console.log('· 旧记录：没有 kernelSnapshot 字段')
}

/* 3) 诊断 JSON */
const diag = meta.diagnostics
if (diag?.file) {
  const p = join(dir, diag.file)
  check(existsSync(p), `诊断记录存在: ${diag.file}`)
  if (existsSync(p)) {
    const bytes = readFileSync(p)
    check(sha256(bytes) === diag.sha256, '诊断记录 SHA-256 与记录一致')
    try {
      const doc = JSON.parse(bytes.toString('utf8'))
      check(doc.schemaVersion === diag.schemaVersion, `诊断 schemaVersion=${diag.schemaVersion}`)
      check(doc.recordId === recordId, `诊断 recordId 一致: ${recordId}`)
      if (ks?.id) check(doc.kernel?.snapshotId === ks.id, '诊断内核快照 id 与记录一致')
      if (inFile?.sha256) check(doc.inputSha256 === inFile.sha256, '诊断输入哈希与记录一致')
    } catch (e) {
      fail(`诊断 JSON 不合法：${e.message}`)
    }
  }
} else if (diag) {
  console.log(`· 诊断记录状态 ${diag.status}${diag.detail ? `：${diag.detail}` : ''}`)
} else {
  console.log('· 旧记录：没有 diagnostics 字段')
}

/* 4) 元数据快照标识 */
if (meta?.detail?.snapshot?.presetSha256) {
  check(/^[0-9a-f]{64}$/.test(meta.detail.snapshot.presetSha256), '参数快照 presetSha256 形状正确')
}

if (!ok) {
  console.error('结果：有校验未通过')
  process.exit(1)
}
console.log(`结果：记录 ${recordId} 全部校验通过`)
