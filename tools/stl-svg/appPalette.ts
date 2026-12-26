/*
 * 主软件「当前正在用」的校准板最终配色（照抄，不要凭印象改）。
 *
 * 来源：主软件 `src/app/calib/PageCalib.tsx` 用 `{dark:'深色',light:'浅色'}` 取主题名，
 * `CalibPlate.tsx` 再叠一层 `VAR_PATCHES['{model}/{theme}']`（并删掉 hover 变量）。
 * 印刷 Z（zoffset / 一次性 Z ease2）与 XY（precise / 一次性 XY ease1）两块板的生效值不同，
 * 所以工作台的「软件浅色 / 软件深色」按当前模型族解析 —— 预览就是客户端里看到的那副样子。
 */
import type { ThemeOptions } from './core/types.ts'

export type AppFamily = 'zoffset' | 'precise'

/** X/Y 轴分色缺省跟随细线填充/描边与选中填充：不改时外观与原来完全一致 */
const withAxes = (t: Omit<ThemeOptions, 'xFill' | 'xStroke' | 'xSel' | 'yFill' | 'yStroke' | 'ySel'>): ThemeOptions => ({
  ...t,
  xFill: t.markFill,
  xStroke: t.markStroke,
  xSel: t.selFill,
  yFill: t.markFill,
  yStroke: t.markStroke,
  ySel: t.selFill,
})

const Z_LIGHT = withAxes({
  bg: '#fbfcfd',
  plateFill: '#e6e6e6',
  plateStroke: '#c6c6c8',
  plateWidth: 0,
  padFill: '#f7f7f7',
  padStroke: '#c6c6c6',
  padWidth: 0.18,
  markFill: '#8e8e93',
  markStroke: '#00000000',
  markWidth: 0,
  barFill: '#b9b1a9',
  barStroke: '#00000000',
  barWidth: 0,
  glyphFill: '#1c1c1e',
  glyphStroke: '#00000000',
  glyphWidth: 0,
  selFill: '#3a3a3a',
  selStroke: '#3a3a3a',
  selWidth: 0.18,
})

const Z_DARK = withAxes({
  bg: '#1c1c1e',
  plateFill: '#3b3b3b',
  plateStroke: '#48484a',
  plateWidth: 0,
  padFill: '#333333',
  padStroke: '#4c4c4c',
  padWidth: 0.18,
  markFill: '#98989d',
  markStroke: '#00000000',
  markWidth: 0,
  barFill: '#7a736c',
  barStroke: '#00000000',
  barWidth: 0,
  glyphFill: '#c7c7cc',
  glyphStroke: '#00000000',
  glyphWidth: 0,
  selFill: '#5e5e5e',
  selStroke: '#9c9c9c',
  selWidth: 0.18,
})

/* 一次性 XY 板对齐已认可的 Z 板（ease2-zoffset）色值：
 * 底板 = Z 大板面、可点校准条 = Z 可点格、连接条 = Z 横杠，选中/刻字同套。
 * 连接条带一圈与刻度块同色的细描边。 */
const XY_LIGHT = withAxes({
  bg: '#fbfcfd',
  plateFill: '#e6e6e6',
  plateStroke: '#c6c6c8',
  plateWidth: 0,
  padFill: '#f7f7f7',
  padStroke: '#c6c6c6',
  padWidth: 0.18,
  markFill: '#f7f7f7',
  markStroke: '#c6c6c6',
  markWidth: 0.18,
  barFill: '#f0f0f0',
  barStroke: '#c6c6c6',
  barWidth: 0.18,
  glyphFill: '#1c1c1e',
  glyphStroke: '#00000000',
  glyphWidth: 0,
  selFill: '#3a3a3a',
  selStroke: '#3a3a3a',
  selWidth: 0,
})

const XY_DARK = withAxes({
  bg: '#1c1c1e',
  plateFill: '#262626',
  plateStroke: '#48484a',
  plateWidth: 0,
  padFill: '#333333',
  padStroke: '#4c4c4c',
  padWidth: 0.18,
  markFill: '#333333',
  markStroke: '#4c4c4c',
  markWidth: 0.18,
  barFill: '#3b3b3b',
  barStroke: '#4c4c4c',
  barWidth: 0.18,
  glyphFill: '#c7c7cc',
  glyphStroke: '#00000000',
  glyphWidth: 0,
  selFill: '#5e5e5e',
  selStroke: '#878787',
  selWidth: 0,
})

/** 一次性 Z 板（ease2-zoffset）定稿配色：在工作台按用户这次调好的参数固化 */
const EASE2_Z_LIGHT: ThemeOptions = {
  ...Z_LIGHT,
  markFill: '#e6e6e6',
  barFill: '#f0f0f0',
}
const EASE2_Z_DARK: ThemeOptions = {
  ...Z_DARK,
  markFill: '#262626',
  barFill: '#3b3b3b',
  selStroke: '#878787',
}

/** 板名（STL 名 / 产物名）→ 主软件里它属于哪一族配色 */
export function appFamilyOf(model: string): AppFamily {
  const m = model.toLowerCase()
  if (/ease1|precise|xy/.test(m)) return 'precise'
  return 'zoffset'
}

export function appPaletteOf(model: string, dark: boolean): ThemeOptions {
  const m = model.toLowerCase()
  if (m.includes('ease2') || m.includes('zoffset-calibration-v2')) {
    return { ...(dark ? EASE2_Z_DARK : EASE2_Z_LIGHT) }
  }
  const fam = appFamilyOf(model)
  if (fam === 'precise') return { ...(dark ? XY_DARK : XY_LIGHT) }
  return { ...(dark ? Z_DARK : Z_LIGHT) }
}
