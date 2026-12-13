/**
 * Development-only compatibility fixtures.
 *
 * Copies the existing A1_MINI-standard preset into five stable versionIds, adds
 * realistic parameter definitions and values, and records per-stage releases.
 * This never writes to presets/delivery; only the development snapshot consumes it.
 */
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'

const sha256 = (text) => createHash('sha256').update(Buffer.from(text, 'utf8')).digest('hex')
const clone = (v) => JSON.parse(JSON.stringify(v))

function stageOf(version) {
  const m = String(version).match(/preview\.(\d+)/)
  return m ? Number(m[1]) : 0
}

function tomlValue(value, valueType) {
  if (valueType === 'bool') return value ? 'true' : 'false'
  if (valueType === 'int') return String(Number(value))
  if (valueType === 'float') {
    const n = Number(value)
    return Number.isInteger(n) ? `${n}.0` : String(n)
  }
  return JSON.stringify(String(value))
}

function presetText(base, values, removeKeys) {
  const lines = base.split(/\r?\n/)
  let out = []
  let inCompat = false
  for (const line of lines) {
    if (line.trim() === '[compat_probe]') {
      inCompat = true
      continue
    }
    if (inCompat && line.trim().startsWith('[')) inCompat = false
    if (!inCompat) out.push(line)
  }
  while (out.length > 0 && out[out.length - 1].trim() === '') out.pop()
  out.push('', '[compat_probe]')
  for (const [key, value] of Object.entries(values)) {
    if (key === '__defs' || removeKeys.includes(key)) continue
    const def = values.__defs?.[key]
    const comment = def?.tomlComment ? ` # ${def.tomlComment}` : ''
    out.push(`${key} = ${tomlValue(value, def?.valueType ?? 'string')}${comment}`)
  }
  out.push('')
  return out.join('\n')
}

function fieldMeta(fields, key) {
  return fields.find((f) => f.key === key || f.tomlKey === key)
}

