/**
 * 生成 development 数据空间的测试快照。
 *
 * 复用 presets/delivery 已生成的真字节，不做发布、不推进 Tag、不改 Rust 生成器。
 * 快照刻意保持交付面同构：catalog.files[].path 仍是 delivery/mkp/...，
 * filesRoot=".." 指向空间根，因此 mkp/ 落在 delivery/ 下、assets/ 落在空间根。
 *
 * 用法：node scripts/make-development-snapshot.mjs
 */
import { readFileSync, writeFileSync, existsSync, mkdirSync, cpSync, rmSync, readdirSync, statSync } from 'node:fs'
import { basename } from 'node:path'
import { join, dirname, relative } from 'node:path'
import { createHash } from 'node:crypto'
import { execFileSync, spawnSync } from 'node:child_process'
import { applyCompatFixtures, applyHistorySamples, stampPresetGeneratedAt } from './lib/development-fixtures.mjs'
import { syncSharedAssets } from './lib/shared-assets.mjs'

const ROOT = process.cwd()
const SPACE = 'development'
const SRC_DELIVERY = join(ROOT, 'presets', 'delivery')
const SRC_ASSETS = join(ROOT, 'presets', 'assets')
const SPACE_ROOT = join(ROOT, 'preset-data', SPACE)
const DST_DELIVERY = join(SPACE_ROOT, 'delivery')
const DST_ASSETS = join(SPACE_ROOT, 'assets')

/* 渲染源稿不交付。所有 download 型静态资产的字节只留在 presets/assets/**，
   三个数据空间只写 catalog.files 条目，由 remotePath/remoteRoot 指回唯一源；
   bundled 资产继续随程序包走，不复制进快照。 */
const EXCLUDED = new Set([
  'assets/guides/source/bambu-advanced.png',
  'assets/guides/source/bambu-devmode.png',
  'assets/guides/source/bambu-script-box.png',
])

const sha256 = (buf) => createHash('sha256').update(buf).digest('hex')
const readJson = (p) => JSON.parse(readFileSync(p, 'utf8'))

/* 真正参与 Catalog 构建的权威源；与 Rust runtime::source_snapshot::DATA_SOURCE_PATHS 同口径。
   排除 presets/delivery（旧产物）、编译产物与所有软件代码。 */
const DATA_SOURCE_PATHS = [
  'presets/brands.toml', 'presets/machines', 'presets/forbidden_zones', 'presets/plates',
  'presets/assets.toml', 'presets/assets', 'presets/bundles.toml', 'presets/registry',
  'presets/layout_schema.toml', 'presets/structure-signatures.toml',
  'presets/development-fixtures',
]

/** 来源更新时间：权威源最近一次已提交数据变更；有未提交数据修改则如实返回 null。 */
function sourceChangeOf() {
  const git = (args) => spawnSync('git', args, { cwd: ROOT, encoding: 'utf8' })
  const dirty = git(['status', '--porcelain=v1', '--untracked-files=all', '--', ...DATA_SOURCE_PATHS])
  if (dirty.status !== 0 || (dirty.stdout ?? '').trim() !== '') return null
  const log = git(['log', '-1', '--format=%H%x1f%cI', '--', ...DATA_SOURCE_PATHS])
  if (log.status !== 0) return null
  const [commit, at] = (log.stdout ?? '').trim().split('\x1f')
  if (!commit || !/^[0-9a-f]{40}$|^[0-9a-f]{64}$/.test(commit) || !at) return null
  return { commit, at }
}
/** 平台与仓库：与 Rust runtime::source_snapshot::parse_repo_remote 同口径。 */
function parseRepoRemote(url) {
  const raw = (url ?? '').trim()
  if (!raw) return [null, null]
  let host = ''
  let path = ''
  const scheme = raw.indexOf('://')
  if (scheme >= 0) {
    const rest = raw.slice(scheme + 3)
    const slash = rest.indexOf('/')
    const hostRaw = slash >= 0 ? rest.slice(0, slash) : rest
    host = (hostRaw.split('@').pop() ?? hostRaw).toLowerCase()
    path = (slash >= 0 ? rest.slice(slash) : '').replace(/^\/+|\/+$/g, '')
  } else {
    const colon = raw.indexOf(':')
    if (colon < 0) return [null, null]
    const hostRaw = raw.slice(0, colon)
    host = (hostRaw.split('@').pop() ?? hostRaw).toLowerCase()
    path = raw.slice(colon + 1).replace(/^\/+|\/+$/g, '')
  }
  path = path.replace(/\.git$/, '').replace(/^\/+|\/+$/g, '')
  if (!path) return [null, null]
  let platform = host
  if (host === 'github.com' || host.endsWith('.githubusercontent.com')) platform = 'github'
  else if (host === 'gitee.com' || host === 'raw.gitee.com') platform = 'gitee'
  if (platform === 'github' || platform === 'gitee') {
    const [owner, repo] = path.split('/')
    if (!owner || !repo) return [null, null]
    return [platform, `${owner.toLowerCase()}/${repo.toLowerCase()}`]
  }
  return [platform, `${host}/${path}`]
}

