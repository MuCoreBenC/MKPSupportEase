#!/usr/bin/env node
/**
 * 判据 —— `data-debug-id` 纪律与映射表同步（挂在 `npm run lint`）。
 *
 * # 五道判据
 *
 *   ① 只在登记过的目录里出现（`gen-debug-ids.mjs` 的 AREAS，没登记直接红）；
 *   ② 只允许静态字面量（含两个静态字面量的条件表达式），禁止模板拼接 / 变量 / 调用；
 *   ③ 命名纪律：小写点段、业务语义，至少两段；禁止纯数字段（序号）；
 *   ④ 同一个 ID 不许跨页面 / 跨功能；
 *   ⑤ `docs/DEBUG-IDS.md` 与源码一致（改了 ID 要重跑 `npm run debug-ids`）。
 *
 * 纯静态、不启服务、不写盘。红的时候按提示改，不许为了过而放宽判据。
 */

import { readFileSync, existsSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { collectDebugIds, groupDebugIds, renderDoc, validDebugId } from './gen-debug-ids.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const DOCS = join(ROOT, 'docs/DEBUG-IDS.md')

function main() {
  const ids = collectDebugIds()
  const bad = ids.filter((item) => !validDebugId(item.id))
  if (bad.length > 0) {
    for (const item of bad) {
      console.error(`✗ ${item.file}:${item.line}: debug ID 不合命名纪律 —— "${item.id}"`)
    }
    process.exit(1)
  }

  /* collect 里已经校验过跨页面；这里再过一遍去重后的表，防止分组逻辑以后被改坏 */
  const rows = groupDebugIds(ids)
  const seen = new Map()
  for (const row of rows) {
    const prev = seen.get(row.id)
    if (prev !== undefined && (prev.page !== row.page || prev.feature !== row.feature)) {
      console.error(`✗ ${row.id}: 同一个 ID 出现在不同页面 / 功能（${prev.page} / ${row.page}）`)
      process.exit(1)
    }
    seen.set(row.id, row)
  }

  if (!existsSync(DOCS)) {
    console.error('✗ 缺 docs/DEBUG-IDS.md —— 跑一次 `npm run debug-ids` 生成')
    process.exit(1)
  }

  const { text, count } = renderDoc(ids)
  const current = readFileSync(DOCS, 'utf8')
  if (current !== text) {
    console.error('✗ docs/DEBUG-IDS.md 与源码不一致 —— 跑一次 `npm run debug-ids` 重新生成')
    process.exit(1)
  }

  console.log(`✓ debug-id 闸通过：${count} 个 ID，覆盖 ${new Set(ids.map((i) => i.file)).size} 个文件`)
}

try {
  main()
} catch (e) {
  console.error(`✗ ${e.message}`)
  process.exit(1)
}
