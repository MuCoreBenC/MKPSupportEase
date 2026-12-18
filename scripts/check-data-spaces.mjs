/**
 * 交付空间自检（docs/PRESET-DATA-SPACES-SPEC.md §2/§3）。
 *
 * 只有一个交付空间：`production`，对应 main 分支的 `preset-data/production/delivery/`。
 * 分支本身就是隔离，不再叠第二层「数据空间」。
 *
 * 只检查结构与隔离，不校验兼容性或发布身份（那是 M1/M2 的事）：
 * - production 的 delivery/mkp/assets 骨架与最小文件齐备；
 * - source.json 的 filesRoot=".."、catalog/manifest 声明存在；
 * - 不伪造 assetReleases，不引用已删除的旧空间路径；
 * - workbench/data-space.json 固定为 production；
 * - 旧 presets/delivery/ 与 .scratch/m0-data-spaces-before.sha256 一致（若该基线存在）。
 *
 * 用法：node scripts/check-data-spaces.mjs [--json]
 */
import { readFileSync, existsSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { createHash } from 'node:crypto'

const ROOT = process.cwd()
const SPACE = 'production'
const REMOVED_SPACES = ['development', 'testing']
const results = []
const check = (name, ok, detail = '') => results.push({ name, ok: Boolean(ok), detail })

function readJson(p) {
  return JSON.parse(readFileSync(p, 'utf8'))
}
function walk(dir, out = []) {
  for (const ent of readdirSync(dir)) {
    const p = join(dir, ent)
    if (statSync(p).isDirectory()) walk(p, out)
    else out.push(p)
  }
  return out
}
function sha256(buf) {
  return createHash('sha256').update(buf).digest('hex')
}

/* 1. production 骨架 */
{
  const base = join(ROOT, 'preset-data', SPACE)
  const d = join(base, 'delivery')
  check('production 目录骨架', ['delivery', 'mkp', 'assets'].every((n) => existsSync(join(base, n))))
  const files = ['source.json', 'catalog.json', 'manifest.json', 'release.json', 'release-preview.json', 'publish-tag.json']
  check('production 最小入口文件齐备', files.every((f) => existsSync(join(d, f))))
}

/* 2. source.json 契约 + catalog 最小占位 + 无已删空间的残留引用 */
{
  const d = join(ROOT, 'preset-data', SPACE, 'delivery')
  const src = readJson(join(d, 'source.json'))
  check('production sourceSchema=2', src.sourceSchema === 2)
  check('production filesRoot=".."', src.filesRoot === '..')
  check('production catalog/manifest 声明存在', Boolean(src.catalog && src.manifest) && existsSync(join(d, src.catalog)) && existsSync(join(d, src.manifest)))
  const catalog = readJson(join(d, src.catalog))
  check('production catalogSchema=1', catalog.catalogSchema === 1)
  check(
    'production files 非空（共享资产由唯一源生成）',
    Array.isArray(catalog.files) && catalog.files.length > 0
  )
  const releases = Array.isArray(catalog.assetReleases) ? catalog.assetReleases : []
  check(
    'production assetReleases 为空（模型不进预设发布索引）',
    Array.isArray(catalog.assetReleases) && releases.length === 0,
    releases.length ? `${releases.length} 条` : undefined
  )
  const blob = walk(join(ROOT, 'preset-data', SPACE)).map((p) => readFileSync(p, 'utf8')).join('\n')
  const leaked = REMOVED_SPACES.filter((s) => blob.includes(`preset-data/${s}/`))
  check('production 无已删空间路径引用', leaked.length === 0, leaked.join(','))
}

/* 3. 空间选择配置：固定 production，identity 一份 */
const choice = readJson(join(ROOT, 'workbench', 'data-space.json')).dataSpace
check('data-space.json 固定为 production', choice === SPACE, String(choice))
const spacesCfg = readJson(join(ROOT, 'workbench', 'data-spaces.json'))
check('data-spaces.json schema=1', spacesCfg.schema === 1)
check('data-spaces.json 只声明 production', Object.keys(spacesCfg.spaces ?? {}).length === 1 && Boolean(spacesCfg.spaces?.[SPACE]))
for (const platform of ['github', 'gitee']) {
  const id = spacesCfg.spaces?.[SPACE]?.[platform]
  check(`production/${platform} 身份齐备`, Boolean(id?.owner && id?.repo && id?.branch && id?.path))
  check(`production/${platform} 分支归属 main`, id?.branch === 'main', `${id?.branch}`)
  check(`production/${platform} 路径归属正确`, id?.path === `preset-data/${SPACE}/delivery/source.json`, `${id?.path}`)
}
const gh = spacesCfg.spaces[SPACE].github
const gt = spacesCfg.spaces[SPACE].gitee
check('production 双源镜像同身份', gh.owner === gt.owner && gh.repo === gt.repo && gh.branch === gt.branch && gh.path === gt.path)

/* 3b. Gitee raw 的分支名含 '/' 必须编码，URL 与运行时身份校验同一口径 */
const buildRs = readFileSync(join(ROOT, 'src-tauri', 'build.rs'), 'utf8')
check('build.rs Gitee 分支名编码 %2F', buildRs.includes("tb.replace('/', \"%2F\")"))
check('build.rs Gitee URL 使用编码分支', /gt_default = format!\([^\n]*\{gt_branch\}/.test(buildRs))
check('build.rs 空间身份使用编码分支', buildRs.includes('to, tr, gt_branch, tp'))

/* 4. 旧空间 SHA 基线（存在基线文件时才校验） */
const baseline = join(ROOT, '.scratch', 'm0-data-spaces-before.sha256')
if (existsSync(baseline)) {
  const lines = readFileSync(baseline, 'utf8').trim().split('\n').filter(Boolean)
  const bad = lines.filter((line) => {
    const [want, rel] = line.split(/\s+/)
    const p = join(ROOT, rel)
    return !existsSync(p) || sha256(readFileSync(p)) !== want
  })
  check('旧 presets/delivery/ 逐文件 SHA 未变', bad.length === 0, `${bad.length} 处差异`)
  const now = walk(join(ROOT, 'presets', 'delivery')).map((p) => p.slice(ROOT.length + 1)).sort()
  check('旧空间文件数一致', now.length === lines.length, `${now.length} vs ${lines.length}`)
} else {
  check('旧空间 SHA 基线（本地缺基线，跳过）', true, 'CI 无可提交基线，按设计跳过严格比对')
}

const failed = results.filter((r) => !r.ok)
if (process.argv.includes('--json')) {
  console.log(JSON.stringify(results, null, 2))
} else {
  for (const r of results) console.log(`${r.ok ? '✓' : '✗'} ${r.name}${r.detail ? ` — ${r.detail}` : ''}`)
  console.log(`\n${results.length - failed.length}/${results.length} 通过`)
}
process.exit(failed.length ? 1 : 0)
