/*
 * 说明页页脚那颗「教程」小钮（与左下角翻页钮并排，同高同胶囊，绿色字）+ 教程模态框。
 * 只在说明页（耗材 / 支撑设置）处于当前页时由调用方摆出来。
 */

import { useState } from 'react'

import { useLocale, useT } from '../../i18n'
import { useCatalog } from '../home/useCatalog'
import { localizeTutorial, tutorialById, tutorialFigures } from '../guide/tutorials'
import TutorialModal from '../guide/TutorialModal'
import s from './NoteGuideButton.module.css'

export default function NoteGuideButton({ tutorialId }: { tutorialId: string }) {
  const tr = useT()
  const locale = useLocale()
  const catalog = useCatalog()
  const [open, setOpen] = useState(false)
  const tutorial = tutorialById(catalog.tutorials, tutorialId)
  const view = tutorial === null ? null : localizeTutorial(tutorial, locale)
  if (tutorial === null || view === null) return null
  return (
    <>
      <button
        type="button"
        className={s.guide}
        aria-label={tr('postproc.note.guideAria')}
        data-tip={tr('postproc.note.guideAria')}
        onClick={() => setOpen(true)}
      >
        {tr('postproc.note.guide')}
      </button>
      <TutorialModal
        open={open}
        tutorial={view}
        figures={tutorialFigures(
          tutorial,
          view,
          catalog.assets,
          catalog.catalogFiles,
          catalog.assetLqip,
        )}
        host={typeof document === 'undefined' ? null : document.body}
        nested
        onClose={() => setOpen(false)}
      />
    </>
  )
}