/** 逐资产 Git 来源快照：键 = catalog.files[].path（与 Rust attach_asset_snapshots 同形）。 */
function assetSourceSnapshots(catalog) {
  if (!catalog.files?.length) return undefined
  const git = (args) => spawnSync('git', args, { cwd: ROOT, encoding: 'utf8' })
  const inside = git(['rev-parse', '--is-inside-work-tree'])
  const inRepo = inside.status === 0 && (inside.stdout ?? '').trim() === 'true'
  const dirty = sourceChangeOf() === null
  const commitRaw = inRepo ? (git(['rev-parse', 'HEAD']).stdout ?? '').trim() : ''
  const commit = inRepo && !dirty && /^([0-9a-f]{40}|[0-9a-f]{64})$/.test(commitRaw) ? commitRaw : null
  const refRaw = inRepo
    ? (git(['symbolic-ref', '--quiet', '--short', 'HEAD']).stdout ?? '').trim() ||
      (git(['describe', '--tags', '--exact-match']).stdout ?? '').trim()
    : ''
  const [platform, repository] = parseRepoRemote(
    inRepo ? (git(['remote', 'get-url', 'origin']).stdout ?? '').trim() : '',
  )
  const out = {}
  for (const file of catalog.files) {
    let rel = null
    if (file.kind === 'mkp_preset') {
      const product = join(ROOT, 'presets', 'delivery', 'mkp', 'presets', file.fileName)
      const bundled = join(ROOT, 'crates', 'preset', 'assets', 'presets', file.fileName)
      if (existsSync(product)) rel = `presets/delivery/mkp/presets/${file.fileName}`
      else if (existsSync(bundled)) rel = `crates/preset/assets/presets/${file.fileName}`
    } else if (file.remoteRoot === 'repo' && file.remotePath) {
      rel = file.remotePath
    }
    if (!rel) continue
    const abs = join(ROOT, rel)
    const logicalKey =
      file.kind === 'mkp_preset'
        ? file.versionId
          ? `${file.machineId}/${file.versionId}`
          : file.machineId
        : null
    const snap = {
      ...(file.assetId ? { assetId: file.assetId } : {}),
      ...(logicalKey ? { logicalKey } : {}),
      ...(repository ? { repository } : {}),
      ...(platform ? { platform } : {}),
      ...(refRaw ? { gitRef: refRaw } : {}),
      ...(commit ? { commit } : {}),
      dirty: dirty || !inRepo,
      repoPath: rel,
      ...(existsSync(abs) ? { sha256: sha256(readFileSync(abs)) } : {}),
    }
    out[file.path] = snap
  }
  return Object.keys(out).length > 0 ? out : undefined
}

const writeJson = (p, obj) => {
  mkdirSync(dirname(p), { recursive: true })
  writeFileSync(p, `${JSON.stringify(obj, null, 2)}\n`)
}
/**
 * development 快照生成事务：所有预设字节统一盖当前生成时刻。
 *
 * 目录元数据（files / manifest / assetReleases / generatedAtByFile）必须跟着
 * 真字节在同一趟里重算，不能手改时间，也不能留下旧 SHA。
 */
function stampDevelopmentPresets(generatedAt) {
  const presetsRoot = join(DST_DELIVERY, 'mkp', 'presets')
  for (const abs of walk(presetsRoot)) {
    if (!abs.endsWith('.toml')) continue
    const rel = `delivery/${relative(DST_DELIVERY, abs).replace(/\\/g, '/')}`
    const before = readFileSync(abs, 'utf8')
    const stamped = stampPresetGeneratedAt(before, generatedAt)
    if (stamped !== before) writeFileSync(abs, stamped)
    const sha = sha256(Buffer.from(stamped, 'utf8'))
    const size = Buffer.byteLength(stamped, 'utf8')

    const file = catalog.files.find((f) => f.path === rel)
    if (file !== undefined) {
      file.sha256 = sha
      file.size = size
    }
    const asset = (manifest.assets ?? []).find((a) => a.relativePath === rel)
    if (asset !== undefined) {
      asset.sha256 = sha
      asset.size = size
    }
    for (const release of catalog.assetReleases ?? []) {
      if (release.sourcePath === rel) {
        release.sha256 = sha
        release.size = size
      }
    }
    if (!rel.includes('/history/')) {
      catalog.generatedAtByFile = catalog.generatedAtByFile ?? {}
      catalog.generatedAtByFile[basename(abs)] = generatedAt
    }
  }
}

