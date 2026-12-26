#!/usr/bin/env node
/**
 * 普通预设同步唯一入口：`npm run preset:sync`。
 *
 *   npm run preset:sync                  # 预演（零写入）：展示计划 + 待生成差异 + 工作区状态
 *   npm run preset:sync -- --confirm     # 生成 → 数据/SHA 校验 → 提交快照 → 快进推送功能分支
 *
 * 与正式发布（`preset:publish` / `ship`）完全分离，不是同一个脚本的模式开关：
 * - 只调用 `presets generate` / `presets verify`；**从不调用正式发布事务**；
 * - 不改 `preset-data/production/publish-tag.json`、不建正式 Tag、不做发布审计；
 * - 只跑快速数据检查（file-truth / data-spaces / catalog-compat / release-source），
 *   不跑 cargo test / Rust / 前端检查；
 * - 交付产物与 `presets/` 源同批提交属于「已生成、尚未正式发布」快照；正式 Tag 只由
 *   显式 `npm run preset:publish -- --confirm` 推进。
 *
 * 静态闸 `scripts/check-hook-policy.mjs` 会扫描本文件的导入图与调用，防止上述边界被改回去。
 */
import { execFileSync } from 'node:child_process'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  assertFeatureBranch,
  git,
  pushFastForward,
  remoteStates,
} from './lib/publish-flow.mjs'
import { planChecks, planNotes } from './lib/check-policy.mjs'
import { defaultLockPath, runPlan, runStep, withLock } from './lib/runner.mjs'

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const LEDGER_PATH = 'preset-data/production/publish-tag.json'

/* 普通同步允许触摸的路径：预设源 + 生成器产出。发布账本 / 发布索引真源
   （publish-tag.json / release-index.jsonl）/ 软件发布清单必须在外面 —— 生成只读真源。 */
const ALLOWED_ROOTS = [
  'presets/',
  'preset-data/production/delivery/',
  'preset-data/production/mkp/',
  'crates/preset/assets/presets/',
  'src-tauri/src/runtime/catalog.generated.json',
  'workbench/built.json',
]
const SOFTWARE_RELEASE_MANIFESTS = [
  'preset-data/production/delivery/release.json',
  'preset-data/production/delivery/release-preview.json',
]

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

const log = (s) => console.error(s)

class CliFailure extends Error {
  constructor(msg, hints = []) {
    super(msg)
    this.hints = hints
  }
}
function fail(msg, hints = []) {
  throw new CliFailure(msg, hints)
}

/** 解析 `git status --porcelain=v1 -z`：返回 [{code, path}]（重命名取新路径）。 */
function dirtyEntries() {
  const r = git(REPO, ['status', '--porcelain=v1', '-z', '--untracked-files=all'], { raw: true })
  if (!r.ok) fail(`读不出工作区状态：${r.err || r.out}`)
  const tokens = r.out.split('\0').filter(Boolean)
  const out = []
  for (let i = 0; i < tokens.length; i += 1) {
    const entry = tokens[i]
    if (entry.length < 3) continue
    const code = entry.slice(0, 2)
    const path = entry.slice(3)
    if (code.startsWith('R') || code.startsWith('C')) i += 1
    out.push({ code, path })
  }
  return out
}

function isAllowedPath(p) {
  if (SOFTWARE_RELEASE_MANIFESTS.includes(p)) return false
  return ALLOWED_ROOTS.some((r) => p === r.replace(/\/$/, '') || p.startsWith(r.endsWith('/') ? r : `${r}/`))
}

function isLedger(p) {
  return p === LEDGER_PATH
}

function checkDirtyScope(entries) {
  const ledger = entries.filter((e) => isLedger(e.path))
  const outside = entries.filter((e) => !isAllowedPath(e.path) && !isLedger(e.path))
  return { ledger, outside: outside.map((e) => `${e.code} ${e.path}`) }
}

