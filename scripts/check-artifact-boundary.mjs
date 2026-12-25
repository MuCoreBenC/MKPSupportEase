#!/usr/bin/env node
/**
 * **产物边界闸** —— 别让开发时生成的东西混进正式交付。
 *
 * ```bash
 * npm run check:artifacts                 # 与 CHECK_BASE / origin/main 比
 * npm run check:artifacts -- --base X     # 与任意基准比
 * npm run check:artifacts -- --staged     # 只看暂存区（pre-commit 用）
 * node scripts/check-artifact-boundary.mjs --stdin-files  # 文件清单从 stdin 读（pre-push 本次推送范围）
 * ```
 *
 * # 它防的是哪一类事故（作者 2026-10-28）
 *
 * 「我改个预设测一下，AI 忘了还原就提交了，最后用户撞上一个根本不算 bug 的 bug。」
 *
 * 三条判据（都是零误报的，能用才敢天天跑）：
 *
 * | 判据 | 红了说明 |
 * |---|---|
 * | R1 交付目录变了，源没变、账本也没变 | 这批产物既不是生成同步也不是正式发布 —— 是测试残留 |
 * | R2 内核产物变了，源没变（生成器也没变） | 产物无源 —— 几乎必然是测试时重生成留下的 |
 * | R3 本该被忽略的路径进来了 | `dist/`、沙箱、临时脚本…… 有人 `-f` 强加了 |
 *
 * # 2026-12-18：普通同步 / 正式发布分离后的口径
 *
 * - 正式发布（`publish-tag.json` 变了）⇒ R1 放行；
 * - 普通同步（`preset:sync`）：交付产物与 `presets/` 源同批提交、账本不动 ⇒ R1 放行，
 *   属于「已生成、尚未正式发布」的快照；
 * - 交付变了但源、生成器、账本全都没变 ⇒ 仍然是测试残留，拦。
 *
 * 产物与源内容对不对由 `presets verify` / `presets diff` 管（`preset:sync` 会跑），
 * 这里刻意不做第二套，免得两个实现慢慢漂开。
 *
 * # 逃生口
 *
 * `ALLOW_PRESET_ARTIFACTS=1`：确实要「只提交产物」时用（会打印一行警告，写进 CI 日志）。
 */
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { classifyChanges } from './lib/check-policy.mjs'

/* ---------- 路径分类（唯一一批定义，改这里就够） ---------- */

const DELIVERY = 'preset-data/production/delivery'
const LEDGER = [
  'preset-data/production/publish-tag.json',
  'preset-data/production/release-index.jsonl',
]
const KERNEL_ARTIFACTS = ['crates/preset/assets/presets/', 'src-tauri/src/runtime/catalog.generated.json']

/** 本该被 `.gitignore` 挡住、绝不能出现在提交里的路径 */
const FORBIDDEN = [
  { prefix: 'dist/', why: 'Vite 构建产物（`.gitignore` 已挡，别 -f 强加）' },
  { prefix: 'dist-ssr/', why: '同上' },
  { prefix: 'client-assets/', why: '随包资产交付结果，构建时重建' },
  { prefix: 'workbench/.sandbox/', why: '测试模式那棵树（本机状态）' },
  { prefix: 'workbench/.draft/', why: '工作台草稿（本机状态）' },
  { prefix: 'tmp-shots/', why: '探针截图（一次走查的现场）' },
  { prefix: 'tmp-port/', why: '一次性脚本的临时落点' },
  { prefix: 'node_modules/', why: '依赖' },
  { prefix: 'target/', why: '构建产物' },
  { prefix: 'target-workbench/', why: '工作台构建产物' },
  { prefix: '.playwright-cli/', why: '浏览器验证会话快照' },
]

const isForbidden = (p) =>
  FORBIDDEN.find((f) => p === f.prefix.replace(/\/$/, '') || p.startsWith(f.prefix)) ??
  (/\.(orig|rej|bak|swp)$/.test(p) || /(^|\/)\.DS_Store$/.test(p)
    ? { prefix: p, why: '编辑器 / 系统的残留文件' }
    : null)

