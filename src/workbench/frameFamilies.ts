/*
 * **加投影的"族表"**：同一个出图管线出来的图，四边留白与圆角是**绝对像素**，
 * 跟画布多大、内容什么比例都无关。
 *
 * 依据（2026-12-04 作者批量量了 15 张）：
 *
 *   尺寸从 492×806 到 9534×1748、内容比例从 0.37 到 8.35，
 *   四边**全部**是 112 / 76 / 112 / 148，圆角 46~48.25（同一族，差的是拟合噪声）。
 *
 * 所以这里存的是像素，不是比例；比例是按目标图当场反解出来的
 * （`画布 = 内容 + 四边`，见 [`paramsFromFamily`]）。
 */
import type { FrameParams } from './api'

export interface FrameFamily {
  id: string
  label: string
  /** 四边留白（原图像素，绝对） */
  left: number
  top: number
  right: number
  bottom: number
  /** 圆角（原图像素，绝对） */
  radius: number
  /** 平滑度 0~1（`n = 2 + 4*smooth`） */
  smooth: number
  /** 这份数是从哪来的，面板上给一句依据 */
  note: string
}

export const FRAME_FAMILIES: readonly FrameFamily[] = [
  {
    id: 'desktop',
    label: '桌面 2x',
    left: 112,
    top: 76,
    right: 112,
    bottom: 148,
    radius: 48,
    smooth: 0.28,
    note: '15 张实测：492~9534 宽全是 112/76/112/148',
  },
  {
    id: 'bambu',
    label: 'Bambu 截图',
    left: 39,
    top: 27,
    right: 39,
    bottom: 52,
    radius: 10,
    smooth: 0,
    note: '1080×640 三张实测：39/27/39/52',
  },
]

/** 没选过的默认族：选图时按它自动套一次 */
export const DEFAULT_FAMILY_ID = 'desktop'

export function familyById(id: string): FrameFamily | undefined {
  return FRAME_FAMILIES.find((f) => f.id === id)
}

/**
 * 这套参数**正好**是这一族在某个尺寸下的那组数吗？
 *
 * 用来把"来源"反过来推出来：只要有人动过任意一格，就不该再显示成某一族。
 * 容差按 4 位小数的比例给 0.002 —— 面板输入步长是 0.1%，够分辨。
 */
export function familyMatches(
  family: FrameFamily,
  params: {
    insetX: number
    insetRight: number
    insetTop: number
    insetBottom: number
    radius: number
    smooth: number
    freeCanvas: boolean
  },
  width: number,
  height: number,
): boolean {
  if (width <= 0 || height <= 0) return false
  const t = paramsFromFamily(family, width, height, params.freeCanvas)
  const near = (a: number, b: number, tol: number) => Math.abs(a - b) <= tol
  return (
    near(t.insetX, params.insetX, 0.002) &&
    near(t.insetRight, params.insetRight, 0.002) &&
    near(t.insetTop, params.insetTop, 0.002) &&
    near(t.insetBottom, params.insetBottom, 0.002) &&
    near(t.radius, params.radius, 0.6) &&
    near(t.smooth, params.smooth, 0.02)
  )
}

/** 当前参数落在哪一族上；都不对就是"自定义"（`null`） */
export function detectFamily(
  params: Parameters<typeof familyMatches>[1],
  width: number,
  height: number,
): FrameFamily | null {
  return FRAME_FAMILIES.find((f) => familyMatches(f, params, width, height)) ?? null
}

/**
 * 一族的像素 → 这套图该用的参数（四边比例 + 圆角 + 平滑）。
 *
 * 传进来的 `width/height` 是**原图（内容）尺寸**，不含留白 —— 所以画布要自己算出来：
 * `画布 = W + L + R`，`左 = L / (W + L + R)`。
 *
 * ★ 跟 `FrameLab` 的 `paramsFromMeasure` 口径**不同**：那边拿到的是**画布宽**
 *   （测量结果本身就是一张成品图），分母直接用它。两处别互相抄。
 *
 * `freeCanvas` 关掉时画布锁成原图，四边按占原图算。
 */
export function paramsFromFamily(
  family: FrameFamily,
  width: number,
  height: number,
  freeCanvas = true,
): Pick<FrameParams, 'insetX' | 'insetRight' | 'insetTop' | 'insetBottom' | 'radius' | 'smooth'> {
  const w = Math.max(1, width)
  const h = Math.max(1, height)
  const cw = freeCanvas ? w + family.left + family.right : w
  const ch = freeCanvas ? h + family.top + family.bottom : h
  return {
    insetX: Math.min(0.45, family.left / cw),
    insetRight: Math.min(0.45, family.right / cw),
    insetTop: Math.min(0.45, family.top / ch),
    insetBottom: Math.min(0.45, family.bottom / ch),
    radius: family.radius,
    smooth: family.smooth,
  }
}

/** `112 / 76 / 112 / 148 · R 48`：面板上那一行说明 */
export function familyText(f: FrameFamily): string {
  return `${f.left} / ${f.top} / ${f.right} / ${f.bottom} · R ${f.radius}`
}
