/*
 * 耗材情形那一问 / 那份归档的「说明」页（文案待定稿）。
 * 只消费内核事实：阀层界面单列一行，再列实际用到的槽；认不出耗材就照实说未识别。
 */

import { useState } from 'react'

import { useT } from '../../i18n'
import type { MaterialFacts } from '../../api/contract'
import {
  MATERIAL_TUTORIAL,
  materialTutorialFigures,
} from '../guide/postprocTutorial'
import TutorialModal from '../guide/TutorialModal'
import s from './MaterialMismatchNote.module.css'

export default function MaterialMismatchNote({ facts }: { facts: MaterialFacts }) {
  const tr = useT()
  const [guideOpen, setGuideOpen] = useState(false)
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
      <p className={s.line}>{tr('postproc.material.noteRule')}</p>
      <p className={s.line}>{tr('postproc.material.noteFind')}</p>
      <button type="button" className={s.guideBtn} onClick={() => setGuideOpen(true)}>
        {tr('postproc.material.guide')}
      </button>
      <TutorialModal
        open={guideOpen}
        tutorial={MATERIAL_TUTORIAL}
        figures={materialTutorialFigures()}
        host={typeof document === 'undefined' ? null : document.body}
        onClose={() => setGuideOpen(false)}
      />
    </div>
  )
}
