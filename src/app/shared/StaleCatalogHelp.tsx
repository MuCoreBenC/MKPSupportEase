/*
 * 交付校验失败时**内容区那一块说明**（判据在 `staleCatalog.ts`）。
 *
 * 标题格管"出了什么事"，内容区这一块说明实际情况：云端可能只发了新文件、
 * 哈希值没跟着更新，导致文件与校验码对不上。颜色用琥珀警示色。
 * 摆放位置由调用方定（都在模态框内容区那句状态下面）。
 */

import { useT } from '../../i18n'
import s from './StaleCatalogHelp.module.css'

/** 说明实际成因的一块，不摆 SHA / revision —— 那些住在后端 `detail` 与日志里。 */
export function StaleCatalogHelp() {
  const tr = useT()
  return (
    <div className={s.help}>
      <span className={s.title}>{tr('catalog.stale.title')}</span>
      <span className={s.body}>{tr('catalog.stale.body')}</span>
    </div>
  )
}
