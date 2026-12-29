/*
 * 模态框的背景 inert 边界（2026-12-27）。
 *
 * 模态框打开时，内容区里除了这一扇框之外的分支必须退出 Tab 序列、点击命中与
 * 辅助功能树 —— 否则焦点会顺着 Tab 掉到背后的页面（用户报的「按 Tab 还是在
 * 后面的切片器焦点」），方向键也会打到背后。
 *
 * 边界只画在**内容区**（`[data-a11y-stage]`），不碰顶栏页签、窗口按钮与 resize
 * 手柄：本项目的模态遮罩本来就只盖标题栏以下（见 `Modal.tsx` 文件头），顶栏页签
 * 仍是「收起这一屏」的明路之一，不能被 inert 掉。
 *
 * 做法是从内容区根往下走，只跳过「通向当前最上层可见模态 scrim 的那条链」，
 * 其余分支整棵加 `inert`。幂等：每次重算先清干净上一轮标记，不靠增量记账，
 * 所以切页、morph、嵌套框开合都不会残留 inert。
 *
 * ★ 标题栏与 resize 命中条额外标 `[data-a11y-chrome]`（2026-12-29）：
 *   body-portaled 的模态框（教程框 / 放大图）不在 `[data-a11y-stage]` 内，回退到
 *   `document.body` 时会把 `#root` 整棵 inert，连带废掉标题栏的点击与拖窗。
 *   含 chrome 的节点一律不整棵 inert，改为往下递归保护，只让内容区旁支退出交互。
 */
const STAGE_SELECTOR = '[data-a11y-stage]'
const CHROME_SELECTOR = '[data-a11y-chrome]'
const MARK = 'data-a11y-inert'

function clearAll(): void {
  document.querySelectorAll<HTMLElement>(`[${MARK}]`).forEach((el) => {
    el.removeAttribute('inert')
    el.removeAttribute(MARK)
  })
}

/**
 * 把内容区里除 `keep`（最上层可见模态的 scrim）所在分支以外的节点全部 inert。
 * `keep` 为 null 时只清理、不重新标记（模态全关）。
 */
export function applyBackgroundInert(keep: HTMLElement | null): void {
  clearAll()
  if (keep === null || !document.body.contains(keep)) return
  /* 内容区里的模态只画 `[data-a11y-stage]`（顶栏页签、resize 手柄留着可点）；
     portal 到 body 的全屏自建层（如排序面板）回退到 body，除 chrome 外 inert */
  const stage = keep.closest<HTMLElement>(STAGE_SELECTOR) ?? document.body
  for (const child of Array.from(stage.children)) {
    if (!(child instanceof HTMLElement)) continue
    if (child.tagName === 'SCRIPT' || child.tagName === 'STYLE') continue
    markUnlessOnPath(child, keep)
  }
}

function markUnlessOnPath(node: HTMLElement, keep: HTMLElement): void {
  if (node === keep) return
  /* 标题栏 / resize 手柄本身：任何模态期间都必须保持可点、可拖 */
  if (node.matches(CHROME_SELECTOR)) return
  if (node.contains(keep) || node.querySelector(CHROME_SELECTOR) !== null) {
    /* 通向模态的那条链，或含 chrome 的祖先：不整棵 inert，继续往里找分叉 */
    for (const child of Array.from(node.children)) {
      if (!(child instanceof HTMLElement)) continue
      markUnlessOnPath(child, keep)
    }
    return
  }
  /* 旁支整棵退出交互与 Tab 序列 */
  node.setAttribute('inert', '')
  node.setAttribute(MARK, '')
}
