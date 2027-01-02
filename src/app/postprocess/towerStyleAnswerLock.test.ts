import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..')
const read = (file: string): string => readFileSync(resolve(ROOT, file), 'utf8')

describe('塔样式提问点强制继续后立即锁定选择切换器', () => {
  it('实时说明页在已作答或保存预设期间立即 disabled', () => {
    const modal = read('src/app/postprocess/PostProcessModal.tsx')
    expect(modal).toContain('const answeringTowerStyle =')
    expect(modal).toContain('const towerNoteLocked = answeringTowerStyle || towerSavingKey !== null')
    expect(modal).toContain('if (towerNoteLocked) return')
    expect(modal).toContain('disabled={towerNoteLocked}')
    expect(modal).toContain('disabled={busy || towerNoteLocked}')
    const note = read('src/app/postprocess/TowerStyleNoticeNote.tsx')
    expect(note).toContain('disabled: disabledProp = false')
    expect(note).toContain('const disabled = disabledProp === true || savingKey !== null')
    const matrix = read('src/app/postprocess/questionMatrix.tsx')
    expect(matrix).toContain('towerLocked?: boolean')
    expect(matrix).toContain('disabled={ctx.towerLocked === true}')
  })

  it('禁用后的切换器与页脚选项呈虚线不可点样式', () => {
    const css = read('src/app/postprocess/PostProcessModal.module.css')
    expect(css).toContain('.footChoices .choiceBtn:disabled')
    expect(css).toContain('border-style: dashed')
    const seg = read('src/components/field/SegmentedField.module.css')
    expect(seg).toContain('border: 1px dashed')
    expect(seg).toContain('cursor: not-allowed')
  })
})