const RELEASE_MANIFESTS = [
  `${DELIVERY}/release.json`,
  `${DELIVERY}/release-preview.json`,
  `${DELIVERY}/release-windows.json`,
  `${DELIVERY}/release-windows-preview.json`,
]
/** 清单与它的分离签名同批写、同批提交；`.sig` 与清单属于同一类，不是预设交付产物。 */
const isReleaseManifest = (p) =>
  RELEASE_MANIFESTS.includes(p) || RELEASE_MANIFESTS.some((m) => p === `${m}.sig`)
const isDelivery = (p) =>
  (p === DELIVERY || p.startsWith(`${DELIVERY}/`)) && !isReleaseManifest(p)
const isLedger = (p) => LEDGER.includes(p)
const isKernelArtifact = (p) => KERNEL_ARTIFACTS.some((k) => p === k || p.startsWith(k))
/** 权威源 = `presets/` 下除交付目录（与发布清单）之外的一切 */
const isSource = (p) => p.startsWith('presets/') && !isDelivery(p) && !isReleaseManifest(p)

/**
 * 纯判定：给定变更文件清单，返回问题清单与计数（测试与 CLI 共用）。
 * `rulesSource`：是否有生成器/规则代码改动（例如 crates/preset、workbench 生成链路）。
 */
export function judgeArtifactBoundary(filesInput, opts = {}) {
  const files = [...new Set((filesInput || []).map((s) => String(s).replaceAll('\\', '/')).filter(Boolean))].sort()
  const classified = classifyChanges(files)
  const generator = classified.presetGenerator.length > 0
  const delivery = files.filter(isDelivery)
  const ledger = files.filter(isLedger)
  const kernel = files.filter(isKernelArtifact)
  const source = files.filter(isSource)
  const releaseManifests = files.filter(isReleaseManifest)
  const forbidden = files.map((p) => [p, isForbidden(p)]).filter(([, f]) => f !== null)

  const problems = []

  /* R1 —— 交付目录既能由正式发布（带账本）提交，也能由普通同步（与源/生成器同批）提交；
         两样都没有才是测试残留。 */
  if (delivery.length > 0 && ledger.length === 0 && source.length === 0 && !generator && opts.allowSnapshot !== true) {
    problems.push({
      id: 'R1',
      title: '交付目录变了，但源没变、发布账本也没变 —— 这批产物不是生成同步也不是正式发布',
      files: delivery,
      why:
        '`preset-data/production/delivery/` 只认两种来源：\n' +
        '    ① 正式发布（`publish-tag.json` 同批、写发布账本）；\n' +
        '    ② 普通生成同步（`npm run preset:sync`：`presets/` 源同批，`publish-tag.json` 不动）。\n' +
        '    两样都没有，说明这些字节是测试留下的或手改的。',
      fix:
        '两条路，选一条：\n' +
        '      · 这是测试残留 ⇒ 还原：`git restore --staged --worktree preset-data/production/delivery`\n' +
        '      · 这是要同步的源改动 ⇒ 走普通同步：`npm run preset:sync -- --confirm`；\n' +
        '        要正式发布 ⇒ `npm run preset:publish -- --confirm`',
    })
  }

  /* R2 —— 内核产物必须与源/生成器同批 */
  if (kernel.length > 0 && source.length === 0 && !generator) {
    problems.push({
      id: 'R2',
      title: '内核产物变了，但预设源（与生成器）都没变 —— 产物无源',
      files: kernel,
      why:
        '这两个位置是「配方 → 产物」那一层的输出：`crates/preset/assets/presets/*.toml`\n' +
        '    被 `include_str!` 编进客户端，`catalog.generated.json` 是随包目录。\n' +
        '    只改产物不改源，等于悄悄换掉所有用户的随包预设。',
      fix:
        '两条路，选一条：\n' +
        '      · 测试时重生成留下的 ⇒ `git restore --staged --worktree` 那两个路径\n' +
        '      · 真的改了配方或生成器 ⇒ 把 `presets/` 源 / 生成器改动一起提交',
    })
  }

  /* R3 —— 该被忽略的路径不该出现在变更里 */
  for (const [p, f] of forbidden) {
    problems.push({
      id: 'R3',
      title: '本该被忽略的路径进了变更',
      files: [p],
      why: `${f.why}。它被 \`.gitignore\` 挡着，出现在这里说明是 \`git add -f\` 强加的。`,
      fix: `git restore --staged '${p}'（或 \`git rm --cached\`）`,
    })
  }

  return {
    files,
    problems,
    counts: {
      delivery: delivery.length,
      ledger: ledger.length,
      kernel: kernel.length,
      source: source.length,
      generator: classified.presetGenerator.length,
      releaseManifests: releaseManifests.length,
    },
  }
}

