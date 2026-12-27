/*
 * 条件依赖的**搜索带出**：「修改参数」页与「当时的参数」快照弹框共用。
 *
 * 词先说清（作者：「不要叫他父级吧，叫做什么好呢」）：
 * **条件参数** = 它的值决定别人能不能用；**受控参数** = 被那个条件管着的那些。
 * 关系只有一条：`meta.showWhen.key` 就是条件参数（`useParams` 的 `findBlocked`
 * 也是顺着它往上走的）。这两个函数把那条关系反着、正着各走一遍。
 */

import type { ParamDef } from './useParams'

/**
 * 命中项的全部**受控参数**（顺着 `showWhen.key` 往下走，孙子也算）。
 *
 * 作者搜「支」，结果里只有「支撑面熨烫」自己 —— 它下面那条受控参数
 * （熨烫挤出阈值）名字里不带「支」，没出来。他要的是「搜索到条件参数也要显示受控参数」。
 *
 * `out` 同时当访问标记，注册表里真有环也转不住。
 *
 * **`defs` 传一张卡的**：于是走到卡外的路自动断掉 ——
 * 「擦料方式」那种模式开关一命中，就不会把跨卡的两片互斥分支全拖出来。
 */
export function descendantsOf(defs: ParamDef[], roots: Set<string>): Set<string> {
  const childrenByParent = new Map<string, string[]>()
  for (const def of defs) {
    const parent = def.meta?.showWhen?.key
    if (parent === undefined) continue
    const list = childrenByParent.get(parent)
    if (list === undefined) childrenByParent.set(parent, [def.key])
    else list.push(def.key)
  }

  const out = new Set<string>()
  const queue = [...roots]
  while (queue.length > 0) {
    const at = queue.shift() as string
    for (const child of childrenByParent.get(at) ?? []) {
      if (out.has(child) || roots.has(child)) continue
      out.add(child)
      queue.push(child)
    }
  }
  return out
}

/**
 * 命中项的**条件参数**（顺着 `showWhen.key` 往上走，爷爷也算）—— 上一段的另一半。
 *
 * 作者：「需要显示父参数」。命中一个受控参数时（比如直接搜「熨烫挤出阈值」），
 * 结果里只有它自己，还挂着一句「需先让『支撑面熨烫』等于 自动」—— 而**要开的那一项
 * 不在眼前**，那是一句没有主语的话。把条件行一起带出来，它就与分类里那一屏长得一样了
 * （条件行 + 灰底子块）。
 *
 * 两处「就停」：
 *   · 走到 `defs` 里没有的条件参数就停 —— 卡外的不带（见 `descendantsOf`）；
 *     顺带也管住了「被 machineFilter 排除的字段」（这台机型上无从满足、也无从开启，
 *     与 `useParams` 的 `findBlocked` 同一条规则，否则界面会写
 *     「需先开启 某个本机型根本没有的项」）。
 */
export function ancestorsOf(defs: ParamDef[], roots: Set<string>): Set<string> {
  const parentByKey = new Map<string, string>()
  const known = new Set<string>()
  for (const def of defs) {
    known.add(def.key)
    const parent = def.meta?.showWhen?.key
    if (parent !== undefined) parentByKey.set(def.key, parent)
  }

  const out = new Set<string>()
  const queue = [...roots]
  while (queue.length > 0) {
    const at = queue.shift() as string
    const parent = parentByKey.get(at)
    if (parent === undefined || !known.has(parent)) continue
    if (out.has(parent) || roots.has(parent)) continue
    out.add(parent)
    queue.push(parent)
  }
  return out
}
