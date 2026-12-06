/*
 * 视口高亮通道：事件、特征、边缘、注释、Pass 2 差异各占一层，
 * 三套渲染器共用同一组颜色与通道顺序。
 */

import type { Point3 } from '../../src/app/glueLab/gcodeGeometry'
import type { Palette } from './theme'

export const HIGHLIGHT_CHANNELS = ['event', 'feature', 'edge', 'annotation', 'pass2'] as const

export type HighlightChannel = (typeof HIGHLIGHT_CHANNELS)[number]

/** 数字仍是当前块内下标；绝对段用于全文 G-code move，不塞进 blocks */
export interface GeometrySegment {
  from: Point3
  to: Point3
}

export type HighlightValue = number | GeometrySegment

export type HighlightGroups = Partial<Record<HighlightChannel, readonly HighlightValue[]>>

export function isAbsoluteSegment(value: HighlightValue): value is GeometrySegment {
  return typeof value !== 'number'
}

export function highlightColor(channel: HighlightChannel, p: Palette): string {
  switch (channel) {
    case 'event':
      return p.teal
    case 'feature':
      return p.violet
    case 'edge':
      return p.amber
    case 'annotation':
      return p.blue
    case 'pass2':
      return p.red
  }
}