export function applyCompatFixtures({ root, catalog, manifest, fixturePath, version }) {
  const fixture = JSON.parse(readFileSync(fixturePath, 'utf8'))
  const stage = stageOf(version)
  if (stage < 4) return { changed: false, stage }

  const tab = clone(fixture.tab)
  const section = clone(fixture.section)
  const tabs = catalog.registry.tabs
  let t = tabs.find((x) => x.id === tab.id)
  if (!t) {
    t = clone(tab)
    t.sections = []
    tabs.push(t)
  }
  if (!t.sections.some((s) => s.id === section.id)) t.sections.push(clone(section))

  const layout = catalog.registry.layout.find((x) => x.id === tab.id) ?? {
    id: tab.id,
    sections: [],
  }
  if (!catalog.registry.layout.includes(layout)) catalog.registry.layout.push(layout)
  let lsec = layout.sections.find((s) => s.id === section.id)
  if (!lsec) {
    lsec = { id: section.id, items: [], component: null, showWhen: null, layout: null, width: null, visible: null }
    layout.sections.push(lsec)
  }

  const baseDef = catalog.registry.params.find((p) => p.key === 'toolhead.MKP_retract')
  if (!baseDef) throw new Error('参数注册表缺少基准定义，无法叠加兼容夹具')

  for (const f of fixture.fields) {
    let p = catalog.registry.params.find((x) => x.key === f.key)
    if (!p) {
      p = clone(baseDef)
      p.key = f.key
      p.configKey = f.configKey
      p.tomlKey = f.tomlKey
      p.jsonKey = f.jsonKey
      catalog.registry.params.push(p)
    }
    p.label = f.label
    p.labelEn = f.labelEn
    p.labelJa = f.labelJa
    p.labelTw = f.labelTw
    p.desc = f.desc
    p.descEn = f.descEn
    p.descJa = f.descJa
    p.descTw = f.descTw
    p.tomlComment = f.tomlComment
    p.valueType = f.valueType
    p.uiComponent = f.uiComponent
    p.defaultValue = f.defaultValue
    p.min = f.min ?? null
    p.max = f.max ?? null
    p.step = f.step ?? null
    p.unit = f.unit ?? null
    p.choices = f.choices ?? []
    p.section = 'compat_probe'
    p.layout = { order: f.order, sectionId: section.id }
    p.parentKey = null
    p.showWhen = null
    p.variantMode = null
    p.machineFilter = []
    p.deprecated = false
    p.requiresClientVersion = '0.0.20-preview.4'
    p.machineVariants = {}
    p.machineMinVariants = {}
    p.machineMaxVariants = {}
    p.mergeGroup = null
    p.pinned = false
    p.omitWhenUnset = false
    p.serialization = null
    for (const preset of fixture.presets) {
      p.machineVariants[`A1_MINI:${preset.versionId}`] = preset.values[f.tomlKey] ?? f.defaultValue
    }
    if (!lsec.items.some((i) => i.paramKey === f.key)) {
      lsec.items.push({ id: `item_${f.tomlKey}`, paramKey: f.key })
    }
  }

  const basePath = join(root, 'preset-data/development/delivery/mkp/presets/A1_MINI-standard.toml')
  const baseText = readFileSync(basePath, 'utf8')
  const historyDir = join(root, 'preset-data/development/delivery/mkp/presets/history/v4')
  if (stage >= 5) mkdirSync(historyDir, { recursive: true })

  catalog.assetReleases = catalog.assetReleases.filter(
    (r) => !String(r.assetKey).startsWith('A1_MINI/COMPAT_'),
  )
  catalog.files = catalog.files.filter(
    (f) => !fixture.presets.some((p) => p.fileName === f.fileName),
  )
  manifest.assets = (manifest.assets ?? []).filter(
    (a) => !fixture.presets.some((p) => p.fileName === a.fileName),
  )

  const now = new Date().toISOString()
  for (const preset of fixture.presets) {
    const defs = Object.fromEntries(fixture.fields.map((f) => [f.tomlKey, f]))
    const values = { ...preset.values, __defs: defs }
    const values4 = values
    const values5 = { ...values }
    for (const key of preset.stage5RemoveValues ?? []) delete values5[key]
    const removeFields5 = preset.stage5RemoveFields ?? []
    const values5ForText = { ...values5 }
    for (const key of removeFields5) delete values5ForText[key]
    if (preset.stage5Values) Object.assign(values5ForText, preset.stage5Values)

    const text4 = presetText(baseText, values4, [])
    const text5 = presetText(baseText, values5ForText, removeFields5)
    const outPath = join(root, 'preset-data/development/delivery/mkp/presets', preset.fileName)
    const outText = stage >= 5 ? text5 : text4
    writeFileSync(outPath, outText)

    let sourcePath = null
    if (stage >= 5) {
      const histPath = join(historyDir, preset.fileName)
      writeFileSync(histPath, text4)
      sourcePath = `delivery/mkp/presets/history/v4/${preset.fileName}`
    }

    const rel = `delivery/mkp/presets/${preset.fileName}`
    const file = {
      kind: 'mkp_preset',
      fileName: preset.fileName,
      path: rel,
      machineId: 'A1_MINI',
      versionId: preset.versionId,
      sha256: sha256(outText),
      size: Buffer.byteLength(outText, 'utf8'),
    }
    catalog.files.push(file)
    manifest.assets.push({
      id: preset.fileName,
      resourceType: 'mkp_preset',
      machineId: 'A1_MINI',
      fileName: preset.fileName,
      relativePath: rel,
      sha256: file.sha256,
      size: file.size,
    })

    const fieldNames = preset.fields
      .map((k) => fieldMeta(fixture.fields, k))
      .filter(Boolean)
      .map((f) => f.tomlKey)
    const activeFieldNames = stage >= 5 ? fieldNames.filter((n) => !removeFields5.includes(n)) : fieldNames
    const bundled = JSON.parse(readFileSync(join(root, 'src-tauri/src/runtime/catalog.generated.json'), 'utf8'))
    const sourceManifest = catalog.fieldManifest ?? bundled.fieldManifest ?? {}
    const baseFields = clone(sourceManifest.fields ?? [])
    const baseBaseline = clone(sourceManifest.baselineFields ?? [])
    const probeFields = (names) => names.map((n) => {
      const f = fieldMeta(fixture.fields, n)
      return {
        path: `toolhead.${n}`,
        shape: f?.valueType === 'bool' ? 'boolean' : f?.valueType === 'int' || f?.valueType === 'float' ? 'number' : 'string',
        required: ['compatProbeA', 'compatProbeD'].includes(n),
      }
    })
    const manifestFor = (names) => ({
      signature: catalog.structureSignature,
      baselineFields: [...new Set([...baseBaseline, 'compatProbeA', 'compatProbeD'])],
      fields: [...baseFields, ...probeFields(names)],
    })
    const fieldManifestV4 = manifestFor(fieldNames)
    const fieldManifestV5 = manifestFor(activeFieldNames)
    const compat = { schemaVersion: 2, requiredCapabilities: [], clientVersionHint: '0.0.20' }
    const baseRelease = {
      assetKind: 'mkp',
      assetKey: `A1_MINI/${preset.versionId}`,
      tag: 'test-preset-v0.0.20.4',
      commitSha: 'compat-fixture-v4',
      version: '0.0.20.4',
      baseClientVersion: '0.0.20',
      compatibility: compat,
      fieldManifest: fieldManifestV4,
      sourcePath: null,
      sha256: sha256(text4),
      size: Buffer.byteLength(text4, 'utf8'),
      status: 'active',
      publishedAt: now,
    }
    catalog.assetReleases.push(baseRelease)
    if (stage >= 5) {
      catalog.assetReleases.push({
        ...baseRelease,
        tag: 'test-preset-v0.0.20.5',
        commitSha: 'compat-fixture-v5',
        version: '0.0.20.5',
        fieldManifest: fieldManifestV5,
        sourcePath: null,
        sha256: file.sha256,
        size: file.size,
        publishedAt: now,
      })
      baseRelease.sourcePath = sourcePath
    }
  }

  return { changed: true, stage }
}
