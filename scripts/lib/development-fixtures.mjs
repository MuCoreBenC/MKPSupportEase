/**
 * Development-only three-stage compatibility fixtures.
 *
 * 三个阶段由**起点版本**推导，不再认 `preview.6/7/8` 字面量：
 *
 *   第 1 批（起点）   compat 预设零字段
 *   第 2 批（+1）      add/edit/delbc/deld 加 A–G；stable 保持零字段
 *   第 3 批（+2）      edit 改一个值、add/stable 不变、delbc 删 B/C 定义、deld 只删 D 的值
 *
 * 三批恒生成：`test-preset-v<base>.<起点>/<+1>/<+2>`，`targetClientVersions`
 * 依次为 `[起点]`、`[起点, +1]`、`[+1, +2]`，与「三个编译」的客户端一一对上。
 *
 * This never writes to presets/delivery; only the development snapshot consumes it.
 */
import { createHash } from 'node:crypto'
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'

const sha256 = (text) => createHash('sha256').update(Buffer.from(text, 'utf8')).digest('hex')
const clone = (v) => JSON.parse(JSON.stringify(v))

const VERSION_RE = /^(\d+\.\d+\.\d+)-preview\.(\d+)$/

/**
 * 起点 → 三批预览号。认不出形状就返回 `null`（调用方报错，不猜）。
 * `0.1.1-preview.4` → base `0.1.1`，previews `[4, 5, 6]`。
 */
