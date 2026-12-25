/**
 * 文件真相源一致性闸（只读）。
 *
 * 权威源只有 `presets/`，唯一正式交付面是 `preset-data/production/delivery/`。
 * 只检查规则与数据一致性，不修复、不改写生成物：
 * - 共享资产在 catalog.files 里指回唯一源（remoteRoot=repo + remotePath=presets/assets/…），
 *   SHA/size 必须与唯一源真实字节一致；
 * - 预设产物路径真实存在、SHA/size 与真实字节一致；
 * - manifest.assets 与 catalog.files 一一对应；
 * - presets/assets 里每个交付字节都要在 assets.toml 登记；数据空间不留资产副本。
 */

import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { basename, join } from 'node:path'

const ROOT = process.cwd()
const DELIVERY = join(ROOT, 'preset-data', 'production', 'delivery')
const results = []
const check = (name, ok, detail = '') => results.push({ name, ok: Boolean(ok), detail })
const sha256 = (buf) => createHash('sha256').update(buf).digest('hex')
const readJson = (p) => JSON.parse(readFileSync(p, 'utf8'))
const field = (body, name) => body.match(new RegExp(`^\\s*${name}\\s*=\\s*'([^']*)'`, 'm'))?.[1] ?? null

/** 解析 assets.toml 的 [[assets]] 条目（含 variants）。 */
function assetDeclarations() {
  const text = readFileSync(join(ROOT, 'presets', 'assets.toml'), 'utf8')
  const out = []
  for (const block of text.split('[[assets]]').slice(1)) {
    const body = block.split(/\n\s*\[\[/)[0]
    const id = field(body, 'id')
    const type = field(body, 'type')
    const path = field(body, 'path')
    const delivery = field(body, 'delivery') ?? 'download'
    const variantsRaw = body.match(/^\s*variants\s*=\s*\[([^\]]*)\]/m)?.[1] ?? ''
    const variants = [...variantsRaw.matchAll(/'([^']+)'/g)].map((m) => m[1])
    if (id === null || type === null || path === null) continue
    out.push({ id, type, path, delivery, variants })
  }
  return out
}

const SHARED_TYPES = new Set(['model', 'icon', 'guide', 'slicerProfile'])
const KIND_OF = { model: 'model', icon: 'icon', guide: 'guide', slicerProfile: 'bbs_config' }
const declarations = assetDeclarations()

const walk = (dir, out = []) => {
  if (!existsSync(dir)) return out
  for (const ent of readdirSync(dir)) {
    const p = join(dir, ent)
    if (statSync(p).isDirectory()) walk(p, out)
    else out.push(p)
  }
  return out
}

/* 未登记闸：presets/assets 里的交付字节必须在 assets.toml 有条目。
   引导图的压缩 / 渲染派生稿由登记的成品名派生（原图 guides/source/** 不计）。 */
const registered = new Set(declarations.flatMap((d) => [d.path, ...d.variants]))
for (const path of [...registered]) {
  if (!path.startsWith('guides/')) continue
  const stem = path.replace(/(\.rendered(\.frame)?|\.compressed(\.rendered)?)\.webp$/, '')
  if (stem === path) continue
  registered.add(`${stem}.rendered.webp`)
  registered.add(`${stem}.compressed.webp`)
  registered.add(`${stem}.compressed.rendered.webp`)
}
for (const file of walk(join(ROOT, 'presets', 'assets'))) {
  const rel = file.slice(join(ROOT, 'presets', 'assets').length + 1).replaceAll('\\', '/')
  if (basename(file) === '.DS_Store' || rel.endsWith('.anno.json') || rel.startsWith('guides/source/')) continue
  check(`资产文件已登记 ${rel}`, registered.has(rel), '加进 presets/assets.toml')
}

const catalog = readJson(join(DELIVERY, 'catalog.json'))
const manifest = readJson(join(DELIVERY, 'manifest.json'))
const files = Array.isArray(catalog.files) ? catalog.files : []
const assets = Array.isArray(manifest.assets) ? manifest.assets : []

check('manifest 是交付清单', manifest.manifestVersion === 3 && Array.isArray(manifest.assets))

/* 校准档表三层一致性：正式内置配置 ↔ OTA 资产副本必须逐字节一致。
   工作台草稿 `presets/calib-strokes.toml` 不参与这条检查（允许存在未应用改动）。 */
const formalCalibPath = join(ROOT, 'presets', 'calibration_models.toml')
const otaCalibPath = join(ROOT, 'presets', 'assets', 'calibration', 'calibration_models.toml')
const formalCalib = existsSync(formalCalibPath) ? readFileSync(formalCalibPath) : null
const otaCalib = existsSync(otaCalibPath) ? readFileSync(otaCalibPath) : null
check('校准正式配置存在', formalCalib !== null, 'presets/calibration_models.toml')
check(
  '校准正式配置与 OTA 资产逐字节一致',
  formalCalib !== null && otaCalib !== null && formalCalib.equals(otaCalib),
  'presets/calibration_models.toml ↔ presets/assets/calibration/calibration_models.toml（走工作台「应用为正式配置」同步，不手改副本）',
)

/* catalog -> manifest 一一对应；每条文件记录与真实字节一致。 */
check(
  'manifest.assets 与 catalog.files 数量一致',
  assets.length === files.length,
  `${assets.length} vs ${files.length}`,
)
const manifestByPath = new Map(assets.map((a) => [a.relativePath, a]))
for (const f of files) {
  let real
  if (f.remoteRoot === 'repo') {
    check(
      `共享资产 ${f.fileName} 指向唯一源`,
      f.remotePath === `presets/assets/${String(f.path).replace(/^assets\//, '')}`,
      `${f.remoteRoot} / ${f.remotePath}`,
    )
    real = join(ROOT, f.remotePath ?? '')
  } else {
    real = join(DELIVERY, String(f.path).replace(/^delivery\//, ''))
  }
  if (!existsSync(real)) {
    check(`文件存在 ${f.fileName}`, false, real)
    continue
  }
  const bytes = readFileSync(real)
  check(`SHA 与真实字节一致 ${f.fileName}`, sha256(bytes) === f.sha256, `${fileRel(real)}`)
  check(`size 与真实字节一致 ${f.fileName}`, bytes.length === f.size, `${bytes.length} vs ${f.size}`)

  const m = manifestByPath.get(f.path)
  check(`manifest 有 ${f.fileName}`, m !== undefined, f.path)
  if (m !== undefined) {
    check(`manifest SHA 对齐 ${f.fileName}`, m.sha256 === f.sha256)
    check(`manifest size 对齐 ${f.fileName}`, m.size === f.size)
  }
}

function fileRel(p) {
  return p.startsWith(ROOT) ? p.slice(ROOT.length + 1) : p
}

/* 下载型共享资产：声明必须有对应字节条目（bundled 不进交付）。 */
for (const a of Array.isArray(catalog.assets) ? catalog.assets : []) {
  if (a.delivery !== 'download' || !SHARED_TYPES.has(a.type)) continue
  const path = `assets/${a.path}`
  const entry = files.find((f) => f.path === path)
  check(`下载声明有字节 ${a.path}`, entry !== undefined, path)
  if (entry !== undefined) {
    check(`下载声明指向唯一源 ${a.path}`, entry.remoteRoot === 'repo' && entry.remotePath === `presets/assets/${a.path}`)
    check(`下载声明 kind 一致 ${a.path}`, entry.kind === KIND_OF[a.type])
  }
  const decl = declarations.find((d) => d.type === a.type && d.path === a.path)
  check(`下载声明已登记在源 ${a.path}`, decl !== undefined && decl.delivery === 'download')
}

/* 唯一源纪律：下载型资产不许在数据空间里留下第二份字节。 */
const copied = walk(join(ROOT, 'preset-data', 'production', 'assets')).filter((p) => basename(p) !== '.gitkeep')
check('production assets 目录没有下载资产副本', copied.length === 0, copied.join(','))

const failed = results.filter((r) => !r.ok)
if (failed.length > 0) {
  console.error(`✗ 文件真相源闸失败（${failed.length}）：`)
  for (const r of failed) console.error(`  - ${r.name}${r.detail === '' ? '' : `：${r.detail}`}`)
  console.error('')
  console.error('  交付产物与 presets/ 源不一致：运行单一生成器 / `npm run preset:publish -- --confirm` 重新生成，不要手改生成物。')
  process.exit(1)
}
console.log(`✓ 文件真相源闸通过：${results.length} 项`)
