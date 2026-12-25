/**
 * 永久行为验收表（`node --test scripts/check/check-policy.test.mjs`）。
 *
 * 这里保护的不是某次修改的产物，而是「什么变化应该触发什么检查」这条长期规则：
 * - 只改 TOML / 交付产物：生成、SHA、数据检查；不跑 Rust 全量测试、不进入正式发布；
 * - 改 Rust：fmt + clippy（按受影响 package 限定），不跑 cargo test；
 * - 改前端：前端相关检查，不跑无关 Rust；
 * - 正式发布：只有显式模式才进入正式事务；
 * - 推送范围只算本次推送，不算分支累计历史；
 * - 静态扫描器对反向样本必须判红，防止 Hook / 脚本越权逻辑被加回来。
 */
import {
  assertAllowed,
  ciPlanFromChanges,
  classifyChanges,
  parsePushRefs,
  planChecks,
  planNotes,
  pushRangeFiles,
} from '../lib/check-policy.mjs'
import {
  scanCiWorkflowText,
  scanFastPlans,
  scanHookText,
  scanPackageScripts,
  scanPresetSyncGraph,
  scanPresetSyncSource,
  checkRepo,
} from '../check-hook-policy.mjs'
import { judgeArtifactBoundary } from '../check-artifact-boundary.mjs'
import { judgePresetRelease } from '../check-preset-release.mjs'
import { acquireLock, runPlan, runStep } from '../lib/runner.mjs'
import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import test from 'node:test'
import assert from 'node:assert/strict'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..')
const ZERO = '0'.repeat(40)

const stepTexts = (steps) => steps.map((s) => `${s.id}: ${[s.cmd, ...(s.args || [])].join(' ')}`)
const hasText = (steps, re) => stepTexts(steps).some((t) => re.test(t))

/* ---------------- 变更分类与计划 ---------------- */

test('只改参数 / TOML：只跑数据检查与快速全局项，不跑 Rust / Web / 正式发布', () => {
  const files = ['presets/machines/a.toml']
  const c = classifyChanges(files)
  assert.deepEqual(c.presetSource, files)
  assert.equal(c.rust.length, 0)
  assert.equal(c.web.length, 0)

  const steps = planChecks({ mode: 'pre-push', changedFiles: files })
  for (const id of ['file-truth', 'data-spaces', 'catalog-compat', 'release-source', 'artifact-boundary']) {
    assert.ok(steps.some((s) => s.id === id), `缺少 ${id}`)
  }
  assert.equal(hasText(steps, /\bcargo\s+test\b/), false)
  assert.equal(hasText(steps, /cargo\s+(fmt|clippy)/), false)
  assert.equal(hasText(steps, /web-tsc|eslint|stylelint/), false)
  assert.equal(hasText(steps, /\bpresets\s+publish\b/), false)
  assert.ok(steps.every((s) => s.kind === 'fast'))
  const notes = planNotes({ mode: 'pre-push', changedFiles: files }).join('\n')
  assert.match(notes, /未运行 Rust 检查与测试/)
  assert.match(notes, /正式发布事务未触发/)
})

test('改 TOML 和 Catalog：生成未发布快照走 preset:sync，不碰发布账本与正式发布', () => {
  const files = ['presets/bundles.toml', 'preset-data/production/delivery/catalog.json']
  const c = classifyChanges(files)
  assert.deepEqual(c.presetSource, ['presets/bundles.toml'])
  assert.deepEqual(c.presetDelivery, ['preset-data/production/delivery/catalog.json'])

  const steps = planChecks({ mode: 'preset-sync', changedFiles: files })
  const text = stepTexts(steps).join('\n')
  assert.match(text, /presets.*generate/)
  assert.match(text, /presets.*verify/)
  for (const id of ['file-truth', 'data-spaces', 'catalog-compat', 'release-source']) {
    assert.ok(steps.some((s) => s.id === id), `缺少 ${id}`)
  }
  assert.equal(/\bcargo\s+test\b/.test(text), false)
  assert.equal(/check:(rust|web|full|all)\b/.test(text), false)
  assert.equal(/\bpresets\s+publish\b/.test(text), false)
  assert.ok(steps.every((s) => s.kind === 'fast'))

  // 普通同步的预检查也明确不进入正式发布
  const notes = planNotes({ mode: 'preset-sync', changedFiles: files }).join('\n')
  assert.match(notes, /未进入正式发布事务/)
  assert.match(notes, /未运行 cargo test/)
})

test('改 Rust 代码：只触发 fmt + 按 package 限定的 clippy + 寻址，不启动 cargo test', () => {
  const files = ['src-tauri/src/runtime/catalog.rs']
  const steps = planChecks({ mode: 'pre-push', changedFiles: files })
  assert.ok(steps.some((s) => s.id === 'rust-fmt'))
  const clippy = steps.filter((s) => s.id.startsWith('rust-clippy'))
  assert.ok(clippy.some((s) => (s.args || []).includes('mkp-support-ease') && !(s.args || []).includes('--features')))
  assert.ok(clippy.some((s) => (s.args || []).includes('--features') && (s.args || []).includes('workbench')))
  assert.ok(clippy.every((s) => !(s.args || []).includes('mkpse-preset') && !(s.args || []).includes('mkpse-postprocess')))
  assert.equal(hasText(steps, /\bcargo\s+test\b/), false)
  assert.equal(hasText(steps, /web-tsc|eslint|stylelint/), false)
  assert.equal(hasText(steps, /presets\s+publish/), false)

  const crateSteps = planChecks({ mode: 'pre-push', changedFiles: ['crates/preset/src/generate.rs'] })
  assert.ok(crateSteps.some((s) => s.id === 'rust-clippy-mkpse-preset'))
  assert.equal(crateSteps.some((s) => s.id === 'rust-clippy-mkp-support-ease'), false)
  assert.equal(hasText(crateSteps, /\bcargo\s+test\b/), false)
})

