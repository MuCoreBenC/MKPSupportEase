import { describe, expect, it } from 'vitest'

import type { StringKey } from '../../i18n'
import { en } from '../../i18n/en'
import { ja } from '../../i18n/ja'
import { zhCN } from '../../i18n/zh-CN'
import { zhTW } from '../../i18n/zh-TW'
import { partKey, shiftOf } from './compactTower'

describe('无稀疏层图示 · 碰撞部件到文案键', () => {
  it('四个部件各有一句，未知/空值不硬套', () => {
    expect(partKey('nozzle')).toBe('compact.part.nozzle')
    expect(partKey('toolhead')).toBe('compact.part.toolhead')
    expect(partKey('rod')).toBe('compact.part.rod')
    expect(partKey('lid')).toBe('compact.part.lid')
    expect(partKey('unknown')).toBeNull()
    expect(partKey(null)).toBeNull()
    expect(partKey(undefined)).toBeNull()
  })
})

describe('无稀疏层图示 · 挪塔/建议塔位位移', () => {
  it('位置没动或没给目标 ⇒ 不画虚框和箭头', () => {
    expect(shiftOf([20, 20], null)).toBeNull()
    expect(shiftOf([20, 20], undefined)).toBeNull()
    expect(shiftOf([20, 20], [20, 20])).toBeNull()
  })

  it('双轴/单轴位移各自保留方向', () => {
    expect(shiftOf([20, 20], [180, 180])).toEqual([160, 160])
    expect(shiftOf([10, 10], [10, 4.5])).toEqual([0, -5.5])
    expect(shiftOf([10, 10], [31.5, 10])).toEqual([21.5, 0])
  })
})

describe('无稀疏层图示 · 三视角与净空文案四语齐全', () => {
  const keys: StringKey[] = [
    'compact.view.zoomAria',
    'compact.zoom.close',
    'compact.top.title',
    'compact.top.tower',
    'compact.top.rodBand',
    'compact.top.model',
    'compact.top.offender',
    'compact.top.nozzleRing',
    'compact.top.bodyRing',
    'compact.top.points',
    'compact.top.legendOld',
    'compact.top.legendNew',
    'compact.top.legendCandidate',
    'compact.side.title',
    'compact.side.bed',
    'compact.side.lidLine',
    'compact.side.rodLine',
    'compact.side.towerBlock',
    'compact.side.modelBlock',
    'compact.side.nozzle',
    'compact.side.allowedRise',
    'compact.side.actualRise',
    'compact.side.collision',
    'compact.side.legendTower',
    'compact.side.legendModel',
    'compact.side.legendNozzle',
    'compact.side.legendRod',
    'compact.side.legendLid',
    'compact.side.legendHit',
    'compact.compare.title',
    'compact.compare.allowed',
    'compact.compare.actual',
    'compact.compare.conclusion',
    'compact.compare.layer',
    'compact.compare.clearanceTitle',
    'compact.compare.legendAllowed',
    'compact.compare.legendActual',
    'compact.clearance.lid',
    'compact.clearance.rod',
    'compact.clearance.bodyRadius',
    'compact.clearance.nozzleHeight',
    'compact.clearance.enclosedNote',
  ]

  it('每句在四种语言里都不为空，且占位符集合一致', () => {
    const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort()
    const dicts: Record<string, Record<string, string>> = { 'zh-CN': zhCN, 'zh-TW': zhTW, ja, en }
    for (const key of keys) {
      const base = dicts['zh-CN'][key]
      expect(base, `缺键 ${key}`).toBeTruthy()
      expect(base.trim()).not.toBe('')
      for (const [name, dict] of Object.entries(dicts)) {
        const text = dict[key]
        expect(text, `${name} 缺 ${key}`).toBeTruthy()
        expect(text.trim(), `${name} ${key} 为空`).not.toBe('')
        expect(placeholders(text), `${name} ${key} 占位符不一致`).toEqual(placeholders(base))
      }
    }
  })
})
