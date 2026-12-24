/*
 * 校准件较旧那一屏的「说明」页。
 * 这次后处理本身是成功的，只是命中的是本机历史 / 出厂旧档表，不是云端最新那份 3MF。
 * 排版：首句浅底竖线 + 正文 + 分隔线下的档表日期 + 句尾胶囊按钮（见同目录 CSS）。
 */
import { useT } from '../../i18n'
import type { CalibTableNotice } from '../../api/contract'
import s from './CalibOldNote.module.css'

export default function CalibOldNote({
  notice,
  onGoCalib,
}: {
  notice: CalibTableNotice
  onGoCalib?: () => void
}) {
  const tr = useT()
  return (
    <div className={s.note}>
      <p className={s.head}>{tr('postproc.calibOld.title')}</p>
      <p className={s.body}>{tr('postproc.calibOld.body')}</p>
      {notice.matchedDateLabel != null && (
        <p className={s.meta}>{tr('postproc.calibOld.matched', { date: notice.matchedDateLabel })}</p>
      )}
      {onGoCalib !== undefined && (
        <button type="button" className={s.goCalib} onClick={onGoCalib}>
          {tr('postproc.calibOld.goCalib')}
        </button>
      )}
    </div>
  )
}
