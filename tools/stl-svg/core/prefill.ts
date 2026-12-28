/**
 * 首批模型的预填文案。中心与尺寸是实测跑出来的：
 *   node scripts/stl-to-svg.mjs "ZOffset Calibration.stl" --dump-runs
 * 匹配靠 textruns.applyPatches 的「中心 + 尺寸就近」，参数微调后依然认得回来。
 * 工作台导出的 config.texts 优先级高于这里。
 */
import type { TextPatch } from './types.ts'

const label = (cx: number, cy: number, w: number, h: number, text: string): TextPatch => ({
  match: { center: [cx, cy], size: [w, h] },
  text,
  anchor: 'middle',
})

const line = (cx: number, cy: number, w: number, h: number, text: string): TextPatch => ({
  match: { center: [cx, cy], size: [w, h] },
  text,
  anchor: 'start',
})

export const PREFILL: Record<string, TextPatch[]> = {
  'zoffset-calibration': [
    line(
      70.82,
      4.66,
      119.2,
      2.89,
      '*听到音乐后开始观察。观察到完美的涂胶平面后，你有10秒钟的时间终止打印（不得暂停）',
    ),
    label(13.14, 23.99, 3.56, 2.07, '+.5'),
    label(23.77, 23.98, 3.66, 2.1, '+.4'),
    label(34.28, 24.02, 3.49, 2.01, '+.3'),
    label(45.78, 24.0, 3.64, 2.05, '+.2'),
    label(56.95, 23.99, 3.14, 2.07, '+.1'),
    label(68.22, 23.98, 1.32, 2.1, '0'),
    label(78.64, 23.99, 2.41, 2.07, '-.1'),
    label(89.53, 24.0, 2.91, 2.05, '-.2'),
    label(100.93, 24.02, 2.75, 2.01, '-.3'),
    label(111.65, 23.98, 2.92, 2.1, '-.4'),
    label(122.24, 23.99, 2.82, 2.07, '-.5'),
    line(
      69.25,
      29.88,
      116.07,
      2.89,
      '*结束测试后，请将喷嘴笔尖高度差加上（减去）对应平面上的数字。+为加上，-为减去。',
    ),
  ],
  'precise-calibration': [
    label(16.54, 2.2, 2.42, 2.74, 'Y'),
    line(38.01, 7.25, 30.92, 2.16, '*这是MKPSupport XY精调校准程序'),
    line(37.95, 11.11, 30.81, 1.87, '*找到与笔尖完全重合的横线和纵线'),
    line(37.87, 15.27, 30.64, 2.16, '*它们是中央0线正(负)数侧第m根线'),
    line(37.57, 19.14, 30.05, 1.91, '*mX0.2=偏移值（是负数侧加负号）'),
    line(30.28, 23.18, 15.48, 1.9, '*加到原偏移值上，'),
    line(46.52, 23.16, 13.52, 1.85, '保存后再次打印'),
    line(37.95, 27.19, 30.82, 1.91, '*不要开裙边，也不要修复这个模型'),
    label(51.24, 37.65, 2.83, 2.74, 'X'),
    label(23.77, 53.25, 5.62, 1.85, '←负数'),
    label(33.33, 53.33, 0.88, 1.4, '0'),
    label(43.44, 53.25, 5.62, 1.85, '正数→'),
  ],
}
