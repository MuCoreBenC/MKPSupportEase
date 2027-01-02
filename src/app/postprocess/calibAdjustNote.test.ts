import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..')
const read = (file: string): string => readFileSync(resolve(ROOT, file), 'utf8')

describe('X 校准精度说明（说明页，不进信息页）', () => {
  it('信息页不再新增校准调整行；说明页组件由模态框挂载', () => {
    const modal = read('src/app/postprocess/PostProcessModal.tsx')
    expect(modal).not.toContain('postproc.facts.calibAdjust')
    expect(modal).toContain("import CalibAdjustNote from './CalibAdjustNote'")
    expect(modal).toContain('<CalibAdjustNote notice={calibAdjustNote} />')
    expect(modal).toContain('calibAdjustKey !== \'\'')
    const doneGroup = modal.slice(modal.indexOf('function doneGroup'), modal.indexOf('function baseGroup'))
    expect(doneGroup).not.toContain('calibAdjust')
  })

  it('V6 粗略校准 Z 偏移二选一问句有标题与按钮选项（通用 choices 路径）', () => {
    const modal = read('src/app/postprocess/PostProcessModal.tsx')
    expect(modal).toContain("run.question.questionKind === 'v6-z-calibration'")
    const matrix = read('src/app/postprocess/questionMatrix.tsx')
    expect(matrix).toContain("kind: 'v6-z-calibration'")
    expect(matrix).toContain('postproc.ask.v6ZCalibTitle')
  })

  it('说明页标题与中位锚点两行紧贴、不画中间分隔线（少占高度避免滚动）', () => {
    const tsx = read('src/app/postprocess/CalibAdjustNote.tsx')
    expect(tsx).toContain('<div className={s.top}>')
    const css = read('src/app/postprocess/CalibAdjustNote.module.css')
    expect(css).toContain('.top {')
    expect(css).not.toContain('border-top: 1px solid var(--line)')
    expect(css).not.toContain('border-bottom: 1px solid var(--line);\n  color: var(--text-1)')
    expect(css).toContain('.row:last-child')
  })

  it('四语言都有说明页文案且旧信息页键已移除', () => {
    for (const loc of ['zh-CN', 'zh-TW', 'en', 'ja']) {
      const s = read(`src/i18n/${loc}.ts`)
      expect(s).toContain("'postproc.calibAdjust.title'")
      expect(s).toContain("'postproc.calibAdjust.align'")
      expect(s).toContain("'postproc.calibAdjust.leftLabel'")
      expect(s).toContain("'postproc.calibAdjust.rightLabel'")
      expect(s).toContain("'postproc.calibAdjust.layoutValue'")
      expect(s).toContain("'postproc.calibAdjust.reserved'")
      expect(s).toContain("'postproc.choice.confirm'")
      expect(s).toContain("'postproc.v6ZCalib.groupLabel'")
      expect(s).toContain("'postproc.v6ZCalib.hint'")
      expect(s).not.toContain('postproc.facts.calibAdjust')
    }
  })

  it('V6 粗略校准 Z 二选一问句：中间是说明页 radiogroup + 页脚终止/确认，支持键盘', () => {
    const modal = read('src/app/postprocess/PostProcessModal.tsx')
    expect(modal).toContain("import XPrecisionChooser from './XPrecisionChooser'")
    expect(modal).toContain('isAskingPrecision')
    expect(modal).toContain('<XPrecisionChooser')
    expect(modal).toContain("answer('stop')")
    expect(modal).toContain("tr('postproc.choice.confirm')")
    expect(modal).toContain("precisionChoiceId")
    const chooser = read('src/app/postprocess/XPrecisionChooser.tsx')
    expect(chooser).toContain('role="radiogroup"')
    expect(chooser).toContain('role="radio"')
    expect(chooser).toContain('aria-checked={selected}')
    expect(chooser).toContain('tabIndex={selected ? 0 : -1}')
    expect(chooser).toContain('e.stopPropagation()')
    expect(chooser).toContain("case 'Enter':")
    expect(chooser).toContain("case ' ':")
    expect(chooser).toContain('refs.current[id]?.focus')
    const nav = read('src/app/postprocess/choiceNav.ts')
    expect(nav).toContain("case 'ArrowDown':")
    expect(nav).toContain("case 'ArrowLeft':")
    expect(nav).toContain("case 'ArrowRight':")
    expect(nav).toContain("case 'ArrowUp':")
    const css = read('src/app/postprocess/XPrecisionChooser.module.css')
    expect(css).toContain(':focus-visible')
    expect(css).toContain('box-shadow: inset 0 0 0 2px var(--accent-deep)')
  })
})
