import { describe, expect, it } from 'vitest'

import {
  isModalVisible,
  MODAL_PRIORITY_PAGE,
  MODAL_PRIORITY_POSTPROCESS,
  modalFieldsEqual,
  patchModalFields,
  topScrimRecord,
  type ModalRecord,
} from './modalSession'

function record(
  id: string,
  overrides: Partial<ModalRecord> = {},
): ModalRecord {
  return {
    id: Symbol(id),
    owner: id,
    active: true,
    close: () => {},
    scrimActive: true,
    priority: MODAL_PRIORITY_PAGE,
    ...overrides,
  }
}

describe('模态框会话状态', () => {
  it('切走的页面框仍在注册表里，只是不可见；回来时原样恢复', () => {
    const home = record('home', { active: false })
    expect(isModalVisible(home)).toBe(false)

    const back = { ...home, active: true }
    expect(isModalVisible(back)).toBe(true)
    expect(back.id).toBe(home.id)
    expect(back.close).toBe(home.close)
  })

  it('遮罩只归可见的最上层：同级取后开的，高优先级压过页面框', () => {
    const first = record('first')
    const second = record('second')
    expect(topScrimRecord([first, second])).toBe(second)

    const postprocess = record('postprocess', { priority: MODAL_PRIORITY_POSTPROCESS })
    expect(topScrimRecord([first, second, postprocess])).toBe(postprocess)
  })

  it('隐藏的页面框不抢遮罩，也不算下面的页面框', () => {
    const hidden = record('hidden', { active: false })
    const postprocess = record('postprocess', {
      priority: MODAL_PRIORITY_POSTPROCESS,
      scrimActive: false,
    })
    expect(topScrimRecord([hidden, postprocess])).toBeNull()
  })

  it('收起中的框交出遮罩后，下面的可见页面框立刻接管', () => {
    const page = record('page')
    const collapsing = record('postprocess', {
      priority: MODAL_PRIORITY_POSTPROCESS,
      scrimActive: false,
    })
    expect(topScrimRecord([page, collapsing])).toBe(page)
  })

  it('没有可画幕的框时返回 null', () => {
    const inactive = record('inactive', { scrimActive: false })
    expect(topScrimRecord([inactive])).toBeNull()
    expect(topScrimRecord([])).toBeNull()
  })

  it('切页隐藏再回归只原地更新字段，不翻转同级打开顺序、遮罩仍归内层框', () => {
    /* 外层「修改参数」先开、内层「参数已保存」后开 → 内层拿遮罩 */
    const outer = record('outer')
    const inner = record('inner')
    let list: ModalRecord[] = [outer, inner]
    expect(topScrimRecord(list)?.id).toBe(inner.id)

    /* 切走：两层 active 变 false（原地更新，不重新 push） */
    const hidden = { active: false }
    list = patchModalFields(list, outer.id, hidden)
    list = patchModalFields(list, inner.id, hidden)
    expect(topScrimRecord(list)).toBeNull()
    /* 数组顺序没动：仍是外层在前、内层在后 */
    expect(list.map((r) => r.id)).toEqual([outer.id, inner.id])

    /* 切回：两层 active 变 true；若按 React「子先父后」重新入栈就会翻成 [inner, outer]，
       遮罩被外层抢走 —— 原地更新不会，遮罩仍归内层 */
    const shown = { active: true }
    list = patchModalFields(list, inner.id, shown)
    list = patchModalFields(list, outer.id, shown)
    expect(list.map((r) => r.id)).toEqual([outer.id, inner.id])
    expect(topScrimRecord(list)?.id).toBe(inner.id)
  })

  it('modalFieldsEqual 只比较可变字段，字段没变时不触发额外通知', () => {
    const base = { owner: 'preset', active: true, scrimActive: true, priority: 0 }
    expect(modalFieldsEqual(base, { ...base })).toBe(true)
    expect(modalFieldsEqual(base, { ...base, active: false })).toBe(false)
    expect(modalFieldsEqual(base, { ...base, priority: MODAL_PRIORITY_POSTPROCESS })).toBe(false)
  })
})
