/**
 * **检查触发规则的唯一来源**：什么变更 → 该跑什么检查。
 *
 * 被这些入口共同消费，别处不许再写第二套路径分类或「origin/main...HEAD 里有没有 .rs」：
 * - `scripts/check/hook-gate.mjs`（pre-commit / pre-push 的真正执行者）
 * - `scripts/check/run.mjs`（本地显式命令 / CI 的 job 入口）
 * - `scripts/check/ci-plan.mjs`（CI 变更分类 → job 开关）
 * - `scripts/preset-sync.mjs` / `scripts/preset-publish.mjs`（两条独立链路各自的计划）
 * - `scripts/check-hook-policy.mjs` 与 `scripts/check/check-policy.test.mjs`（防回归）
 *
 * 铁律：
 * 1. 按**本次实际变更**判定（暂存区 / 本次推送范围 / PR diff），不按分支累计历史；
 * 2. 日常模式（pre-commit / pre-push / preset-sync）只允许 `kind: 'fast'` 的步骤；
 *    `cargo test`、`check:rust`、`check:web`、`check:full`、`presets publish` 一律不在其中；
 * 3. 全量测试只留 `mode: 'full'`（显式 `npm run check:full`）与 CI；
 * 4. 正式发布只留 `mode: 'preset-publish'`（显式 `npm run preset:publish -- --confirm` / `ship`）。
 */
import { execFileSync } from 'node:child_process'
import { WORKBENCH_TARGET } from '../target-dirs.mjs'

const EMPTY_TREE = '4b825dc642cb6eb9a060e54bf8d69288fbee4904'
const ZERO_SHA = /^0+$/

export const EMPTY_TREE_SHA = EMPTY_TREE

