/*
 * 支撑设置预检的「说明」页：只消费内核事实，每行写出当前值 → 建议值（含教程入口在页脚）。
 */

import { useT } from '../../i18n'
import type { SupportSettingsFacts } from '../../api/contract'
import s from './SupportSettingsNote.module.css'

interface Row {
  key: string
  label: string
  from: string
  to: string
  tone: 'danger' | 'warn' | null
}

export default function SupportSettingsNote({ facts }: { facts: SupportSettingsFacts }) {
  const tr = useT()
  const rows: Row[] = []

  if (facts.contactRegionOnly === true && facts.interfaceTopLayers != null && facts.interfaceTopLayers <= 2) {
    rows.push({
      key: 'layers',
      label: tr('postproc.support.topLayers'),
      from: tr('postproc.support.valueLayers', { n: facts.interfaceTopLayers }),
      to: tr('postproc.support.suggestLayers'),
      tone: facts.interfaceTopLayers <= 1 ? 'danger' : 'warn',
    })
  }
  if (facts.topZDistance != null && facts.topZDistance !== 0) {
    rows.push({
      key: 'topZ',
      label: tr('postproc.support.topZDistance'),
      from: tr('postproc.support.valueMm', { value: facts.topZDistance }),
      to: tr('postproc.support.valueMm', { value: 0 }),
      tone: 'warn',
    })
  }
  if (facts.interfaceSpacing != null && facts.interfaceSpacing !== 0) {
    rows.push({
      key: 'spacing',
      label: tr('postproc.support.interfaceSpacing'),
      from: tr('postproc.support.valueMm', { value: facts.interfaceSpacing }),
      to: tr('postproc.support.valueMm', { value: 0 }),
      tone: 'warn',
    })
  }

  return (
    <div className={s.note}>
      {/* 只命中层数这一条时多补一句上下文，命中多条时保持紧凑 */}
      {rows.length === 1 && rows[0].key === 'layers' && (
        <p className={s.line}>{tr('postproc.support.noteLayersWhy')}</p>
      )}
      {rows.map((row) => (
        <p key={row.key} className={s.line}>
          {row.label}{' '}
          <span className={row.tone === 'danger' ? s.dangerVal : row.tone === 'warn' ? s.warnVal : undefined}>
            {row.from}
          </span>
          {' → '}
          {row.to}
        </p>
      ))}
      <p className={s.line}>{tr('postproc.support.noteFind')}</p>
    </div>
  )
}