/* ---------- git ---------- */

const git = (args) => {
  try {
    return execFileSync('git', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] })
  } catch (e) {
    return `__ERR__${String(e.stderr ?? e.message)}`
  }
}

function changedFiles({ staged, base, stdinFiles }) {
  if (stdinFiles) {
    const raw = stdinFiles.replace(/\0/g, '\n')
    const files = [...new Set(raw.split(/\r?\n/).map((s) => s.trim()).filter(Boolean))].sort()
    return { files }
  }
  const args = staged
    ? ['diff', '--cached', '--name-only', '--diff-filter=ACDMRTUXB', '-z']
    : ['diff', '--name-only', '--diff-filter=ACDMRTUXB', '-z', `${base}...HEAD`]
  const out = git(args)
  if (typeof out === 'string' && out.startsWith('__ERR__')) {
    return { error: out.slice(7).trim() }
  }
  return {
    files: [...new Set(out.split('\0').filter((s) => s !== ''))].sort(),
  }
}

/* ---------- 主判定（仅 CLI 调用） ---------- */

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const argv = process.argv.slice(2)
  const staged = argv.includes('--staged')
  const stdinMode = argv.includes('--stdin-files')
  /* pre-commit 在 file-truth/data-spaces 通过之后运行：允许只有生成的交付/清单快照。 */
  const allowSnapshot = argv.includes('--allow-snapshot')
  const baseArg = argv.indexOf('--base')
  const base = baseArg >= 0 ? (argv[baseArg + 1] ?? 'origin/main') : process.env.CHECK_BASE || 'origin/main'
  const allow = process.env.ALLOW_PRESET_ARTIFACTS === '1'

  if (staged && baseArg >= 0) {
    console.error('✗ --staged 与 --base 不能同时用（暂存区没有"基准"这个概念）')
    process.exit(2)
  }
  if (stdinMode && (staged || baseArg >= 0)) {
    console.error('✗ --stdin-files 与 --staged / --base 不能同时用')
    process.exit(2)
  }

  const stdinFiles = stdinMode ? readFileSync(0, 'utf8') : null
  const scope = stdinMode ? '本次推送范围' : staged ? '暂存区' : `${base}...HEAD`
  const got = changedFiles({ staged, base, stdinFiles })
  if (got.error) {
    console.error(`\n  产物边界：读不出变更清单（${scope}）`)
    console.error(`  ${got.error.split('\n')[0]}`)
    console.error(`\n  基准 \`${base}\` 在本地可能不存在。先：git fetch origin main\n`)
    process.exit(1)
  }

  const judged = judgeArtifactBoundary(got.files, { allowSnapshot })
  const { problems, counts } = judged
  const total = judged.files.length

  if (problems.length === 0) {
    const snapshot =
      counts.delivery > 0 && counts.ledger === 0
        ? '；交付为生成未发布快照（账本未动）'
        : ''
    console.log(
      `✓ 产物边界干净（${scope}：${total} 个变更文件；交付 ${counts.delivery} / 内核产物 ${counts.kernel} / 源 ${counts.source} / 发布清单 ${counts.releaseManifests}${snapshot}）`,
    )
    process.exit(0)
  }

  console.error(`\n  产物边界：${problems.length} 处不对（${scope}，${total} 个变更文件）\n`)
  for (const p of problems) {
    console.error(`  ✗ [${p.id}] ${p.title}`)
    const shown = p.files.slice(0, 8)
    for (const f of shown) console.error(`      ${f}`)
    if (p.files.length > shown.length) console.error(`      …还有 ${p.files.length - shown.length} 个`)
    console.error(`    ${p.why}`)
    console.error(`    怎么办：${p.fix}\n`)
  }

  if (allow) {
    console.error('  ⚠ ALLOW_PRESET_ARTIFACTS=1 —— 这次放行（会写进 CI 日志）。\n')
    process.exit(0)
  }

  console.error('  确实要这么提交（会留痕）：ALLOW_PRESET_ARTIFACTS=1 git push … / npm run …\n')
  process.exit(1)
}
