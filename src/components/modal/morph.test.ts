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
    const b = bezier(0.08, 1.3, 0.22, 1)
    expect(b(0)).toBeCloseTo(0, 4)
    expect(b(1)).toBeCloseTo(1, 4)
  })

  it('展开前段爽快：50ms 已过半，150ms 接近到位', () => {
    expect(sampleMorph('open', 50 / OPEN_MS, chip, card).rect.w).toBeGreaterThan(chip.w + (card.w - chip.w) * 0.5)
    expect(sampleMorph('open', 150 / OPEN_MS, chip, card).rect.w).toBeGreaterThan(chip.w + (card.w - chip.w) * 0.88)
  })

  it('展开末端有过冲再回 1', () => {
    const peak = sampleMorph('open', 0.78, chip, card)
    expect(peak.rect.w).toBeGreaterThan(card.w)
    expect(peak.rect.h).toBeGreaterThan(card.h)

    const end = sampleMorph('open', 1, chip, card)
    expect(end.rect).toEqual(card)
    expect(end.capP).toBe(0)
    expect(end.cardP).toBe(1)
    expect(end.scrimP).toBe(1)
  })

  it('收起按轴分时，遮罩晚一点再走', () => {
    const mid = sampleMorph('close', 0.2, card, chip)
    /* 用归一化剩余量比：四条轴的行程差了一个数量级，不能直接比像素 */
    const remainH = Math.max(0, mid.rect.h - chip.h) / (card.h - chip.h)
    const remainW = Math.max(0, mid.rect.w - chip.w) / (card.w - chip.w)
    const remainXY = Math.max(0, mid.rect.x - chip.x) / (card.x - chip.x)
    expect(remainH).toBeLessThan(remainW)
    expect(remainW).toBeLessThan(remainXY)
    /* 高度已经压扁，但灰罩还不能在半路突然亮起来 */
    expect(mid.scrimP).toBe(1)

    const late = sampleMorph('close', 0.75, card, chip)
    expect(late.scrimP).toBeLessThan(1)
    expect(late.scrimP).toBeGreaterThan(0)

    const end = sampleMorph('close', 1, card, chip)
    expect(end.rect).toEqual(chip)
    expect(end.capP).toBe(1)
    expect(end.cardP).toBe(0)
    expect(end.scrimP).toBe(0)
  })

  it('收起末段底色退干净，胶囊替身不靠整层缩放', () => {
    const end = sampleMorph('close', 1, card, chip)
    expect(end.bgP).toBe(0)
    expect(end.cardP).toBe(0)
    expect(end.capP).toBe(1)

    const open = sampleMorph('open', 1, chip, card)
    expect(open.bgP).toBe(1)
    expect(open.capP).toBe(0)
  })

  it('过场时长与试验台定稿一致', () => {
    expect(OPEN_MS).toBe(380)
    /* 收起是四根弹簧，x/y 要 500ms 多才落定 */
    expect(CLOSE_MS).toBe(540)
  })
})
