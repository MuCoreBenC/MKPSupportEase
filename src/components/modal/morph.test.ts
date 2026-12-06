import { describe, expect, it } from 'vitest'
import {
  CLOSE_MS,
  OPEN_MS,
  bezier,
  sampleMorph,
  smoothstep,
} from './morph'

const chip = { x: 164, y: 7, w: 71, h: 24 }
const card = { x: 210, y: 89, w: 480, h: 425 }

describe('morph 纯函数', () => {
  it('smoothstep 两端夹住', () => {
    expect(smoothstep(0.1, 0.3, 0)).toBe(0)
    expect(smoothstep(0.1, 0.3, 0.5)).toBe(1)
  })

  it('bezier 端点严格落在 0 / 1', () => {
    const b = bezier(0.2, 1.35, 0.35, 1)
    expect(b(0)).toBeCloseTo(0, 4)
    expect(b(1)).toBeCloseTo(1, 4)
  })

  it('展开末端有过冲再回 1', () => {
    const peak = sampleMorph('open', 0.38, chip, card)
    expect(peak.rect.w).toBeGreaterThan(card.w)
    expect(peak.rect.h).toBeGreaterThan(card.h)

    const end = sampleMorph('open', 1, chip, card)
    expect(end.rect).toEqual(card)
    expect(end.capP).toBe(0)
    expect(end.cardP).toBe(1)
    expect(end.scrimP).toBe(1)
  })

  it('收起按轴分时：高度先到，宽度后到，位置最后到', () => {
    const mid = sampleMorph('close', 0.2, card, chip)
    /* 用归一化剩余量比：四条轴的行程差了一个数量级，不能直接比像素 */
    const remainH = Math.max(0, mid.rect.h - chip.h) / (card.h - chip.h)
    const remainW = Math.max(0, mid.rect.w - chip.w) / (card.w - chip.w)
    const remainXY = Math.max(0, mid.rect.x - chip.x) / (card.x - chip.x)
    expect(remainH).toBeLessThan(remainW)
    expect(remainW).toBeLessThan(remainXY)

    const end = sampleMorph('close', 1, card, chip)
    expect(end.rect).toEqual(chip)
    expect(end.capP).toBe(1)
    expect(end.cardP).toBe(0)
    expect(end.scrimP).toBe(0)
  })

  it('过场时长与试验台定稿一致', () => {
    expect(OPEN_MS).toBe(380)
    expect(CLOSE_MS).toBe(340)
  })
})
