#!/usr/bin/env node
/**
 * Git Hook 的策略化薄入口（由 `scripts/hooks/pre-commit` / `pre-push` 调用）。
 *
 * Hook 自己只管「安全闸 + 留痕」；这里做变更范围 → `check-policy` 选检查 → `runner` 执行。
 * 整个计划只允许快速白名单（policy.assertAllowed 已兜底），永远不会出现 cargo test、
 * check:rust、check:web、check:full 或 presets publish。
 */
import { execFileSync } from 'node:child_process'
import { appendFileSync, readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  classifyChanges,
  parsePushRefs,
  planChecks,
  planNotes,
  pushRangeFiles,
} from '../lib/check-policy.mjs'
import { defaultLockPath, gitDirOf, runPlan } from '../lib/runner.mjs'

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '../..')

function git(args, opts = {}) {
  return execFileSync('git', args, {
    cwd: opts.cwd ?? REPO,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  })
}

function stagedFiles() {
  const out = git(['diff', '--cached', '--name-only', '--diff-filter=ACDMRTUXB', '-z'])
  return out.split('\0').filter(Boolean)
}

function logBypass(name) {
  const dir = gitDirOf(REPO)
  if (!dir) return
  let branch = '(detached)'
  try {
    branch = git(['symbolic-ref', '--short', 'HEAD']).trim() || '(detached)'
  } catch {
    /* detached HEAD 就用占位 */
  }
  let head = '(none)'
  try {
    head = git(['rev-parse', '--short', 'HEAD']).trim() || '(none)'
  } catch {
    /* 还没有提交 */
  }
  const line = `${new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')}  ${name}  branch=${branch}  head=${head}\n`
  appendFileSync(join(dir, 'bypass.log'), line)
  process.stderr.write('  （已记入 .git/bypass.log，下次 npm run ship 会复述）\n')
}

async function main() {
  const mode = process.argv[2]
  if (mode !== 'pre-commit' && mode !== 'pre-push') {
    console.error('用法：node scripts/check/hook-gate.mjs <pre-commit|pre-push>')
    process.exit(2)
  }

  let changedFiles = []
  let deletedFiles = []
  let title = 'pre-commit · 提交前数据检查'
  let extraNotes = []
  let releaseBase = null
  let releaseRev = null
  if (mode === 'pre-commit') {
    changedFiles = stagedFiles()
  } else {
    const text = readFileSync(0, 'utf8')
    const refs = parsePushRefs(text)
    if (refs.length === 0) return 0
    const scope = pushRangeFiles(refs, { repo: REPO })
    changedFiles = scope.files
    deletedFiles = scope.deletedFiles
    /* 发布索引闸按本次推送范围取基线（remote_sha / 新分支 merge-base）与被推提交 */
    const range = (scope.ranges || [])[0]
    if (range) {
      releaseBase = range.base
      releaseRev = range.localSha
    }
    title = `pre-push · 本次推送范围（${scope.context}）`
    extraNotes = scope.notes
    const c = classifyChanges(changedFiles)
    const summary = [
      `${scope.files.length} 个文件`,
      `数据 ${c.presetSource.length + c.presetDelivery.length + c.presetGenerated.length + c.presetLedger.length}`,
      `Rust ${c.rust.length}`,
      `前端 ${c.web.length}`,
      `文档 ${c.docs.length}`,
      `工具 ${c.tooling.length}`,
    ].join(' · ')
    process.stderr.write(`  推送范围：${summary}\n`)
  }

  const steps = planChecks({
    mode,
    changedFiles,
    deletedFiles,
    releaseBase,
    releaseRev,
  }).map((step) => {
    if (mode === 'pre-push' && step.id === 'artifact-boundary') {
      return { ...step, input: `${changedFiles.join('\n')}\n` }
    }
    return step
  })

  if (steps.length === 0) {
    if (mode === 'pre-commit') return 0
    process.stderr.write('  本次推送没有需要运行的检查。\n')
    return 0
  }

  const result = await runPlan({
    title,
    mode,
    steps,
    cwd: REPO,
    lockPath: defaultLockPath(REPO),
    notes: [...extraNotes, ...planNotes({ mode, changedFiles })],
  })

  if (result.ok) {
    for (const name of result.bypassed || []) logBypass(name)
  }
  return result.exitCode
}

main()
  .then((code) => process.exit(code))
  .catch((e) => {
    console.error(`\n✗ Hook 检查失败：${e?.message ?? e}`)
    process.exit(1)
  })
