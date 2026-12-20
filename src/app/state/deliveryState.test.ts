/*
 * 数据源 / 投递面代次广播（`deliveryState`）：换镜像 / 换地址 / 换更新分支之后，
 * 两条代次都要往前走 —— 读来源身份的页面与读盘上文件的页面各自会重读。
 */
import { describe, expect, it } from 'vitest'

import {
  deliveryMutated,
  deliveryRevisionNow,
  sourceChanged,
  sourceMutated,
  sourceRevisionNow,
} from './deliveryState'

describe('数据源广播', () => {
  it('sourceChanged 同时推进数据源与投递面两条代次', () => {
    const source = sourceRevisionNow()
    const delivery = deliveryRevisionNow()
    sourceChanged()
    expect(sourceRevisionNow()).toBe(source + 1)
    expect(deliveryRevisionNow()).toBe(delivery + 1)
  })

  it('两条代次各自独立推进', () => {
    const source = sourceRevisionNow()
    const delivery = deliveryRevisionNow()
    sourceMutated()
    expect(sourceRevisionNow()).toBe(source + 1)
    expect(deliveryRevisionNow()).toBe(delivery)
    deliveryMutated()
    expect(sourceRevisionNow()).toBe(source + 1)
    expect(deliveryRevisionNow()).toBe(delivery + 1)
  })
})
