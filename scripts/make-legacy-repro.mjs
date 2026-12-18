/**
 * 把旧提交的 presets/ 导出到 .scratch/，作为隔离复现用的本地预设源。
 *
 * 只读 git 历史；只写 .scratch/legacy-preset-source/，不碰工作区 presets/。
 * 之后用 PRESET_TEST_ROOT 指向导出的 presets/ 起本地测试服务：
 *
 *   npm run repro:legacy:fixture
 *   PRESET_TEST_ROOT=.scratch/legacy-preset-source/presets npm run preset-source:dev
 *   MKPSE_PRESET_SOURCE_URL=http://127.0.0.1:8787 MKP_SUPPORT_EASE_DATA=.scratch/legacy-app-data npm run tauri
 */
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const argv = process.argv.slice(2)
const at = argv.indexOf('--commit')
const commit = at >= 0 ? argv[at + 1] : '4d2a6157'
const outAt = argv.indexOf('--out')
const out = resolve(outAt >= 0 ? argv[outAt + 1] : '.scratch/legacy-preset-source')
const json = argv.includes('--json')
const root = process.cwd()

if (!commit || commit.startsWith('--')) {
  console.error('✗ --commit 后面要跟一个提交号')
  process.exit(2)
}

try {
  execFileSync('git', ['cat-file', '-e', `${commit}^{commit}`], { cwd: root, stdio: 'ignore' })
} catch {
  console.error(`✗ 找不到提交 ${commit}`)
  process.exit(1)
}

rmSync(out, { recursive: true, force: true })
mkdirSync(out, { recursive: true })
const archive = execFileSync('git', ['archive', commit, 'presets'], {
  cwd: root,
  maxBuffer: 64 * 1024 * 1024,
})
execFileSync('tar', ['-x', '-C', out], { input: archive })

const catalogPath = join(out, 'presets', 'delivery', 'catalog.json')
if (!existsSync(catalogPath)) {
  console.error('✗ 导出结果里没有 preset-data/production/delivery/catalog.json')
  process.exit(1)
}
const catalog = JSON.parse(readFileSync(catalogPath, 'utf8'))
const revision = catalog.revision ?? null
writeFileSync(
  join(out, 'README.txt'),
  `旧目录隔离复现夹具\n提交：${commit}\n目录 revision：${revision}\n用途：本地测试源，不发布、不合并、不提交。\n`,
)

const result = {
  command: 'make-legacy-repro',
  ok: true,
  commit,
  revision,
  sourceRoot: join(out, 'presets'),
  dataRoot: resolve('.scratch/legacy-app-data'),
  summary: `旧目录夹具已导出：${revision}（${join(out, 'presets')}）`,
}
if (json) console.log(JSON.stringify(result))
else {
  console.log(result.summary)
  console.log('启动方式见 docs/BUG-INTAKE.md「旧目录问题复现」。')
}
