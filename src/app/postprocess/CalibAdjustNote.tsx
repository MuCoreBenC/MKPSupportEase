/*
 * X 校准结果的「说明」页：显示本次所选精度、格子布局/预留，以及以中间为 0 点
 * 向左右逐格错开的偏移。信息页保持左右各 4 行，不在这里额外加行。
 */
import { useT } from '../../i18n'
import type { CalibAdjustNotice } from '../../api/contract'
import s from './CalibAdjustNote.module.css'

const trim = (v: number): string => String(Number(v.toFixed(4)))

const offsetsText = (count: number, step: number): string => {
  const out: string[] = []
  for (let i = 1; i <= count; i++) out.push(trim(i * step))
  return out.join(' / ')
}

export default function CalibAdjustNote({ notice }: { notice: CalibAdjustNotice }) {
  const tr = useT()
  if (notice.kind !== 'rectGlue') return null
  const centerIdx = (notice.slots - 1) / 2
  const leftSlots = Math.ceil(centerIdx)
  const rightSlotsAll = notice.slots - 1 - leftSlots
  const rightSlotsActive = rightSlotsAll - (notice.reservedRight ? 1 : 0)
  const reservedSlot = notice.slots
  const reservedOffset =
    notice.reservedOffset ?? (notice.reservedRight ? rightSlotsAll * notice.precision : 0)
  return (
    <div className={s.note}>
      <div className={s.top}>
        <p className={s.head}>
          {tr('postproc.calibAdjust.title', { precision: trim(notice.precision) })}
        </p>
        <p className={s.body}>
          {tr('postproc.calibAdjust.align', {
            cx: trim(notice.centerX),
            cy: trim(notice.centerY),
            spacing: trim(notice.spacing),
          })}
        </p>
      </div>
      <div className={s.rows}>
        <div className={s.row}>
          <span className={s.label}>{tr('postproc.calibAdjust.leftLabel')}</span>
          <b className={s.value}>{offsetsText(leftSlots, notice.precision)} mm</b>
        </div>
        <div className={s.row}>
          <span className={s.label}>{tr('postproc.calibAdjust.rightLabel')}</span>
          <b className={s.value}>{offsetsText(rightSlotsActive, notice.precision)} mm</b>
        </div>
        <div className={s.row}>
          <span className={s.label}>{tr('postproc.calibAdjust.layoutLabel')}</span>
          <b className={s.value}>
            {tr('postproc.calibAdjust.layoutValue', {
              slots: String(notice.slots),
              active: String(notice.activeCount),
              left: String(leftSlots),
              right: String(rightSlotsAll),
            })}
          </b>
        </div>
      </div>
      {notice.reservedRight && (
        <p className={s.reserved}>
          {tr('postproc.calibAdjust.reserved', {
            slot: String(reservedSlot),
            offset: trim(reservedOffset),
          })}
        </p>
      )}
    </div>
  )
}