/**
 * 给普通 development 预设补 development-only AssetRelease。
 *
 * 不是正式发布：只在 development 快照里给下载链一个可冻结的发布声明，
 * 让新下载也能得到 CompatSnapshot + contractHash。范围与签名故意不写进 release，
 * 由 snapshot_of 回落目录规则并标 declaredFrom=catalogRule，避免第二套真值。
 */
function addDevelopmentPresetReleases({ catalog, generatedAt, version, base, preview }) {
  const releaseVersion = `${base}.${preview}`
  const bundled = readJson(join(ROOT, 'src-tauri', 'src', 'runtime', 'catalog.generated.json'))
  const rule = (bundled.compatibilityRules ?? []).find(
    (r) => r.signature === catalog.structureSignature,
  )
  if (rule === undefined) fail('随包目录没有结构规则，无法生成 development 发布声明')

  const seen = new Set()
  for (const file of catalog.files ?? []) {
    if (file.kind !== 'mkp_preset') continue
    if (file.path.includes('/history/')) continue
    const assetKey = file.versionId === '' ? file.machineId : `${file.machineId}/${file.versionId}`
    if (seen.has(assetKey)) continue
    seen.add(assetKey)
    catalog.assetReleases.push({
      assetKind: 'mkp',
      assetKey,
      tag: `test-preset-v${releaseVersion}`,
      commitSha: devRevision,
      version: releaseVersion,
      baseClientVersion: base,
      compatibility: {
        schemaVersion: rule.schemaVersion,
        requiredCapabilities: [],
        clientVersionHint: base,
      },
      sourcePath: file.path,
      sha256: file.sha256,
      size: file.size,
      targetClientVersions: [],
      contentKind: 'unchanged',
      requiredFields: [],
      status: 'active',
      publishedAt: generatedAt,
    })
  }
}

const fail = (msg) => {
  console.error(`✗ ${msg}`)
  process.exit(1)
}

function walk(dir, out = []) {
  if (!existsSync(dir)) return out
  for (const ent of readdirSync(dir)) {
    const p = join(dir, ent)
    if (statSync(p).isDirectory()) walk(p, out)
    else out.push(p)
  }
  return out
}

for (const p of ['source.json', 'catalog.json', 'manifest.json']) {
  if (!existsSync(join(SRC_DELIVERY, p))) fail(`缺少生成产物 presets/delivery/${p}，请先跑 npm run presets -- generate --all`)
}
if (!existsSync(join(SRC_DELIVERY, 'mkp', 'presets'))) fail('缺少生成产物 presets/delivery/mkp/presets/')
if (!existsSync(SRC_ASSETS)) fail('缺少源资产 presets/assets/')

mkdirSync(DST_DELIVERY, { recursive: true })
mkdirSync(DST_ASSETS, { recursive: true })

cpSync(join(SRC_DELIVERY, 'source.json'), join(DST_DELIVERY, 'source.json'))
cpSync(join(SRC_DELIVERY, 'catalog.json'), join(DST_DELIVERY, 'catalog.json'))
cpSync(join(SRC_DELIVERY, 'content'), join(DST_DELIVERY, 'content'), { recursive: true, force: true })
cpSync(join(SRC_DELIVERY, 'mkp'), join(DST_DELIVERY, 'mkp'), { recursive: true, force: true })
/* DST_ASSETS 只留空目录骨架：下载型资产从唯一源取，bundled 资产随程序包走。 */
for (const p of walk(DST_ASSETS)) {
  if (basename(p) !== '.gitkeep') rmSync(p, { force: true })
}

const catalogPath = join(DST_DELIVERY, 'catalog.json')
const tagBookPath = join(DST_DELIVERY, 'publish-tag.json')
const sourceCatalogBytes = readFileSync(catalogPath)
const catalog = JSON.parse(sourceCatalogBytes.toString('utf8'))
const dropped = catalog.files.filter((f) => EXCLUDED.has(f.path)).map((f) => f.path)
catalog.files = catalog.files.filter((f) => !EXCLUDED.has(f.path))