test('改前端代码：只触发前端相关检查，不跑无关 Rust 检查', () => {
  const files = ['src/app/App.tsx']
  const steps = planChecks({ mode: 'pre-push', changedFiles: files })
  assert.ok(steps.some((s) => s.id === 'web-tsc'))
  assert.ok(steps.some((s) => s.id === 'web-eslint'))
  assert.equal(hasText(steps, /\bcargo\b/), false)
  assert.equal(hasText(steps, /\bcargo\s+test\b/), false)
  assert.equal(hasText(steps, /file-truth|data-spaces/), false)
})

test('删除的前端文件不喂给 eslint / stylelint', () => {
  const steps = planChecks({
    mode: 'pre-push',
    changedFiles: ['src/app/App.tsx', 'src/app/guide/postprocTutorial.ts', 'src/styles/old.css'],
    deletedFiles: ['src/app/guide/postprocTutorial.ts', 'src/styles/old.css'],
  })
  const eslint = steps.find((s) => s.id === 'web-eslint')
  const stylelint = steps.find((s) => s.id === 'web-stylelint')
  assert.ok(eslint)
  assert.deepEqual(eslint.args, ['node_modules/eslint/bin/eslint.js', 'src/app/App.tsx'])
  assert.equal(stylelint, undefined)
})

test('工具类变更（scripts / package.json / .github）不按前端源码触发 tsc，但跑策略自测', () => {
  const steps = planChecks({ mode: 'pre-push', changedFiles: ['package.json', '.github/workflows/ci.yml', 'scripts/check/run.mjs'] })
  assert.ok(steps.some((s) => s.id === 'policy-tests'))
  assert.ok(steps.some((s) => s.id === 'hook-policy'))
  assert.equal(hasText(steps, /web-tsc|eslint|stylelint/), false)
  assert.equal(hasText(steps, /\bcargo\b/), false)
  const c = classifyChanges(['package.json', 'package-lock.json'])
  assert.equal(c.web.length, 0)
  assert.equal(c.tooling.length, 2)
})

test('只改文档：不触发数据 / Rust / 前端检查', () => {
  const steps = planChecks({ mode: 'pre-push', changedFiles: ['docs/README.md'] })
  assert.deepEqual(
    steps.map((s) => s.id),
    ['version-check', 'copy-check', 'hook-policy'],
  )
})

test('pre-commit 只做数据只读检查；没有数据变更时计划为空', () => {
  const dataSteps = planChecks({ mode: 'pre-commit', changedFiles: ['preset-data/production/delivery/catalog.json'] })
  assert.deepEqual(
    dataSteps.map((s) => s.id),
    ['file-truth', 'data-spaces', 'preset-release', 'artifact-boundary'],
  )
  const gate = dataSteps.find((s) => s.id === 'preset-release')
  assert.deepEqual(gate.args, ['scripts/check-preset-release.mjs', '--from-index', '--base', 'HEAD'])
  assert.ok(dataSteps.every((s) => s.kind === 'fast'))
  assert.deepEqual(planChecks({ mode: 'pre-commit', changedFiles: ['src/app/App.tsx'] }), [])

  /* pre-push 的发布索引闸按本次推送范围取基线与被推提交 */
  const pushSteps = planChecks({
    mode: 'pre-push',
    changedFiles: ['preset-data/production/publish-tag.json'],
    releaseBase: 'base-sha',
    releaseRev: 'head-sha',
  })
  const pushGate = pushSteps.find((s) => s.id === 'preset-release')
  assert.deepEqual(pushGate.args, [
    'scripts/check-preset-release.mjs',
    '--rev',
    'head-sha',
    '--base',
    'base-sha',
  ])
  assert.ok(pushSteps.every((s) => s.kind === 'fast'))
})

test('正式发布模式才包含发布事务；显式全量模式才包含 cargo test', () => {
  const sync = planChecks({ mode: 'preset-sync' })
  assert.equal(hasText(sync, /\bpresets\s+publish\b/), false)
  assert.equal(sync.some((s) => s.kind === 'publish'), false)

  const publish = planChecks({ mode: 'preset-publish' })
  assert.ok(publish.some((s) => s.id === 'preset-publish-tx' && s.kind === 'publish'))
  assert.ok(publish.some((s) => /\bpublish\b/.test(stepTexts([s])[0])))
  assert.ok(publish.every((s) => s.kind === 'publish'))

  const full = planChecks({ mode: 'full' })
  assert.ok(hasText(full, /\bcargo\s+test\b/))
  assert.ok(full.some((s) => s.id === 'job-web-lint'))

  assert.throws(() => assertAllowed('pre-push', [{ id: 'x', kind: 'full', cmd: 'cargo', args: ['test'] }]))
  assert.throws(() => assertAllowed('preset-sync', [{ id: 'x', kind: 'fast', cmd: 'npm', args: ['run', 'check:rust'] }]))
  assert.throws(() => assertAllowed('pre-commit', [{ id: 'x', kind: 'publish', cmd: 'node', args: ['x'] }]))
})

test('CI 计划：按变更类型裁剪，main 合并走完整集成检查', () => {
  const toml = ciPlanFromChanges('ci-pr', ['presets/machines/a.toml'])
  assert.equal(toml.preset_data, true)
  assert.equal(toml.preset_ledger, false)
  assert.equal(toml.web_full, false)
  assert.equal(toml.rust, false)

  const data = ciPlanFromChanges('ci-pr', ['presets/bundles.toml', 'preset-data/production/delivery/catalog.json'])
  assert.equal(data.preset_data, true)
  assert.equal(data.preset_ledger, false)
  assert.equal(data.web_full, false)
  assert.equal(data.rust, false)

  const ledger = ciPlanFromChanges('ci-pr', ['preset-data/production/publish-tag.json'])
  assert.equal(ledger.preset_data, true)
  assert.equal(ledger.preset_ledger, true)

  const rust = ciPlanFromChanges('ci-pr', ['src-tauri/src/lib.rs'])
  assert.equal(rust.rust, true)
  assert.equal(rust.web_full, false)
  assert.equal(rust.preset_data, false)

  const web = ciPlanFromChanges('ci-pr', ['src/app/App.tsx'])
  assert.equal(web.web_full, true)
  assert.equal(web.rust, false)

  const docs = ciPlanFromChanges('ci-pr', ['docs/README.md'])
  assert.equal(docs.web_full, false)
  assert.equal(docs.rust, false)
  assert.equal(docs.preset_data, false)
  assert.equal(docs.docs_only, true)

  const main = ciPlanFromChanges('ci-main', ['docs/README.md'])
  assert.equal(main.web_full, true)
  assert.equal(main.rust, true)
  assert.equal(main.preset_data, false)

  const missing = ciPlanFromChanges('ci-pr', [], { baseMissing: true })
  assert.equal(missing.web_full, true)
  assert.equal(missing.rust, true)
  assert.equal(missing.preset_data, true)
  assert.equal(missing.preset_ledger, false)
})

