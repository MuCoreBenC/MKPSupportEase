/**
 * Development-only three-stage compatibility fixtures (p6 / p7 / p8).
 *
 * p6: every compat preset has zero compat fields.
 * p7: add/edit/delbc/deld gain A–G; stable stays zero.
 * p8: edit changes a value, add/stable stay unchanged, delbc drops B/C definitions,
 *     deld drops only D's value while keeping the definition.
 *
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
  const out = []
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
  const keys = Object.entries(values).filter(
    ([key]) => key !== '__defs' && !removeKeys.includes(key),
  )
  if (keys.length === 0) return `${out.join('\n')}\n`
  out.push('', '[compat_probe]')
  for (const [key, value] of keys) {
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
  if (stage < 6) return { changed: false, stage }

  const tab = clone(fixture.tab)
  const section = clone(fixture.section)
  const tabs = catalog.registry.tabs
  let t = tabs.find((x) => x.id === tab.id)
  if (!t) {
    t = clone(tab)
    t.sections = []
    tabs.push(t)
  }
  if (!t.sections.some((x) => x.id === section.id)) t.sections.push(clone(section))

  const layout = catalog.registry.layout.find((x) => x.id === tab.id) ?? {
    id: tab.id,
    sections: [],
  }
  if (!catalog.registry.layout.includes(layout)) catalog.registry.layout.push(layout)
  let lsec = layout.sections.find((x) => x.id === section.id)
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
      catalog.registry.params.push(p)
    }
    Object.assign(p, {
      configKey: f.configKey,
      tomlKey: f.tomlKey,
      jsonKey: f.jsonKey,
      label: f.label,
      labelEn: f.labelEn,
      labelJa: f.labelJa,
      labelTw: f.labelTw,
      desc: f.desc,
      descEn: f.descEn,
      descJa: f.descJa,
      descTw: f.descTw,
      tomlComment: f.tomlComment,
      valueType: f.valueType,
      uiComponent: f.uiComponent,
      defaultValue: f.defaultValue,
      min: f.min ?? null,
      max: f.max ?? null,
      step: f.step ?? null,
      unit: f.unit ?? null,
      choices: f.choices ?? [],
      section: 'compat_probe',
      layout: { order: f.order, sectionId: section.id },
      parentKey: null,
      showWhen: null,
      variantMode: null,
      machineFilter: [],
      deprecated: false,
      requiresClientVersion: '0.0.20-preview.7',
      machineVariants: {},
      machineMinVariants: {},
      machineMaxVariants: {},
      mergeGroup: null,
      pinned: false,
      omitWhenUnset: false,
      serialization: null,
    })
    for (const preset of fixture.presets) {
      p.machineVariants[`A1_MINI:${preset.versionId}`] = preset.values[f.tomlKey] ?? f.defaultValue
    }
    if (!lsec.items.some((i) => i.paramKey === f.key)) {
      lsec.items.push({ id: `item_${f.tomlKey}`, paramKey: f.key })
    }
  }

  const presetDir = join(root, 'preset-data/development/delivery/mkp/presets')
  const baseText = readFileSync(join(presetDir, 'A1_MINI-standard.toml'), 'utf8')
  const bundled = JSON.parse(readFileSync(join(root, 'src-tauri/src/runtime/catalog.generated.json'), 'utf8'))
  const sourceManifest = catalog.fieldManifest ?? bundled.fieldManifest ?? {}
  const baseFields = clone(sourceManifest.fields ?? [])
  const baseBaseline = clone(sourceManifest.baselineFields ?? [])
  const now = new Date().toISOString()

  catalog.assetReleases = catalog.assetReleases.filter(
    (r) => !String(r.assetKey).startsWith('A1_MINI/COMPAT_'),
  )
  catalog.files = catalog.files.filter(
    (f) => !fixture.presets.some((p) => p.fileName === f.fileName),
  )
  manifest.assets = (manifest.assets ?? []).filter(
    (a) => !fixture.presets.some((p) => p.fileName === a.fileName),
  )

  for (const preset of fixture.presets) {
    const defs = Object.fromEntries(fixture.fields.map((f) => [f.tomlKey, f]))
    const values7 = { ...preset.values, __defs: defs }
    const values8 = { ...values7 }
    for (const key of preset.stage8RemoveValues ?? []) delete values8[key]
    for (const key of preset.stage8RemoveFields ?? []) delete values8[key]
    for (const [key, value] of Object.entries(preset.stage8Values ?? {})) values8[key] = value

    const names7 = (preset.fields ?? []).map((k) => fieldMeta(fixture.fields, k)?.tomlKey).filter(Boolean)
    const names8 = names7.filter((n) => !(preset.stage8RemoveFields ?? []).includes(n))
    const texts = {
      6: presetText(baseText, { __defs: defs }, []),
      7: presetText(baseText, values7, []),
      8: presetText(baseText, values8, preset.stage8RemoveFields ?? []),
    }
    const currentStage = Math.min(stage, 8)
    const outText = texts[currentStage]
    const outPath = join(presetDir, preset.fileName)
    writeFileSync(outPath, outText)

    for (const s of [6, 7, 8]) {
      if (s > stage) continue
      const dir = join(presetDir, 'history', `v${s}`)
      mkdirSync(dir, { recursive: true })
      writeFileSync(join(dir, preset.fileName), texts[s])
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
      baselineFields: [...new Set([...baseBaseline, ...(names.length > 0 ? ['compatProbeA', 'compatProbeD'] : [])])],
      fields: [...baseFields, ...probeFields(names)],
    })
    const compat = { schemaVersion: 2, requiredCapabilities: [], clientVersionHint: '0.0.20' }
    const required = names7.length > 0 ? ['compatProbeA', 'compatProbeB', 'compatProbeC', 'compatProbeD'] : []
    const required8 = names8.length > 0 ? ['compatProbeA', 'compatProbeD'] : []
    const makeRelease = (s, names, text, sourcePath, contentKind, fieldsRequired, targets) => ({
      assetKind: 'mkp',
      assetKey: `A1_MINI/${preset.versionId}`,
      tag: `test-preset-v0.0.20.${s}`,
      commitSha: `compat-fixture-v${s}`,
      version: `0.0.20.${s}`,
      baseClientVersion: '0.0.20',
      compatibility: clone(compat),
      fieldManifest: manifestFor(names),
      sourcePath,
      sha256: sha256(text),
      size: Buffer.byteLength(text, 'utf8'),
      targetClientVersions: targets,
      contentKind,
      requiredFields: fieldsRequired,
      status: 'active',
      publishedAt: now,
    })

    catalog.assetReleases.push(makeRelease(
      6,
      [],
      texts[6],
      stage >= 7 ? `delivery/mkp/presets/history/v6/${preset.fileName}` : null,
      'unchanged',
      [],
      ['0.0.20-preview.6'],
    ))
    if (stage >= 7) {
      catalog.assetReleases.push(makeRelease(
        7,
        names7,
        texts[7],
        stage >= 8 ? `delivery/mkp/presets/history/v7/${preset.fileName}` : null,
        preset.contentKind7 ?? (names7.length > 0 ? 'capabilityAdd' : 'unchanged'),
        required,
        ['0.0.20-preview.6', '0.0.20-preview.7'],
      ))
    }
    if (stage >= 8) {
      catalog.assetReleases.push(makeRelease(
        8,
        names8,
        texts[8],
        null,
        preset.contentKind8 ?? 'valueChange',
        required8,
        ['0.0.20-preview.7', '0.0.20-preview.8'],
      ))
    }
  }

  return { changed: true, stage }
}
