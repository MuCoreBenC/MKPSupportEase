#!/usr/bin/env node
/**
 * 发版清单防错闸（**流程防错**，不是"错误修复"）—— 纯 Node、跨平台，Windows 也能跑。
 *
 * 它把「版本号 / 产物名 / 资产 URL / 签名」四件互相约束的东西锁在一起，任何一件对不上
 * 就**直接退出、不产出清单**。客户端拿到「version 0.9.4 + 0.9.3 的 url + 0.9.3 的合法签名」
 * 在运行时修不了（它照规矩验签通过、装上、发现还是 0.9.3、下次又提示）—— 所以防线在发版侧。
 *
 * 检查项：
 *   1. 版本只从 `src-tauri/Cargo.toml` 取（不手抄、不猜）；
 *   2. 每份清单的 `version` 与 Cargo.toml 一致；
 *   3. `assets[].name` 含 `_<version>_`（塞旧包发新版 → 红字退出）；
 *   4. `assets[].url` 的文件名与 `name` 同源（同一变量生成，不指向别处）；
 *   5. 每份清单有同名 `.sig`，且是 64 字节签名的 base64（可解码、64 字节）。
 *
 * 用法：`node scripts/check-release-manifest.mjs [--dir <交付目录>]`
 * 缺省 `<repo>/preset-data/production/delivery`。清单不存在时跳过（尚未发版是合法的）。
 */

import { readFileSync, existsSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'
import { join, basename } from 'node:path'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const DEFAULT_DIR = join(ROOT, 'preset-data', 'production', 'delivery')

const MANIFESTS = [
  'release.json',
  'release-preview.json',
  'release-windows.json',
  'release-windows-preview.json',
]

/** 版本唯一真源：Cargo.toml 的 `version = "…"`（src-tauri 包那一段第一行）。 */
function cargoVersion() {
  const text = readFileSync(join(ROOT, 'src-tauri', 'Cargo.toml'), 'utf8')
  const m = text.match(/^version\s*=\s*"([^"]+)"/m)
  if (!m) throw new Error('src-tauri/Cargo.toml 读不到 version —— 不猜、不兜底')
  return m[1]
}

function fail(msg) {
  console.error(`✗ ${msg}`)
  process.exitCode = 1
}

function isBase64Of64Bytes(s) {
  try {
    return Buffer.from(s.trim(), 'base64').length === 64
  } catch {
    return false
  }
}

function check(dir) {
  const version = cargoVersion()
  let bad = 0
  for (const name of MANIFESTS) {
    const path = join(dir, name)
    if (!existsSync(path)) continue // 这一通道 / 平台还没发过，跳过（不是故障）
    let info
    try {
      info = JSON.parse(readFileSync(path, 'utf8'))
    } catch (e) {
      fail(`${name} 不是合法 JSON：${e.message}`)
      bad++
      continue
    }
    if (info.version !== version) {
      fail(`${name} 的版本是 ${info.version}，Cargo.toml 是 ${version} —— 别拿旧清单发新版`)
      bad++
    }
    const assets = info.assets ?? []
    for (const a of assets) {
      if (!String(a.name).includes(`_${version}_`)) {
        fail(`${name} 的产物名是 ${a.name}，里面不含 _${version}_ —— 别拿旧包发新版`)
        bad++
      }
      const urlName = basename(String(a.url ?? '').split('?')[0])
      if (urlName && urlName !== a.name) {
        fail(`${name} 的 ${a.name} 的 url 指向 ${urlName} —— 产物名与地址不同源`)
        bad++
      }
    }
    const sigPath = join(dir, `${name}.sig`)
    if (!existsSync(sigPath)) {
      fail(`${name} 缺分离签名 ${name}.sig —— 客户端会拒装`)
      bad++
    } else if (!isBase64Of64Bytes(readFileSync(sigPath, 'utf8'))) {
      fail(`${name}.sig 不是 64 字节签名的 base64 —— 客户端会拒装`)
      bad++
    }
  }
  if (bad === 0) {
    console.log(`✓ 发版清单防错通过（版本 ${version}，${MANIFESTS.length} 个落点）`)
  }
  return bad
}

/** 负向自检：塞一个旧版本包名进新版本清单，必须红字退出（不产出清单）。 */
function selfTest() {
  const dir = mkdtempSync(join(tmpdir(), 'mkp-release-guard-'))
  const version = cargoVersion()
  const old = version.replace(/^(\d+)\.(\d+)\.(\d+)/, (_, a, b, c) => `${a}.${b}.${Math.max(0, Number(c) - 1)}`)
  const sig = Buffer.alloc(64, 1).toString('base64')
  writeFileSync(
    join(dir, 'release-windows.json'),
    JSON.stringify({
      releaseSchema: 1,
      version,
      assets: [
        {
          name: `SupportEase_${old}_x64-setup.exe`,
          url: `https://gitee.com/o/r/releases/download/v${version}/SupportEase_${old}_x64-setup.exe`,
          size: 1,
          sha256: '0'.repeat(64),
          platform: 'windows',
          kind: 'nsis',
        },
      ],
    })
  )
  writeFileSync(join(dir, 'release-windows.json.sig'), sig)
  const err = console.error
  let logged = ''
  console.error = (...args) => { logged += args.join(' ') }
  const before = process.exitCode
  const bad = check(dir)
  console.error = err
  process.exitCode = before
  rmSync(dir, { recursive: true, force: true })
  if (bad === 0 || !logged.includes('不含')) {
    console.error('✗ 负向自检失败：旧包配新版本竟然放行了')
    process.exit(1)
  }
  console.log('✓ 负向自检通过：旧包配新版本被挡下')
}

if (process.argv.includes('--self-test')) {
  selfTest()
} else {
  const arg = process.argv.indexOf('--dir')
  const dir = arg >= 0 ? process.argv[arg + 1] : DEFAULT_DIR
  if (!dir) {
    console.error('--dir 后面要跟交付目录')
    process.exit(1)
  }
  check(dir)
}
