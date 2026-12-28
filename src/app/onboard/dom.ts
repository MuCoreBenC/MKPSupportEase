/*
 * 「这一步的锚点现在**真的**能看见、能点到吗」—— 引导层唯一的 DOM 判据。
 *
 * # 为什么不能只 `querySelector`
 *
 * 页签是常驻挂载的（`App` 的 `PageSlot`：藏起来的页只是 `visibility: hidden`），
 * 首页的卡片是 `SlideDeck` 里"当前页 + 右侧露出卡"两层装的，露出卡带
 * `aria-hidden` 与 `inert`。光按属性查，会在台下那张卡、在藏起来的页上"查到"一颗
 * 用户根本没看见的按钮，提示就贴到空气上去了。
 *
 * # 三条排除
 *
 *   1. 在 `[inert]` / `[aria-hidden="true"]` 的子树里 ⇒ 不是给人看的（露出卡、装饰层）；
 *   2. 尺寸为 0，或逐级算出来的 `visibility` / `display` 不可见 ⇒ 藏着的页；
 *   3. **有模态框开着时，只认那扇框里的锚点**：框外的按钮被遮罩挡着，指它等于骗人。
 *      （"从云端获取"那条只在框里，框一关锚点就没了 —— 提示自己收起来，进度不丢。）
 *   4. **容器自己说"我正在动"（`data-busy="true"`）⇒ 一律不可达**：翻页动画期间台上的
 *      卡片一直在移动 / 缩放，跟着它跑只会看到提示追着尾巴。任何会整块动的容器都可以
 *      挂这个标（首页的 `SlideDeck` 就是），引导层不认具体是谁。
 *
 * 不用 `offsetParent`：`position: fixed` 的元素它恒为 `null`，会把正常的锚点判成隐藏。
 */

/** 当前最上面那扇模态框（`Modal` 的框恒带 `role="dialog"`）；没有 = `null` */
export function topModal(): HTMLElement | null {
  const all = document.querySelectorAll<HTMLElement>('[role="dialog"]')
  return all.length === 0 ? null : (all[all.length - 1] ?? null)
}

/** 元素自己与全部祖先都可见（`visibility` 是继承属性，藏起来的页靠它传下来） */
function isShown(el: HTMLElement): boolean {
  let node: HTMLElement | null = el
  while (node !== null) {
    const cs = getComputedStyle(node)
    if (cs.display === 'none' || cs.visibility === 'hidden' || cs.visibility === 'collapse') {
      return false
    }
    node = node.parentElement
  }
  return true
}

/** 这一把钥匙现在指向的可达元素；没有 ⇒ `null` */
export function findAnchor(key: string, modal: HTMLElement | null): HTMLElement | null {
  const list = document.querySelectorAll<HTMLElement>(`[data-tour="${key}"]`)
  for (const el of list) {
    if (el.closest('[inert]') !== null) continue
    if (el.closest('[aria-hidden="true"]') !== null) continue
    /* 容器在动（翻页动画）时先收手 —— 见文件头第 4 条 */
    if (el.closest('[data-busy="true"]') !== null) continue
    const r = el.getBoundingClientRect()
    if (r.width <= 0 || r.height <= 0) continue
    if (!isShown(el)) continue
    /* 框开着时只认框里的 —— 框外的都被遮罩挡着 */
    if (modal !== null && !modal.contains(el)) continue
    return el
  }
  return null
}
