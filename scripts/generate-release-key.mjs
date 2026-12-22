#!/usr/bin/env node
/**
 * 生成软件发布签名密钥对（仿 `tauri signer generate`）—— 纯 Node、跨平台。
 *
 * 用法：`node scripts/generate-release-key.mjs [-w <私钥文件路径>]`
 * 缺省写到 `~/.MKPSupportEase/release.key`（仓库外、权限 0600）。
 *
 * 纪律：
 *   - **私钥内容绝不打印、绝不进仓库**，只打印它的路径与公钥；
 *   - 私钥文件已存在时拒绝覆盖（防误伤正在用的密钥）；
 *   - 公钥（base64 32 字节）贴进 `src-tauri/src/runtime/release_pubkey.txt`，随客户端编译期烤入；
 *   - 发版时 `MKP_RELEASE_SIGNING_KEY` 指向这个文件（ship.mjs 在默认位置会自动带上），
 *     也可把私钥内容直接放进 CI secret。
 */

import { generateKeyPairSync } from 'node:crypto'
import { existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join } from 'node:path'

const PKCS8_PREFIX = '302e020100300506032b657004220420' // 16 字节头 + 32 字节 seed
const SPKI_PREFIX = '302a300506032b6570032100' // 12 字节头 + 32 字节公钥

const i = process.argv.indexOf('-w')
const target = i >= 0 ? process.argv[i + 1] : join(homedir(), '.MKPSupportEase', 'release.key')
if (!target) {
  console.error('-w 后面要跟私钥文件路径')
  process.exit(1)
}
if (existsSync(target)) {
  console.error(`✗ 私钥文件已存在：${target} —— 拒绝覆盖（要换密钥先自己备份并删除它）`)
  process.exit(1)
}

const { privateKey, publicKey } = generateKeyPairSync('ed25519', {
  privateKeyEncoding: { type: 'pkcs8', format: 'der' },
  publicKeyEncoding: { type: 'spki', format: 'der' },
})
const seed = privateKey.subarray(16)
const pub = publicKey.subarray(12)
if (privateKey.subarray(0, 16).toString('hex') !== PKCS8_PREFIX || seed.length !== 32) {
  throw new Error('Ed25519 私钥 DER 形状不符预期，停止')
}
if (publicKey.subarray(0, 12).toString('hex') !== SPKI_PREFIX || pub.length !== 32) {
  throw new Error('Ed25519 公钥 DER 形状不符预期，停止')
}

mkdirSync(dirname(target), { recursive: true })
writeFileSync(target, `${seed.toString('base64')}\n`, { mode: 0o600, flag: 'wx' })

console.log(`✓ 密钥对已生成`)
console.log(`  私钥文件（不打印内容、不进仓库）：${target}`)
console.log(`  公钥（贴进 src-tauri/src/runtime/release_pubkey.txt）：`)
console.log(`  ${pub.toString('base64')}`)
