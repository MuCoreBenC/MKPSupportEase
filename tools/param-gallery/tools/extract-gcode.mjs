#!/usr/bin/env node
/*
 * 从本机真实 G-code 中切出小片段，写到 data/gcode-slices/<id>.json 与 data/gcode-manifest.json。
 *
 * 只读取用户指定的源文件（只读），逐行保留原文与原始行号；页面里再按参数语义改编成演示，
 * 不重跑内核，也不复制整份用户文件。
 *
 * 用法：
 *   node tools/extract-gcode.mjs --id layer-0.6 --title "..." \
 *     --src .scratch/134706_new_on.gcode --start 4881 --end 5654 \
 *     --ranges '[{"id":"glue","label":"涂胶组","lineStart":5353,"lineEnd":5558}]' \
 *     --note "..."
 */
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const GALLERY = resolve(HERE, '..');
const REPO_ROOT = resolve(GALLERY, '../..');
const DATA_DIR = join(GALLERY, 'data');
const SLICE_DIR = join(DATA_DIR, 'gcode-slices');
const MANIFEST = join(DATA_DIR, 'gcode-manifest.json');

// 入库文件里不留个人绝对路径：仓库内路径写相对仓库，SupportEase 用户数据写成占位前缀
function sanitizeSource(file) {
  var home = homedir();
  var s = file;
  if (s === REPO_ROOT || s.startsWith(REPO_ROOT + sep)) {
    s = s.slice(REPO_ROOT.length + 1);
  } else if (s === home || s.startsWith(home + sep)) {
    s = '~' + s.slice(home.length);
    s = s.replace(/^~\/Library\/Application Support\/SupportEase\//, '<SupportEase 用户数据>/');
  }
  return s;
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const k = a.slice(2);
      const v = argv[i + 1];
      if (v === undefined || v.startsWith('--')) fail(`参数 ${a} 缺少值`);
      out[k] = v;
      i++;
    }
  }
  return out;
}

function fail(msg) {
  console.error(`ERROR: ${msg}`);
  process.exit(1);
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const id = args.id;
  const src = args.src;
  const start = Number(args.start);
  const end = Number(args.end);
  if (!id || !/^[a-z0-9._-]+$/i.test(id)) fail('需要 --id（字母数字 . _ -）');
  if (!src) fail('需要 --src');
  if (!Number.isInteger(start) || !Number.isInteger(end) || start < 1 || end < start) fail('需要合法的 --start / --end 行号');
  const srcPath = resolve(process.cwd(), src);
  if (!existsSync(srcPath)) fail(`源文件不存在: ${srcPath}`);

  const raw = await readFile(srcPath, 'utf8');
  const allLines = raw.split(/\r?\n/);
  if (allLines.length && allLines[allLines.length - 1] === '') allLines.pop();
  if (end > allLines.length) fail(`--end ${end} 超过文件行数 ${allLines.length}`);

  const lines = allLines.slice(start - 1, end);
  let ranges = [];
  if (args.ranges) {
    try {
      ranges = JSON.parse(args.ranges);
    } catch (e) {
      fail(`--ranges 不是 JSON: ${e.message}`);
    }
    for (const r of ranges) {
      if (!r.id || !Number.isInteger(r.lineStart) || !Number.isInteger(r.lineEnd)) fail(`range 缺 id/lineStart/lineEnd: ${JSON.stringify(r)}`);
      if (r.lineStart < start || r.lineEnd > end || r.lineStart > r.lineEnd) fail(`range ${r.id} 超出切片行号范围`);
    }
  }

  // 切片里必须有运动指令与 G-code 特征，否则视为切错行
  const gCodeLines = lines.filter((l) => /^G[0-3]\s/.test(l.trim())).length;
  if (gCodeLines < 5) fail(`切片里只有 ${gCodeLines} 条 G0-G3 运动，疑似切错范围`);

  const flags = {
    hasGlueGroup: lines.some((l) => l.includes('MKP_GROUP_BEGIN')),
    hasSupportIroning: lines.some((l) => l.includes('IRONING_EXTRUSIONS_START') || l.includes('Support ironing')),
    hasSupportInterface: lines.some((l) => l.includes('FEATURE: Support interface')),
    hasTower: lines.some((l) => l.includes('Tower_Layer_Gcode')),
    hasSwap: lines.some((l) => l.includes('MKP_BEGIN swap') || l.includes('Toolhead Mounted')),
    hasFan: lines.some((l) => /^M10[46]\s/.test(l.trim())),
  };
  if (!Object.values(flags).some(Boolean)) fail('切片里没有识别到任何 MKP 标记/特征（MKP_GROUP / ironing / tower / swap / M106）');

  const slice = {
    id,
    title: args.title || id,
    note: args.note || '',
    source: {
      file: sanitizeSource(srcPath),
      lineStart: start,
      lineEnd: end,
      totalLines: allLines.length,
      lineCount: lines.length,
      adapted: true,
      adaptedNote: '页面上的路径/代码是按参数语义改编后的演示，不是重新跑内核的产物；坐标与原文保留不自造。',
    },
    flags,
    ranges,
    lines,
  };

  await mkdir(SLICE_DIR, { recursive: true });
  const outFile = join(SLICE_DIR, `${id}.json`);
  await writeFile(outFile, JSON.stringify(slice, null, 0) + '\n', 'utf8');

  let manifest = { slices: [] };
  if (existsSync(MANIFEST)) {
    try {
      manifest = JSON.parse(await readFile(MANIFEST, 'utf8'));
    } catch {
      manifest = { slices: [] };
    }
  }
  const entry = {
    id,
    title: slice.title,
    note: slice.note,
    source: slice.source,
    flags,
    gCodeLines,
    ranges,
    file: `gcode-slices/${id}.json`,
  };
  manifest.slices = manifest.slices.filter((s) => s.id !== id).concat(entry);
  manifest.slices.sort((a, b) => a.id.localeCompare(b.id));
  manifest.generatedAt = new Date().toISOString();
  await writeFile(MANIFEST, JSON.stringify(manifest, null, 1) + '\n', 'utf8');

  console.log(`OK: ${id} 行 ${start}-${end}（${lines.length} 行，${gCodeLines} 条运动，${(Buffer.byteLength(JSON.stringify(slice)) / 1024).toFixed(0)}KB）-> ${outFile}`);
  console.log(`    flags: ${Object.entries(flags).filter(([, v]) => v).map(([k]) => k).join(', ')}`);
}

main().catch((e) => fail(e.stack || String(e)));