/* ---------------- 本次推送范围（真实临时 git 仓库） ---------------- */

function makeRepo() {
  const dir = mkdtempSync(join(tmpdir(), 'mkp-push-range-'))
  const git = (...args) => execFileSync('git', args, { cwd: dir, encoding: 'utf8' }).trim()
  git('init', '-q')
  git('symbolic-ref', 'HEAD', 'refs/heads/main')
  git('config', 'user.email', 'test@example.com')
  git('config', 'user.name', 'test')
  const write = (rel, text) => {
    const p = join(dir, rel)
    mkdirSync(dirname(p), { recursive: true })
    writeFileSync(p, text)
  }
  const commit = (files, msg) => {
    for (const [rel, text] of Object.entries(files)) write(rel, text)
    git('add', '-A')
    git('commit', '--no-verify', '-q', '-m', msg)
    return git('rev-parse', 'HEAD')
  }
  return { dir, git, commit, cleanup: () => rmSync(dir, { recursive: true, force: true }) }
}

test('推送范围只算本次新推的提交，不算分支累计历史', () => {
  const r = makeRepo()
  try {
    const base = r.commit({ 'presets/machines/a.toml': 'a = 1\n', 'docs/base.md': '# base\n' }, 'base')
    r.git('update-ref', 'refs/remotes/origin/main', base)
    r.git('checkout', '-q', '-b', 'feat/x')
    const b = r.commit({ 'presets/machines/b.toml': 'b = 1\n' }, 'b')
    const c = r.commit({ 'docs/c.md': '# c\n' }, 'c')

    // 远端已经有 b；这次只推 c —— 范围必须只有 docs/c.md，而不是分支累计的 b + c
    const res = pushRangeFiles(
      [{ localRef: 'refs/heads/feat/x', localSha: c, remoteRef: 'refs/heads/feat/x', remoteSha: b }],
      { repo: r.dir },
    )
    assert.deepEqual(res.files, ['docs/c.md'])
    assert.equal(res.context, 'existing-branch')

    // `git push origin HEAD:refs/heads/feat/x` 时 pre-push 的 local_ref 是 HEAD（实测），
    // 分支判断必须看 remote_ref，否则变更范围会被误判为空、所有检查被跳过。
    const viaHead = pushRangeFiles(
      [{ localRef: 'HEAD', localSha: c, remoteRef: 'refs/heads/feat/x', remoteSha: b }],
      { repo: r.dir },
    )
    assert.deepEqual(viaHead.files, ['docs/c.md'])
    assert.equal(viaHead.context, 'existing-branch')
  } finally {
    r.cleanup()
  }
})

test('新分支首推按 origin/main 的 merge-base 算；多 ref 取并集；删除引用为空', () => {
  const r = makeRepo()
  try {
    const base = r.commit({ 'presets/machines/a.toml': 'a = 1\n' }, 'base')
    r.git('update-ref', 'refs/remotes/origin/main', base)

    r.git('checkout', '-q', '-b', 'feat/x')
    const b = r.commit({ 'presets/machines/b.toml': 'b = 1\n' }, 'b')
    const c = r.commit({ 'docs/c.md': '# c\n' }, 'c')

    r.git('checkout', '-q', 'main')
    r.git('checkout', '-q', '-b', 'feat/y')
    const d = r.commit({ 'src-tauri/src/lib.rs': '// d\n' }, 'd')

    const multi = pushRangeFiles(
      [
        { localRef: 'refs/heads/feat/x', localSha: c, remoteRef: 'refs/heads/feat/x', remoteSha: b },
        { localRef: 'refs/heads/feat/y', localSha: d, remoteRef: 'refs/heads/feat/y', remoteSha: ZERO },
      ],
      { repo: r.dir },
    )
    assert.deepEqual(multi.files, ['docs/c.md', 'src-tauri/src/lib.rs'])
    assert.equal(multi.context, 'mixed')
    assert.ok(multi.contexts.includes('existing-branch'))
    assert.ok(multi.contexts.includes('new-branch'))

    const newNode = pushRangeFiles(
      [{ localRef: 'refs/heads/feat/y', localSha: d, remoteRef: 'refs/heads/feat/y', remoteSha: ZERO }],
      { repo: r.dir },
    )
    assert.deepEqual(newNode.files, ['src-tauri/src/lib.rs'])
    assert.equal(newNode.context, 'new-branch')

    const deleted = pushRangeFiles(
      [{ localRef: ZERO, localSha: ZERO, remoteRef: 'refs/heads/feat/x', remoteSha: b }],
      { repo: r.dir },
    )
    assert.deepEqual(deleted.files, [])

    const tag = pushRangeFiles(
      [{ localRef: 'refs/tags/v1', localSha: c, remoteRef: 'refs/tags/v1', remoteSha: ZERO }],
      { repo: r.dir },
    )
    assert.deepEqual(tag.files, [])
  } finally {
    r.cleanup()
  }
})

test('parsePushRefs 对格式不对的输入直接报错，不静默跳过', () => {
  assert.throws(() => parsePushRefs('refs/heads/x abc\n'), /输入格式不对/)
  const refs = parsePushRefs('refs/heads/x a refs/heads/x b\n\nrefs/heads/y c refs/heads/y d\n')
  assert.equal(refs.length, 2)
})

/* ---------------- 产物边界 / 发布闸口径 ---------------- */

