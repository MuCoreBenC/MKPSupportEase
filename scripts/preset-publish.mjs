#!/usr/bin/env node
/**
 * 预设**正式发布**唯一入口：`npm run preset:publish`。
 *
 *   npm run preset:publish                  # 预演（零写入）：检查 + 差异预览 + 远端状态
 *   npm run preset:publish -- --confirm     # 生成 → 检查 → 正式发布事务（账本/Tag/提交）→ 发布后验收 → 快进推送
 *
 * 边界（2026-12-18）：
 * - 本入口只走**正式发布链路**：调用 `presets publish --confirm` 写发布账本与正式 Tag；
 * - 普通日常改动走独立入口 `npm run preset:sync`（生成 + 数据校验 + 普通提交推送），
 *   两者不共享脚本，也不是同一个脚本的模式开关；
 * - 任一步失败立即停止并指出环节，不自动改生成物凑绿；
 * - 功能分支是正常发布分支：不要求切到 main / 合并 main，禁止在 main 上直接操作、禁止 force push。
 */
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  assertFeatureBranch,
  git,
  pushFastForward,
  remoteStates,
} from './lib/publish-flow.mjs'
import {
  formalPublishStep,
  presetGenerateStep,
  presetVerifyStep,
  readonlyCheckSteps,
} from './lib/check-policy.mjs'
import { defaultLockPath, runPlan, runStep, withLock } from './lib/runner.mjs'

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '..')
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
const remotes =
  !remoteArg || remoteArg === 'both'
    ? ['origin', 'gitee']
    : remoteArg
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean)

function line(msg) {
  console.log(msg)
}
class CliFailure extends Error {
  constructor(msg, hints = []) {
    super(msg)
    this.hints = hints
  }
}
function fail(msg, hints = []) {
  throw new CliFailure(msg, hints)
}

function catalogs() {
  const c = JSON.parse(readFileSync(CATALOG, 'utf8'))
  const files = Array.isArray(c.files) ? c.files : []
  const mkp = files.filter((f) => f.kind === 'mkp_preset').length
  const shared = files.filter((f) => f.remoteRoot === 'repo').length
  return { catalog: c, files, mkp, shared }
}

