/*
 * 工艺页（路由 id 仍为 `bbs`）—— 页面壳。
 *
 * 无顶栏：置顶/小窗两枚开关固定在右上角，正文区是「支撑设置教程」（ProcessGuide）。
 * 深浅跟随应用主题（useIsDark），不另起一套主题开关。
 */

import { useIsDark } from '../state/appState'
import type { Density } from '../../hooks/useDensity'
import ProcessGuide from './ProcessGuide'
import WindowGadgets from './WindowGadgets'
import s from './PageBbs.module.css'

export default function PageBbs({ density }: { density: Density }) {
  const light = !useIsDark()

  return (
    <div className={s.page} data-density={density} data-theme={light ? 'light' : 'dark'}>
      <div className={s.gadgetsDock}>
        <WindowGadgets />
      </div>
      <div className={s.body}>
        <ProcessGuide />
      </div>
    </div>
  )
}