function norm(p) {
  return String(p ?? '').replaceAll('\\', '/').replace(/^\.\//, '')
}

function pushUniq(arr, value) {
  if (!arr.includes(value)) arr.push(value)
}

/** 只按**本次变更的文件**分类；任何入口都不得自己再写一套路径判断。 */
export function classifyChanges(files) {
  const out = {
    files: [],
    presetSource: [],
    presetDelivery: [],
    presetGenerated: [],
    presetLedger: [],
    presetGenerator: [],
    rust: [],
    web: [],
    docs: [],
    tooling: [],
    version: [],
  }
  const seen = new Set()
  for (const raw of files || []) {
    const p = norm(raw)
    if (!p || seen.has(p)) continue
    seen.add(p)
    out.files.push(p)

    const isPresetSource = p.startsWith('presets/')
    const isLedger =
      p === 'preset-data/production/publish-tag.json' ||
      p === 'preset-data/production/release-index.jsonl'
    const isDelivery = !isLedger && p.startsWith('preset-data/production/')
    const isGenerated =
      p.startsWith('crates/preset/assets/presets/') ||
      p === 'src-tauri/src/runtime/catalog.generated.json' ||
      p === 'workbench/built.json'
    const generatedOrDelivery = isDelivery || isLedger || isGenerated

    if (isPresetSource) pushUniq(out.presetSource, p)
    if (isLedger) pushUniq(out.presetLedger, p)
    if (isDelivery) pushUniq(out.presetDelivery, p)
    if (isGenerated) pushUniq(out.presetGenerated, p)

    const isGenerator =
      (p.startsWith('crates/preset/') && !isGenerated) ||
      p === 'src-tauri/src/bin/presets.rs' ||
      p.startsWith('src-tauri/src/workbench/') ||
      p === 'scripts/lib/publish-flow.mjs' ||
      p === 'scripts/preset-sync.mjs' ||
      p === 'scripts/preset-publish.mjs'
    if (isGenerator) pushUniq(out.presetGenerator, p)

    const isRust =
      p.endsWith('.rs') ||
      /(^|\/)(Cargo\.toml|Cargo\.lock)$/.test(p) ||
      p === 'rust-toolchain.toml' ||
      p === 'clippy.toml' ||
      p.startsWith('src-tauri/') ||
      p.startsWith('crates/') ||
      p.startsWith('installer/')
    // 三处生成物与预设源不算 Rust 变更：改 TOML 生成后不该拖起 clippy
    if (isRust && !generatedOrDelivery && !isPresetSource) pushUniq(out.rust, p)

    const isWeb =
      p.startsWith('src/') ||
      p === 'index.html' ||
      p === 'workbench.html' ||
      p.startsWith('public/') ||
      p.startsWith('tools/') ||
      [
        'vite.config.ts',
        'vitest.config.ts',
        'tsconfig.json',
        'tsconfig.app.json',
        'tsconfig.node.json',
        'eslint.config.js',
        '.stylelintrc.json',
      ].includes(p)
    if (isWeb) pushUniq(out.web, p)

    const isDoc =
      p.startsWith('docs/') ||
      /\.(md|png|jpe?g|gif|svg|webp)$/i.test(p) ||
      p === 'LICENSE'
    if (isDoc && !isPresetSource && !generatedOrDelivery) pushUniq(out.docs, p)

    const isTooling =
      p.startsWith('scripts/') ||
      p.startsWith('.github/') ||
      p === 'package.json' ||
      p === 'package-lock.json' ||
      p === '.gitattributes' ||
      p === '.gitignore' ||
      (p.startsWith('workbench/') && p !== 'workbench/built.json')
    if (isTooling) pushUniq(out.tooling, p)

    if (['version.toml', 'package.json', 'src-tauri/Cargo.toml', 'src-tauri/tauri.conf.json', 'Cargo.lock'].includes(p)) {
      pushUniq(out.version, p)
    }
  }
  return out
}

/** 从 Rust 变更文件推导受影响的 Cargo package / 是否需要 workbench 档。 */
export function rustPackages(rustFiles) {
  const packages = new Set()
  let workbench = false
  let workspace = false
  for (const raw of rustFiles || []) {
    const p = norm(raw)
    if (p.startsWith('crates/postprocess/')) packages.add('mkpse-postprocess')
    else if (p.startsWith('crates/preset/')) packages.add('mkpse-preset')
    else if (p.startsWith('src-tauri/')) {
      packages.add('mkp-support-ease')
      workbench = true
    } else if (
      /(^|\/)(Cargo\.toml|Cargo\.lock)$/.test(p) ||
      p === 'rust-toolchain.toml' ||
      p === 'clippy.toml'
    ) {
      workspace = true
    }
  }
  return { packages: [...packages].sort(), workbench, workspace }
}

/* ------------------------------------------------------------------ */
/* 检查步骤定义：命令只在这里登记一次；各模式只负责选步骤                */
/* ------------------------------------------------------------------ */

const DATA_CHECKS = [
  { id: 'file-truth', label: '文件真相源（SHA/清单）', cmd: 'node', args: ['scripts/check-file-truth.mjs'] },
  { id: 'data-spaces', label: '交付空间结构', cmd: 'node', args: ['scripts/check-data-spaces.mjs'] },
  { id: 'catalog-compat', label: '交付 catalog 兼容', cmd: 'node', args: ['scripts/check-catalog-compat.mjs'] },
  { id: 'release-source', label: '发布来源地址', cmd: 'node', args: ['scripts/check-release-source.mjs'] },
  // 发布索引完整性（账本 ↔ assetReleases ↔ 已发布快照 ↔ 基线）：免编译镜像，判据与 Rust release_index 对齐
  { id: 'preset-release', label: '预设发布闸（账本+索引）', cmd: 'node', args: ['scripts/check-preset-release.mjs'] },
  // 发版清单防错：版本单一真源 / 产物名含版本 / 资产名与 URL 同源 / .sig 形状
  { id: 'release-manifest', label: '发版清单防错', cmd: 'node', args: ['scripts/check-release-manifest.mjs'] },
]

function cloneStep(s, patch = {}) {
  return {
    ...s,
    args: s.args ? [...s.args] : undefined,
    env: s.env ? { ...s.env } : undefined,
    ...patch,
  }
}

const STEP_DEFS = {
  'version-check': { id: 'version-check', label: '版本号策略', kind: 'fast', cmd: 'node', args: ['scripts/version.mjs', 'check'] },
  'copy-check': { id: 'copy-check', label: '界面文案', kind: 'fast', cmd: 'node', args: ['scripts/check-copy.mjs'] },
  'hook-policy': { id: 'hook-policy', label: 'Hook 策略扫描', kind: 'fast', cmd: 'node', args: ['scripts/check-hook-policy.mjs'] },
  'policy-tests': {
    id: 'policy-tests',
    label: '检查策略自测',
    kind: 'fast',
    cmd: 'node',
    args: ['--test', 'scripts/check/check-policy.test.mjs'],
  },
  'file-truth': { ...DATA_CHECKS[0], kind: 'fast' },
  'data-spaces': { ...DATA_CHECKS[1], kind: 'fast' },
  'catalog-compat': { ...DATA_CHECKS[2], kind: 'fast' },
  'release-source': { ...DATA_CHECKS[3], kind: 'fast' },
  'preset-release': { ...DATA_CHECKS[4], kind: 'fast' },
  'artifact-boundary': {
    id: 'artifact-boundary',
    label: '产物边界',
    kind: 'fast',
    cmd: 'node',
    args: ['scripts/check-artifact-boundary.mjs'],
  },
  'rust-fmt': { id: 'rust-fmt', label: 'rustfmt 检查', kind: 'fast', cmd: 'cargo', args: ['fmt', '--all', '--', '--check'] },
  addressing: { id: 'addressing', label: '寻址扫描', kind: 'fast', cmd: 'node', args: ['scripts/check/addressing.mjs'] },
  'web-tsc': {
    id: 'web-tsc',
    label: '前端类型检查',
    kind: 'fast',
    cmd: 'node',
    args: ['node_modules/typescript/bin/tsc', '-b'],
  },
}

const PRESET_CLI = ['scripts/cargo-workbench.mjs', 'run', '-p', 'mkp-support-ease', '--features', 'workbench', '--bin', 'presets', '--']

export function presetGenerateStep(kind = 'fast') {
  return {
    id: 'preset-generate',
    label: kind === 'fast' ? '生成预设交付产物' : '正式发布·生成',
    kind,
    cmd: 'node',
    args: [...PRESET_CLI, 'generate', '--all', ...(kind === 'fast' ? ['--reconcile-index'] : [])],
  }
}

export function presetVerifyStep(kind = 'fast') {
  return {
    id: 'preset-verify',
    label: kind === 'fast' ? '校验交付一致性' : '正式发布·发布后校验',
    kind,
    cmd: 'node',
    args: [...PRESET_CLI, 'verify', ...(kind === 'fast' ? ['--allow-unpublished'] : [])],
  }
}

export function formalPublishStep() {
  return {
    id: 'preset-publish-tx',
    label: '正式发布事务（审计/账本/Tag/提交推送）',
    kind: 'publish',
    cmd: 'node',
    args: [...PRESET_CLI, 'publish', '--confirm', '--no-review'],
  }
}

export function readonlyCheckSteps(kind = 'fast') {
  return DATA_CHECKS.map((s) => cloneStep(s, { kind }))
}

function fastDataSteps(opts = {}) {
  const releaseArgs = ['scripts/check-preset-release.mjs']
  if (opts.releaseRev) releaseArgs.push('--rev', opts.releaseRev)
  if (opts.releaseFromIndex) releaseArgs.push('--from-index')
  if (opts.releaseBase) releaseArgs.push('--base', opts.releaseBase)
  else if (opts.baseMissing) releaseArgs.push('--base-missing')
  return [
    cloneStep(STEP_DEFS['file-truth']),
    cloneStep(STEP_DEFS['data-spaces']),
    cloneStep(STEP_DEFS['catalog-compat']),
    cloneStep(STEP_DEFS['release-source']),
    cloneStep(STEP_DEFS['preset-release'], { args: releaseArgs }),
    cloneStep(STEP_DEFS['artifact-boundary'], { args: ['scripts/check-artifact-boundary.mjs', '--stdin-files'] }),
  ]
}

function fastRustSteps(rustFiles) {
  const { packages, workbench, workspace } = rustPackages(rustFiles)
  const steps = [cloneStep(STEP_DEFS['rust-fmt'])]
  const add = (s) => steps.push(s)
  const bypass = 'ALLOW_RUST_CHECK'

  if (workspace) {
    add({
      id: 'rust-clippy-workspace',
      label: 'clippy（workspace）',
      kind: 'fast',
      cmd: 'cargo',
      args: ['clippy', '--all-targets', '--', '-D', 'warnings'],
      bypassEnv: bypass,
    })
  }
  for (const pkg of packages) {
    add({
      id: `rust-clippy-${pkg}`,
      label: `clippy（${pkg}）`,
      kind: 'fast',
      cmd: 'cargo',
      args: ['clippy', '--all-targets', '-p', pkg, '--', '-D', 'warnings'],
      bypassEnv: bypass,
    })
  }
  if (workbench || workspace) {
    add({
      id: 'rust-clippy-workbench',
      label: 'clippy（mkp-support-ease · workbench）',
      kind: 'fast',
      cmd: 'cargo',
      args: ['clippy', '--all-targets', '-p', 'mkp-support-ease', '--features', 'workbench', '--', '-D', 'warnings'],
      env: { CARGO_TARGET_DIR: WORKBENCH_TARGET },
      bypassEnv: bypass,
    })
  }
  for (const s of steps) {
    if (s.id === 'rust-fmt') s.bypassEnv = bypass
  }
  steps.push(cloneStep(STEP_DEFS.addressing, { bypassEnv: bypass }))
  return steps
}

function fastWebSteps(webFiles) {
  const steps = [cloneStep(STEP_DEFS['web-tsc'])]
  const lintable = webFiles.filter((p) => /\.(mjs|cjs|js|jsx|ts|tsx)$/.test(p))
  if (lintable.length) {
    steps.push({
      id: 'web-eslint',
      label: `eslint（变更的 ${lintable.length} 个文件）`,
      kind: 'fast',
      cmd: 'node',
      args: ['node_modules/eslint/bin/eslint.js', ...lintable],
    })
  }
  const css = webFiles.filter((p) => p.endsWith('.css'))
  if (css.length) {
    steps.push({
      id: 'web-stylelint',
      label: `stylelint（变更的 ${css.length} 个文件）`,
      kind: 'fast',
      cmd: 'node',
      args: ['node_modules/stylelint/bin/stylelint.mjs', ...css],
    })
  }
  return steps
}

function hasAny(c, keys) {
  return keys.some((k) => c[k].length > 0)
}

const PRESET_DATA_KEYS = ['presetSource', 'presetDelivery', 'presetGenerated', 'presetLedger', 'presetGenerator']

/* ------------------------------------------------------------------ */
/* 各模式的计划                                                         */
/* ------------------------------------------------------------------ */

export const FAST_MODES = new Set(['pre-commit', 'pre-push', 'preset-sync'])

export function planChecks({
  mode,
  changedFiles = [],
  baseMissing = false,
  deletedFiles = [],
  releaseBase = null,
  releaseRev = null,
} = {}) {
  const c = classifyChanges(changedFiles)
  // 删除的文件仍算「本次变更」（产物边界要知道），但不能喂给 eslint/stylelint：
  // 它们已不在工作区，传给检查器只会报 "No files matching the pattern"。
  const deleted = new Set(deletedFiles.map(norm))
  const lintableWeb = c.web.filter((p) => !deleted.has(p))
  const data = hasAny(c, PRESET_DATA_KEYS)
  const rust = c.rust.length > 0
  const web = lintableWeb.length > 0
  const tooling = c.tooling.length > 0
  let steps = []

  if (mode === 'pre-commit') {
    if (data) {
      steps = [
        cloneStep(STEP_DEFS['file-truth']),
        cloneStep(STEP_DEFS['data-spaces']),
        cloneStep(STEP_DEFS['preset-release'], {
          args: ['scripts/check-preset-release.mjs', '--from-index', '--base', 'HEAD'],
        }),
        cloneStep(STEP_DEFS['artifact-boundary'], { args: ['scripts/check-artifact-boundary.mjs', '--staged', '--allow-snapshot'] }),
      ]
    }
  } else if (mode === 'pre-push') {
    steps.push(
      cloneStep(STEP_DEFS['version-check']),
      cloneStep(STEP_DEFS['copy-check']),
      cloneStep(STEP_DEFS['hook-policy']),
    )
    if (tooling) steps.push(cloneStep(STEP_DEFS['policy-tests']))
    if (data) {
      const fast = fastDataSteps({
        releaseBase,
        releaseRev,
        baseMissing: baseMissing || !releaseBase,
      })
      steps.push(
        ...fast.map((s) =>
          s.id === 'artifact-boundary' ? { ...s, bypassEnv: 'ALLOW_PRESET_ARTIFACTS' } : s,
        ),
      )
    }
    if (rust) steps.push(...fastRustSteps(c.rust))
    if (web) steps.push(...fastWebSteps(lintableWeb))
  } else if (mode === 'preset-sync') {
    steps = [presetGenerateStep('fast'), ...readonlyCheckSteps('fast'), presetVerifyStep('fast')]
  } else if (mode === 'preset-publish') {
    steps = [
      presetGenerateStep('publish'),
      ...readonlyCheckSteps('publish'),
      formalPublishStep(),
      presetVerifyStep('publish'),
      ...readonlyCheckSteps('publish').map((s) => ({ ...s, id: `${s.id}-post`, label: `${s.label}（发布后）` })),
    ]
  } else if (mode === 'full') {
    steps = [...jobSteps('web'), ...jobSteps('rust')]
  } else if (mode === 'ci-pr' || mode === 'ci-main') {
    const plan = ciPlanFromChanges(mode, changedFiles, { baseMissing })
    if (plan.preset_data) {
      steps.push(...readonlyCheckSteps('fast'))
      steps.push(cloneStep(STEP_DEFS['artifact-boundary']))
      steps.push({
        id: 'preset-release-gate',
        label: '预设发布账本闸',
        kind: plan.preset_ledger ? 'publish' : 'fast',
        cmd: 'node',
        args: ['scripts/check-preset-release.mjs', ...(plan.preset_ledger ? ['--strict'] : [])],
      })
    }
    if (plan.web_full) {
      steps.push({
        id: 'job-web',
        label: 'CI web（lint / tsc / build / 产物边界）',
        kind: 'full',
        cmd: 'npm',
        args: ['run', 'check:web'],
      })
    }
    if (plan.rust) {
      steps.push(
        { id: 'job-rust', label: 'CI rust（fmt / clippy / cargo test）', kind: 'full', cmd: 'npm', args: ['run', 'check:rust'] },
        {
          id: 'job-rust-windows',
          label: 'CI rust-windows（fmt / clippy / cargo test / 安装器）',
          kind: 'full',
          cmd: 'npm',
          args: ['run', 'check:rust-windows'],
        },
      )
    }
  } else if (mode === 'data') {
    steps = readonlyCheckSteps('fast')
  } else {
    throw new Error(`不认识的检查模式：${mode}`)
  }

  assertAllowed(mode, steps)
  return steps
}

/** 给执行器打印的人话提示（不参与判定，只负责让「没跑什么」一眼可见）。 */
export function planNotes({ mode, changedFiles = [] } = {}) {
  const c = classifyChanges(changedFiles)
  const notes = []
  if (mode === 'pre-push' || mode === 'pre-commit') {
    if (c.rust.length === 0) notes.push('本次未运行 Rust 检查与测试（无 Rust 变更）')
    else notes.push('本次运行 Rust 静态检查（fmt + clippy），未运行 cargo test；全量测试只在 npm run check:full 与 CI')
    if (c.web.length === 0) notes.push('本次未运行前端检查（无前端变更）')
    notes.push('正式发布事务未触发（仅显式 npm run preset:publish / ship）')
  } else if (mode === 'preset-sync') {
    notes.push('本次未运行 cargo test 与 Rust/Web 检查（只做生成、数据一致性与快照提交）')
    notes.push('本次未进入正式发布事务（不改 publish-tag、不打正式 Tag）')
  } else if (mode === 'preset-publish') {
    notes.push('正式发布链路：写发布账本与 Tag（只由显式命令触发）')
  } else if (mode === 'full') {
    notes.push('显式全量检查：含前端构建与 cargo test（仅 npm run check:full 或 CI 会走到这里）')
  }
  return notes
}

/** 快速模式硬拦截：计划里混进全量/发布命令立即抛错（测试与执行前都会调）。 */
export function assertAllowed(mode, steps) {
  if (!FAST_MODES.has(mode)) return true
  const bad = []
  for (const s of steps || []) {
    if (s.kind !== 'fast') bad.push(`${s.id}: kind=${s.kind} 不允许出现在 ${mode}`)
    const text = [s.cmd, ...(s.args || [])].join(' ')
    if (/\bcargo\s+test\b/.test(text)) bad.push(`${s.id}: cargo test`)
    if (/check:(rust|web|full|all)\b/.test(text)) bad.push(`${s.id}: 调用全量入口`)
    if (/\bpresets\s+publish\b/.test(text)) bad.push(`${s.id}: 调用 presets publish`)
    if (/\bpreset-publish\b/.test(text)) bad.push(`${s.id}: 调用预设正式发布入口`)
  }
  if (bad.length) throw new Error(`检查策略违规（${mode} 只允许快速白名单）：${bad.join('；')}`)

  return true
}

/* ------------------------------------------------------------------ */
/* 推送范围：只算本次真正推上去的提交                                    */
/* ------------------------------------------------------------------ */

export function parsePushRefs(text) {
  const refs = []
  for (const line of String(text ?? '').split(/\r?\n/)) {
    const t = line.trim()
    if (!t) continue
    const parts = t.split(/\s+/)
    if (parts.length !== 4 || parts.some((x) => !x)) {
      throw new Error(`pre-push 输入格式不对（要 4 列）：${t}`)
    }
    const [localRef, localSha, remoteRef, remoteSha] = parts
    refs.push({ localRef, localSha, remoteRef, remoteSha })
  }
  return refs
}

function defaultGit(repo) {
  return (args) =>
    execFileSync('git', args, {
      cwd: repo,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    })
}

/**
 * 本次推送范围里有变化的文件（并集）。
 * - 已有远端分支：`remote_sha..local_sha`（只算这次新推的提交，不是分支累计历史）；
 * - 新分支首推：`merge-base(origin/main, local_sha)..local_sha`；
 * - 取不到基线时：对空树求差（仍只做快速检查，不升级为全量）。
 * - tag 引用与删除引用不参与代码检查。
 */
export function pushRangeFiles(refs, opts = {}) {
  const repo = opts.repo ?? process.cwd()
  const git = opts.git ?? defaultGit(repo)
  const files = new Set()
  const deletedFiles = new Set()
  const ranges = []
  const contexts = []
  const notes = []
  const gitOut = (args) => {
    try {
      return String(git(args) ?? '').trim()
    } catch {
      return null
    }
  }
  const mergeBaseWithMain = (localSha) => {
    for (const base of ['origin/main', 'main']) {
      const r = gitOut(['merge-base', base, localSha])
      if (r) return r
    }
    return null
  }

  for (const ref of refs || []) {
    if (ZERO_SHA.test(ref.localSha)) {
      notes.push(`删除引用：${ref.remoteRef}`)
      continue
    }
    /* 目标引用才决定这是不是分支推送：`git push origin HEAD:refs/heads/x` 时
       git 传进来的 local_ref 就是 "HEAD"，不能拿它判断（实测 2026-12-18）。 */
    if (!ref.remoteRef.startsWith('refs/heads/')) {
      notes.push(`非分支引用（不按代码变更检查）：${ref.remoteRef}`)
      continue
    }
    let base = null
    let context = 'existing-branch'
    if (!ZERO_SHA.test(ref.remoteSha) && gitOut(['cat-file', '-e', `${ref.remoteSha}^{commit}`]) !== null) {
      base = ref.remoteSha
      context = 'existing-branch'
    } else if (ZERO_SHA.test(ref.remoteSha)) {
      base = mergeBaseWithMain(ref.localSha)
      context = base ? 'new-branch' : 'no-base'
    } else {
      base = mergeBaseWithMain(ref.localSha)
      context = base ? 'fallback-base' : 'no-base'
    }

    let diff = null
    let deleted = null
    if (base) {
      diff = gitOut(['diff', '--name-only', '--diff-filter=ACDMRTUXB', base, ref.localSha])
      deleted = gitOut(['diff', '--name-only', '--diff-filter=D', base, ref.localSha])
    }
    if (diff === null) {
      base = EMPTY_TREE
      context = 'no-base'
      diff = gitOut(['diff', '--name-only', '--diff-filter=ACDMRTUXB', EMPTY_TREE, ref.localSha])
      deleted = gitOut(['diff', '--name-only', '--diff-filter=D', EMPTY_TREE, ref.localSha])
    }
    if (diff === null) throw new Error(`算不出推送范围：${ref.localRef} ${ref.localSha}`)
    ranges.push({
      localSha: ref.localSha,
      base: base && base !== EMPTY_TREE ? base : null,
      context,
    })
    if (!contexts.includes(context)) contexts.push(context)
    for (const line of diff.split(/\r?\n/)) {
      const p = norm(line)
      if (p) files.add(p)
    }
    for (const line of (deleted ?? '').split(/\r?\n/)) {
      const p = norm(line)
      if (p) deletedFiles.add(p)
    }
  }

  return {
    files: [...files].sort(),
    deletedFiles: [...deletedFiles].sort(),
    ranges,
    contexts,
    context: contexts.length === 1 ? contexts[0] : contexts.length ? 'mixed' : 'none',
    notes,
  }
}

/* ------------------------------------------------------------------ */
/* CI 计划：纯函数，ci-plan.mjs 只负责读 git diff 后调它                 */
/* ------------------------------------------------------------------ */

export function ciPlanFromChanges(mode, files, opts = {}) {
  const baseMissing = Boolean(opts.baseMissing)
  const c = classifyChanges(files)
  const data = hasAny(c, PRESET_DATA_KEYS)
  const ledger = c.presetLedger.length > 0
  const rust = c.rust.length > 0
  const web = c.web.length > 0
  const tooling = c.tooling.length > 0
  const docsOnly = c.files.length > 0 && !data && !rust && !web && !tooling

  if (baseMissing) {
    return {
      mode,
      web_full: true,
      rust: true,
      preset_data: true,
      preset_ledger: false,
      tooling: true,
      docs_only: false,
      base_missing: true,
    }
  }
  if (mode === 'ci-main') {
    return {
      mode,
      web_full: true,
      rust: true,
      preset_data: data,
      preset_ledger: ledger,
      tooling,
      docs_only: docsOnly,
      base_missing: false,
    }
  }
  return {
    mode,
    web_full: web || tooling,
    rust,
    preset_data: data,
    preset_ledger: ledger,
    tooling,
    docs_only: docsOnly,
    base_missing: false,
  }
}

/* ------------------------------------------------------------------ */
/* 显式 job 的步骤（run.mjs 用；CI / 本地同一个入口）                     */
/* ------------------------------------------------------------------ */

const WINDOWS_INSTALLER = [
  {
    id: 'job-rust-windows-installer',
    label: '安装器 cargo check',
    kind: 'full',
    cmd: 'cargo',
    args: ['check', '--manifest-path', 'installer/Cargo.toml', '--bin', 'mkp-installer'],
    env: { MKP_APP_VERSION: '0.0.0', CARGO_TARGET_DIR: 'target-installer' },
  },
  {
    id: 'job-rust-windows-uninstaller',
    label: '卸载器 cargo check',
    kind: 'full',
    cmd: 'cargo',
    args: [
      'check',
      '--manifest-path',
      'installer/Cargo.toml',
      '--bin',
      'mkp-uninstaller',
      '--features',
      'uninstall-only',
    ],
    env: { MKP_APP_VERSION: '0.0.0', CARGO_TARGET_DIR: 'target-installer' },
  },
]

export const FULL_STEPS = {
  web: [
    { id: 'job-web-version', label: '版本号策略', kind: 'full', cmd: 'node', args: ['scripts/version.mjs', 'check'] },
    { id: 'job-web-lint', label: '前端 lint 与静态闸', kind: 'full', cmd: 'npm', args: ['run', 'lint'] },
    { id: 'job-web-tsc', label: 'TypeScript 类型检查', kind: 'full', cmd: 'node', args: ['node_modules/typescript/bin/tsc', '-b'] },
    { id: 'job-web-build', label: '前端构建', kind: 'full', cmd: 'npm', args: ['run', 'build'] },
    { id: 'job-web-bundle', label: '打包与产物检查', kind: 'full', cmd: 'npm', args: ['run', 'check:bundle'] },
    { id: 'job-web-zero-network', label: '零网络检查', kind: 'full', cmd: 'npm', args: ['run', 'check:zero-network'] },
    { id: 'job-web-channel-args', label: '更新渠道参数检查', kind: 'full', cmd: 'npm', args: ['run', 'check:channel-args'] },
    { id: 'job-web-release-source', label: '发布来源检查', kind: 'full', cmd: 'npm', args: ['run', 'check:release-source'] },
    { id: 'job-web-artifacts', label: '产物边界', kind: 'full', cmd: 'node', args: ['scripts/check-artifact-boundary.mjs'] },
  ],
  rust: [
    { id: 'job-rust-fmt', label: 'rustfmt 检查', kind: 'full', cmd: 'cargo', args: ['fmt', '--all', '--', '--check'] },
    { id: 'job-rust-clippy', label: 'clippy（workspace）', kind: 'full', cmd: 'cargo', args: ['clippy', '--all-targets', '--', '-D', 'warnings'] },
    {
      id: 'job-rust-clippy-workbench',
      label: 'clippy（mkp-support-ease · workbench）',
      kind: 'full',
      cmd: 'cargo',
      args: ['clippy', '--all-targets', '-p', 'mkp-support-ease', '--features', 'workbench', '--', '-D', 'warnings'],
      env: { CARGO_TARGET_DIR: WORKBENCH_TARGET },
    },
    { id: 'job-rust-test', label: 'cargo test', kind: 'full', cmd: 'cargo', args: ['test'] },
    {
      id: 'job-rust-test-workbench',
      label: 'cargo test（mkp-support-ease · workbench）',
      kind: 'full',
      cmd: 'cargo',
      args: ['test', '-p', 'mkp-support-ease', '--features', 'workbench'],
      env: { CARGO_TARGET_DIR: WORKBENCH_TARGET },
    },
    { id: 'job-rust-addressing', label: '寻址扫描', kind: 'full', cmd: 'node', args: ['scripts/check/addressing.mjs'] },
  ],
  build: [
    { id: 'job-build-installer', label: '构建 Windows 安装器', kind: 'full', cmd: 'npm', args: ['run', 'build:installer'] },
    { id: 'job-build-portable', label: '构建绿色版', kind: 'full', cmd: 'npm', args: ['run', 'build:portable'] },
  ],
}

export function jobSteps(name) {
  if (name === 'data') return readonlyCheckSteps('fast')
  if (name === 'rust-windows') {
    const base = [...FULL_STEPS.rust]
    if (process.platform === 'win32') base.push(...WINDOWS_INSTALLER)
    return base.map((s) => cloneStep(s))
  }
  const list = FULL_STEPS[name]
  if (!list) throw new Error(`不认识的检查 job：${name}`)
  return list.map((s) => cloneStep(s))
}
