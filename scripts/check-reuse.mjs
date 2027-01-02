#!/usr/bin/env node
/*
 * 复用闸（2027-01-02）：模态框 / 浮层 / 原生弹窗这类东西**只许走共用件**，
 * 不许"再自己写一个"——上一轮排序面板的自建 portal（切页不消失、文案写死中文）
 * 就是漏网的例子，靠 review 挡不住下一个手痒的。
 *
 * 四类写法按**文件白名单**放行（清单=现有共用件 + 既有受管浮层，逐条有名有姓）：
 *   ① `createPortal(`            —— 浮层出口；新浮层必须先进共用件，或把文件加进白名单并写明理由
 *   ② `window.confirm(` 等三件    —— 原生弹窗；客户端一律走共用 `Modal`（workbench 是内部工具，整目录放行）
 *   ③ 白名单条目**不再命中**也要报 —— 清单不许留死条目，否则慢慢烂成一纸空文
 *
 * 挂在 `npm run lint` 链里（package.json），与 check-modal-layers 同一条命。
 * stdout 只出 JSON 摘要，stderr 出人话（与本仓其它 check 脚本同一口径）。
 */

import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = join(fileURLToPath(import.meta.url), '..', '..')

/** ① 浮层出口（createPortal）的白名单：共用件 + 既有受管浮层 */
const PORTAL_ALLOW = [
  // —— 共用件：全站浮层的唯一出口 ——
  'src/components/modal/Modal.tsx',
  'src/components/modal/index.ts',
  'src/components/modal/modalHeadSlot.ts',
  'src/components/modal/HeadNote.tsx',
  'src/components/field/FieldPopover.tsx',
  'src/components/field/NumberField.tsx',
  'src/components/zoom/ZoomLayer.tsx',
  // —— 既有受管浮层（各有归属：通知 / 新手引导 / 后处理 / 报告 / 校准 / 参数页）——
  'src/app/notify/NotifyHost.tsx',
  'src/app/onboard/TourLayer.tsx',
  'src/app/postprocess/RelocatePanel.tsx',
  'src/app/report/CollisionMap.tsx',
  'src/app/report/ExportModal.tsx',
  'src/app/report/CompactTowerBoards.tsx',
  'src/app/bbs/ProcessGuide.tsx',
  'src/app/presets/DescriptionBlock.tsx',
  'src/app/settings/DebugPrefsModal.tsx',
  'src/app/calib/VisionCalibration.tsx',
  'src/app/params/PageParams.tsx',
  'src/app/params/ParamMoveMenu.tsx',
  // —— 开发台调参器 ——
  'src/dev/ModalTuner.tsx',
  'src/dev/PpTuner.tsx',
  // —— 工作台（内部工具，自己的控件语言）——
  'src/workbench/components/modal/Modal.tsx',
  'src/workbench/components/menu/ContextMenu.tsx',
  'src/workbench/components/field/FieldPopover.tsx',
  'src/workbench/c14/field/FieldPopover.tsx',
]

/** ② 原生弹窗（window.confirm / alert / prompt）只许在内部工具里用 */
const NATIVE_DIALOG_PREFIX_ALLOW = ['src/workbench/']

const SCAN_ROOTS = ['src/app', 'src/components', 'src/api', 'src/dev', 'src/workbench']
const EXTENSIONS = ['.ts', '.tsx']

function* walk(dir) {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name)
    const st = statSync(full)
    if (st.isDirectory()) yield* walk(full)
    else if (EXTENSIONS.some((e) => name.endsWith(e))) yield full
  }
}

const rel = (p) => relative(ROOT, p).split(sep).join('/')

const hitPortalAllow = new Set()
const problems = []

for (const d of SCAN_ROOTS) {
  for (const file of walk(join(ROOT, d))) {
    const path = rel(file)
    const text = readFileSync(file, 'utf8')

    if (/createPortal\s*\(/.test(text)) {
      if (PORTAL_ALLOW.includes(path)) hitPortalAllow.add(path)
      else problems.push(`${path}: 出现 createPortal —— 浮层一律走共用件（components/modal 等）；确属新受管浮层就把本文件加进 scripts/check-reuse.mjs 的 PORTAL_ALLOW 并写明理由`)
    }

    const nativeDialog = text.match(/window\.(?:confirm|alert|prompt)\s*\(/g)
    if (nativeDialog !== null && !NATIVE_DIALOG_PREFIX_ALLOW.some((prefix) => path.startsWith(prefix))) {
      problems.push(`${path}: 出现 ${nativeDialog[0].trim()} —— 客户端一律走共用 \`Modal\` 确认框，不用原生弹窗`)
    }
  }
}

/* ③ 白名单里已经不命中的条目也要清掉，别让清单烂掉 */
for (const entry of PORTAL_ALLOW) {
  if (!hitPortalAllow.has(entry)) {
    problems.push(`白名单条目已不再命中（文件删了 / 不再用 createPortal），请从 PORTAL_ALLOW 里移除：${entry}`)
  }
}

const summary = { command: 'check-reuse', ok: problems.length === 0, checked: PORTAL_ALLOW.length, problems }

if (problems.length === 0) {
  console.log('✓ 复用闸通过：浮层出口 / 原生弹窗全部在白名单内')
  console.log(JSON.stringify(summary))
} else {
  for (const p of problems) console.error('  ' + p)
  console.error(`✗ 复用闸没过（${problems.length} 条）—— 共用件清单见 components/modal、components/field`)
  console.log(JSON.stringify(summary))
  process.exit(1)
}
