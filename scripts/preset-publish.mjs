#!/usr/bin/env node
/**
 * 预设数据发布唯一入口：`npm run preset:publish`。
 *
 *   npm run preset:publish                  # 预演（零写入）：检查 + 差异预览 + 远端状态
 *   npm run preset:publish -- --confirm     # 生成 → 检查 → 定稿提交 → 快进推送当前功能分支
 *
 * 职责边界：
 * - 生成器只从 `presets/` 权威源生成；检查器只读，不修生成物；
 * - 任一步失败立即停止并指出环节，不自动改生成物凑绿；
 * - 只允许当前功能分支，禁止 main / force push，不操作远端 main。
 */
import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  assertFeatureBranch,
  currentBranch,
  git,
  pushFastForward,
  remoteStates,
  runReadonlyChecks,
  sh,
} from './lib/publish-flow.mjs'

const REPO = resolve(fileURLToPath(new URL('.', import.meta.url)), '..')
const DELIVERY = join(REPO, 'preset-data', 'production', 'delivery')
const CATALOG = join(DELIVERY, 'catalog.json')

const args = process.argv.slice(2)
const dryRunFlag = args.includes('--dry-run')
const confirmed = args.includes('--confirm') && !dryRunFlag
const remoteArg = (() => {
  const i = args.indexOf('--remote')
  if (i >= 0) return args[i + 1] ?? ''
  const eq = args.find((a) => a.startsWith('--remote='))
  return eq ? eq.slice('--remote='.length) : ''
})()
const remotes = !remoteArg || remoteArg === 'both' ? ['origin', 'gitee'] : remoteArg.split(',').map((s) => s.trim()).filter(Boolean)

function line(msg) {
  console.log(msg)
}
function fail(msg, hints = []) {
  console.error(`\n✗ ${msg}`)
  for (const h of hints) console.error(`    ${h}`)
  console.error('')
  process.exit(1)
}

function catalogs() {
  const c = JSON.parse(readFileSync(CATALOG, 'utf8'))
  const files = Array.isArray(c.files) ? c.files : []
  const mkp = files.filter((f) => f.kind === 'mkp_preset').length
  const shared = files.filter((f) => f.remoteRoot === 'repo').length
  return { catalog: c, files, mkp, shared }
}

function presetCli(argv) {
  const r = sh(REPO, 'node', [
    'scripts/cargo-workbench.mjs',
    'run',
    '--quiet',
    '-p',
    'mkp-support-ease',
    '--features',
    'workbench',
    '--bin',
    'presets',
    '--',
    ...argv,
  ])
  const jsonLine = r.out.split('\n').filter(Boolean).pop() ?? ''
  let json = null
  try {
    json = JSON.parse(jsonLine)
  } catch {
    json = null
  }
  return { ...r, json }
}

function printChecks(results) {
  for (const r of results) {
    const text = r.ok ? r.out.split('\n').filter(Boolean).pop() ?? 'ok' : (r.err || r.out).split('\n').filter(Boolean).slice(-3).join(' | ')
    line(`  ${r.ok ? '✓' : '✗'} ${r.script}${text ? ` — ${text}` : ''}`)
  }
}

function printRemotes(states) {
  for (const s of states) {
    const mark = s.state === 'same' || s.state === 'remote-behind' ? '✓' : s.state === 'absent' ? '-' : '✗'
    line(`  ${mark} ${s.remote}/${s.branch}: ${s.state}${s.head ? ` @ ${s.head.slice(0, 8)}` : ''}${s.error ? ` (${s.error})` : ''}`)
  }
}

function dirtyOutsideAllowed() {
  const r = git(REPO, ['status', '--porcelain=v1', '-z', '--untracked-files=all'], { raw: true })
  if (!r.ok) return []
  const allowed = [
    'preset-data/production/delivery/',
    'preset-data/production/publish-tag.json',
    'presets/structure-signatures.toml',
    'presets/assets.toml',
    'workbench/built.json',
    'crates/preset/assets/presets/',
    'src-tauri/src/runtime/catalog.generated.json',
  ]
  const out = []
  const tokens = r.out.split('\0').filter(Boolean)
  for (let i = 0; i < tokens.length; i += 1) {
    const entry = tokens[i]
    if (entry.length < 3) continue
    const code = entry.slice(0, 2)
    const path = entry.slice(3)
    if (code.startsWith('R') || code.startsWith('C')) i += 1
    if (!allowed.some((p) => path === p || path.startsWith(p))) out.push(`${code} ${path}`)
  }
  return out
}

