#!/usr/bin/env node
/**
 * CI 变更分类入口：替代 ci.yml 里内联的 shell 分类（以前 rust / rust-windows 各抄一份）。
 *
 * 用法：
 *   node scripts/check/ci-plan.mjs --mode ci-pr --base <sha> --head HEAD [--github-output <file>]
 *   node scripts/check/ci-plan.mjs --mode ci-main --base <sha> --head HEAD [--github-output <file>]
 *
 * 拿不到基线（空 / 全 0 / 本地没有那个提交 / 首次 push）时按代码变更处理：
 * web / rust / data / tooling 全开，但 preset_ledger 不强制（避免把「生成未发布快照」
 * 误判成正式发布）。判定逻辑在 scripts/lib/check-policy.mjs::ciPlanFromChanges。
 */
import { execFileSync } from 'node:child_process'
import { appendFileSync } from 'node:fs'
import { ciPlanFromChanges } from '../lib/check-policy.mjs'

function arg(name, fallback = '') {
  const i = process.argv.indexOf(name)
  if (i >= 0) return process.argv[i + 1] ?? ''
  const eq = process.argv.find((a) => a.startsWith(`${name}=`))
  return eq ? eq.slice(name.length + 1) : fallback
}

function git(args) {
  return execFileSync('git', args, {
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  })
    .toString()
    .trim()
}

const modeRaw = arg('--mode') || (process.env.GITHUB_EVENT_NAME === 'push' ? 'ci-main' : 'ci-pr')
const mode = modeRaw === 'ci-main' ? 'ci-main' : 'ci-pr'
const base = arg('--base')
const head = arg('--head', 'HEAD') || 'HEAD'
const outputFile = arg('--github-output')

let files = []
let baseMissing = false
if (!base || /^0+$/.test(base)) {
  baseMissing = true
} else {
  try {
    git(['cat-file', '-e', `${base}^{commit}`])
  } catch {
    baseMissing = true
  }
}
if (!baseMissing) {
  try {
    const out = git(['diff', '--name-only', '--diff-filter=ACDMRTUXB', base, head])
    files = out ? out.split(/\r?\n/).filter(Boolean) : []
  } catch {
    baseMissing = true
  }
}

const plan = ciPlanFromChanges(mode, files, { baseMissing })
const lines = [
  `web_full=${plan.web_full ? '1' : '0'}`,
  `rust=${plan.rust ? '1' : '0'}`,
  `preset_data=${plan.preset_data ? '1' : '0'}`,
  `preset_ledger=${plan.preset_ledger ? '1' : '0'}`,
  `tooling=${plan.tooling ? '1' : '0'}`,
  `docs_only=${plan.docs_only ? '1' : '0'}`,
  `base_missing=${plan.base_missing ? '1' : '0'}`,
]

if (outputFile) {
  appendFileSync(outputFile, `${lines.join('\n')}\n`)
}
console.log(
  JSON.stringify(
    {
      mode,
      base: base || null,
      head,
      files: files.length,
      ...plan,
    },
    null,
    2,
  ),
)
