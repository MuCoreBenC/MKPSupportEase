#!/usr/bin/env node
/**
 * Hook / 脚本越权静态扫描（挂 `npm run lint` 与 `npm run check:policy`）。
 *
 * 它守住的不是某一条测试，而是「什么变更该触发什么检查」这条长期规则的防线：
 * 1. `scripts/hooks/*`：不许出现全量测试命令（cargo test / check:rust / check:web / check:all /
 *    check:full）、`presets publish`、对 `origin/main...HEAD` 累计历史的 diff；
 *    所有 node 调用只允许 `scripts/check/hook-gate.mjs`。
 * 2. `scripts/preset-sync.mjs` 及其本地导入图：不许触达正式发布（presets publish /
 *    preset-publish / ship），自己不许调用全量检查或 cargo test；
 * 3. `package.json` scripts：`check:full` 只能是显式条目，其它脚本不得引用全量入口；
 *    旧全量入口 `check:all` 不得回来；`preset:sync` 必须指向独立脚本；
 * 4. 快速模式的计划里不得混入全量 / 发布步骤（导入 check-policy 实际跑一遍）。
 *
 * 扫描器全部是纯函数，`scripts/check/check-policy.test.mjs` 会喂反向样本验证它们会红。
 */
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync, statSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { planChecks } from './lib/check-policy.mjs'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')

const HOOK_FILES = ['pre-commit', 'pre-push', 'pre-merge-commit', '_lib.sh']
const ALLOWED_HOOK_NODE_SCRIPTS = new Set(['scripts/check/hook-gate.mjs'])

