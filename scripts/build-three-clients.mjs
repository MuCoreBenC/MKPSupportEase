#!/usr/bin/env node
/**
 * **测试三个编译**：从一个起点版本往后编三个连续预览号的 `.app`。
 *
 * ```bash
 * npm run build:three                      # 起点 = 当前 version.toml
 * npm run build:three -- --from 0.0.20-preview.6
 * npm run build:three -- --from 0.1.1-preview.4 --presets
 * npm run build:three -- --dry-run         # 只打印将要做的事，一个字节不改
 * npm run build:three -- --force           # 已存在的包也重编
 * ```
 *
 * # 取号规则
 *
 * 起点就是**最小号**：`0.1.1-preview.4` → 编 4 / 5 / 6，**编完版本号停在 4**。
 * 起点写在 `--from`，缺省才读 `version.toml`；不靠当前值猜方向。
 *
 * # 它保证的三件事
 *
 * 1. 每个包自报的版本 = 目录名（`plutil` 校验，不等就停）。
 * 2. 只收 `.app`，目录里不留 dmg。
 * 3. 不管成功还是编译失败，`version.toml` 与四个派生文件都回到起点（`finally`）。
 *
 * # 为什么不提交
 *
 * 「停在起点」等于把预览号往回写；6/7/8 这种没打过 tag 的本地测试号可以这么干，
 * 但**不要提交**。真发版前跑 `npm run version:ensure`，它会按远端状态收敛回下一个
 * 待交付号。
 */
import { execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = fileURLToPath(new URL('.', import.meta.url))
const ROOT = resolve(HERE, '..')
const VERSION_FILE = join(ROOT, 'version.toml')
const OUT_ROOT = join(ROOT, 'target', 'local-clients')
const BUNDLED_APP = join(ROOT, 'target', 'release', 'bundle', 'macos', 'SupportEase.app')
const VERSION_RE = /^(\d+\.\d+\.\d+)-preview\.(\d+)$/

const argv = process.argv.slice(2)
const has = (flag) => argv.includes(flag)
const valueOf = (flag) => {
  const i = argv.indexOf(flag)
  return i >= 0 ? argv[i + 1] : undefined
}

if (has('--help') || has('-h')) {
  console.log(`用法：
  npm run build:three                       起点 = 当前 version.toml
  npm run build:three -- --from <x.y.z-preview.N>
  npm run build:three -- --dry-run          只打印计划
  npm run build:three -- --force            已存在也重编
  npm run build:three -- --presets          编完顺手生成 development 测试预设`)
  process.exit(0)
}

/** 从 version.toml 读当前版本（唯一的真值）。 */
function readVersion() {
  const text = readFileSync(VERSION_FILE, 'utf8')
  const m = text.match(/^version\s*=\s*"([^"]+)"/m)
  if (!m) throw new Error('version.toml 里没有 version = "..."')
  return m[1]
}

/** 只改 version.toml 那一行，别的字节不动。 */
function writeVersion(version) {
  const text = readFileSync(VERSION_FILE, 'utf8')
  const next = text.replace(/^version\s*=\s*"[^"]+"/m, `version = "${version}"`)
  if (next === text && !text.includes(`version = "${version}"`)) {
    throw new Error('改不动 version.toml（找不到 version 行）')
  }
  writeFileSync(VERSION_FILE, next)
}

/** 同步派生四处（package.json / tauri.conf.json / Cargo.toml / Cargo.lock）。 */
function syncVersion() {
  execFileSync('node', ['scripts/version.mjs', 'sync'], { cwd: ROOT, stdio: 'inherit' })
}

/** 读包内自报的版本；macOS 用 plutil，其他平台退到 grep Info.plist。 */
function bundleVersion() {
  const plist = join(BUNDLED_APP, 'Contents', 'Info.plist')
  if (!existsSync(plist)) throw new Error(`没找到 ${plist}（这次编译没产出 .app）`)
  const out = execFileSync('plutil', ['-extract', 'CFBundleShortVersionString', 'raw', '-o', '-', plist], {
    encoding: 'utf8',
  })
  return out.trim()
}

const from = valueOf('--from') ?? readVersion()
const m = VERSION_RE.exec(from.trim())
if (m === null) {
  console.error(`起点版本认不出（要 x.y.z-preview.N）：${from}`)
  process.exit(1)
}
const base = m[1]
const first = Number(m[2])
const targets = [first, first + 1, first + 2].map((n) => ({
  version: `${base}-preview.${n}`,
  dir: join(OUT_ROOT, `preview.${n}`),
}))

console.log(`起点  ${from}`)
console.log(`编译  ${targets.map((t) => t.version).join(' / ')}`)
console.log(`产物  ${OUT_ROOT}/preview.<n>/SupportEase.app`)
console.log(`结束  版本号停回 ${from}`)

if (has('--dry-run')) {
  for (const t of targets) {
    const done = existsSync(join(t.dir, 'SupportEase.app')) ? '（已有，会跳过）' : ''
    console.log(`  · ${t.version} → ${t.dir}${done}`)
  }
  process.exit(0)
}

mkdirSync(OUT_ROOT, { recursive: true })

try {
  for (const target of targets) {
    const dest = join(target.dir, 'SupportEase.app')
    if (existsSync(dest) && !has('--force')) {
      console.log(`\n== ${target.version}：已有包，跳过（要重编加 --force）`)
      continue
    }

    console.log(`\n== 编译 ${target.version}`)
    writeVersion(target.version)
    syncVersion()

    execFileSync('npm', ['run', 'tauri', '--', 'build', '--bundles', 'app'], {
      cwd: ROOT,
      stdio: 'inherit',
    })

    const reported = bundleVersion()
    if (reported !== target.version) {
      throw new Error(`包自报版本 ${reported} ≠ ${target.version}：不把错号包放进目录`)
    }

    /* 目录里只留 .app：历史上拷进来的 dmg 一并清掉 */
    mkdirSync(target.dir, { recursive: true })
    rmSync(dest, { recursive: true, force: true })
    for (const name of readdirSync(target.dir)) {
      if (name.endsWith('.dmg')) rmSync(join(target.dir, name), { force: true })
    }
    cpSync(BUNDLED_APP, dest, { recursive: true })
    console.log(`   ✔ ${target.version} → ${dest}`)
  }
} finally {
  /* 编译失败也要回到起点，别把工作区留在中间号 */
  writeVersion(from)
  syncVersion()
  console.log(`\n版本号已停回 ${from}`)
}

if (has('--presets')) {
  console.log('\n== 生成 development 测试预设')
  execFileSync('node', ['scripts/make-development-snapshot.mjs', '--from', from], {
    cwd: ROOT,
    stdio: 'inherit',
  })
}
