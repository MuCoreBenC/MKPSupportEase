#!/usr/bin/env node
/*
 * 把 tools/rename/*.tsv 与 data/params.snapshot.json 合并成 data/rename-map.json，
 * 并渲染 RENAME-MAP.md（125 项改名/重描述对照表，供用户确认后再考虑同步注册表）。
 * 缺 key、重复 key、空名字、未知形态/演示一律非零退出。
 */
import { readFile, readdir, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const GALLERY = resolve(HERE, '..');
const SNAPSHOT = join(GALLERY, 'data/params.snapshot.json');
const RENAME_DIR = join(HERE, 'rename');
const OUT_JSON = join(GALLERY, 'data/rename-map.json');
const OUT_MD = join(GALLERY, 'RENAME-MAP.md');

const SHAPES = new Set(['path', 'height', 'gauge', 'switch', 'enum', 'tower', 'template', 'text']);
const DEMOS = new Set([
  'sparse', 'keepout', 'edge', 'raise', 'offset', 'zcomp', 'speed', 'retract', 'ironing',
  'tower', 'prime', 'passes', 'wait',
]);
const SHAPE_LABELS = {
  path: '路径走线', height: '高度空间', gauge: '数值标尺', switch: '开关模式',
  enum: '选项模式', tower: '擦料塔', template: 'G-code 模板', text: '纯说明',
};
const GROUP_LABELS = {
  glue: { label: '涂胶', hint: '涂胶怎么画、涂多高、熨烫和留白' },
  wiping: { label: '擦料塔与擦嘴', hint: '擦料方式、塔结构、圆盘与安全参数' },
  fan: { label: '风扇与温控', hint: '冷却、吹干与等待' },
  offset: { label: '位置与速度', hint: '笔尖偏移与涂胶速度' },
  gcode: { label: '换笔动作', hint: '收笔/落笔指令、点位与回抽' },
  advanced: { label: '进阶设置', hint: '涂胶分组/速度/等待、润笔、Z 抬升、校准与机型专属' },
  internal: { label: '内部开发参数', hint: '离塔螺旋与回抽的开发者选项' },
};
const GROUP_ORDER = ['glue', 'wiping', 'fan', 'offset', 'gcode', 'advanced', 'internal'];
const ZERO_LABELS = {
  LiteralZero: '0 = 真实零值（照常参与计算）',
  Disabled: '0 = 关闭',
  NoEffect: '0 = 不等待/不补偿（功能仍开）',
  Auto: '0 = 自动按公式算',
  Unset: '0 = 未设置（回落默认/推导）',
  Unknown: '0 的含义待确认（注册表未定）',
  NotApplicable: '不适用（开关/选项）',
};

function fail(msg) {
  console.error(`ERROR: ${msg}`);
  process.exit(1);
}

async function main() {
  const snapshot = JSON.parse(await readFile(SNAPSHOT, 'utf8'));
  const params = snapshot.params;
  const byKey = new Map(params.map((p) => [p.key, p]));

  const files = (await readdir(RENAME_DIR)).filter((f) => f.endsWith('.tsv')).sort();
  if (!files.length) fail('tools/rename/ 下没有 TSV 文件');

  const authored = new Map();
  for (const file of files) {
    const text = await readFile(join(RENAME_DIR, file), 'utf8');
    const rows = text.split(/\r?\n/).filter((l) => l.trim() && !l.startsWith('#'));
    rows.forEach((line, i) => {
      const cols = line.split('\t');
      if (cols.length !== 6) {
        fail(`${file}:${i + 1} 需要 6 列（key/newLabel/shape/demo/newDesc/futureHook），实际 ${cols.length} 列：${line.slice(0, 60)}`);
      }
      const [key, newLabel, shape, demoId, newDesc, futureHook] = cols.map((s) => s.trim());
      if (!byKey.has(key)) fail(`${file}:${i + 1} 未知 key: ${key}`);
      if (authored.has(key)) fail(`${file}:${i + 1} 重复 key: ${key}（首次 ${authored.get(key).file}）`);
      if (!newLabel) fail(`${key} 新名字为空`);
      if (!newDesc) fail(`${key} 新描述为空`);
      if (!SHAPES.has(shape)) fail(`${key} shape=${shape} 不在 ${[...SHAPES].join('/')}`);
      if (demoId !== '-' && !DEMOS.has(demoId)) fail(`${key} demoId=${demoId} 未知`);
      authored.set(key, {
        key, newLabel, shape, demoId: demoId === '-' ? null : demoId,
        newDesc, futureHook: futureHook === '-' ? null : futureHook, file,
      });
    });
  }

  const missing = params.filter((p) => !authored.has(p.key));
  if (missing.length) {
    fail(`缺 ${missing.length} 个参数的新名字/描述：\n` + missing.map((p) => `  #${p.index} ${p.key} (${p.label})`).join('\n'));
  }

  const map = params.map((p) => {
    const a = authored.get(p.key);
    return {
      key: p.key,
      index: p.index,
      group: p.tabId,
      groupLabel: GROUP_LABELS[p.tabId]?.label ?? p.tabLabel,
      sectionId: p.sectionId,
      sectionLabel: p.sectionLabel,
      originalLabel: p.label,
      originalDesc: p.desc,
      newLabel: a.newLabel,
      newDesc: a.newDesc,
      shape: a.shape,
      demoId: a.demoId,
      futureHook: a.futureHook,
      zeroSemantics: p.zeroSemantics,
      valueType: p.valueType,
      uiComponent: p.uiComponent,
      min: p.min,
      max: p.max,
      step: p.step,
      unit: p.unit,
      defaultValue: p.defaultValue,
      choices: p.choices,
      parentKey: p.parentKey,
      deprecated: p.deprecated,
    };
  });

  await writeFile(OUT_JSON, JSON.stringify({ generatedFrom: 'tools/rename/*.tsv + data/params.snapshot.json', params: map }, null, 1) + '\n', 'utf8');

  // ---------- RENAME-MAP.md ----------
  const lines = [];
  lines.push('# 参数改名与重描述对照表（125 项）');
  lines.push('');
  lines.push('> 本表由 `tools/build-rename-map.mjs` 从 `tools/rename/*.tsv` 与参数注册表快照生成；**尚未同步进参数注册表或客户端界面**。');
  lines.push('> 口径：新名字尽量让小学生看懂，括号里保留原名；名字实在直译不了时，在描述里说清楚。');
  lines.push('> 0 的含义按注册表 `zeroSemantics` 如实写，`Unknown` 标「待确认」；不把 0 一律写成关闭。');
  lines.push('> G-code 演示是**从本机真实 G-code 切片后按参数语义改编的示意回放**，不是重新跑内核的产物；无演示项在备注里写未来需要什么注释/特征。');
  lines.push('');
  lines.push('## 分类');
  lines.push('');
  lines.push('一级沿用客户端的 7 个页签（改成通俗名字），二级按演示形态：');
  lines.push('');
  lines.push('| 一级分组（原页签） | 参数数 | 内容 |');
  lines.push('|---|---:|---|');
  for (const g of GROUP_ORDER) {
    const list = map.filter((x) => x.group === g);
    if (!list.length) continue;
    lines.push(`| ${GROUP_LABELS[g].label} | ${list.length} | ${GROUP_LABELS[g].hint} |`);
  }
  lines.push('');
  const shapeCounts = {};
  for (const x of map) shapeCounts[x.shape] = (shapeCounts[x.shape] || 0) + 1;
  lines.push('| 形态 | 数量 | 说明 |');
  lines.push('|---|---:|---|');
  for (const [s, n] of Object.entries(shapeCounts)) {
    lines.push(`| ${SHAPE_LABELS[s]} | ${n} | ${shapeHint(s)} |`);
  }
  lines.push('');
  lines.push(`可切「真实 G-code」演示的参数：**${map.filter((x) => x.demoId).length}** 项；其余只有示意图和说明（其中部分在备注里写了未来后处理加注释/特征后可演示）。`);
  lines.push('');

  for (const g of GROUP_ORDER) {
    const list = map.filter((x) => x.group === g);
    if (!list.length) continue;
    lines.push(`## ${GROUP_LABELS[g].label}（${list.length} 项，原页签 ${groupTabName(snapshot, g)}）`);
    lines.push('');
    lines.push('| # | 新名字（原名） | key | 新描述 | 0 的含义 | 形态 | G-code 演示 | 备注 |');
    lines.push('|---:|---|---|---|---|---|---|---|');
    for (const x of list) {
      const demo = x.demoId ? `可（${x.demoId}）` : '—';
      const remark = x.futureHook ? x.futureHook : (x.deprecated ? '已停用，旧预设仍可读' : '—');
      lines.push(`| ${x.index} | **${md(x.newLabel)}**<br>（${md(x.originalLabel)}） | \`${x.key}\` | ${md(x.newDesc)} | ${md(ZERO_LABELS[x.zeroSemantics] ?? x.zeroSemantics)} | ${SHAPE_LABELS[x.shape]} | ${demo} | ${md(remark)} |`);
    }
    lines.push('');
  }
  lines.push('## 说明');
  lines.push('');
  lines.push('- 本表与 `tools/param-gallery/` 示例图已纳入 git（`tools/param-gallery/RENAME-MAP.md`）；确认后再决定是否同步到 `presets/registry/param_registry.toml` 的 `label` / `desc` 与客户端文案。');
  lines.push('- `小喷嘴涂胶：保留比例` 按内核 `glue_block.rs` 的 `step = 100 / ratio` 实现命名和解释（数值越大保留越多、0 也全留）；若以后改抽样公式为「越大越稀」，需同步改名称与描述。');
  lines.push('- 预留/停用参数保留建卡，文案标注「暂不生效」/「已停用」，不为了整齐而删除。');
  lines.push('');

  await writeFile(OUT_MD, lines.join('\n'), 'utf8');
  const demoCount = map.filter((x) => x.demoId).length;
  console.log(`OK: 125 项改名对照表 -> ${OUT_JSON}、${OUT_MD}；可 G-code 演示 ${demoCount} 项`);
}

function shapeHint(s) {
  return {
    path: '平面俯视走线示意，可切真实 G-code 路径回放',
    height: 'Z 高度 / 空间示意，可切真实 G-code 高度回放',
    gauge: '数值滑杆 + 标尺/刻度示意',
    switch: '开 / 关两态对比示意',
    enum: '选项切换对比示意',
    tower: '擦料塔几何/位置示意',
    template: 'G-code 模板文本示例',
    text: '无图，只给说明与注册表原文',
  }[s] ?? '';
}

function groupTabName(snapshot, g) {
  return snapshot.tabs.find((t) => t.id === g)?.label ?? g;
}

function md(s) {
  return String(s ?? '').replace(/\|/g, '\\|').replace(/\n/g, ' ');
}

main().catch((e) => fail(e.stack || String(e)));
