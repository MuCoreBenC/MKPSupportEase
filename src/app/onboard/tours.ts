/*
 * **引导注册表**（全站唯一一处）。
 *
 * 加一趟引导：在这张表里加一条 + 给目标挂 `data-tour="<anchor>"`。
 * 页面里不写"第几步指哪儿"，渲染与推进全在 `TourLayer`。
 *
 * # 现有这一趟（2026-11-30 作者要的）
 *
 *   ① 首页第三步 / 第四步校准卡右上的「打开模型」
 *   ② 那一扇「打开模型」框页脚的「从云端获取」
 *   ③ 左上角悬浮的「教程」入口
 *
 * ②的锚点只在那扇框开着的时候存在 ⇒ 框一关提示自己就没了，再打开又回来
 * （步骤进度不丢，见 `TourLayer`）。③的锚点在开关打开时常驻。
 */
import type { TourDef } from './types'

export const TOURS: readonly TourDef[] = [
  {
    id: 'calib-model',
    steps: [
      /* 卡片右上角那颗：下方就是卡片台面，摆下方不压预设 pill */
      { anchor: 'calib-open-model', text: 'onboard.calib.open', advance: 'click', side: 'bottom' },
      /*
       * 模态框页脚那颗：下方只剩框外一条边，摆上方（框身里）才不压旁边那颗按钮。
       * 已缓存 / 还没下载是两句话（宿主把状态写在 `data-tour-variant` 上）。
       */
      {
        anchor: 'open-model-cloud',
        text: 'onboard.calib.cloud',
        advance: 'click',
        side: 'top',
        variants: { cached: 'onboard.calib.cloudCached' },
      },
      /* 底部按钮栏里复制脚本右边那颗：提示贴在它上方 */
      { anchor: 'open-postproc-guide', text: 'onboard.calib.guide', advance: 'click', side: 'top' },
    ],
  },
]
