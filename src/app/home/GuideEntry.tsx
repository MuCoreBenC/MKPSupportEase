/*
 * 教程入口（2026-12-09 起固定在底部「复制脚本」右边）。
 *
 * # 位置为什么变了
 *
 * 原来是左上角一枚可拖的悬浮绿钮：上边距按窗高成比例，拖动还会记位置 ——
 * 作者说它「总是在变位置」，要固定在复制脚本右边。现在它只是 CardFrame
 * 左下角那一组里的一颗胶囊，跟着那排按钮走，不参与拖动、不记坐标。
 *
 * # 只在校准那几页
 *
 * 由调用方传 `visible`（Z / XY / 测试模型三页）决定要不要摆这一格。
 * 弹窗本体常驻挂载：换页时胶囊收起，但已经开着的教程框不跟着关。
 *
 * # 引导的最后一站
 *
 * `data-tour="open-postproc-guide"` 由胶囊上的 `tour` 字段提供，点开教程框
 * 这趟引导就算走完。
 */

import { useMemo, useState, type ReactNode } from 'react'

import { useLocale, useT } from '../../i18n'
import TutorialModal from '../guide/TutorialModal'
import {
  localizeTutorial,
  tutorialById,
  tutorialFigures,
} from '../guide/tutorials'
import type { Capsule } from './CardFrame'
import { useCatalog } from './useCatalog'

/** 客户端按 id 取的那一条教程（源 `presets/tutorials.toml`） */
const POSTPROC_TUTORIAL_ID = 'postproc'

export function useGuideEntry(visible: boolean): { capsule: Capsule | null; modal: ReactNode } {
  const tr = useT()
  const locale = useLocale()
  const [open, setOpen] = useState(false)
  const catalog = useCatalog()
  const tutorial = tutorialById(catalog.tutorials, POSTPROC_TUTORIAL_ID)

  const capsule = useMemo<Capsule | null>(
    () =>
      visible && tutorial !== null
        ? {
            label: tr('home.guideEntry'),
            title: tr('home.guideEntry.tip'),
            tour: 'open-postproc-guide',
            onClick: () => setOpen(true),
          }
        : null,
    [visible, tr, tutorial],
  )

  const view = tutorial === null ? null : localizeTutorial(tutorial, locale)
  const modal =
    tutorial === null || view === null ? null : (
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
        onClose={() => setOpen(false)}
      />
    )

  return { capsule, modal }
}