/** 跑一次 presets CLI 子命令并解析它 stdout 末行 JSON（流式输出照常显示）。 */
async function presetJsonStep(argv, label, opts = {}) {
  const r = await runStep(
    {
      id: `preset-${argv[0]}`,
      label,
      command: `presets ${argv.join(' ')}`,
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
        ...argv,
      ],
      capture: true,
    },
    opts,
  )
  const line = r.stdout.split('\n').filter(Boolean).pop() ?? ''
  let json = null
  try {
    json = JSON.parse(line)
  } catch {
    json = null
  }
  return { ...r, json }
}

async function printPreview(branch) {
  console.log(`\n普通预设同步 · 分支 ${branch} · 交付面 preset-data/production/delivery/ · 远端 ${remotes.join('+')}`)
  console.log('【预演：零写入】')
  const steps = planChecks({ mode: 'preset-sync' })
  console.log(`\n  确认后会执行（${steps.length} 步）：`)
  for (let i = 0; i < steps.length; i += 1) {
    const s = steps[i]
    console.log(`    [${i + 1}/${steps.length}] ${s.label} · ${s.cmd} ${(s.args || []).join(' ')}`)
  }
  for (const note of planNotes({ mode: 'preset-sync' })) console.log(`  · ${note}`)

  const dirty = dirtyEntries()
  const scope = checkDirtyScope(dirty)
  console.log('')
  console.log(`  工作区改动：${dirty.length} 处`)
  if (scope.outside.length) {
    console.log(`  范围外改动（确认前必须先处理）：`)
    for (const p of scope.outside.slice(0, 12)) console.log(`    ${p}`)
  }
  console.log(`  远端状态：`)
  for (const s of remoteStates(REPO, branch, remotes)) {
    const mark = s.state === 'same' || s.state === 'remote-behind' ? '✓' : s.state === 'absent' ? '-' : '✗'
    console.log(`    ${mark} ${s.remote}/${s.branch}: ${s.state}${s.head ? ` @ ${s.head.slice(0, 8)}` : ''}`)
  }

  const diff = await presetJsonStep(['diff'], '读取待生成差异（presets diff）', { index: 1, total: 1 })
  console.log('')
  if (diff.ok && diff.json) {
    const changed = Array.isArray(diff.json.files) ? diff.json.files : []
    console.log(`  待生成差异：${changed.length} 份${changed.length ? `（${changed.slice(0, 8).join(', ')}${changed.length > 8 ? '…' : ''}）` : ''}`)
  } else {
    console.log(`  待生成差异：无法读取（${diff.lastOutput || 'presets diff 失败'}）`)
  }
  console.log('')
  if (!diff.ok) {
    console.log('✗ 预演未完成：presets diff 失败')
    process.exit(1)
  }
  if (scope.outside.length) {
    console.log('  ⚠ 工作区有范围外改动：先提交或还原它们，--confirm 才会执行。')
    process.exit(0)
  }
  console.log('✓ 预演结束（零写入）—— 确认后运行：')
  console.log('    npm run preset:sync -- --confirm')
}

