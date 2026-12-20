#!/usr/bin/env node
/*
 * 把参数快照、改名对照表与真实 G-code 切片打包成 data/gallery-data.js（classic script，file:// 也可读）。
 * 页面运行期不再 fetch JSON；JSON 源仍保留在 data/ 下供检查。
 */
import { readFile, readdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const GALLERY = resolve(HERE, '..');
const DATA = join(GALLERY, 'data');

async function readJson(name) {
  return JSON.parse(await readFile(join(DATA, name), 'utf8'));
}

async function main() {
  const snapshot = await readJson('params.snapshot.json');
  const rename = await readJson('rename-map.json');
  const manifest = await readJson('gcode-manifest.json');
  if (snapshot.params.length !== 125 || rename.params.length !== 125) {
    console.error('ERROR: 参数数不是 125，先跑 extract-params.py 与 build-rename-map.mjs');
    process.exit(1);
  }
  const byKey = new Map(snapshot.params.map((p) => [p.key, p]));
  const params = rename.params.map((r) => {
    const p = byKey.get(r.key);
    if (!p) {
      console.error('ERROR: 改名表 key 不在参数快照里:', r.key);
      process.exit(1);
    }
    return Object.assign({}, r, {
      configKey: p.configKey,
      tomlKey: p.tomlKey,
      valueType: p.valueType,
      uiComponent: p.uiComponent,
      defaultFromRegistry: p.defaultValue,
      scope: p.scope,
      showWhen: p.showWhen,
      tomlComment: p.tomlComment,
      hasMachineVariants: p.hasMachineVariants,
      layoutOrder: p.order,
    });
  });

  const slices = {};
  const files = (await readdir(join(DATA, 'gcode-slices'))).filter((f) => f.endsWith('.json')).sort();
  const manifestIds = new Set((manifest.slices || []).map((s) => s.id));
  for (const f of files) {
    const s = JSON.parse(await readFile(join(DATA, 'gcode-slices', f), 'utf8'));
    if (!manifestIds.has(s.id)) {
      console.error('ERROR: 切片不在 manifest 里:', s.id);
      process.exit(1);
    }
    slices[s.id] = {
      id: s.id, title: s.title, note: s.note, flags: s.flags, ranges: s.ranges, lines: s.lines,
      source: {
        file: s.source.file, lineStart: s.source.lineStart, lineEnd: s.source.lineEnd,
        totalLines: s.source.totalLines, adapted: s.source.adapted, adaptedNote: s.source.adaptedNote,
      },
    };
  }
  for (const id of manifestIds) {
    if (!slices[id]) {
      console.error('ERROR: manifest 里的切片文件缺失:', id);
      process.exit(1);
    }
  }

  const out = {
    generatedFrom: 'presets/registry/param_registry.toml + tools/rename/*.tsv + 本机真实 G-code 切片',
    tabs: snapshot.tabs,
    params,
    slices,
  };
  const body =
    '/* 自动生成：tools/build-gallery-data.mjs；不要手改。源：presets/registry/param_registry.toml、tools/rename/*.tsv、data/gcode-slices、data/gcode-manifest.json */\n' +
    'window.GALLERY_DATA = ' + JSON.stringify(out) + ';\n';
  await writeFile(join(DATA, 'gallery-data.js'), body, 'utf8');
  console.log(`OK: gallery-data.js ${(Buffer.byteLength(body) / 1024).toFixed(1)}KB · ${params.length} params · ${Object.keys(slices).length} slices`);
}

main().catch((e) => { console.error(e.stack || String(e)); process.exit(1); });