test('产物边界：交付+源同批放行；仅交付或仅内核产物仍拦；生成器改动可解释内核产物', () => {
  const okSync = judgeArtifactBoundary([
    'presets/bundles.toml',
    'preset-data/production/delivery/catalog.json',
  ])
  assert.deepEqual(okSync.problems, [])

  const onlyDelivery = judgeArtifactBoundary(['preset-data/production/delivery/catalog.json'])
  assert.deepEqual(onlyDelivery.problems.map((p) => p.id), ['R1'])

  /* 软件发版写清单 + 分离签名与「预设交付产物」是两条链：清单与 .sig 不该触发 R1 */
  const releaseManifests = judgeArtifactBoundary([
    'preset-data/production/delivery/release-preview.json',
    'preset-data/production/delivery/release-preview.json.sig',
  ])
  assert.deepEqual(releaseManifests.problems, [])

  const formal = judgeArtifactBoundary([
    'preset-data/production/delivery/catalog.json',
    'preset-data/production/publish-tag.json',
  ])
  assert.deepEqual(formal.problems, [])

  const onlyKernel = judgeArtifactBoundary(['crates/preset/assets/presets/a.toml'])
  assert.deepEqual(onlyKernel.problems.map((p) => p.id), ['R2'])

  const generator = judgeArtifactBoundary([
    'crates/preset/src/generate.rs',
    'crates/preset/assets/presets/a.toml',
  ])
  assert.deepEqual(generator.problems, [])

  const forbidden = judgeArtifactBoundary(['dist/app.js'])
  assert.ok(forbidden.problems.some((p) => p.id === 'R3'))
})

test('预设发布闸：普通同步允许目录领先账本；正式发布（strict）要求账本与目录同代', () => {
  const book = JSON.stringify({
    tagSchema: 2,
    catalogId: 'support-ease',
    latestTag: 'preset-v1',
    entries: [{ tag: 'preset-v1', contentDigest: 'aaa', publishedAt: '2026-12-18T00:00:00Z' }],
    catalogHash: 'aaa',
  })
  const catalog = JSON.stringify({
    catalogSchema: 1,
    assetReleases: [{ tag: 'preset-v1', sha256: 'x', assetKey: 'k' }],
  })
  const snapReleases = [{ tag: 'preset-v1', sha256: 'x', assetKey: 'k' }]
  const baseOpts = { publishedSnapshotReleases: snapReleases, historyUnionReleases: snapReleases, baseMissing: true }

  const snapshot = judgePresetRelease(book, catalog, { ...baseOpts, catalogDigest: 'bbb', strict: false })
  assert.ok(snapshot.every(([, ok]) => ok), JSON.stringify(snapshot.filter(([, ok]) => !ok)))
  assert.ok(snapshot.some(([name]) => name === '目录为未发布生成快照'))

  const strict = judgePresetRelease(book, catalog, { ...baseOpts, catalogDigest: 'bbb', strict: true })
  assert.ok(strict.some(([name, ok]) => name === '账本摘要与目录一致' && !ok))

  const same = judgePresetRelease(book, catalog, { ...baseOpts, catalogDigest: 'aaa', strict: true })
  assert.ok(same.every(([, ok]) => ok), JSON.stringify(same.filter(([, ok]) => !ok)))

  const brokenBook = JSON.stringify({
    tagSchema: 2,
    entries: [{ tag: 'preset-v1', contentDigest: 'zzz' }],
    catalogHash: 'aaa',
  })
  const broken = judgePresetRelease(brokenBook, catalog, { ...baseOpts, catalogDigest: 'aaa', strict: false })
  assert.ok(broken.some(([name, ok]) => name === '账本摘要与最新条目一致' && !ok))

  /* 一个批次 tag 下多份资产是正常形状；同一 (tag, assetKey) 重复才算坏档 */
  const multiAsset = JSON.stringify({
    catalogSchema: 1,
    assetReleases: [
      { tag: 'preset-v1', sha256: 'x', assetKey: 'A1/STANDARD' },
      { tag: 'preset-v1', sha256: 'y', assetKey: 'P1S/LITE' },
    ],
  })
  const multiReleases = [
    { tag: 'preset-v1', sha256: 'x', assetKey: 'A1/STANDARD' },
    { tag: 'preset-v1', sha256: 'y', assetKey: 'P1S/LITE' },
  ]
  const multi = judgePresetRelease(book, multiAsset, {
    ...baseOpts,
    publishedSnapshotReleases: multiReleases,
    historyUnionReleases: multiReleases,
    catalogDigest: 'aaa',
    strict: false,
  })
  assert.ok(multi.every(([, ok]) => ok), JSON.stringify(multi.filter(([, ok]) => !ok)))
  const dupAsset = JSON.stringify({
    catalogSchema: 1,
    assetReleases: [
      { tag: 'preset-v1', sha256: 'x', assetKey: 'A1/STANDARD' },
      { tag: 'preset-v1', sha256: 'z', assetKey: 'A1/STANDARD' },
    ],
  })
  const dup = judgePresetRelease(book, dupAsset, { ...baseOpts, catalogDigest: 'aaa', strict: false })
  assert.ok(dup.some(([name, ok]) => name === '目录资产身份唯一' && !ok))

  /* 资源类发布：账本只追加 resourceRevisions（不占 preset Tag），catalogHash 记该修订摘要也判同代 */
  const resourceBook = JSON.stringify({
    tagSchema: 2,
    catalogId: 'support-ease',
    latestTag: 'preset-v1',
    entries: [{ tag: 'preset-v1', contentDigest: 'aaa', publishedAt: '2026-12-18T00:00:00Z' }],
    resourceRevisions: [{ contentDigest: 'bbb', publishedAt: '2026-12-22T00:00:00Z' }],
    catalogHash: 'bbb',
  })
  const resource = judgePresetRelease(resourceBook, catalog, {
    ...baseOpts,
    catalogDigest: 'bbb',
    strict: true,
  })
  assert.ok(resource.every(([, ok]) => ok), JSON.stringify(resource.filter(([, ok]) => !ok)))
})