export const HOOK_RULES = [
  { id: 'cargo-test', re: /\bcargo\s+test\b|['"]cargo['"][^\n]{0,40}['"]test['"]/, message: 'Hook 中不允许出现 cargo test（全量测试只在 check:full / CI）' },
  { id: 'check-full', re: /check:(rust|rust-windows|web|all|full)\b/, message: 'Hook 中不允许调用 check:rust / check:web / check:all / check:full' },
  { id: 'presets-publish', re: /\bpresets\s+publish\b/, message: '普通 Hook 不允许进入正式发布事务（presets publish）' },
  { id: 'preset-publish', re: /\bpreset-publish\b/, message: '普通 Hook 不允许调用预设正式发布入口' },
  { id: 'runner-full', re: /scripts\/check\/run\.mjs/, message: 'Hook 不允许直接调用 scripts/check/run.mjs（应走 hook-gate 快速白名单）' },
  { id: 'cumulative', re: /origin\/main\.\.\.HEAD/, message: 'Hook 不允许用 origin/main...HEAD 分支累计历史决定检查范围' },
  { id: 'cumulative-diff', re: /git\s+diff[^\n]*origin\/main/, message: 'Hook 不允许对 origin/main 求 diff（应按本次推送 stdin 的 remote_sha..local_sha）' },
]

const FORMAL_RULES = [
  {
    id: 'presets-publish',
    re: /\bpresets\s+publish\b|['"]presets['"]\s*,\s*['"]publish['"]/,
    message: '普通同步不允许调用正式发布事务（presets publish）',
  },
  { id: 'preset-publish', re: /\bpreset-publish\b/, message: '普通同步不允许引用 preset-publish 入口' },
  { id: 'ship', re: /scripts\/ship\.mjs|\bbin\/ship\b|--bin\s+ship\b/, message: '普通同步不允许引用软件发版 / 正式发布内核' },
]

const FULL_RULES = [
  { id: 'cargo-test', re: /\bcargo\s+test\b|['"]cargo['"][^\n]{0,40}['"]test['"]/, message: '普通流程检查不允许调用 cargo test' },
  { id: 'full-check', re: /check:(rust|rust-windows|web|all|full)\b/, message: '普通流程检查不允许调用全量检查入口' },
  { id: 'runner-full', re: /scripts\/check\/run\.mjs/, message: '普通流程检查不允许调用全量检查 runner' },
]

/** 快速检查链实际执行的脚本：它们自己不许偷跑全量测试 / 正式发布。 */
const FAST_SCRIPT_FILES = [
  'scripts/version.mjs',
  'scripts/check-copy.mjs',
  'scripts/check-file-truth.mjs',
  'scripts/check-data-spaces.mjs',
  'scripts/check-catalog-compat.mjs',
  'scripts/check-release-source.mjs',
  'scripts/check-artifact-boundary.mjs',
  'scripts/check/addressing.mjs',
]

/** 去掉 JS 注释（保留字符串与模板里的内容；用于扫描代码而不是说明文字）。 */
export function stripJsComments(text) {
  let out = ''
  let i = 0
  let quote = null
  while (i < text.length) {
    const ch = text[i]
    const next = text[i + 1]
    if (quote) {
      out += ch
      if (ch === '\\') {
        out += text[i + 1] ?? ''
        i += 2
        continue
      }
      if (ch === quote) quote = null
      i += 1
      continue
    }
    if (ch === '"' || ch === "'" || ch === '`') {
      quote = ch
      out += ch
      i += 1
      continue
    }
    if (ch === '/' && next === '/') {
      while (i < text.length && text[i] !== '\n') i += 1
      continue
    }
    if (ch === '/' && next === '*') {
      i += 2
      while (i < text.length && !(text[i] === '*' && text[i + 1] === '/')) i += 1
      i += 2
      continue
    }
    out += ch
    i += 1
  }
  return out
}

/** 去掉 POSIX sh 注释（引号里的 # 不算注释）。 */
export function stripShellComments(text) {
  return text
    .split('\n')
    .map((line) => {
      let out = ''
      let quote = null
      for (let i = 0; i < line.length; i += 1) {
        const ch = line[i]
        if (quote) {
          out += ch
          if (ch === quote && line[i - 1] !== '\\') quote = null
          continue
        }
        if (ch === '"' || ch === "'") {
          quote = ch
          out += ch
          continue
        }
        if (ch === '#') break
        out += ch
      }
      return out
    })
    .join('\n')
}

function applyRules(text, rules, label) {
  const out = []
  const lines = text.split('\n')
  for (const rule of rules) {
    for (let i = 0; i < lines.length; i += 1) {
      if (rule.re.test(lines[i])) {
        out.push(`${label}:${i + 1} [${rule.id}] ${rule.message}`)
        break
      }
    }
  }
  return out
}

/** 纯函数：扫描一个 Hook 文件的内容，返回违规描述数组。 */
export function scanHookText(text, filename = 'hook') {
  const code = stripShellComments(text)
  const violations = applyRules(code, HOOK_RULES, filename)
  const nodeCalls = [...code.matchAll(/\bnode\s+([^\s"'`;&|]+\.mjs)/g)].map((m) => m[1])
  for (const script of nodeCalls) {
    if (!ALLOWED_HOOK_NODE_SCRIPTS.has(script)) {
      violations.push(`${filename}: Hook 只能通过 scripts/check/hook-gate.mjs 调脚本，实际出现：node ${script}`)
    }
  }
  return violations
}

/** 纯函数：扫描 package.json scripts 入口边界。 */
export function scanPackageScripts(pkg) {
  const violations = []
  const scripts = pkg?.scripts ?? {}
  for (const required of ['preset:sync', 'check:full', 'check:policy', 'check:data']) {
    if (!scripts[required]) violations.push(`package.json: 缺少入口 ${required}`)
  }
  if (scripts['check:all']) violations.push('package.json: 不得保留旧全量入口 check:all')
  if (scripts['preset:sync'] && !/^node\s+scripts\/preset-sync\.mjs(\s|$)/.test(scripts['preset:sync'])) {
    violations.push('package.json: preset:sync 必须指向独立的 scripts/preset-sync.mjs')
  }
  if (scripts['preset:sync'] && /(preset-publish|presets\s+publish|\bship\b)/.test(scripts['preset:sync'])) {
    violations.push('package.json: preset:sync 不得调用正式发布入口')
  }
  const FULL_JOBS = new Set(['web', 'rust', 'rust-windows', 'full', 'all'])
  const EXPLICIT_KEYS = new Set(['check:full', 'check:web', 'check:rust', 'check:rust-windows'])
  for (const [key, value] of Object.entries(scripts)) {
    if (typeof value !== 'string') continue
    if (/\bcargo\s+test\b/.test(value)) violations.push(`package.json: scripts.${key} 不得直接调用 cargo test`)
    const m = value.match(/scripts\/check\/run\.mjs\s+([A-Za-z-]+)/)
    if (m) {
      const job = m[1]
      if (job === 'all') violations.push(`package.json: scripts.${key} 使用了已退役的全量 job all`)
      else if (FULL_JOBS.has(job) && !(EXPLICIT_KEYS.has(key) && key === `check:${job}`)) {
        violations.push(`package.json: scripts.${key} 调用了全量 job ${job}（只允许显式 check:full / CI）`)
      }
    }
    if (!EXPLICIT_KEYS.has(key) && /check:(full|rust|rust-windows|web|all)\b/.test(value)) {
      violations.push(`package.json: scripts.${key} 引用了全量入口（只允许显式命令）`)
    }
  }
  return violations
}

/** 纯函数：扫描 preset:sync 及其导入图。check-policy 只按模式裁决（由行为测试覆盖）。 */
export function scanPresetSyncSource(files) {
  const violations = []
  for (const { rel, text } of files) {
    // check-policy 同时服务全量 / 正式模式，里面的命令名是它必须存在的定义；
    // preset-sync 只允许按 preset-sync 模式取步骤，由行为测试（scanFastPlans）兜底。
    if (rel === 'scripts/lib/check-policy.mjs') continue
    const code = stripJsComments(text)
    violations.push(...applyRules(code, FORMAL_RULES, rel))
    violations.push(...applyRules(code, FULL_RULES, rel))
  }
  return violations
}

function localImports(text) {
  const code = stripJsComments(text)
  const specs = []
  for (const m of code.matchAll(/(?:from|import)\s*['"](\.[^'"]+)['"]/g)) specs.push(m[1])
  for (const m of code.matchAll(/import\s*\(\s*['"](\.[^'"]+)['"]\s*\)/g)) specs.push(m[1])
  return specs
}

export function scanPresetSyncGraph(root) {
  const start = join(root, 'scripts', 'preset-sync.mjs')
  if (!existsSync(start)) return ['scripts/preset-sync.mjs: 文件不存在（普通同步入口缺失）']
  const seen = new Set()
  const files = []
  const queue = [start]
  while (queue.length) {
    const file = queue.shift()
    if (seen.has(file)) continue
    if (!existsSync(file)) continue
    seen.add(file)
    const text = readFileSync(file, 'utf8')
    files.push({ rel: relative(root, file).replaceAll('\\', '/'), text })
    for (const spec of localImports(text)) {
      const base = resolve(dirname(file), spec)
      const candidates = [base, `${base}.mjs`, `${base}.js`, join(base, 'index.mjs')]
      const found = candidates.find((p) => existsSync(p) && statSync(p).isFile())
      if (found) queue.push(found)
    }
  }
  return scanPresetSyncSource(files)
}

/** 纯函数：扫描快速模式的计划（用真实策略跑代表性变更）。 */
export function scanFastPlans() {
  const violations = []
  const samples = {
    toml: ['presets/machines/a.toml'],
    data: ['presets/bundles.toml', 'preset-data/production/delivery/catalog.json'],
    rust: ['src-tauri/src/runtime/catalog.rs'],
    web: ['src/app/App.tsx'],
    tooling: ['scripts/lib/check-policy.mjs'],
    docs: ['docs/README.md'],
  }
  for (const mode of ['pre-commit', 'pre-push', 'preset-sync']) {
    for (const [name, files] of Object.entries(samples)) {
      try {
        const steps = planChecks({ mode, changedFiles: files })
        for (const s of steps) {
          if (s.kind !== 'fast') violations.push(`策略: ${mode}/${name} 出现非快速步骤 ${s.id}（kind=${s.kind}）`)
        }
        const syncSteps = steps.filter((s) => /preset-publish|preset-publish-tx/.test(s.id))
        if (mode === 'preset-sync' && syncSteps.length) {
          violations.push(`策略: preset-sync/${name} 混入正式发布步骤`)
        }
      } catch (e) {
        violations.push(`策略: ${mode}/${name} 计划非法：${e?.message ?? e}`)
      }
    }
  }
  return violations
}

/** 纯函数：扫描 ci.yml，防止内联分类 / 去掉条件把全量检查加回数据 PR。 */
export function scanCiWorkflowText(text) {
  const violations = []
  const lines = text.split('\n')
  const planCount = lines.filter((l) => l.includes('scripts/check/ci-plan.mjs')).length
  if (planCount < 4) violations.push('ci.yml: 四个 job 都必须通过 scripts/check/ci-plan.mjs 做变更分类')
  if (/git\s+diff\s+--name-only\s+"?\$base"?\s+HEAD/.test(text) || /echo\s+"code=1"/.test(text)) {
    violations.push('ci.yml: 不得恢复内联的变更分类逻辑（唯一规则在 check-policy）')
  }
  const gate = (lineText, expectedIf, where) => {
    const idx = lines.findIndex((l) => l.trim() === lineText)
    if (idx < 0) return
    const around = lines.slice(Math.max(0, idx - 4), idx).map((l) => l.trim())
    if (!around.includes(expectedIf)) {
      violations.push(`ci.yml:${idx + 1} ${where} 必须受 \`${expectedIf}\` 条件保护`)
    }
  }
  gate("run: npm run check:rust", "if: steps.scope.outputs.rust == '1'", 'rust job 全量检查')
  gate("run: npm run check:rust-windows", "if: steps.scope.outputs.rust == '1'", 'rust-windows job 全量检查')
  gate("run: npm run check:web", "if: steps.scope.outputs.web_full == '1'", 'web job 全量检查')
  gate("run: npm run check:data", "if: steps.scope.outputs.preset_data == '1'", 'web job 数据检查')
  if (!/scripts\/check-preset-release\.mjs\s+--strict/.test(text)) {
    violations.push('ci.yml: 正式发布（账本变更）的 --strict 发布闸缺失')
  }
  return violations
}

function checkHookFiles(root) {
  const violations = []
  const enforced = process.platform !== 'win32'
  for (const name of HOOK_FILES) {
    const file = join(root, 'scripts', 'hooks', name)
    const rel = `scripts/hooks/${name}`
    if (!existsSync(file)) {
      violations.push(`${rel}: 文件不存在`)
      continue
    }
    const text = readFileSync(file, 'utf8')
    if (text.includes('\r\n')) violations.push(`${rel}: 出现 CRLF 换行（#!/bin/sh 会静默失效）`)
    if (!text.startsWith('#!/bin/sh')) violations.push(`${rel}: 缺少 #!/bin/sh 头`)
    if (enforced && name !== '_lib.sh' && !(statSync(file).mode & 0o111)) violations.push(`${rel}: 没有可执行位`)
    if (enforced) {
      const r = spawnSync('sh', ['-n', file], { encoding: 'utf8' })
      if (r.error && r.error.code !== 'ENOENT') violations.push(`${rel}: 语法检查起不来（${r.error.message}）`)
      else if (!r.error && r.status !== 0) violations.push(`${rel}: sh 语法错误：${(r.stderr || '').trim()}`)
    }
    violations.push(...scanHookText(text, rel))
  }
  // hook-gate 自身也是普通流程入口，不能偷偷带全量 / 正式发布命令
  const gate = join(root, 'scripts', 'check', 'hook-gate.mjs')
  if (!existsSync(gate)) {
    violations.push('scripts/check/hook-gate.mjs: 文件不存在')
  } else {
    const code = stripJsComments(readFileSync(gate, 'utf8'))
    violations.push(...applyRules(code, HOOK_RULES, 'scripts/check/hook-gate.mjs'))
    if (!code.includes('planChecks')) {
      violations.push('scripts/check/hook-gate.mjs: 必须通过 check-policy 的 planChecks 选检查')
    }
  }
  return violations
}

/** 全量扫描仓库；返回 { violations, checked }。 */
export function checkRepo(root = ROOT) {
  const violations = []
  const hookViolations = checkHookFiles(root)
  violations.push(...hookViolations)
  violations.push(...scanPresetSyncGraph(root))
  for (const rel of FAST_SCRIPT_FILES) {
    const p = join(root, rel)
    if (!existsSync(p)) {
      violations.push(`${rel}: 快速检查脚本不存在`)
      continue
    }
    const code = stripJsComments(readFileSync(p, 'utf8'))
    violations.push(...applyRules(code, FORMAL_RULES, rel))
    violations.push(...applyRules(code, FULL_RULES, rel))
  }
  const ciPath = join(root, '.github', 'workflows', 'ci.yml')
  if (!existsSync(ciPath)) {
    violations.push('.github/workflows/ci.yml: 文件不存在')
  } else {
    violations.push(...scanCiWorkflowText(readFileSync(ciPath, 'utf8')))
  }
  const pkgPath = join(root, 'package.json')
  if (existsSync(pkgPath)) {
    try {
      violations.push(...scanPackageScripts(JSON.parse(readFileSync(pkgPath, 'utf8'))))
    } catch (e) {
      violations.push(`package.json: 读不出/不是 JSON（${e.message}）`)
    }
  } else {
    violations.push('package.json: 文件不存在')
  }
  violations.push(...scanFastPlans())
  return { violations, checked: HOOK_FILES.length + 1 }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const { violations } = checkRepo(ROOT)
  if (violations.length === 0) {
    console.log('✓ Hook 与脚本越权扫描通过（Hook 仅走快速白名单；preset:sync 不触达正式发布；全量入口只有 check:full）')
    process.exit(0)
  }
  console.error(`✗ Hook 与脚本越权扫描失败（${violations.length} 项）：`)
  for (const v of violations) console.error(`  - ${v}`)
  console.error('\n  规则见 scripts/check-hook-policy.mjs 与 scripts/lib/check-policy.mjs；不要放宽闸门，改回正确入口。')
  process.exit(1)
}
