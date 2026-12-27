/*
 * **校准件在板上的位置**（2026-11-23；2026-12-24 补强制打印热床兜底）。
 *
 * 作者：「我希望这个校准模式的话，也是像这种结论一样的出现。这个板子，这个画布显示
 * 它那个包围盒的轮廓」。所以它和越界那张图同一个位置关系（结论字段下面一块板子）、
 * 同一块画布（`CollisionMap`），不另写一套画法。
 *
 * 三条口径：
 *   · 轮廓用 `modelMap.modelOutlines`（**真实外形**，内凹保留）—— L 形件不许画成凸包的
 *     梯形；旧记录没有这一格 ⇒ 退回 `modelPolygons` 的凸包（与从前一致）；
 *   · 外面再圈一圈**实测包围盒**（`detail.calibration.measured`）：档位就是按它认的，
 *     图上要能对上"这一件当时量到多大"；
 *   · **没有 `measured` 但 `modelMap` 有模型几何**（校准件被强制普通打印 / 失败 / 旧记录，
 *     2026-12-24 作者：「强制打印的也要画出这个热床呀」）⇒ 用模型框/轮廓兜底画热床，
 *     不再整块不摆；两样都没有才不画（不编）。
 */
import type { ReportBox4, ReportCollision, ReportModelMap } from '../../api'
import { useT } from '../../i18n'
import CollisionMap from './CollisionMap'
import { fallbackModelBox, shouldShowMeasuredBox } from './plateBox'

export default function CalibrationPlate({
  measured = [],
  modelMap,
  strokes = null,
  machineType,
  height = 132,
}: {
  /**
   * 实测挤出包围盒列表（`[xMin, xMax, yMin, yMax]`，mm，机器坐标）。
   *
   * 一盘两块校准件（Z + XY）时给两项，**画在同一张板上**两个虚线框；
   * 单块记录仍是一项；强制打印 / 旧记录可能为空（用模型几何兜底画热床）。
   */
  measured?: [number, number, number, number][]
  /** 板上那块可打印区与模型几何（映射基准）；旧记录可能没有 */
  modelMap?: ReportModelMap | null
  /** 当时真实跑过的校准空驶描线（机器坐标 `[x1,y1,x2,y2]`）；旧记录 / 非校准件为 null */
  strokes?: [number, number, number, number][] | null
  machineType: string | null
  /** 行内缩略图的高度（px）；放大层不认它 */
  height?: number
}) {
  const tr = useT()
  /* 退化框（量成 0）逐个剔掉：那一块没有可画的"在哪" */
  const valid = measured.filter(([x0, x1, y0, y1]) => x1 > x0 && y1 > y0)
  const box: ReportBox4 | null =
    valid.length > 0
      ? { xMin: valid[0][0], xMax: valid[0][1], yMin: valid[0][2], yMax: valid[0][3] }
      : fallbackModelBox(modelMap)
  if (box === null) return null

  const outlines = modelMap?.modelOutlines ?? []
  const collision: ReportCollision = {
    modelBbox: box,
    ...(modelMap != null
      ? {
          printable: modelMap.printable,
          modelBoxes: modelMap.modelBoxes,
          /* 真实外形优先；旧记录退回凸包（与整理前一致） */
          modelPolygons: outlines.length > 0 ? outlines : modelMap.modelPolygons,
          /* 走线投影（内核预先渲染好的第一层；旧记录没有这一格） */
          modelRaster: modelMap.modelRaster,
          forbiddenZones: modelMap.forbiddenZones,
        }
      : null),
  }

  return (
    <CollisionMap
      collision={collision}
      machineType={machineType}
      noTower
      height={height}
      label={tr('report.calibMap.label')}
      calibStrokes={strokes}
      /* 轮廓与实测框贴在一起时只留轮廓（见 plateBox.ts）；多块逐块判 */
      boxes={valid
        .filter((m) => shouldShowMeasuredBox(m, outlines))
        .map(([a, b, c, d]) => ({ xMin: a, xMax: b, yMin: c, yMax: d }))}
    />
  )
}