test('发布索引硬闸：账本非空时索引不得为空 / 不得收缩 / 改动须经发布或合法恢复', () => {
  const mkBook = (entries, hash, extra = {}) =>
    JSON.stringify({
      tagSchema: 2,
      catalogId: 'support-ease',
      latestTag: entries.length ? entries[entries.length - 1].tag : undefined,
      entries,
      catalogHash: hash,
      ...extra,
    })
  const e13 = { tag: 'preset-v0.0.20.13', contentDigest: 'd13', publishedAt: '2026-12-23T00:00:00Z' }
  const e12 = { tag: 'preset-v0.0.20.12', contentDigest: 'd12', publishedAt: '2026-12-22T00:00:00Z' }
  const r12 = { tag: 'preset-v0.0.20.12', sha256: 's12', assetKey: 'A1/STANDARD' }
  const r13 = { tag: 'preset-v0.0.20.13', sha256: 's13', assetKey: 'A1/STANDARD' }
  const book = mkBook([e12, e13], 'd13')
  const empty = JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [] })

  /* 账本有历史 + 空索引（本次事故）→ 立刻红 */
  const wiped = judgePresetRelease(book, empty, {
    catalogDigest: 'dx',
    publishedSnapshotReleases: [r12, r13],
    historyUnionReleases: [r12, r13],
    baseMissing: true,
  })
  assert.ok(wiped.some(([name, ok]) => name === '索引非空' && !ok))
  assert.ok(wiped.some(([name, ok]) => name === 'latestTag 有索引条目' && !ok))
  assert.ok(wiped.some(([name, ok]) => name === '索引覆盖已发布快照' && !ok))

  /* 从未发布过的仓库：空索引合法 */
  const freshBook = JSON.stringify({ tagSchema: 2, catalogId: 'support-ease', entries: [] })
  const fresh = judgePresetRelease(freshBook, empty, { catalogDigest: 'dx', baseMissing: true })
  assert.ok(fresh.every(([, ok]) => ok), JSON.stringify(fresh.filter(([, ok]) => !ok)))

  /* 手改：比已发布快照少一条，账本未变，基线为空 → 收窄 + 不等于快照 */
  const partial = JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [r13] })
  const manual = judgePresetRelease(book, partial, {
    catalogDigest: 'dx',
    publishedSnapshotReleases: [r12, r13],
    historyUnionReleases: [r12, r13],
    baseCatalogText: JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [r12, r13] }),
    baseBookText: book,
  })
  assert.ok(manual.some(([name, ok]) => name === '索引覆盖已发布快照' && !ok))
  assert.ok(manual.some(([name, ok]) => name === '索引相对基线不收缩' && !ok))
  assert.ok(manual.some(([name, ok]) => name === '索引改动须经发布或合法恢复' && !ok))

  /* 合法恢复：基线空、账本未变、当前 = 已发布快照 → 绿 */
  const recovered = judgePresetRelease(
    book,
    JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [r12, r13] }),
    {
      catalogDigest: 'dx',
      publishedSnapshotReleases: [r12, r13],
      historyUnionReleases: [r12, r13],
      baseCatalogText: JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [] }),
      baseBookText: book,
    },
  )
  assert.ok(recovered.every(([, ok]) => ok), JSON.stringify(recovered.filter(([, ok]) => !ok)))

  /* 正式发布：索引增加一条、账本同笔追加条目 → 写权限放行 */
  const newRelease = { tag: 'preset-v0.0.20.14', sha256: 's14', assetKey: 'A1/STANDARD' }
  const e14 = { tag: 'preset-v0.0.20.14', contentDigest: 'd14', publishedAt: '2026-12-25T00:00:00Z' }
  const published = judgePresetRelease(
    mkBook([e12, e13, e14], 'd14'),
    JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [r12, r13, newRelease] }),
    {
      catalogDigest: 'd14',
      strict: true,
      publishedSnapshotReleases: [r12, r13],
      historyUnionReleases: [r12, r13],
      baseCatalogText: JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [r12, r13] }),
      baseBookText: book,
    },
  )
  assert.ok(published.every(([, ok]) => ok), JSON.stringify(published.filter(([, ok]) => !ok)))

  /* 历史里同身份 SHA 冲突 / 当前改了历史 SHA → 红 */
  const conflict = judgePresetRelease(
    book,
    JSON.stringify({ catalogSchema: 1, assetReleases: [r12, { ...r13, sha256: 'OTHER' }] }),
    {
      catalogDigest: 'dx',
      publishedSnapshotReleases: [r12, r13],
      historyUnionReleases: [r12, r13],
      baseMissing: true,
    },
  )
  assert.ok(conflict.some(([name, ok]) => name === '索引与历史无 SHA 冲突' && !ok))

  /* 基线账本条目减少 / publishSerial 回退 → 红 */
  const rollback = judgePresetRelease(
    mkBook([e13], 'd13'),
    JSON.stringify({ catalogSchema: 1, publishSerial: 1, assetReleases: [r12, r13] }),
    {
      catalogDigest: 'dx',
      publishedSnapshotReleases: [r12, r13],
      historyUnionReleases: [r12, r13],
      baseCatalogText: JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [r12, r13] }),
      baseBookText: book,
    },
  )
  assert.ok(rollback.some(([name, ok]) => name === '账本相对基线不自减' && !ok))

  /* 浅克隆 / 定位不到已发布快照 → 红（不可静默通过） */
  const unlocatable = judgePresetRelease(book, empty, {
    catalogDigest: 'dx',
    publishedSnapshotReleases: null,
    baseMissing: true,
  })
  assert.ok(unlocatable.some(([name, ok]) => name === '索引覆盖已发布快照' && !ok))
})

/* ---------------- 静态越权扫描与防回归 ---------------- */

