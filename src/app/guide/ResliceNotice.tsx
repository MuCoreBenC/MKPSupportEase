/*
 * **保存成功之后那一句提示**：「参数存好了，切片器不会自己知道 —— 要重新切片才生效」。
 *
 * 切片器那份参数里没有 MKP 这些字段（XYZ 偏移、涂胶…），它**不会**因为我们改了
 * 就把上一次的切片作废 —— 于是「切片」按钮不给点，用户只觉得"改完没反应"。
 * 这条链我们改不动（没有外部入口，见 `docs/INVESTIGATION-BBS-INVALIDATE.md` §5/§7），
 * 这里把那一步说清楚，并给一扇图片教程框指路。
 *
 * # 两颗按钮 + 一个「不再显示」
 *
 * - 「查看教程」：打开图片教程框，按图 + 编号步骤讲一遍怎么回切片器重切；
 * - 「关闭」：这次不问了；
 * - 「不再显示」：勾上 = **以后保存不再弹这一屏**。它与设置页「引导」那一格
 *   写同一个键（`app/guide/guidesPref`）—— 一处关、处处关；参数页与校准页共用。
 *
 * 「不再显示」按**设置开关**的口径：勾上**立即写盘**。带着勾点 × / Esc 收屏也照样算数。
 */

import { useState } from 'react'

import { Modal } from '../../components/modal'
import { useLocale, useT } from '../../i18n'
/* 勾选共用件：全站同一套墨色勾 */
import { Check } from '../../components/check'
import { useCatalog } from '../home/useCatalog'
import { useGuidesPref } from './guidesPref'
import TutorialModal from './TutorialModal'
import { localizeTutorial, tutorialById, tutorialFigures } from './tutorials'
import s from './ResliceNotice.module.css'

/** 保存后这一屏对应的教程 id（源 `presets/tutorials.toml`） */
const RESLICE_TUTORIAL_ID = 'reslice'

export default function ResliceNotice({
  open,
  onClose,
  host = null,
}: {
  open: boolean
  onClose: () => void
  /**
   * 遮罩挂到哪一层。嵌在「修改参数」全屏框里时，宿主给外层内容区（参数框的兄弟节点），
   * 幕才铺满顶栏以下整块、不被框的圆角裁住；不传就原地渲染，供校准页那类无外壳的页面用。
   */
  host?: HTMLElement | null
}) {
  const tr = useT()
  const locale = useLocale()
  const [tutorialOpen, setTutorialOpen] = useState(false)
  const catalog = useCatalog()
  const tutorial = tutorialById(catalog.tutorials, RESLICE_TUTORIAL_ID)
  const view = tutorial === null ? null : localizeTutorial(tutorial, locale)
  /*
   * 「不再显示」与设置页「引导」同一格。勾上立即写盘，
   * 带着勾点 × / Esc 收屏也算数（见模块头）。
   */
  const [showGuides, setShowGuides] = useGuidesPref()

  return (
    <>
      <Modal
        open={open}
        size="sm"
        host={host}
        title={tr('guide.savedTitle')}
        subtitle={tr('guide.savedSubtitle')}
        closeTitle={tr('guide.closeTitle')}
        onClose={onClose}
        footer={
          <>
            <button type="button" className={s.ghost} onClick={onClose}>
              {tr('guide.close')}
            </button>
            {tutorial !== null && view !== null && (
              <button type="button" className={s.primary} onClick={() => setTutorialOpen(true)}>
                {tr('guide.viewTutorial')}
              </button>
            )}
          </>
        }
      >
        <div className={s.body}>
          <p className={s.text}>
            {tr('guide.body1.pre')}
            <b>{tr('guide.body1.strong')}</b>
            {tr('guide.body1.post')}
          </p>
          <p className={s.text}>
            {tr('guide.body2.pre')}
            <b>{tr('guide.body2.strong')}</b>
            {tr('guide.body2.post')}
          </p>
          <Check
            className={s.check}
            checked={!showGuides}
            onChange={(v) => setShowGuides(!v)}
          >
            {tr('guide.dontShow')}
          </Check>
        </div>
      </Modal>
      {tutorial !== null && view !== null && (
        <TutorialModal
          open={tutorialOpen}
          tutorial={view}
          figures={tutorialFigures(
            tutorial,
            view,
            catalog.assets,
            catalog.catalogFiles,
            catalog.assetLqip,
          )}
          host={host}
          onClose={() => setTutorialOpen(false)}
        />
      )}
    </>
  )
}
