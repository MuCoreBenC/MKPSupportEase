import { describe, expect, it } from 'vitest'

import {
  hasPageModalOpen,
  MODAL_PRIORITY_PAGE,
  MODAL_PRIORITY_POSTPROCESS,
  shouldCloseOnTabLeave,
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
    close: () => {},
    scrimActive: true,
    priority: MODAL_PRIORITY_PAGE,
    ...overrides,
  }
}

describe('模态框会话状态', () => {
  it('切页只收页面框，不动全局框和留在当前页的框', () => {
    expect(shouldCloseOnTabLeave('preset', 'settings')).toBe(true)
    expect(shouldCloseOnTabLeave('settings', 'settings')).toBe(false)
    expect(shouldCloseOnTabLeave(null, 'settings')).toBe(false)
  })

  it('遮罩只归可见的最上层：同级取后开的，高优先级压过页面框', () => {
    const first = record('first')
    const second = record('second')
    expect(topScrimRecord([first, second])).toBe(second)

    const postprocess = record('postprocess', { priority: MODAL_PRIORITY_POSTPROCESS })
    expect(topScrimRecord([first, second, postprocess])).toBe(postprocess)
  })

  it('收起中的框交出遮罩后，下面的页面框立刻接管', () => {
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

  it('初始没有页面框，后处理单独收起时保留自己的渐出', () => {
    /* 注册表初始为空：只有全局框时才不该提前交出遮罩 */
    expect(hasPageModalOpen()).toBe(false)
  })
})
