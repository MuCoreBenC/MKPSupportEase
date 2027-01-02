/*
 * 耗材情形那一问 / 那份归档的「说明」页。
 * 只消费内核事实：支撑/筏层界面槽单列一行，再列实际用到的槽；教程入口在页脚。
 */

import { useT } from '../../i18n'
import type { MaterialFacts } from '../../api/contract'
import s from './MaterialMismatchNote.module.css'

export default function MaterialMismatchNote({ facts }: { facts: MaterialFacts }) {
  const tr = useT()
  const interfaceOff = facts.interfaceSlot == null || facts.interfaceSlot === 0
  const interfaceSlot = facts.slots.find((slot) => slot.slot === facts.interfaceSlot)
  const interfaceName = interfaceSlot?.profileName || interfaceSlot?.materialType || tr('postproc.material.unknown')
  const interfaceLine = interfaceOff
    ? tr('postproc.material.interfaceOff')
    : `${tr('postproc.material.interfaceSlot')} ${tr('postproc.material.filament')} ${facts.interfaceSlot} ${interfaceName}`

  return (
    <div className={s.note}>
      <p className={s.detail}>
        {tr('postproc.material.factsLabel')}
        <br />
        {interfaceLine}
        {facts.slots.length > 0 && (
          <>
            <br />
            {facts.slots.map((slot) =>
              `${tr('postproc.material.filament')} ${slot.slot} ${slot.profileName || slot.materialType || tr('postproc.material.unknown')}`,
            ).join('\n')}
          </>
        )}
      </p>
      <p className={s.line}>{tr('postproc.material.noteFind')}</p>
    </div>
  )
}
