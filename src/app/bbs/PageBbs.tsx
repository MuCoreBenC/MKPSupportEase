/*
 * 工艺页（路由 id 仍为 `bbs`）—— 页面壳。
 *
 * 当前为占位空态：工具条保留置顶与小窗两枚开关，主区显示后续功能说明。
 * 深浅跟随应用主题（useIsDark），不另起一套主题开关。
 */

import { useIsDark } from '../state/appState'
import type { Density } from '../../hooks/useDensity'
import { useT } from '../../i18n'
import WindowGadgets from './WindowGadgets'
import s from './PageBbs.module.css'

export default function PageBbs({ density }: { density: Density }) {
  const tr = useT()
  const light = !useIsDark()

  return (
    <div className={s.page} data-density={density} data-theme={light ? 'light' : 'dark'}>
      <div className={s.bar}>
        <span className={s.name}>{tr('bbs.page.title')}</span>
        <WindowGadgets />
      </div>
      <div className={s.body}>
        <p className={s.blank}>{tr('bbs.placeholder')}</p>
      </div>
    </div>
  )
}