function dirtyOutsideAllowed() {
  const r = git(REPO, ['status', '--porcelain=v1', '-z', '--untracked-files=all'], { raw: true })
  if (!r.ok) return []
  /* 与 src-tauri/src/workbench/app/git.rs::STAGE_ALLOWLIST 保持同一份（测试会核对）。 */
  const allowed = [
    'preset-data/production/delivery/',
    'preset-data/production/publish-tag.json',
    'preset-data/production/release-index.jsonl',
    'presets/structure-signatures.toml',
    'presets/assets.toml',
    'presets/tutorials.toml',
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

function printRemotes(states) {
  for (const s of states) {
    const mark = s.state === 'same' || s.state === 'remote-behind' ? '✓' : s.state === 'absent' ? '-' : '✗'
    line(`  ${mark} ${s.remote}/${s.branch}: ${s.state}${s.head ? ` @ ${s.head.slice(0, 8)}` : ''}${s.error ? ` (${s.error})` : ''}`)
  }
}

async function presetsStep(step, opts = {}) {
  const withCapture = { ...step, capture: true }
  const r = await runStep(withCapture, { cwd: REPO, record: false, ...opts })
  const last = r.stdout.split('\n').filter(Boolean).pop() ?? ''
  let json = null
  try {
    json = JSON.parse(last)
  } catch {
    json = null
  }
  return { ...r, json }
}

async function preview(branch) {
  console.log(`\n预设正式发布 · 分支 ${branch} · 交付面 preset-data/production/delivery/ · 远端 ${remotes.join('+')}\n`)
  console.log('【预演：零写入】')
  if (!existsSync(CATALOG)) {
    fail('production catalog 不存在：先运行生成 / 正式发布命令')
  }
  const { catalog, files, mkp, shared } = catalogs()
  line(`  交付概况：${files.length} 文件（预设 ${mkp} · 共享资产 ${shared}）· revision ${catalog.revision ?? '?'} · sourceChannel ${catalog.sourceChannel ?? '?'}`)

  const checksPlan = await runPlan({
    title: '只读检查',
    mode: 'preset-publish-preview',
    steps: readonlyCheckSteps('fast'),
    cwd: REPO,
    record: false,
  })
  line('')
  line(`  只读检查：通过 ${checksPlan.passed} / 失败 ${checksPlan.failed}`)

  const diffStep = await presetsStep(
    {
      id: 'preset-diff',
      label: '待生成差异',
      kind: 'fast',
      command: 'presets diff',
      cmd: 'node',
      args: [
        'scripts/cargo-workbench.mjs',
        'run',
        '-p',
        'mkp-support-ease',
        '--features',
        'workbench',
        '--bin',
        'presets',
        '--',
        'diff',
      ],
    },
    { index: 1, total: 1 },
  )
  line('')
  if (diffStep.ok && diffStep.json) {
    const changed = Array.isArray(diffStep.json.files) ? diffStep.json.files : []
    line(`  待生成差异：${changed.length} 份${changed.length ? `（${changed.slice(0, 8).join(', ')}${changed.length > 8 ? '…' : ''}）` : ''}`)
  } else {
    line(`  待生成差异：无法读取（${diffStep.lastOutput || 'presets diff 失败'}）`)
  }

  line('')
  line('  远端状态：')
  printRemotes(remoteStates(REPO, branch, remotes))

  const dirty = git(REPO, ['status', '--porcelain']).out.split('\n').filter(Boolean)
  line('')
  line(`  工作区改动：${dirty.length} 处（当前功能分支即可发布；非发布产物改动需先提交，发布提交只包含发布产物）`)

  if (!(checksPlan.ok && diffStep.ok)) {
    fail('预演未通过：先修复上面的红项（检查器不会替你改生成物）')
  }
  line('')
  line('✓ 预演通过 —— 目标：仅提交/推送当前功能分支；确认后运行：')
  line('    npm run preset:publish -- --confirm')
}

async function publish(branch) {
  console.log(`\n预设正式发布 · 分支 ${branch} · 交付面 preset-data/production/delivery/ · 远端 ${remotes.join('+')}\n`)

  const outside = dirtyOutsideAllowed()
  if (outside.length > 0) {
    fail('工作区有未提交的非生成改动，拒绝发布（请先提交源码改动）', outside.slice(0, 20))
  }

  console.log('【① 正式发布·生成与只读检查】')
  const genStep = { ...presetGenerateStep('publish'), capture: true }
  const pre = await runPlan({
    title: '正式发布 · 生成与只读检查',
    mode: 'preset-publish',
    steps: [genStep, ...readonlyCheckSteps('publish')],
    cwd: REPO,
    lockPath: defaultLockPath(REPO),
    record: false,
  })
  if (!pre.ok) fail('生成或只读检查未通过，已停止（未提交、未推送；不要手改生成物凑绿）')
  const genLine = pre.steps[0]?.stdout?.split('\n').filter(Boolean).pop() ?? ''
  let genJson = null
  try {
    genJson = JSON.parse(genLine)
  } catch {
    genJson = null
  }
  line(`  ${genJson?.summary ?? '生成完成'}`)

  const outsideAfter = dirtyOutsideAllowed()
  if (outsideAfter.length > 0) {
    fail('生成后出现非生成产物改动，范围越界，已停止', outsideAfter.slice(0, 20))
  }

  console.log('\n【② 正式发布事务（审计 → 账本 / Tag → 提交 → 推送 origin）】')
  const pub = await presetsStep(formalPublishStep(), { index: 1, total: 1 })
  if (pub.err) console.error(pub.err)
  if (!pub.ok || pub.json?.ok === false) {
    fail('发布事务失败，已停止（检查上面的环节与文件；不自动重试修生成物）')
  }
  line(`  ${pub.json?.summary ?? '发布完成'}`)

  console.log('\n【③ 发布后验收】')
  const verify = await presetsStep(presetVerifyStep('publish'), { index: 1, total: 1 })
  line(`  ${verify.ok ? '✓' : '✗'} presets verify — ${verify.json?.summary ?? (verify.ok ? '一致' : '不一致')}`)
  if (!verify.ok) fail('发布后 verify 不通过，已停止（未推送剩余远端）')
  const post = await runPlan({
    title: '发布后只读检查',
    mode: 'preset-publish',
    steps: readonlyCheckSteps('publish').map((s) => ({
      ...s,
      id: `${s.id}-post`,
      label: `${s.label}（发布后）`,
    })),
    cwd: REPO,
    lockPath: defaultLockPath(REPO),
    record: false,
  })
  if (!post.ok) fail('发布后只读检查不通过，已停止')

  console.log('\n【④ 快进推送其余远端】')
  const pushed = await pushFastForward(REPO, branch, remotes)
  if (!pushed.every((p) => p.ok)) fail('远端推送失败，已停止（本地提交保留；不 force、不覆盖）')

  console.log('\n【远端最终状态】')
  printRemotes(remoteStates(REPO, branch, remotes))
  console.log(`\n✓ 预设正式发布完成：${branch} 已快进同步（只推送当前功能分支）\n`)
}

async function main() {
  let branch
  try {
    branch = assertFeatureBranch(REPO)
  } catch (e) {
    fail(String(e.message ?? e))
  }
  if (!confirmed) {
    await preview(branch)
    return
  }
  const lockPath = defaultLockPath(REPO)
  try {
    await withLock(lockPath, { title: 'preset:publish', command: 'npm run preset:publish -- --confirm' }, async () => {
      await publish(branch)
    })
  } catch (e) {
    if (e?.code === 'E_RUN_LOCKED') fail(e.message, [`锁文件：${e.lockPath}`])
    throw e
  }
}

main().catch((e) => {
  if (e instanceof CliFailure) {
    console.error(`\n✗ ${e.message}`)
    for (const h of e.hints || []) console.error(`    ${h}`)
    console.error('')
    process.exit(1)
  }
  console.error(e?.stack ?? e)
  process.exit(1)
})
