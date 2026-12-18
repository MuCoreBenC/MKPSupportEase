#!/usr/bin/env node
/**
 * 本地与 CI 共用的检查入口（步骤定义在 `scripts/lib/check-policy.mjs` 的 FULL_STEPS / jobSteps）。
 *
 * 用法：
 *   node scripts/check/run.mjs web           # 前端全量（lint / tsc / build / 产物边界）
 *   node scripts/check/run.mjs rust          # Rust 全量（fmt / clippy ×2 / cargo test ×2 / 寻址）
 *   node scripts/check/run.mjs rust-windows  # 同上 + Windows 安装器 cargo check
 *   node scripts/check/run.mjs data          # 只读数据一致性（SHA / 空间结构 / 兼容 / 来源）
 *   node scripts/check/run.mjs build         # 安装器 / 绿色版构建
 *   node scripts/check/run.mjs full          # 显式全量：web + rust（含 cargo test）
 *
 * 这是唯一允许跑到 cargo test / 全量 lint 的本地入口（`npm run check:full`）。
 * 普通提交 / 推送 / 预设同步只能走快速白名单（`hook-gate.mjs` / `preset-sync.mjs`），
 * 静态闸 `scripts/check-hook-policy.mjs` 会拦住把它们接回日常流程的改动。
 */
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { jobSteps, planChecks, planNotes } from '../lib/check-policy.mjs'
import { runPlan } from '../lib/runner.mjs'

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '../..')

const JOBS = {
  web: { title: '检查 · web', steps: () => jobSteps('web') },
  rust: { title: '检查 · rust', steps: () => jobSteps('rust') },
  'rust-windows': { title: '检查 · rust-windows', steps: () => jobSteps('rust-windows') },
  data: { title: '检查 · data', steps: () => jobSteps('data') },
  build: { title: '检查 · build', steps: () => jobSteps('build') },
  full: {
    title: '检查 · full（显式全量）',
    steps: () => planChecks({ mode: 'full' }),
    notes: () => planNotes({ mode: 'full' }),
  },
}

async function main() {
  const name = process.argv[2] || ''
  const job = JOBS[name]
  if (!job) {
    console.error(`不认识的检查项：${name}（只认 ${Object.keys(JOBS).join(' / ')}）`)
    process.exit(2)
  }
  const steps = job.steps()
  const result = await runPlan({
    title: job.title,
    mode: `job:${name}`,
    steps,
    cwd: REPO,
    notes: job.notes ? job.notes() : [],
  })
  if (!result.ok) {
    if (result.locked) process.exit(result.exitCode)
    console.error(`\n✗ ${name} 没通过；修完只重跑这一项：node scripts/check/run.mjs ${name}`)
    process.exit(result.exitCode)
  }
  console.error(`\n✓ ${name} 通过`)
}

main().catch((e) => {
  console.error(e?.stack ?? e)
  process.exit(1)
})
