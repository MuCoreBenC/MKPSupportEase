#!/usr/bin/env node
/**
 * 模态框层级闸（`npm run check:layers`）。
 *
 * 管的是**全局层**，不是组件内部的局部叠放：
 * - 模态框 / 放大层 / 提示层这些目录里，`z-index` 不许写大于 3 的数字；
 *   全局层一律走 `tokens.css` 的 `--z-*`，遮罩优先级走 `modalPriority`。
 * - `-1..3` 是组件内部的局部叠放（垫底 / 盖住兄弟节点），不归这张表管。
 * - 客户端 CSS / TS 里引用的每个 `--z-*` 都必须在 `tokens.css` 定义。
 *
 * 工作台（`src/workbench/**`）自带一套层表，暂不纳入这一闸。
 */
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const SRC = join(ROOT, 'src')
const TOKENS = join(SRC, 'styles', 'tokens.css')

/** 这些目录直接参与模态框 / 浮层的层级，禁止写出全局层的裸数字 */
const STRICT_DIRS = [
  'components/modal',
  'components/zoom',
  'components/tooltip',
  'app/notify',
  'app/guide',
  'app/postprocess',
  'dev',
]
const LOCAL_MAX = 3

function walk(dir) {
  const out = []
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name)
    if (entry.isDirectory()) {
      if (entry.name !== 'workbench') out.push(...walk(full))
      continue
    }
    if (/\.(css|ts|tsx)$/.test(entry.name)) out.push(full)
  }
  return out
}

const problems = []
const defined = new Set(
  [...readFileSync(TOKENS, 'utf8').matchAll(/--z-[\w-]+(?=\s*:)/g)].map((m) => m[0]),
)

for (const file of walk(SRC)) {
  const rel = relative(ROOT, file)
  const source = readFileSync(file, 'utf8')
  const strict = STRICT_DIRS.some((d) => rel.startsWith(`src/${d}/`))

  source.split('\n').forEach((line, i) => {
    const trimmed = line.trim()
    if (trimmed.startsWith('*') || trimmed.startsWith('/*') || trimmed.startsWith('//')) return

    if (strict) {
      const raw = line.match(/z-index:\s*(-?\d+)/)
      if (raw !== null && Number(raw[1]) > LOCAL_MAX) {
        problems.push(`${rel}:${i + 1} 写了裸 z-index ${raw[1]}；全局层请用 tokens.css 的 --z-*`)
      }
    }

    for (const m of line.matchAll(/var\((--z-[\w-]+)\)/g)) {
      if (!defined.has(m[1])) problems.push(`${rel}:${i + 1} 引用了未定义的层令牌 ${m[1]}`)
    }
  })
}

if (problems.length > 0) {
  console.error(`✗ 层级闸没过（${problems.length} 条）：`)
  for (const p of problems) console.error(`  · ${p}`)
  process.exit(1)
}
console.log(`✓ 层级闸通过：全局层只走 ${defined.size} 个 --z-* 令牌`)
