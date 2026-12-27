/**
 * 双远端一致性检查（只读）。
 *
 * 比当前分支（或 --branch 指定分支）在 origin / gitee 上的提交是否一致。
 * 不 push、不 fetch、不改本地引用；只给状态与处置提示。
 *
 * 用法：
 *   node scripts/check-remote-parity.mjs
 *   node scripts/check-remote-parity.mjs --branch feat/x --json
 */
import { execFileSync } from 'node:child_process'

const argv = process.argv.slice(2)
const json = argv.includes('--json')
const at = argv.indexOf('--branch')
let branch = at >= 0 ? argv[at + 1] : ''
if (!branch || branch.startsWith('--')) {
  branch = execFileSync('git', ['rev-parse', '--abbrev-ref', 'HEAD'], {
    encoding: 'utf8',
  }).trim()
}
if (!branch || branch === 'HEAD') {
  console.error('✗ 当前是 detached HEAD，请用 --branch 指定分支')
  process.exit(2)
}

function remoteHead(remote) {
  try {
    const out = execFileSync('git', ['ls-remote', '--heads', remote, `refs/heads/${branch}`], {
      encoding: 'utf8',
    }).trim()
    if (!out) return null
    const sha = out.split(/\s+/)[0]
    return /^[0-9a-f]{40}$/.test(sha) ? sha : null
  } catch {
    return null
  }
}

const local = execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim()
const origin = remoteHead('origin')
const gitee = remoteHead('gitee')
const missing = [origin === null && 'origin', gitee === null && 'gitee'].filter(Boolean)
const parity = origin !== null && gitee !== null && origin === gitee
const localInSync = parity && local === origin
const ok = parity && localInSync && missing.length === 0

const result = {
  command: 'check-remote-parity',
  ok,
  branch,
  local,
  origin,
  gitee,
  missing,
  parity,
  localInSync,
  summary: !ok
    ? missing.length > 0
      ? `${branch} 在 ${missing.join(' / ')} 上没有对应分支`
      : origin !== gitee
        ? `${branch} 双远端不一致：origin ${origin?.slice(0, 7)} / gitee ${gitee?.slice(0, 7)}`
        : `${branch} 远端一致，但本地 HEAD ${local.slice(0, 7)} 还没跟上`
    : `${branch} 本地与 origin / gitee 都在 ${local.slice(0, 7)}`,
}

if (json) console.log(JSON.stringify(result))
else {
  console.log(result.summary)
  if (!ok) console.log('处置：先 push / fetch 对齐两个远端；不要用 force push 覆盖任一边。')
}
process.exit(0)
