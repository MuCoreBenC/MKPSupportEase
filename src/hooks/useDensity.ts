import type { RefObject } from 'react'

/*
 * 全站固定一套版式（2026-12-06 作者：「统一吧……有那种跳变的感觉，我不算很喜欢」）。
 *
 * 密度永远 `compact` —— 也就是按窗口最小宽 600 设计的那一套。窗口更宽时列宽 /
 * 面板宽度照常伸缩，但字号、间距、列数、单双栏都不再变；1080 不再是断点。
 *
 * 类型与 hook 的壳保留：各页仍读 `data-density`、CSS 仍按 `[data-density='compact']`
 * 分组，只是不再有宽档。
 */
export type Density = 'wide' | 'compact'

export const DENSITY_BREAKPOINTS = { wide: 1080 } as const

export function pickDensity(width: number): Density {
  void width
  return 'compact'
}

/**
 * 观测容器宽度的口子保留（调用方签名不变），但档位恒为 compact。
 * 里面的 ResizeObserver 随之退休 —— 拖窗口不再因为"跨档"重渲染一次。
 */
export function useDensity(ref: RefObject<HTMLElement>): Density {
  void ref
  return 'compact'
}