/*
 * 开发夹具在 frozen 指纹之前写盘。
 *
 * 起点决定三批测试预设的号：`--from 0.0.20-preview.6` → 6/7/8，
 * 缺省读 version.toml。不认 `preview.6/7/8` 字面量 —— 换基准（0.1.1-preview.4）照样对。
 */
const argv = process.argv.slice(2)
const fromArg = argv.indexOf('--from')
const from = fromArg >= 0 ? argv[fromArg + 1] : undefined
if (fromArg >= 0 && !from) {
  console.error('--from 后面要跟起点版本，例如 --from 0.0.20-preview.6')
  process.exit(1)
}
const versionText = readFileSync(join(ROOT, 'version.toml'), 'utf8')
const version = versionText.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? ''
const manifestPath = join(DST_DELIVERY, 'manifest.json')
let manifest = readJson(manifestPath)
/* 开发快照身份 = 生成它的那个 commit 的完整 SHA。
   同一 commit 身份不变；有新提交时重新生成就是新身份。
   内容摘要只用于校验字节是否被改动，不再冒充身份。 */
const commitSha = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: ROOT, encoding: 'utf8' }).trim()
if (!/^[0-9a-f]{40}$|^[0-9a-f]{64}$/.test(commitSha)) {
  fail(`git HEAD 不是完整 commit SHA: ${commitSha}`)
}
const devRevision = `dev-rev-${commitSha}`

/* 一次生成事务只取一个生成时刻：夹具、目录元数据、manifest 与下载字节同源。 */
const generatedAt = new Date().toISOString()
const fixture = applyCompatFixtures({
  root: ROOT,
  catalog,
  manifest,
  fixturePath: join(ROOT, 'presets/development-fixtures/compat-matrix.json'),
  version,
  from,
  generatedAt,
})
applyHistorySamples({
  root: ROOT,
  catalog,
  manifest,
  fixturePath: join(ROOT, 'presets/development-fixtures/history-samples.json'),
  generatedAt,
  base: fixture.base,
})
/* 先补普通预设的 development release，再由同一趟盖戳回填它们的真字节 SHA/size。 */
addDevelopmentPresetReleases({
  catalog,
  generatedAt,
  version,
  base: fixture.base,
  preview: fixture.previews[0],
})
stampDevelopmentPresets(generatedAt)
writeJson(manifestPath, manifest)

const frozen = [sourceCatalogBytes]
for (const p of walk(DST_DELIVERY).concat(walk(DST_ASSETS)).sort()) {
  /* catalog 与 tagBook 都是本脚本的派生输出，不进快照指纹。 */
  if (p === catalogPath || p === tagBookPath) continue
  frozen.push(readFileSync(p))
}
const contentDigest = sha256(Buffer.concat(frozen))

catalog.sourceChannel = 'development'
catalog.developmentRevision = devRevision
/* 交付 catalog 为 0.0.18 做过投影，maxClientExclusive 被剥掉；新空间要完整范围。
   唯一未投影副本是随包 catalog.generated.json，取它的规则填回，避免第二套真值。 */
const bundled = readJson(join(ROOT, 'src-tauri', 'src', 'runtime', 'catalog.generated.json'))
if (!Array.isArray(bundled.compatibilityRules) || bundled.compatibilityRules.length === 0) {
  fail('随包目录没有 compatibilityRules，无法补回适用范围')
}
catalog.compatibilityRules = bundled.compatibilityRules
const currentRule = catalog.compatibilityRules.find(
  (r) => r.signature === catalog.structureSignature,
)
if (
  !currentRule?.previewMinClient ||
  !currentRule.previewMaxClientExclusive
) {
  fail('随包目录当前结构签名缺 preview 范围，development 客户端会显示正式范围')
}

/* 来源更新时间烘焙进交付快照：既有提交时间又有完整 commit 才写，脏数据留空（未知）。
   两字段不进 revision，本地与远端读同一份快照必得同一值。 */
const sourceChange = sourceChangeOf()
catalog.sourceUpdatedAt = sourceChange?.at ?? null
catalog.sourceUpdatedCommit = sourceChange?.commit ?? null
const snapshots = assetSourceSnapshots(catalog)
if (snapshots) catalog.assetSourceSnapshots = snapshots
else delete catalog.assetSourceSnapshots
writeJson(catalogPath, catalog)

/* 下载型静态资产（模型 / 图标 / BBS 配置 / 引导图）统一由唯一人工源登记。
   必须在 manifest 对齐之前跑：旧 manifest 的停用机型残留也在这里被清掉。 */
