#!/usr/bin/env node
/**
 * 生成界面对象映射表：`data-debug-id` → 功能 / 页面 / 组件 / 文件（行号仅辅助）。
 *
 * # 为什么生成、不手写
 *
 * 映射表是**派生数据**：ID 住在 JSX 里，文档跟着源码走才不会过期。
 * 只扫静态字面量（含由两个静态字面量组成的条件表达式）；模板拼接、变量、函数调用一律报错 ——
 * 运行时拼出来的 ID 查不到人，等于没有。
 *
 * # 命名纪律
 *
 *   小写点段 `a.b[.c]`，写业务语义；不含序号、中文文案、组件文件名。
 *   目录 → 功能 / 页面的映射在文件末尾 `AREAS`，没登记的目录直接报错，不兜底。
 *
 * 用法：
 *   node scripts/gen-debug-ids.mjs     # 写 docs/DEBUG-IDS.md
 */

import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { join, relative, sep } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import ts from 'typescript'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const SRC = join(ROOT, 'src')
const DOCS = join(ROOT, 'docs/DEBUG-IDS.md')

/** 目录 → 所属页面 / 功能。没登记的目录不许出现 data-debug-id */
const AREAS = [
  {
    prefix: 'src/app/calib/',
    page: '校准',
    feature: 'XY 笔尖视觉粗校准',
  },
  {
    prefix: 'src/app/presets/',
    page: '预设',
    feature: '预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源）',
  },
  {
    prefix: 'src/app/settings/',
    page: '设置',
    feature: '预设数据来源',
  },
  {
    prefix: 'src/app/report/',
    page: '报告',
    feature: '处理结果报告与图示',
  },
  {
    prefix: 'src/components/zoom/',
    page: '通用组件',
    feature: '缩放图层（比例指示）',
  },
]

/** 命名：小写点段，至少两段；纯数字段（序号）禁止 */
export const ID_PATTERN = /^[a-z][a-z0-9]*(\.[a-z][a-z0-9]*)+$/

export function validDebugId(id) {
  if (!ID_PATTERN.test(id)) return false
  if (id.split('.').some((seg) => /^\d+$/.test(seg))) return false
  return true
}

function norm(file) {
  return file.split(sep).join('/')
}

function walk(dir) {
  const out = []
  for (const name of readdirSync(dir)) {
    const full = join(dir, name)
    if (statSync(full).isDirectory()) {
      out.push(...walk(full))
    } else if (/\.(ts|tsx)$/.test(name) && !/\.test\.(ts|tsx)$/.test(name)) {
      out.push(full)
    }
  }
  return out
}

function areaOf(rel) {
  const hit = AREAS.find((a) => rel.startsWith(a.prefix))
  if (hit === undefined) {
    throw new Error(
      `${rel}: 这个目录没在 scripts/gen-debug-ids.mjs 的 AREAS 里登记 —— ` +
        '先在映射表里写明它属于哪个页面 / 功能，再给控件加 data-debug-id',
    )
  }
  return hit
}

/** 从属性值里取出全部静态 ID；动态值直接报错 */
function staticIdsOf(expr, file, line) {
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) {
    return [expr.text]
  }
  if (ts.isParenthesizedExpression(expr)) {
    return staticIdsOf(expr.expression, file, line)
  }
  if (ts.isConditionalExpression(expr)) {
    return [
      ...staticIdsOf(expr.whenTrue, file, line),
      ...staticIdsOf(expr.whenFalse, file, line),
    ]
  }
  throw new Error(
    `${file}:${line}: data-debug-id 只允许静态字面量（模板拼接 / 变量 / 调用都查不到人）`,
  )
}

function scriptKindOf(file) {
  return file.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS
}

