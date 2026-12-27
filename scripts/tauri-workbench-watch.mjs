/**
 * 工作台 dev 的 Rust 源码看门狗。
 *
 * 为什么不直接去掉 `tauri dev --no-watch`：
 * 发版事务会写 version 文件（Cargo.toml / package.json / Cargo.lock / tauri.conf.json），
 * 那些文件在 Tauri 自带 watcher 的清单里。开着 watcher 时，发版一落盘就把 dev 进程
 * 杀在半路（2026-10-06 踩过）。所以工作台 dev 保留 `--no-watch`，本脚本只盯
 * **真正的 Rust 源码**（`.rs` / `build.rs` / crate 的 Cargo.toml），不盯版本文件。
 *
 * 用法：`npm run tauri:workbench:dev:watch`
 */
import { spawn, spawnSync } from 'node:child_process'
import { readdirSync, statSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const REPO_ROOT = resolve(fileURLToPath(new URL('../', import.meta.url)))
const WATCH_DIRS = [join(REPO_ROOT, 'src-tauri', 'src'), join(REPO_ROOT, 'crates')]
const WATCH_FILES = [join(REPO_ROOT, 'src-tauri', 'build.rs')]
const IGNORE_DIRS = new Set(['target', 'node_modules', '.git', '.draft'])
const POLL_MS = 1000
const DEBOUNCE_MS = 700

/** 只收集会影响 cargo 编译的 Rust 源码；版本文件刻意不在这里。 */
function snapshot() {
  const out = new Map()
  const add = (file) => {
    try {
      const st = statSync(file)
      out.set(file, `${st.mtimeMs}:${st.size}`)
    } catch {
      // 文件被删/暂时不存在：下一次变化会体现，不把缺失当错误。
    }
  }
  const walk = (dir) => {
    let entries
    try {
      entries = readdirSync(dir, { withFileTypes: true })
    } catch {
      return
    }
    for (const entry of entries) {
      const path = join(dir, entry.name)
      if (entry.isDirectory()) {
        if (!IGNORE_DIRS.has(entry.name)) walk(path)
      } else if (/\.rs$/.test(entry.name) || entry.name === 'Cargo.toml') {
        add(path)
      }
    }
  }
  for (const dir of WATCH_DIRS) walk(dir)
  for (const file of WATCH_FILES) add(file)
  return out
}

function diffLabel(before, after) {
  const changed = []
  for (const [file, stamp] of after) {
    if (before.get(file) !== stamp) changed.push(relative(REPO_ROOT, file))
  }
  for (const file of before.keys()) {
    if (!after.has(file)) changed.push(relative(REPO_ROOT, file))
  }
  return changed.slice(0, 5).join(', ') + (changed.length > 5 ? ` … (+${changed.length - 5})` : '')
}

let child = null
let stopping = false
let restarting = false
let debounce = null
let baseline = snapshot()

function killTree(done) {
  if (!child || child.exitCode !== null || child.signalCode !== null) {
    done()
    return
  }
  const pid = child.pid
  if (process.platform === 'win32') {
    spawnSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' })
    setTimeout(done, 400)
    return
  }
  let finished = false
  const finish = () => {
    if (finished) return
    finished = true
    clearTimeout(force)
    done()
  }
  const force = setTimeout(() => {
    try {
      process.kill(-pid, 'SIGKILL')
    } catch {
      // 已经退出了
    }
    finish()
  }, 3000)
  child.once('exit', finish)
  try {
    process.kill(-pid, 'SIGINT')
  } catch {
    finish()
  }
}

function start() {
  if (stopping) return
  restarting = false
  child = spawn(process.execPath, ['scripts/tauri-workbench.mjs', 'dev'], {
    cwd: REPO_ROOT,
    stdio: 'inherit',
    detached: process.platform !== 'win32',
  })
  child.on('exit', (code, signal) => {
    if (stopping) process.exit(code ?? (signal ? 1 : 0))
    if (restarting) return
    process.exit(code ?? (signal ? 1 : 0))
  })
}

function scheduleRestart(label) {
  if (stopping || restarting) return
  restarting = true
  console.log(`\n[Rust watch] ${label} 变了 → 重启工作台 dev（会重新编译）\n`)
  killTree(start)
}

console.log('[Rust watch] 盯住 src-tauri/src、crates/*.rs、build.rs；版本文件不盯，避免发版时误重启。')
console.log('[Rust watch] 改前端仍走 vite HMR；改 Rust 会自动重启本命令。')
start()

const timer = setInterval(() => {
  if (stopping || restarting) return
  const now = snapshot()
  for (const [file, stamp] of now) {
    if (baseline.get(file) !== stamp) {
      baseline = now
      clearTimeout(debounce)
      debounce = setTimeout(() => scheduleRestart(relative(REPO_ROOT, file)), DEBOUNCE_MS)
      return
    }
  }
  for (const file of baseline.keys()) {
    if (!now.has(file)) {
      baseline = now
      clearTimeout(debounce)
      debounce = setTimeout(() => scheduleRestart(relative(REPO_ROOT, file)), DEBOUNCE_MS)
      return
    }
  }
}, POLL_MS)

function stop() {
  if (stopping) return
  stopping = true
  clearInterval(timer)
  clearTimeout(debounce)
  killTree(() => process.exit(0))
}

process.on('SIGINT', stop)
process.on('SIGTERM', stop)
