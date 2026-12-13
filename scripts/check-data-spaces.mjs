/**
 * M0 数据空间自检（docs/PRESET-DATA-SPACES-SPEC.md §2/§3）。
 *
 * 只检查结构与隔离，不校验兼容性或发布身份（那是 M1/M2 的事）：
 * - 三空间 delivery/mkp/assets 骨架与最小文件齐备；
 * - source.json 的 filesRoot=".."、catalog/manifest 声明存在；
 * - production/testing 保持 M0 空占位，development 允许测试快照有真实 files；
 * - 任一空间不伪造 assetReleases，也不引用其他空间路径；
 * - development 测试快照的身份字段与 catalogHash 自洽；
 * - workbench/data-space.json 是三值之一；
 * - 旧 presets/delivery/ 与 .scratch/m0-data-spaces-before.sha256 一致（若该基线存在）。
 *
 * 用法：node scripts/check-data-spaces.mjs [--json]
 */
import { readFileSync, existsSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { createHash } from 'node:crypto'

const ROOT = process.cwd()
const SPACES = ['production', 'development', 'testing']
const VALID = new Set(SPACES)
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

/* 1. 三空间骨架 */
for (const space of SPACES) {
  const base = join(ROOT, 'preset-data', space)
  const d = join(base, 'delivery')
  check(`${space} 目录骨架`, ['delivery', 'mkp', 'assets'].every((n) => existsSync(join(base, n))))
  const files = ['source.json', 'catalog.json', 'manifest.json', 'release.json', 'release-preview.json', 'publish-tag.json']
  check(`${space} 最小入口文件齐备`, files.every((f) => existsSync(join(d, f))))
}

/* 2. source.json 契约 + catalog 最小占位 + 无跨空间引用 */
for (const space of SPACES) {
  const d = join(ROOT, 'preset-data', space, 'delivery')
  const src = readJson(join(d, 'source.json'))
  check(`${space} sourceSchema=2`, src.sourceSchema === 2)
  check(`${space} filesRoot=".."`, src.filesRoot === '..')
  check(`${space} catalog/manifest 声明存在`, Boolean(src.catalog && src.manifest) && existsSync(join(d, src.catalog)) && existsSync(join(d, src.manifest)))
  const catalog = readJson(join(d, src.catalog))
  check(`${space} catalogSchema=1`, catalog.catalogSchema === 1)
  const isDevSnapshot = space === 'development'
  check(
    `${space} ${isDevSnapshot ? 'files 非空（测试快照）' : 'files 为空（M0 不伪造资产）'}`,
    Array.isArray(catalog.files) && (isDevSnapshot ? catalog.files.length > 0 : catalog.files.length === 0)
  )
  const releases = Array.isArray(catalog.assetReleases) ? catalog.assetReleases : []
  const devReleasesAreFixtures = releases.every((r) =>
    r?.assetKind === 'mkp' && typeof r.tag === 'string' && r.tag.startsWith('test-preset-v')
  )
  check(
    `${space} ${isDevSnapshot ? 'assetReleases 只含测试候选' : 'assetReleases 为空（不伪造正式 Release）'}`,
    Array.isArray(catalog.assetReleases) && (isDevSnapshot ? devReleasesAreFixtures : releases.length === 0),
    isDevSnapshot && !devReleasesAreFixtures ? 'development 只接受 test-preset-v* 候选，正式 preset-v* 仍禁止' : undefined
  )
  if (isDevSnapshot) {
    check('development sourceChannel=development', catalog.sourceChannel === 'development', String(catalog.sourceChannel))
    check('development 有完整 SHA 快照身份', /^dev-rev-[0-9a-f]{40}$|^dev-rev-[0-9a-f]{64}$/.test(catalog.developmentRevision ?? ''), String(catalog.developmentRevision))
    check(
      'development compatibilityRules 非空',
      Array.isArray(catalog.compatibilityRules) && catalog.compatibilityRules.length > 0
        && catalog.compatibilityRules.some((r) => r.minClient && typeof r.maxClientExclusive === 'string'),
      '新空间必须带完整适用范围，旧端投影剥掉的字段要补回'
    )
    const book = readJson(join(d, 'publish-tag.json'))
    check('development catalogHash 与目录一致', book.catalogHash === sha256(readFileSync(join(d, src.catalog))), book.catalogHash)
  }
  /* 任一空间文件文本不得出现另一空间名作为路径段 */
  const other = SPACES.filter((s) => s !== space)
  const blob = walk(join(ROOT, 'preset-data', space)).map((p) => readFileSync(p, 'utf8')).join('\n')
  const leaked = other.filter((s) => blob.includes(`preset-data/${s}/`))
  check(`${space} 无跨空间路径引用`, leaked.length === 0, leaked.join(','))
}

/* 3. 空间选择配置（selector 与 identity 两份职责分离） */
const choice = readJson(join(ROOT, 'workbench', 'data-space.json')).dataSpace
check('data-space.json 是三值之一', VALID.has(choice), String(choice))
const spacesCfg = readJson(join(ROOT, 'workbench', 'data-spaces.json'))
check('data-spaces.json schema=1', spacesCfg.schema === 1)
check('data-spaces.json 声明三个空间', SPACES.every((s) => spacesCfg.spaces?.[s]))
const expectedBranch = { production: 'main', development: 'feat/preset-versioning-rework', testing: 'testing' }
for (const space of SPACES) {
  for (const platform of ['github', 'gitee']) {
    const id = spacesCfg.spaces?.[space]?.[platform]
    check(`${space}/${platform} 身份齐备`, Boolean(id?.owner && id?.repo && id?.branch && id?.path))
    check(`${space}/${platform} 分支归属正确`, id?.branch === expectedBranch[space], `${id?.branch}`)
    check(`${space}/${platform} 路径归属正确`, id?.path === `preset-data/${space}/delivery/source.json`, `${id?.path}`)
  }
  const gh = spacesCfg.spaces[space].github
  const gt = spacesCfg.spaces[space].gitee
  check(`${space} 双源镜像同身份`, gh.owner === gt.owner && gh.repo === gt.repo && gh.branch === gt.branch && gh.path === gt.path)
}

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
  /* 本地实施前的临时基线不进仓库（.scratch 被忽略）：CI 检出里没有它。
     注释与用法都写"存在才校验"，这里按同一口径明确跳过，不把本地证据当发布闸。 */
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
