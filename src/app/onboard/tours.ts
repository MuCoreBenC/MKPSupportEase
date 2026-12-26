/*
 * **引导注册表**（全站唯一一处）。
 *
 * 加一趟引导：在这张表里加一条 + 给目标挂 `data-tour="<anchor>"`。
 * 页面里不写"第几步指哪儿"，渲染与推进全在 `TourLayer`。
 *
 * # 现有这一趟
 *
 *   ① 首页第三步 / 第四步校准卡右上的「打开模型」
 *   ② 「打开模型」框里「用哪个打开」那颗下拉：先选切片器
 *   ③ 框页脚的「从云端获取」（下载后会直接打开；想先改切片器先做②）
 *   ④ 左上角悬浮的「教程」入口
 *
 * ②③的锚点只在那扇框开着的时候存在 ⇒ 框一关提示自己就没了，再打开又回来
 * （步骤进度不丢，见 `TourLayer`）。④的锚点在开关打开时常驻。
 */
import type { TourDef } from './types'

export const TOURS: readonly TourDef[] = [
  {
    id: 'calib-model',
    steps: [
      /* 卡片右上角那颗：下方就是卡片台面，摆下方不压预设 pill */
      { anchor: 'calib-open-model', text: 'onboard.calib.open', advance: 'click', side: 'bottom' },
      /*
       * 框身里「用哪个打开」下拉：点开就换切片器（右侧是框外空白，摆右边不压框内内容）。
       * 点它推进到下一步，下拉菜单由 FieldLayer（90）盖过引导层（89）。
       */
      { anchor: 'open-model-slicer', text: 'onboard.calib.slicer', advance: 'click', side: 'right' },
      /*
       * 模态框页脚那颗：放它下面（框外下方空白），不压框身里的下拉与说明。
       * 已缓存 / 还没下载是两句话（宿主把状态写在 `data-tour-variant` 上）。
       */
      {
        anchor: 'open-model-cloud',
        text: 'onboard.calib.cloud',
        advance: 'click',
        side: 'bottom',
        variants: { cached: 'onboard.calib.cloudCached' },
      },
      /* 底部按钮栏里复制脚本右边那颗：提示贴在它上方 */
      { anchor: 'open-postproc-guide', text: 'onboard.calib.guide', advance: 'click', side: 'top' },
    ],
  },
]
