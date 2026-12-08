import { describe, expect, it } from 'vitest'

import {
  isModalVisible,
  MODAL_PRIORITY_PAGE,
  MODAL_PRIORITY_POSTPROCESS,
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
})