test('Hook 静态扫描对反向样本判红（全量测试 / 累计历史 / 绕过 hook-gate）', () => {
  assert.ok(scanHookText('#!/bin/sh\nnpm run check:rust\n', 'fake-hook').length > 0)
  assert.ok(scanHookText('#!/bin/sh\ncargo test --workspace\n', 'fake-hook').length > 0)
  assert.ok(scanHookText("#!/bin/sh\nnode -e \"require('child_process').spawnSync('cargo', ['test'])\"\n", 'fake-hook').length > 0)
  assert.ok(scanHookText('#!/bin/sh\ngit diff --name-only "origin/main...HEAD"\n', 'fake-hook').length > 0)
  assert.ok(scanHookText('#!/bin/sh\nnode scripts/check-file-truth.mjs\n', 'fake-hook').length > 0)
  assert.ok(scanHookText('#!/bin/sh\npresets publish --confirm\n', 'fake-hook').length > 0)
  // 注释里的说明不算违规
  assert.deepEqual(scanHookText('#!/bin/sh\n# 这里以前写 cargo test，现在禁止\nnode scripts/check/hook-gate.mjs pre-push\n', 'fake-hook'), [])
})

test('preset:sync 扫描：出现正式发布 / 全量命令立即判红', () => {
  const bad = scanPresetSyncSource([
    { rel: 'scripts/preset-sync.mjs', text: "execFileSync('node', ['scripts/preset-publish.mjs'])\n" },
    { rel: 'scripts/lib/helper.mjs', text: "const x = 'cargo test'\n" },
  ])
  assert.ok(bad.some((v) => /preset-publish/.test(v)))
  assert.ok(bad.some((v) => /cargo-test/.test(v)))

  const publishCall = scanPresetSyncSource([
    { rel: 'scripts/preset-sync.mjs', text: "run(['presets', 'publish', '--confirm'])\n" },
  ])
  assert.ok(publishCall.some((v) => /presets-publish/.test(v)))
})

test('package.json 入口扫描：不得留 check:all / 其它脚本引用全量入口', () => {
  const bad = scanPackageScripts({
    scripts: {
      'preset:sync': 'node scripts/preset-publish.mjs',
      'check:all': 'node scripts/check/run.mjs all',
      'check:full': 'node scripts/check/run.mjs full',
      'check:policy': 'node scripts/check-hook-policy.mjs',
      'check:data': 'node scripts/check/run.mjs data',
      build: 'npm run check:full',
      other: 'node scripts/check/run.mjs rust',
    },
  })
  assert.ok(bad.some((v) => /check:all/.test(v)))
  assert.ok(bad.some((v) => /preset:sync 必须指向独立/.test(v)))
  assert.ok(bad.some((v) => /scripts\.build/.test(v)))
  assert.ok(bad.some((v) => /scripts\.other/.test(v)))
})

test('CI 工作流扫描：内联分类 / 无条件的全量检查立即判红', () => {
  const bad = scanCiWorkflowText(
    [
      'name: ci',
      'steps:',
      '  - run: node scripts/check/ci-plan.mjs',
      '  - run: node scripts/check/ci-plan.mjs',
      '  - run: node scripts/check/ci-plan.mjs',
      '  - run: node scripts/check/ci-plan.mjs',
      '  - name: 无条件 rust',
      '    run: npm run check:rust',
      '  - run: node scripts/check-preset-release.mjs --strict',
      '  - run: echo "code=1"',
    ].join('\n'),
  )
  assert.ok(bad.some((v) => /条件保护/.test(v)))
  assert.ok(bad.some((v) => /内联/.test(v)))
  assert.ok(scanCiWorkflowText('name: ci\nsteps:\n  - run: echo hi\n').length >= 2)
})

test('仓库当前状态通过静态越权扫描与快速策略自检', () => {
  assert.deepEqual(scanFastPlans(), [])
  assert.deepEqual(scanPresetSyncGraph(ROOT), [])
  const { violations } = checkRepo(ROOT)
  assert.deepEqual(violations, [])
})

/* ---------------- 执行器：并发锁 ---------------- */

