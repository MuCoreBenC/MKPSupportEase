/*
 * 放大层层级状态机的判据回归 —— 锁住「来源决定档位」与「完整事务」。
 */
import { describe, expect, it } from 'vitest'

import { MODAL_PRIORITY_POSTPROCESS, MODAL_PRIORITY_NESTED, type ModalRecord } from '../modal/modalSession'
import {
  hasVisiblePostProcess,
  initialZoomState,
  resolveZoomTier,
  sessionTierOf,
  zoomTransition,
  type ZoomOrigin,
  type ZoomState,
} from './zoomTier'

const record = (over: Partial<ModalRecord> = {}): ModalRecord => ({
  id: Symbol('modal'),
  owner: null,
  active: true,
  close: () => undefined,
  scrimActive: true,
  priority: 0,
  ...over,
})

type ModalOrigin = Extract<ZoomOrigin, { kind: 'modal' }>

const modalOrigin = (over: Partial<ModalOrigin> = {}): ModalOrigin => ({
  kind: 'modal',
  layerId: Symbol('layer'),
  priority: 0,
  nested: false,
  ...over,
})

const pageOrigin: ZoomOrigin = { kind: 'page' }

describe('resolveZoomTier：来源 × 后处理是否活跃', () => {
  it('页面里点开的图恒为 page 档，压不过后处理', () => {
    expect(resolveZoomTier(pageOrigin, [])).toBe('page')
    expect(resolveZoomTier(pageOrigin, [record({ priority: MODAL_PRIORITY_POSTPROCESS })])).toBe('page')
  })

  it('普通模态框里点开的图：后处理没活跃时 elevated，活跃时退到 page', () => {
    const origin = modalOrigin()
    expect(resolveZoomTier(origin, [record({ id: origin.layerId })])).toBe('elevated')
    expect(
      resolveZoomTier(origin, [
        record({ id: origin.layerId }),
        record({ priority: MODAL_PRIORITY_POSTPROCESS }),
      ]),
    ).toBe('page')
  })

  it('后处理那一屏内部点开的图恒为 postprocess 档（例外）', () => {
    const origin = modalOrigin({
      layerId: Symbol('pp'),
      priority: MODAL_PRIORITY_POSTPROCESS,
    })
    expect(resolveZoomTier(origin, [])).toBe('postprocess')
    expect(resolveZoomTier(origin, [record({ id: origin.layerId, priority: MODAL_PRIORITY_POSTPROCESS })])).toBe(
      'postprocess',
    )
  })

  it('后处理内部的嵌套教程点开的图也是 postprocess 档', () => {
    const origin = modalOrigin({
      layerId: Symbol('nested'),
      priority: MODAL_PRIORITY_NESTED,
      nested: true,
    })
    expect(resolveZoomTier(origin, [record({ priority: MODAL_PRIORITY_NESTED })])).toBe('postprocess')
    /* 即使嵌套标记丢了，优先级也足以认出它属于后处理子树 */
    expect(resolveZoomTier({ ...origin, nested: false }, [])).toBe('postprocess')
  })

  it('隐藏的后处理记录不算活跃', () => {
    expect(
      hasVisiblePostProcess([record({ priority: MODAL_PRIORITY_POSTPROCESS, active: false })]),
    ).toBe(false)
    expect(resolveZoomTier(modalOrigin(), [record({ priority: MODAL_PRIORITY_POSTPROCESS, active: false })])).toBe(
      'elevated',
    )
  })
})

