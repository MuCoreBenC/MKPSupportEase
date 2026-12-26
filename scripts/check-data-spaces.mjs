/**
 * 交付空间自检（只读，docs/PRESET-DATA-SPACES-SPEC.md 现行口径）。
 *
 * 只有一个正式交付面：`preset-data/production/delivery/`（唯一权威源在 `presets/`）。
 * 只检查结构与隔离，不校验兼容性或发布身份（那是结构/一致性闸的事）：
 * - 交付骨架、source.json 契约、catalogSchema、sourceChannel=official；
 * - 旧 `presets/delivery/` 已彻底退役；
 * - 不混入已删除的 development/testing 空间数据或占位文件；
 * - workbench/data-space.json 固定 production；
 * - 双源构建地址绑定 production/…/delivery/source.json。
 */
import { readFileSync, existsSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'

const ROOT = process.cwd()
const SPACE = 'production'
const REMOVED_SPACES = ['development', 'testing']
const results = []
const check = (name, ok, detail = '') => results.push({ name, ok: Boolean(ok), detail })
const readJson = (p) => JSON.parse(readFileSync(p, 'utf8'))

function walk(dir, out = []) {
  if (!existsSync(dir)) return out
  for (const ent of readdirSync(dir)) {
    const p = join(dir, ent)
    if (statSync(p).isDirectory()) walk(p, out)
    else out.push(p)
  }
  return out
}

/* 1. production 骨架：正式交付只留客户端真正消费的内容 */
{
  const base = join(ROOT, 'preset-data', SPACE)
  const d = join(base, 'delivery')
  check('production 目录骨架', ['delivery', 'mkp', 'delivery/mkp/presets'].every((n) => existsSync(join(base, n))))
  const must = ['source.json', 'catalog.json', 'manifest.json']
  check('production 最小入口文件齐备', must.every((f) => existsSync(join(d, f))), must.join(','))
  check('production 预设字节非空', walk(join(d, 'mkp', 'presets')).some((p) => p.endsWith('.toml')))
  /* 孤儿占位文件不许留：真实 release 清单由 ship 写，缺失即可，存在必须是真实版本 */
  for (const rel of ['release.json', 'release-preview.json']) {
    const p = join(d, rel)
    if (!existsSync(p)) continue
    const v = readJson(p)
    check(`${rel} 不是占位文件`, !String(v.version ?? '').startsWith('0.0.0-m0'), String(v.version))
  }
  check('delivery 不携带发布账本（账本在 production 根）', !existsSync(join(d, 'publish-tag.json')))
  check('旧 presets/delivery 已退役', !existsSync(join(ROOT, 'presets', 'delivery')))
}

/* 2. source.json 契约 + catalog 结构 + 无已删空间的残留引用 */
{
  const d = join(ROOT, 'preset-data', SPACE, 'delivery')
  const src = readJson(join(d, 'source.json'))
  check('production sourceSchema=2', src.sourceSchema === 2)
  check('production filesRoot=".."', src.filesRoot === '..')
  check(
    'production catalog/manifest 声明存在',
    Boolean(src.catalog && src.manifest) && existsSync(join(d, src.catalog)) && existsSync(join(d, src.manifest)),
  )
  const catalog = readJson(join(d, src.catalog))
  check('production catalogSchema=1', catalog.catalogSchema === 1)
  check(
    'production files 非空',
    Array.isArray(catalog.files) && catalog.files.length > 0,
  )
  check(
    'production sourceChannel=official',
    catalog.sourceChannel === 'official',
    String(catalog.sourceChannel),
  )
  check(
    'production catalog 不含开发空间数据',
    !String(catalog.revision ?? '').includes('dev-rev') &&
      catalog.developmentRevision === undefined &&
      catalog.sourceChannel !== 'development',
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

const failed = results.filter((r) => !r.ok)
if (process.argv.includes('--json')) {
  console.log(JSON.stringify(results, null, 2))
} else {
  for (const r of results) console.log(`${r.ok ? '✓' : '✗'} ${r.name}${r.detail ? ` — ${r.detail}` : ''}`)
  console.log(`\n${results.length - failed.length}/${results.length} 通过`)
}
process.exit(failed.length ? 1 : 0)