test('运行锁：存活进程持锁时拒绝重复启动，过期锁自动清掉', () => {
  const dir = mkdtempSync(join(tmpdir(), 'mkp-run-lock-'))
  try {
    const lockPath = join(dir, 'lock.json')
    const lock = acquireLock(lockPath, { title: 'task-1' })
    assert.throws(() => acquireLock(lockPath, { title: 'task-2' }), /已有检查在运行/)
    lock.release()
    writeFileSync(lockPath, JSON.stringify({ pid: 999999, title: 'stale', startedAtMs: Date.now() - 1000 }))
    const again = acquireLock(lockPath, { title: 'task-3' })
    again.release()
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('运行锁：进程 process.exit 异常退出后由 exit 钩子释放', () => {
  const dir = mkdtempSync(join(tmpdir(), 'mkp-run-lock-exit-'))
  try {
    const lockPath = join(dir, 'lock.json')
    const runnerUrl = pathToFileURL(join(ROOT, 'scripts', 'lib', 'runner.mjs')).href
    const script = `import { withLock } from ${JSON.stringify(runnerUrl)}; await withLock(${JSON.stringify(lockPath)}, { title: 'abnormal-exit' }, async () => { process.exit(7) })`
    const r = spawnSync(process.execPath, ['--input-type=module', '-e', script], {
      cwd: ROOT,
      encoding: 'utf8',
      timeout: 5000,
    })
    assert.equal(r.status, 7, r.stderr)
    assert.equal(existsSync(lockPath), false, '异常退出后锁文件应已释放')
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('运行锁：SIGINT 终止后释放锁并以 130 退出', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'mkp-run-lock-sigint-'))
  try {
    const lockPath = join(dir, 'lock.json')
    const runnerUrl = pathToFileURL(join(ROOT, 'scripts', 'lib', 'runner.mjs')).href
    /* Windows 上 child.kill('SIGINT') 直接强杀子进程（退出码 null、signal=SIGINT），
     * 不投递可捕获的 SIGINT，runner 的 onSignal 释放链根本不会执行。
     * 改为在 Windows 上由子进程 READY 后自发 process.emit('SIGINT')，两端都真正
     * 走到 onSignal('SIGINT') → release() + process.exit(130)，断言不放宽。 */
    const win = process.platform === 'win32'
    const selfSigint = win ? 'setTimeout(() => process.emit("SIGINT"), 30); ' : ''
    const script = `import { withLock } from ${JSON.stringify(runnerUrl)}; await withLock(${JSON.stringify(lockPath)}, { title: 'sigint' }, async () => { console.log('READY'); ${selfSigint}setInterval(() => {}, 1000); await new Promise(() => {}) })`
    const child = spawn(process.execPath, ['--input-type=module', '-e', script], {
      cwd: ROOT,
      stdio: ['ignore', 'pipe', 'ignore'],
    })
    await new Promise((ready, reject) => {
      const timer = setTimeout(() => reject(new Error('子进程迟迟没拿到锁')), 5000)
      let buf = ''
      child.stdout.on('data', (chunk) => {
        buf += chunk.toString('utf8')
        if (buf.includes('READY')) {
          clearTimeout(timer)
          ready()
        }
      })
    })
    assert.equal(existsSync(lockPath), true, '子进程应先拿到锁')
    if (!win) child.kill('SIGINT')
    const code = await new Promise((done) => child.on('exit', (c) => done(c)))
    assert.equal(code, 130)
    assert.equal(existsSync(lockPath), false, 'SIGINT 退出后锁文件应已释放')
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('可观察执行器：阶段进度 / 命令 / 耗时 / 心跳 / 退出码都打印并落运行记录', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'mkp-runner-'))
  try {
    const logs = []
    const log = (s) => logs.push(s)
    const slow = await runStep(
      {
        id: 'silent',
        label: '静默步骤',
        command: 'node -e 稍等',
        cmd: process.execPath,
        args: ['-e', 'setTimeout(() => console.log("done"), 120)'],
      },
      { index: 1, total: 1, cwd: dir, heartbeatMs: 40, log },
    )
    assert.equal(slow.ok, true)
    assert.equal(slow.exitCode, 0)
    assert.match(slow.startedAt, /^\d{4}-\d{2}-\d{2}T/)
    assert.match(slow.finishedAt, /^\d{4}-\d{2}-\d{2}T/)
    assert.ok(slow.durationMs >= 100)
    assert.ok(logs.some((l) => /运行中/.test(l) && /开始 \d{2}:\d{2}:\d{2}/.test(l) && /node -e 稍等/.test(l)))
    assert.ok(logs.some((l) => /进程仍在运行/.test(l) && /当前 \d{2}:\d{2}:\d{2}/.test(l) && /已耗时/.test(l) && /最近输出/.test(l)))
    assert.ok(logs.some((l) => /完成/.test(l) && /开始 \d{2}:\d{2}:\d{2} → 结束 \d{2}:\d{2}:\d{2}/.test(l) && /退出码 0/.test(l)))

    const planLogs = []
    const result = await runPlan({
      title: '执行器自测',
      mode: 'pre-push',
      cwd: dir,
      steps: [
        { id: 'ok', label: '成功步骤', kind: 'fast', cmd: process.execPath, args: ['-e', 'process.exit(0)'] },
        { id: 'bad', label: '失败步骤', kind: 'fast', cmd: process.execPath, args: ['-e', 'process.exit(3)'] },
        { id: 'never', label: '不会执行', kind: 'fast', cmd: process.execPath, args: ['-e', 'process.exit(0)'] },
      ],
      log: (s) => planLogs.push(s),
    })
    assert.equal(result.ok, false)
    assert.equal(result.exitCode, 1)
    assert.equal(result.steps.length, 2)
    assert.equal(result.steps[1].exitCode, 3)
    assert.ok(
      planLogs.some(
        (l) =>
          /总结：通过 1 \/ 失败 1/.test(l) &&
          /开始 \d{2}:\d{2}:\d{2} → 结束 \d{2}:\d{2}:\d{2}/.test(l) &&
          /总耗时 \d+\.\ds/.test(l) &&
          /退出码 1/.test(l),
      ),
    )
    assert.ok(planLogs.some((l) => /失败即停/.test(l)))
    const record = JSON.parse(readFileSync(join(dir, '.git', 'mkp-last-run.json'), 'utf8'))
    assert.equal(record.exitCode, 1)
    assert.match(record.startedAt, /^\d{4}-\d{2}-\d{2}T/)
    assert.match(record.finishedAt, /^\d{4}-\d{2}-\d{2}T/)
    assert.ok(record.durationMs >= 0)
    assert.equal(existsSync(join(dir, '.git', 'mkp-check-run.lock')), false, '计划结束后应释放锁')
    assert.equal(record.steps.length, 2)
    for (const s of record.steps) {
      assert.match(s.startedAt, /^\d{4}-\d{2}-\d{2}T/)
      assert.match(s.finishedAt, /^\d{4}-\d{2}-\d{2}T/)
      assert.equal(typeof s.durationMs, 'number')
      assert.equal(typeof s.exitCode, 'number')
    }
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('发布索引真源 release-index.jsonl：分类归账本、CI 触发 strict、派生与写权限判据', () => {
  const c = classifyChanges(['preset-data/production/release-index.jsonl'])
  assert.deepEqual(c.presetLedger, ['preset-data/production/release-index.jsonl'])
  assert.equal(c.presetDelivery.length, 0)
  const plan = ciPlanFromChanges('ci-pr', ['preset-data/production/release-index.jsonl'])
  assert.equal(plan.preset_data, true)
  assert.equal(plan.preset_ledger, true)

  const mkBook = (entries, hash) =>
    JSON.stringify({
      tagSchema: 2,
      catalogId: 'support-ease',
      latestTag: entries.length ? entries[entries.length - 1].tag : undefined,
      entries,
      catalogHash: hash,
    })
  const e13 = { tag: 'preset-v0.0.20.13', contentDigest: 'd13', publishedAt: '2026-12-23T00:00:00Z' }
  const book = mkBook([e13], 'd13')
  const r13 = { assetKind: 'mkp', assetKey: 'A1/STANDARD', tag: 'preset-v0.0.20.13', sha256: 's13' }
  const line = (releases, extra = {}) =>
    JSON.stringify({
      schema: 1,
      kind: 'params',
      tag: 'preset-v0.0.20.13',
      publishedAt: '2026-12-23T00:00:00Z',
      commitSha: 'c13',
      releases,
      ...extra,
    })
  const catalog = JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [r13] })
  const base = {
    publishedSnapshotReleases: [r13],
    historyUnionReleases: [r13],
    baseMissing: true,
  }

  /* 派生一致 + 批次 Tag 已入账 → 全绿 */
  const ok = judgePresetRelease(book, catalog, {
    ...base,
    catalogDigest: 'd13',
    releaseIndexText: `${line([r13])}\n`,
  })
  assert.ok(ok.every(([, pass]) => pass), JSON.stringify(ok.filter(([, pass]) => !pass)))

  /* 目录与派生不一致 → 红 */
  const mismatch = judgePresetRelease(book, catalog, {
    ...base,
    catalogDigest: 'd13',
    releaseIndexText: `${line([])}\n`,
  })
  assert.ok(mismatch.some(([name, pass]) => name === '索引派生一致' && !pass))

  /* 真源缺失（账本有历史）→ 红 */
  const missing = judgePresetRelease(book, catalog, {
    ...base,
    catalogDigest: 'd13',
    releaseIndexText: null,
  })
  assert.ok(missing.some(([name, pass]) => name === '索引文件可解析' && !pass))
  assert.ok(missing.some(([name, pass]) => name === '索引派生一致' && !pass))

  /* 行内冲突（同身份异 SHA）→ 红 */
  const r13b = { ...r13, sha256: 'OTHER' }
  const conflictText = `${line([r13])}\n${line([r13b], {
    publishedAt: '2026-12-24T00:00:00Z',
    commitSha: 'c14',
  })}\n`
  const conflict = judgePresetRelease(book, catalog, {
    ...base,
    catalogDigest: 'd13',
    releaseIndexText: conflictText,
  })
  assert.ok(conflict.some(([name, pass]) => name === '索引文件无冲突' && !pass))

  /* 批次 Tag 未入账 → 红 */
  const lineU = JSON.stringify({
    schema: 1,
    kind: 'params',
    tag: 'preset-v0.0.20.99',
    publishedAt: '2026-12-26T00:00:00Z',
    commitSha: 'c99',
    releases: [],
  })
  const unbooked = judgePresetRelease(book, catalog, {
    ...base,
    catalogDigest: 'd13',
    releaseIndexText: `${line([r13])}\n${lineU}\n`,
  })
  assert.ok(unbooked.some(([name, pass]) => name === '索引批次 Tag 已入账' && !pass))

  /* 相对基线：jsonl 丢条目且账本未变、不等于快照 → 收窄 + 写权限红 */
  const r12 = { assetKind: 'mkp', assetKey: 'A1/STANDARD', tag: 'preset-v0.0.20.12', sha256: 's12' }
  const baseLine = JSON.stringify({
    schema: 1,
    kind: 'params',
    tag: 'preset-v0.0.20.12',
    publishedAt: '2026-12-22T00:00:00Z',
    commitSha: 'c12',
    releases: [r12EC(r12)],
  })
  function r12EC(x) {
    return x
  }
  const baseBook = mkBook(
    [
      { tag: 'preset-v0.0.20.12', contentDigest: 'd12', publishedAt: '2026-12-22T00:00:00Z' },
      e13,
    ],
    'd13',
  )
  const shrunk = judgePresetRelease(baseBook, catalog, {
    publishedSnapshotReleases: [r12, r13],
    historyUnionReleases: [r12, r13],
    baseCatalogText: JSON.stringify({ catalogSchema: 1, assetReleases: [r12, r13] }),
    baseBookText: baseBook,
    baseReleaseIndexText: `${baseLine}\n${line([r13])}\n`,
    catalogDigest: 'd13',
    releaseIndexText: `${line([r13])}\n`,
  })
  assert.ok(shrunk.some(([name, pass]) => name === '索引文件相对基线不收缩' && !pass))
  assert.ok(shrunk.some(([name, pass]) => name === '索引改动须经发布或合法恢复' && !pass))

  /* 合法恢复：基线为空、账本未变、目录与 jsonl 都等于已发布快照 → 绿 */
  const recovered = judgePresetRelease(book, catalog, {
    publishedSnapshotReleases: [r13],
    historyUnionReleases: [r13],
    baseCatalogText: JSON.stringify({ catalogSchema: 1, assetReleases: [] }),
    baseBookText: book,
    baseReleaseIndexText: '',
    catalogDigest: 'd13',
    releaseIndexText: `${line([r13])}\n`,
  })
  assert.ok(recovered.every(([, pass]) => pass), JSON.stringify(recovered.filter(([, pass]) => !pass)))

  /* 正式发布：账本追加条目 + jsonl 追加行 → 写权限放行 */
  const e14 = { tag: 'preset-v0.0.20.14', contentDigest: 'd14', publishedAt: '2026-12-25T00:00:00Z' }
  const r14 = { assetKind: 'mkp', assetKey: 'A1/STANDARD', tag: 'preset-v0.0.20.14', sha256: 's14' }
  const line14 = JSON.stringify({
    schema: 1,
    kind: 'params',
    tag: 'preset-v0.0.20.14',
    publishedAt: '2026-12-25T00:00:00Z',
    commitSha: 'c14',
    releases: [r14],
  })
  const published = judgePresetRelease(
    mkBook([e13, e14], 'd14'),
    JSON.stringify({ catalogSchema: 1, publishSerial: 2, assetReleases: [r13, r14] }),
    {
      catalogDigest: 'd14',
      strict: true,
      publishedSnapshotReleases: [r13],
      historyUnionReleases: [r13],
      baseCatalogText: catalog,
      baseBookText: book,
      baseReleaseIndexText: `${line([r13])}\n`,
      releaseIndexText: `${line([r13])}\n${line14}\n`,
    },
  )
  assert.ok(published.every(([, pass]) => pass), JSON.stringify(published.filter(([, pass]) => !pass)))

  /* 产物边界：release-index.jsonl 与交付同批视作发布台账 */
  const boundary = judgeArtifactBoundary([
    'preset-data/production/delivery/catalog.json',
    'preset-data/production/release-index.jsonl',
  ])
  assert.deepEqual(boundary.problems, [])
})