function collectFromFile(abs) {
  const rel = norm(relative(ROOT, abs))
  let area = null
  const text = readFileSync(abs, 'utf8')
  const sf = ts.createSourceFile(abs, text, ts.ScriptTarget.Latest, true, scriptKindOf(abs))
  const out = []

  const visit = (node, stack) => {
    const nextStack = [...stack]
    if (
      (ts.isFunctionDeclaration(node) || ts.isClassDeclaration(node)) &&
      node.name !== undefined
    ) {
      nextStack.push(node.name.text)
    } else if (
      ts.isVariableDeclaration(node) &&
      ts.isIdentifier(node.name) &&
      node.initializer !== undefined &&
      (ts.isArrowFunction(node.initializer) || ts.isFunctionExpression(node.initializer))
    ) {
      nextStack.push(node.name.text)
    }

    if (
      ts.isJsxAttribute(node) &&
      node.name.getText(sf) === 'data-debug-id'
    ) {
      if (area === null) area = areaOf(rel)
      const line = sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1
      const init = node.initializer
      let ids
      if (init === undefined || !ts.isJsxExpression(init) || init.expression === undefined) {
        if (init !== undefined && ts.isStringLiteral(init)) {
          ids = [init.text]
        } else {
          throw new Error(`${rel}:${line}: data-debug-id 必须有静态字面量值`)
        }
      } else {
        ids = staticIdsOf(init.expression, rel, line)
      }
      for (const id of ids) {
        if (!validDebugId(id)) {
          throw new Error(
            `${rel}:${line}: debug ID 不合命名纪律（"${id}"）—— ` +
              '小写点段、业务语义，不要序号 / 中文 / 组件文件名',
          )
        }
        out.push({
          id,
          file: rel,
          line,
          component: nextStack.length > 0 ? nextStack[nextStack.length - 1] : '(module)',
          page: area.page,
          feature: area.feature,
        })
      }
    }

    ts.forEachChild(node, (child) => visit(child, nextStack))
  }

  visit(sf, [])
  return out
}

export function collectDebugIds() {
  const all = walk(SRC).flatMap(collectFromFile)
  if (all.length === 0) {
    throw new Error('src 里一个 data-debug-id 都没扫到 —— 是扫描规则坏了还是 ID 被删光了？')
  }
  return all
}

/** 同一 ID + 文件 + 组件 + 页面的多次出现并成一行，行号列全 */
export function groupDebugIds(ids) {
  const map = new Map()
  for (const item of ids) {
    const key = `${item.id}\u0000${item.file}\u0000${item.component}`
    const prev = map.get(key)
    if (prev === undefined) {
      map.set(key, { ...item, lines: [item.line] })
    } else {
      if (prev.page !== item.page || prev.feature !== item.feature) {
        throw new Error(`${item.id}: 同一 ID 出现在不同页面 / 功能（${prev.page}/${item.page}）`)
      }
      prev.lines.push(item.line)
    }
  }
  return [...map.values()]
    .map((row) => ({ ...row, lines: [...new Set(row.lines)].sort((a, b) => a - b) }))
    .sort((a, b) =>
      a.id !== b.id ? a.id.localeCompare(b.id) : a.file !== b.file ? a.file.localeCompare(b.file) : a.component.localeCompare(b.component),
    )
}

export function renderDoc(ids) {
  const rows = groupDebugIds(ids)
  const lines = [
    '# 界面对象标识（data-debug-id）',
    '',
    '> 本文件由 `node scripts/gen-debug-ids.mjs` 生成，不要手改。',
    '> 源：`src/**/*.{ts,tsx}` 里的静态 `data-debug-id`；行号只作辅助定位，不是稳定身份。',
    '> 查法见 `docs/BUG-INTAKE.md`。',
    '',
    '| debug ID | 所属功能 | 所属页面 | 组件 | 文件 | 行号（辅助） |',
    '|---|---|---|---|---|---|',
  ]
  for (const row of rows) {
    lines.push(
      `| \`${row.id}\` | ${row.feature} | ${row.page} | ${row.component} | \`${row.file}\` | ${row.lines.join(', ')} |`,
    )
  }
  lines.push('')
  return { text: lines.join('\n'), count: rows.length, occurrences: ids.length }
}

function main() {
  const ids = collectDebugIds()
  const { text, count, occurrences } = renderDoc(ids)
  writeFileSync(DOCS, text)
  console.log(`✓ 已生成 docs/DEBUG-IDS.md：${count} 个 ID / ${occurrences} 处标记`)
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  try {
    main()
  } catch (e) {
    console.error(`✗ ${e.message}`)
    process.exit(1)
  }
}