let branch
try {
  branch = assertFeatureBranch(REPO)
} catch (e) {
  fail(String(e.message ?? e))
}

console.log(`\n预设发布 · 分支 ${branch} · 交付面 preset-data/production/delivery/ · 远端 ${remotes.join('+')}\n`)

if (!confirmed) {
  console.log('【预演：零写入】')
  if (!existsSync(CATALOG)) {
    fail('production catalog 不存在：先运行生成器 / `npm run preset:publish -- --confirm`')
  }
  const { catalog, files, mkp, shared } = catalogs()
  line(`  交付概况：${files.length} 文件（预设 ${mkp} · 共享资产 ${shared}）· revision ${catalog.revision ?? '?'} · sourceChannel ${catalog.sourceChannel ?? '?'}`)

  const checks = runReadonlyChecks(REPO)
  line('')
  line('  只读检查：')
  printChecks(checks)

  const diff = presetCli(['diff'])
  line('')
  if (diff.ok && diff.json) {
    const changed = Array.isArray(diff.json.files) ? diff.json.files : []
    line(`  待生成差异：${changed.length} 份${changed.length ? `（${changed.slice(0, 8).join(', ')}${changed.length > 8 ? '…' : ''}）` : ''}`)
  } else {
    line(`  待生成差异：无法读取（${(diff.err || diff.out || '').split('\n').slice(-1)[0]}）`)
  }

  line('')
  line('  远端状态：')
  printRemotes(remoteStates(REPO, branch, remotes))

  const dirty = git(REPO, ['status', '--porcelain']).out.split('\n').filter(Boolean)
  line('')
  line(`  工作区改动：${dirty.length} 处（发布前除生成产物外必须是干净树）`)

  const green = checks.every((c) => c.ok) && diff.ok
  console.log('')
  if (!green) fail('预演未通过：先修复上面的红项（检查器不会替你改生成物）')
  line('✓ 预演通过 —— 目标：仅提交/推送当前功能分支；确认后运行：')
  line('    npm run preset:publish -- --confirm')
  process.exit(0)
}

/* ---------- 真发布 ---------- */

const outside = dirtyOutsideAllowed()
if (outside.length > 0) {
  fail('工作区有未提交的非生成改动，拒绝发布（请先提交源码改动）', outside.slice(0, 20))
}

console.log('【① 单一生成器】')
const gen = presetCli(['generate', '--all'])
if (!gen.ok || gen.json?.ok === false) {
  console.error(gen.err || gen.out)
  fail('生成失败，已停止（未提交、未推送）')
}
line(`  ${gen.json?.summary ?? '生成完成'}`)

console.log('\n【② 只读检查】')
const checks = runReadonlyChecks(REPO)
printChecks(checks)
if (!checks.every((c) => c.ok)) {
  fail('检查未通过，已停止（提交前拦截，未提交、未推送；不要手改生成物凑绿）')
}

const outsideAfter = dirtyOutsideAllowed()
if (outsideAfter.length > 0) {
  fail('生成后出现非生成产物改动，范围越界，已停止', outsideAfter.slice(0, 20))
}

console.log('\n【③ 发布定稿 + 提交 + 推送 origin】')
const pub = presetCli(['publish', '--confirm', '--no-review'])
if (pub.err) console.error(pub.err)
if (!pub.ok || pub.json?.ok === false) {
  fail('发布事务失败，已停止（检查上面的环节与文件；不自动重试修生成物）')
}
line(`  ${pub.json?.summary ?? '发布完成'}`)

console.log('\n【④ 发布后验收】')
const verify = presetCli(['verify'])
line(`  ${verify.ok ? '✓' : '✗'} presets verify — ${verify.json?.summary ?? (verify.ok ? '一致' : '不一致')}`)
if (!verify.ok) fail('发布后 verify 不通过，已停止（未推送剩余远端）')
const afterChecks = runReadonlyChecks(REPO)
printChecks(afterChecks)
if (!afterChecks.every((c) => c.ok)) fail('发布后只读检查不通过，已停止')

console.log('\n【⑤ 快进推送其余远端】')
const pushed = pushFastForward(REPO, branch, remotes)
for (const p of pushed) line(`  ${p.ok ? '✓' : '✗'} ${p.remote}: ${p.detail}`)
if (!pushed.every((p) => p.ok)) fail('远端推送失败，已停止（本地提交保留；不 force、不覆盖）')

console.log('\n【远端最终状态】')
printRemotes(remoteStates(REPO, branch, remotes))
console.log(`\n✓ 预设发布完成：${branch} 已快进同步（未触碰 main）\n`)