async function runSync(branch) {
  console.log(`\n普通预设同步 · 分支 ${branch} · 交付面 preset-data/production/delivery/ · 远端 ${remotes.join('+')}`)

  const before = checkDirtyScope(dirtyEntries())
  if (before.ledger.length) {
    fail('普通同步不允许修改发布账本（publish-tag.json 已脏）', [
      '发布账本只由正式发布命令写入：还原它后重试；要正式发布请走显式发布入口',
    ])
  }
  if (before.outside.length) {
    fail('工作区有范围外的未提交改动，拒绝同步（先提交或还原它们）', before.outside.slice(0, 20))
  }

  const lockPath = defaultLockPath(REPO)
  let locked
  try {
    locked = await withLock(lockPath, { title: 'preset:sync', command: 'npm run preset:sync -- --confirm' }, async () => {
      /* ① 生成 + 只读数据校验 + verify（快速白名单，全部来自 check-policy） */
      const steps = planChecks({ mode: 'preset-sync' })
      const plan = await runPlan({
        title: '预设同步 · 生成与校验',
        mode: 'preset-sync',
        steps,
        cwd: REPO,
        lockPath,
        notes: planNotes({ mode: 'preset-sync' }),
      })
      if (!plan.ok) return { ok: false, exitCode: plan.exitCode }

      /* ② 发布账本必须原样不动（普通同步绝不写入发布身份） */
      const afterGenerate = dirtyEntries()
      const ledgerNow = afterGenerate.filter((e) => isLedger(e.path))
      if (ledgerNow.length) {
        log('✗ 生成后 publish-tag.json 出现改动 —— 普通同步不允许修改发布账本，已停止（未提交、未推送）')
        return { ok: false, exitCode: 1 }
      }
      const scopeNow = checkDirtyScope(afterGenerate)
      if (scopeNow.outside.length) {
        log('✗ 生成后出现范围外的未提交改动，已停止（未提交、未推送）：')
        for (const p of scopeNow.outside.slice(0, 20)) log(`    ${p}`)
        return { ok: false, exitCode: 1 }
      }

      /* ③ 只暂存白名单里的改动并提交（非发布语义的普通提交） */
      const changes = afterGenerate.filter((e) => isAllowedPath(e.path) && !isLedger(e.path))
      let stageResult = null
      if (changes.length > 0) {
        const commitSteps = [
          {
            id: 'preset-sync-stage',
            label: `暂存白名单改动（${changes.length} 个文件）`,
            kind: 'fast',
            cmd: 'git',
            args: ['add', '-A', '--', ...changes.map((e) => e.path)],
          },
          {
            id: 'preset-sync-commit',
            label: '提交生成未发布快照',
            kind: 'fast',
            cmd: 'git',
            args: ['commit', '-m', `chore(presets): 同步预设交付产物（生成未发布，${changes.length} 个文件）`],
          },
        ]
        stageResult = await runPlan({
          title: '预设同步 · 提交快照',
          mode: 'preset-sync',
          steps: commitSteps,
          cwd: REPO,
          lockPath,
          record: false,
        })
        if (!stageResult.ok) return { ok: false, exitCode: stageResult.exitCode }
      } else {
        log('没有需要提交的生成改动。')
      }

      /* ④ 快进推送当前功能分支（流式输出，每个远端单独展示退出码） */
      const pushed = await pushFastForward(REPO, branch, remotes)
      for (const p of pushed) {
        log(`  ${p.ok ? '✓' : '✗'} ${p.remote}/${branch}: ${p.detail}`)
      }
      if (!pushed.every((p) => p.ok)) {
        log('✗ 远端推送失败，已停止（本地提交保留；不 force、不覆盖）')
        return { ok: false, exitCode: 1 }
      }

      log('')
      log('远端最终状态：')
      for (const s of remoteStates(REPO, branch, remotes)) {
        const mark = s.state === 'same' || s.state === 'remote-behind' ? '✓' : s.state === 'absent' ? '-' : '✗'
        log(`  ${mark} ${s.remote}/${s.branch}: ${s.state}${s.head ? ` @ ${s.head.slice(0, 8)}` : ''}`)
      }
      log(`\n✓ 普通同步完成：${branch} 已快进同步（未推进正式 Tag / 未触碰发布账本）\n`)
      return { ok: true, exitCode: 0 }
    })
  } catch (e) {
    if (e?.code === 'E_RUN_LOCKED') {
      fail(e.message, [`锁文件：${e.lockPath}`])
    }
    throw e
  }
  process.exit(locked.exitCode)
}

async function main() {
  let branch
  try {
    branch = assertFeatureBranch(REPO)
  } catch (e) {
    fail(String(e.message ?? e))
  }
  if (!confirmed) {
    await printPreview(branch)
    return
  }
  await runSync(branch)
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
