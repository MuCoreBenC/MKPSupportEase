/**
 * 本机预设目录代次诊断（只读）。
 *
 * 用途：回答「我本机这份 catalog 是不是还停在旧代」。不删数据、不联网、不改盘。
 * 默认比本机数据根的 catalog.json 与仓库 preset-data/production/delivery/catalog.json。
 *
 * 用法：
 *   node scripts/check-local-catalog.mjs
 *   node scripts/check-local-catalog.mjs --source preset-data/production/delivery/catalog.json
 *   node scripts/check-local-catalog.mjs --json
 */
import { existsSync, readFileSync } from 'node:fs'
import { homedir, platform } from 'node:os'
import { join, resolve } from 'node:path'

const argv = process.argv.slice(2)
const json = argv.includes('--json')
const sourceAt = argv.indexOf('--source')
if (sourceAt >= 0 && !argv[sourceAt + 1]) {
  console.error('✗ --source 后面要跟一份 catalog.json 路径')
  process.exit(2)
}

function defaultDataRoot() {
  const over = process.env.MKP_SUPPORT_EASE_DATA
  if (over) return resolve(over)
  const os = platform()
  if (os === 'win32') return join(process.env.APPDATA ?? join(homedir(), 'AppData', 'Roaming'), 'SupportEase')
  if (os === 'darwin') return join(homedir(), 'Library', 'Application Support', 'SupportEase')
  return join(process.env.XDG_DATA_HOME ?? join(homedir(), '.local', 'share'), 'SupportEase')
}

function revisionOf(path) {
  if (!existsSync(path)) return null
  try {
    const value = JSON.parse(readFileSync(path, 'utf8'))
    return typeof value.revision === 'string' && value.revision !== '' ? value.revision : null
  } catch {
    return null
  }
}

const root = process.cwd()
const dataRoot = defaultDataRoot()
const localPath = join(dataRoot, 'catalog.json')
const sourcePath = resolve(root, sourceAt >= 0 ? argv[sourceAt + 1] : 'preset-data/production/delivery/catalog.json')
const localRevision = revisionOf(localPath)
const sourceRevision = revisionOf(sourcePath)
const readable = localRevision !== null && sourceRevision !== null
const stale = readable ? localRevision !== sourceRevision : null

const result = {
  command: 'check-local-catalog',
  ok: readable,
  stale,
  localRevision,
  sourceRevision,
  localPath,
  sourcePath,
  dataRoot,
  summary: !readable
    ? '本机或参照 catalog 读不出来，无法判断代次'
    : stale
      ? `本机目录停在 ${localRevision}，参照目录已是 ${sourceRevision}`
      : `本机目录与参照目录同为 ${localRevision}`,
}

if (json) {
  console.log(JSON.stringify(result))
} else {
  console.log(result.summary)
  if (readable) {
    console.log(stale
      ? '处置：等新目录下发后点「检查更新」；确认要重置本机数据时，用设置里的「清理数据」。'
      : '本机目录已是参照代次。')
  }
}
process.exit(0)