describe('zoomTransition：完整事务', () => {
  const openFrom = (origin: ZoomOrigin, records: readonly ModalRecord[] = [], id = Symbol('zoom')) => {
    const t = zoomTransition(initialZoomState, { type: 'OPEN', id, origin, records })
    return { id, ...t }
  }

  it('打开 → 进场 → 收起 → 卸掉，阶段与副作用各就各位', () => {
    const opened = openFrom(pageOrigin)
    expect(opened.state.sessions).toEqual([
      { id: opened.id, origin: pageOrigin, tier: 'page', phase: 'opening' },
    ])
    expect(opened.close).toEqual([])

    const entered = zoomTransition(opened.state, { type: 'OPENED', id: opened.id })
    expect(sessionTierOf(entered.state, opened.id)).toBe('page')
    expect(entered.state.sessions[0]?.phase).toBe('open')

    const closing = zoomTransition(entered.state, { type: 'CLOSE', id: opened.id })
    expect(closing.state.sessions[0]?.phase).toBe('closing')
    /* 收起交由 ZoomLayer 播倒放，store 不重复叫它 */
    expect(closing.close).toEqual([])

    const gone = zoomTransition(closing.state, { type: 'GONE', id: opened.id })
    expect(gone.state.sessions).toEqual([])
    expect(gone.close).toEqual([])
  })

  it('同一 id 重复打开幂等；新层上位先把旧层立即收掉', () => {
    const first = openFrom(pageOrigin)
    const dup = zoomTransition(first.state, { type: 'OPEN', id: first.id, origin: pageOrigin, records: [] })
    expect(dup.state).toBe(first.state)
    expect(dup.close).toEqual([])

    const ppOrigin = modalOrigin({ priority: MODAL_PRIORITY_POSTPROCESS })
    const second = zoomTransition(first.state, {
      type: 'OPEN',
      id: Symbol('zoom2'),
      origin: ppOrigin,
      records: [],
    })
    expect(second.close).toEqual([{ id: first.id, immediate: true }])
    expect(second.state.sessions).toHaveLength(1)
    expect(second.state.sessions[0]?.tier).toBe('postprocess')
  })

  it('切页立即收掉所有层（不走倒放）', () => {
    const opened = openFrom(pageOrigin)
    const changed = zoomTransition(opened.state, { type: 'PAGE_CHANGE' })
    expect(changed.state.sessions).toEqual([])
    expect(changed.close).toEqual([{ id: opened.id, immediate: true }])
    expect(zoomTransition(initialZoomState, { type: 'PAGE_CHANGE' }).close).toEqual([])
  })

  it('宿主 Modal 消失 / 隐藏 ⇒ 立即收起该层', () => {
    const origin = modalOrigin({ layerId: Symbol('guide') })
    const host = record({ id: origin.layerId })
    const opened = openFrom(origin, [host])
    expect(sessionTierOf(opened.state, opened.id)).toBe('elevated')

    const hidden = zoomTransition(opened.state, {
      type: 'SESSION_CHANGED',
      records: [{ ...host, active: false }],
    })
    expect(hidden.state.sessions).toEqual([])
    expect(hidden.close).toEqual([{ id: opened.id, immediate: true }])

    const closed = zoomTransition(opened.state, { type: 'SESSION_CHANGED', records: [] })
    expect(closed.state.sessions).toEqual([])
    expect(closed.close).toEqual([{ id: opened.id, immediate: true }])
  })

  it('后处理突然活跃 ⇒ 收掉低档放大层，保留 postprocess 档', () => {
    const low = openFrom(pageOrigin)
    const ppOrigin = modalOrigin({ priority: MODAL_PRIORITY_POSTPROCESS })
    const pp = openFrom(ppOrigin, [], Symbol('zoom-pp'))
    const both: ZoomState = {
      sessions: [...low.state.sessions, ...pp.state.sessions],
    }
    const ppRecord = record({
      id: ppOrigin.layerId,
      priority: MODAL_PRIORITY_POSTPROCESS,
    })
    const changed = zoomTransition(both, { type: 'SESSION_CHANGED', records: [ppRecord] })
    expect(changed.close).toEqual([{ id: low.id, immediate: true }])
    expect(changed.state.sessions.map((s) => s.id)).toEqual([pp.id])
    expect(changed.state.sessions[0]?.tier).toBe('postprocess')
  })

  it('后处理收走后，普通模态框里的层档位升回 elevated，不打断动画', () => {
    const origin = modalOrigin({ layerId: Symbol('guide') })
    const host = record({ id: origin.layerId })
    const pp = record({ priority: MODAL_PRIORITY_POSTPROCESS })
    const opened = zoomTransition(initialZoomState, {
      type: 'OPEN',
      id: Symbol('z'),
      origin,
      records: [host, pp],
    })
    const id = opened.state.sessions[0]!.id
    expect(sessionTierOf(opened.state, id)).toBe('page')

    const back = zoomTransition(opened.state, { type: 'SESSION_CHANGED', records: [host] })
    expect(back.close).toEqual([])
    expect(sessionTierOf(back.state, id)).toBe('elevated')
    expect(back.state.sessions[0]?.phase).toBe('opening')
  })

  it('重开幂等：GONE 后再 OPEN 回到干净初始态', () => {
    const origin = modalOrigin({ priority: MODAL_PRIORITY_POSTPROCESS })
    const first = openFrom(origin)
    const gone = zoomTransition(first.state, { type: 'GONE', id: first.id })
    const reopen = zoomTransition(gone.state, {
      type: 'OPEN',
      id: first.id,
      origin,
      records: [],
    })
    expect(reopen.state.sessions).toEqual([
      { id: first.id, origin, tier: 'postprocess', phase: 'opening' },
    ])
    expect(reopen.close).toEqual([])
  })
})