syncSharedAssets(ROOT, SPACE)
/* 同步写盘后读回：下面所有判据只认盘上的最终目录，不拿旧内存对象补判。 */
Object.assign(catalog, readJson(catalogPath))
manifest = readJson(manifestPath)

manifest.channel = 'development'
/* manifest.assets 的 sha256/size 是上一代遗留值，与当前 product 字节不符；
   catalog.files 由生成器按真字节重算，是唯一真值。快照按它对齐，不留假 SHA。 */
const catalogByPath = new Map(catalog.files.map((f) => [f.path, f]))
manifest.assets = (manifest.assets ?? []).filter((a) => !EXCLUDED.has(a.relativePath))
for (const asset of manifest.assets ?? []) {
  const f = catalogByPath.get(asset.relativePath)
  if (!f) fail(`manifest.assets 指向 catalog 未登记的文件: ${asset.relativePath}`)
  asset.sha256 = f.sha256
  asset.size = f.size
}
writeJson(manifestPath, manifest)

const tagBook = readJson(tagBookPath)
tagBook.catalogId = 'support-ease'
tagBook.space = SPACE
tagBook.entries = []
tagBook.catalogHash = sha256(readFileSync(catalogPath))
writeJson(tagBookPath, tagBook)

/* 逐字节核对：catalog / manifest 登记的 SHA 与快照里的真实文件必须一致。 */
const checkFiles = (list, label, key, shared = []) => {
  for (const f of list) {
    const rel = f[key]
    if (shared.includes(rel)) continue
    const p = join(SPACE_ROOT, rel)
    if (!existsSync(p)) fail(`${label} 指向的文件不存在: ${rel}`)
    const buf = readFileSync(p)
    if (f.sha256 && sha256(buf) !== f.sha256) fail(`${label} SHA 不符: ${rel}`)
    if (f.size && buf.length !== f.size) fail(`${label} 大小不符: ${rel}`)
  }
  return list.length
}

if (!Array.isArray(catalog.files) || catalog.files.length === 0) fail('catalog.files 为空，快照不可消费')
const sharedPaths = (catalog.files ?? []).filter((f) => f.remoteRoot === 'repo').map((f) => f.path)
const fileCount = checkFiles(catalog.files, 'catalog.files', 'path', sharedPaths)
const assetCount = checkFiles(
  Array.isArray(manifest.assets) ? manifest.assets : [],
  'manifest.assets',
  'relativePath',
  sharedPaths,
)
/* 发布声明指向的历史/当前字节也必须与登记摘要一致，工作台才不会判成无效。 */
const releaseList = Array.isArray(catalog.assetReleases) ? catalog.assetReleases : []
for (const r of releaseList) {
  if (!r.version || !r.tag) fail(`development 发布声明缺版本号: ${r.assetKey}`)
}
const sourceCatalogRevision = readJson(join(SRC_DELIVERY, 'catalog.json')).revision
if (sourceCatalogRevision !== catalog.revision) {
  fail(`development 目录指纹与源交付目录不一致: ${catalog.revision} / ${sourceCatalogRevision}`)
}
const checkedReleases = checkFiles(
  releaseList.filter((r) => r.sourcePath !== null && r.sourcePath !== undefined),
  'assetReleases',
  'sourcePath',
  sharedPaths,
)

const blob = walk(SPACE_ROOT).map((p) => readFileSync(p, 'utf8')).join('\n')
for (const other of ['production', 'testing']) {
  if (blob.includes(`preset-data/${other}/`)) fail(`快照混入了其他空间路径: ${other}`)
}

console.log(`✓ development 测试快照已生成`)
console.log(`  空间根       ${SPACE_ROOT}`)
console.log(`  开发修订     ${devRevision}`)
console.log(`  来源更新     ${sourceChange ? `${sourceChange.at} (${sourceChange.commit.slice(0, 12)})` : '未知（权威源有未提交修改）'}`)
console.log(`  内容摘要     ${contentDigest}（校验用，不作身份）`)
console.log(`  目录指纹     ${catalog.revision}（已与源交付目录逐字核对；新增身份字段不进指纹）`)
console.log(`  catalog 文件 ${fileCount} 条，manifest 资产 ${assetCount} 条，发布声明 ${releaseList.length} 条（已核 ${checkedReleases} 条）（排除大文件 ${dropped.length} 条）`)
console.log(`  catalog SHA  ${tagBook.catalogHash}`)