export function buildPlan(from) {
  const m = VERSION_RE.exec(String(from ?? '').trim())
  if (!m) return null
  const first = Number(m[2])
  return { base: m[1], previews: [first, first + 1, first + 2] }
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

/**
 * 在夹具字节头写生成时刻。development 快照每次生成都是一次新的测试构建，
 * 这个时间由生成事务统一盖进字节，任何人都不能手改预设头来冒充“刚生成”。
 */
export function stampPresetGeneratedAt(text, generatedAt) {
  const at = `# generated_at: ${generatedAt}`
  /* 保留原文件的尾部换行结构（重复生成不额外长空行） */
  const trailingNewline = text.endsWith('\n')
  const body = trailingNewline ? text.slice(0, -1) : text
  const lines = body.split(/\r?\n/).filter((line) => !/^#\s*generated_at\s*:/.test(line))
  const schemaAt = lines.findIndex((line) => /^#\s*schema_version\s*:/.test(line))
  lines.splice(schemaAt >= 0 ? schemaAt + 1 : Math.min(3, lines.length), 0, at)
  return `${lines.join('\n')}${trailingNewline ? '\n' : ''}`
}

function presetText(base, values, removeKeys, generatedAt) {
  const lines = base.split(/\r?\n/)
  const out = []
  /*
   * 兼容探针住在 `[toolhead]` 段里：客户端的 `TomlConfig` 只有 `toolhead`/`wiping`
   * 两个段且 `deny_unknown_fields` —— 旧夹具写的顶层 `[compat_probe]` 段从第 2 批起
   * 客户端根本解析不了。历史文件里若还留着那一整段，读基准时顺手剥掉。
   */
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

  const sectionAt = out.findIndex((l) => l.trim() === '[toolhead]')
  if (sectionAt < 0) throw new Error('基准预设缺 [toolhead] 段，兼容探针无处落')
  let insertAt = out.length
  for (let i = sectionAt + 1; i < out.length; i++) {
    if (out[i].trim().startsWith('[')) {
      insertAt = i
      break
    }
  }
  while (insertAt > sectionAt + 1 && out[insertAt - 1].trim() === '') insertAt--

  const added = keys.map(([key, value]) => {
    const def = values.__defs?.[key]
    const comment = def?.tomlComment ? ` # ${def.tomlComment}` : ''
    return `${key} = ${tomlValue(value, def?.valueType ?? 'string')}${comment}`
  })
  out.splice(insertAt, 0, ...added)
  return `${out.join('\n')}\n`
}

function fieldMeta(fields, key) {
  return fields.find((f) => f.key === key || f.tomlKey === key)
}

export function applyCompatFixtures({ root, catalog, manifest, fixturePath, version, from, generatedAt }) {
  const fixture = JSON.parse(readFileSync(fixturePath, 'utf8'))
  const plan = buildPlan(from ?? version)
  if (plan === null) {
    throw new Error(
      `测试预设的起点认不出（要 x.y.z-preview.N）：${String(from ?? version)}`,
    )
  }
  const [p0, p1, p2] = plan.previews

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
      requiresClientVersion: `${plan.base}-preview.${p1}`,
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
  /* 生成时刻由调用方（生成事务）给一次，三批夹具共用同一时间 */
  const now = generatedAt ?? new Date().toISOString()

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
      [p0]: stampPresetGeneratedAt(presetText(baseText, { __defs: defs }, []), now),
      [p1]: stampPresetGeneratedAt(presetText(baseText, values7, []), now),
      [p2]: stampPresetGeneratedAt(
        presetText(baseText, values8, preset.stage8RemoveFields ?? []),
        now,
      ),
    }
    /* 目录里这一份永远是最小号那一批：客户端停在起点，看到的就该是它 */
    const outText = texts[p0]
    const outPath = join(presetDir, preset.fileName)
    writeFileSync(outPath, outText)

    for (const n of [p0, p1, p2]) {
      const dir = join(presetDir, 'history', `v${n}`)
      mkdirSync(dir, { recursive: true })
      writeFileSync(join(dir, preset.fileName), texts[n])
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
    catalog.generatedAtByFile = catalog.generatedAtByFile ?? {}
    catalog.generatedAtByFile[preset.fileName] = now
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
    const compat = { schemaVersion: 2, requiredCapabilities: [], clientVersionHint: plan.base }
    const required = names7.length > 0 ? ['compatProbeA', 'compatProbeB', 'compatProbeC', 'compatProbeD'] : []
    const required8 = names8.length > 0 ? ['compatProbeA', 'compatProbeD'] : []
    /*
     * 这一版发布**自带的版本范围**：三个批次的 `targetClientVersions` 各自收窄，
     * 范围与名单同源；`requiredStructureSignature` 让 `declaredFrom = release`。
     */
    const rangeOf = (targets) => {
      const nums = targets.map((t) => Number(/preview\.(\d+)$/.exec(t)[1]))
      return {
        min: targets[0],
        maxExclusive: `${plan.base}-preview.${Math.max(...nums) + 1}`,
      }
    }
    const makeRelease = (n, names, text, sourcePath, contentKind, fieldsRequired, targets) => ({
      assetKind: 'mkp',
      assetKey: `A1_MINI/${preset.versionId}`,
      tag: `test-preset-v${plan.base}.${n}`,
      commitSha: `compat-fixture-v${n}`,
      version: `${plan.base}.${n}`,
      baseClientVersion: plan.base,
      compatibility: clone(compat),
      fieldManifest: manifestFor(names),
      sourcePath,
      sha256: sha256(text),
      size: Buffer.byteLength(text, 'utf8'),
      targetClientVersions: targets,
      clientVersionRange: rangeOf(targets),
      requiredStructureSignature: catalog.structureSignature,
      contentKind,
      requiredFields: fieldsRequired,
      status: 'active',
      publishedAt: now,
    })

    /* 三批恒生成：客户端各自的 targetClientVersions 精确匹配自己的预览号 */
    catalog.assetReleases.push(makeRelease(
      p0,
      [],
      texts[p0],
      `delivery/mkp/presets/history/v${p0}/${preset.fileName}`,
      'unchanged',
      [],
      [`${plan.base}-preview.${p0}`],
    ))
    catalog.assetReleases.push(makeRelease(
      p1,
      names7,
      texts[p1],
      `delivery/mkp/presets/history/v${p1}/${preset.fileName}`,
      preset.contentKind7 ?? (names7.length > 0 ? 'capabilityAdd' : 'unchanged'),
      required,
      [`${plan.base}-preview.${p0}`, `${plan.base}-preview.${p1}`],
    ))
    catalog.assetReleases.push(makeRelease(
      p2,
      names8,
      texts[p2],
      null,
      preset.contentKind8 ?? 'valueChange',
      required8,
      [`${plan.base}-preview.${p1}`, `${plan.base}-preview.${p2}`],
    ))
  }

  return { changed: true, base: plan.base, previews: plan.previews }
}

/* ---------- development-only 历史样本（0.0.20.5/.3/.2） ---------- */

function stripOldCompatSection(text) {
  const out = []
  let inCompat = false
  for (const line of text.split(/\r?\n/)) {
    if (line.trim() === '[compat_probe]') {
      inCompat = true
      continue
    }
    if (inCompat && line.trim().startsWith('[')) inCompat = false
    if (!inCompat) out.push(line)
  }
  return out.join('\n')
}

function removeSectionBlock(lines, section) {
  const header = `[${section}]`
  const out = []
  let skipping = false
  for (const line of lines) {
    const trimmed = line.trim()
    if (trimmed === header) {
      skipping = true
      continue
    }
    if (skipping && trimmed.startsWith('[')) skipping = false
    if (!skipping) out.push(line)
  }
  return out
}

function insertBeforeNextSection(lines, section, additions) {
  if (additions.length === 0) return lines
  const header = `[${section}]`
  const at = lines.findIndex((l) => l.trim() === header)
  if (at < 0) throw new Error(`基准预设缺 ${header} 段，历史样本无处落`)
  let insertAt = lines.length
  for (let i = at + 1; i < lines.length; i++) {
    if (lines[i].trim().startsWith('[')) {
      insertAt = i
      break
    }
  }
  while (insertAt > at + 1 && lines[insertAt - 1].trim() === '') insertAt--
  const next = lines.slice()
  next.splice(insertAt, 0, ...additions)
  return next
}

function applyMutation(text, mutation = {}) {
  let lines = text.split(/\r?\n/)
  for (const section of mutation.removeSections ?? []) {
    lines = removeSectionBlock(lines, section)
  }
  for (const key of mutation.removeKeys ?? []) {
    const re = new RegExp(`^\\s*${key.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*=`)
    lines = lines.filter((line) => !re.test(line))
  }
  for (const [key, raw] of Object.entries(mutation.setValues ?? {})) {
    const re = new RegExp(`^([ \\t]*${key.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*=\\s*)([^#\\n]*)(.*)$`)
    let hit = false
    lines = lines.map((line) => {
      const m = re.exec(line)
      if (!m) return line
      hit = true
      const tail = m[3]?.trim() ? ` ${m[3].trim()}` : ''
      return `${m[1]}${raw}${tail}`
    })
    if (!hit) throw new Error(`历史样本找不到可修改的键：${key}`)
  }
  for (const [key, rawLine] of Object.entries(mutation.rawLine ?? {})) {
    const re = new RegExp(`^\\s*${key.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*=`)
    lines = lines.map((line) => (re.test(line) ? rawLine : line))
  }
  for (const [fromLine, toLine] of Object.entries(mutation.replaceLine ?? {})) {
    lines = lines.map((line) => (line.trim() === fromLine ? toLine : line))
  }
  if (mutation.removeMachineHeader === true) {
    lines = lines.filter((line) => !/^#\s*machine\s*:/.test(line.trim()))
  }
  if (mutation.schemaVersion !== undefined) {
    const at = lines.findIndex((line) => /^#\s*schema_version\s*:/.test(line.trim()))
    const nextLine = `# schema_version: ${mutation.schemaVersion}`
    if (at >= 0) lines[at] = nextLine
    else {
      const machineAt = lines.findIndex((line) => /^#\s*machine\s*:/.test(line.trim()))
      lines.splice(machineAt >= 0 ? machineAt + 1 : 0, 0, nextLine)
    }
  }
  for (const [section, additions] of Object.entries(mutation.insertInSection ?? {})) {
    lines = insertBeforeNextSection(lines, section, additions)
  }
  if (Array.isArray(mutation.append) && mutation.append.length > 0) {
    while (lines.length > 0 && lines[lines.length - 1].trim() === '') lines.pop()
    lines.push('', ...mutation.append)
  }
  return lines.join('\n')
}

/**
 * development-only 历史测试样本：生成当前兼容版 + 0.0.20.5/.3/.2 历史批次变体。
 * 只写 preset-data/development，不触碰正式交付/发布序号。
 */
export function applyHistorySamples({
  root,
  catalog,
  manifest,
  fixturePath,
  generatedAt,
  base,
}) {
  const fixture = JSON.parse(readFileSync(fixturePath, 'utf8'))
  const now = generatedAt ?? new Date().toISOString()
  const presetDir = join(root, 'preset-data/development/delivery/mkp/presets')
  const baseText = stripOldCompatSection(readFileSync(join(presetDir, 'A1_MINI-standard.toml'), 'utf8'))
  const sampleNames = new Set(fixture.samples.map((s) => s.fileName))
  const assetPrefixes = fixture.samples.map((s) => `A1_MINI/${s.versionId}`)

  catalog.assetReleases = (catalog.assetReleases ?? []).filter(
    (r) => !assetPrefixes.some((key) => r.assetKey === key || String(r.assetKey).startsWith(`${key}/`)),
  )
  catalog.files = (catalog.files ?? []).filter((f) => !sampleNames.has(f.fileName))
  manifest.assets = (manifest.assets ?? []).filter((a) => !sampleNames.has(a.fileName))
  catalog.generatedAtByFile = catalog.generatedAtByFile ?? {}

  for (const sample of fixture.samples) {
    const currentText = stampPresetGeneratedAt(
      applyMutation(baseText, sample.current ?? {}),
      now,
    )
    const outPath = join(presetDir, sample.fileName)
    writeFileSync(outPath, currentText)
    const rel = `delivery/mkp/presets/${sample.fileName}`
    const file = {
      kind: 'mkp_preset',
      fileName: sample.fileName,
      path: rel,
      machineId: 'A1_MINI',
      versionId: sample.versionId,
      sha256: sha256(currentText),
      size: Buffer.byteLength(currentText, 'utf8'),
    }
    catalog.files.push(file)
    catalog.generatedAtByFile[sample.fileName] = now
    manifest.assets.push({
      id: sample.fileName,
      resourceType: 'mkp_preset',
      machineId: 'A1_MINI',
      fileName: sample.fileName,
      relativePath: rel,
      sha256: file.sha256,
      size: file.size,
    })
    for (const version of fixture.versions) {
      const mutation = sample.variants?.[version] ?? {}
      const variantText = stampPresetGeneratedAt(applyMutation(baseText, mutation), now)
      const historyDir = join(presetDir, 'history', `legacy-v${version}`)
      mkdirSync(historyDir, { recursive: true })
      writeFileSync(join(historyDir, sample.fileName), variantText)
      const sourcePath = `delivery/mkp/presets/history/legacy-v${version}/${sample.fileName}`
      const last = version.split('.').pop()
      const target = `${base}-preview.${last}`
      const nextTarget = `${base}-preview.${Number(last) + 1}`
      catalog.assetReleases.push({
        assetKind: 'mkp',
        assetKey: `A1_MINI/${sample.versionId}`,
        tag: `test-preset-v${version}`,
        commitSha: `legacy-sample-${version}`,
        version,
        baseClientVersion: base,
        compatibility: { schemaVersion: 2, requiredCapabilities: [], clientVersionHint: base },
        sourcePath,
        sha256: sha256(variantText),
        size: Buffer.byteLength(variantText, 'utf8'),
        targetClientVersions: [target],
        clientVersionRange: { min: target, maxExclusive: nextTarget },
        requiredStructureSignature: catalog.structureSignature,
        contentKind: 'valueChange',
        requiredFields: [],
        status: 'active',
        publishedAt: now,
      })
    }
  }
}
