import { describe, expect, it } from 'vitest'

import type { PostProcessQuestion } from '../../api/contract'
import type { StringKey, Tr } from '../../i18n'
import {
  QUESTION_MATRIX,
  QUESTION_MATRIX_KINDS,
  answerLabelOf,
  buildQuestionMatrix,
  questionMatrixEntry,
  toneOf,
} from './questionMatrix'
import type { QuestionMatrixContext, QuestionMatrixEntry } from './questionMatrix'

const tr: Tr = (key, vars) => {
  const text = key as StringKey
  if (vars === undefined) return text
  return `${text}:${Object.values(vars).join(',')}`
}

const context = (overrides: Partial<QuestionMatrixContext> = {}): QuestionMatrixContext => ({
  tr,
  materialFacts: null,
  supportSettings: null,
  towerStyle: 'cross',
  towerValues: {},
  towerDirty: false,
  towerSavingKey: null,
  towerErrorText: null,
  towerEditable: false,
  txnRecord: null,
  txnCompactRecord: null,
  ...overrides,
})

const question = (questionKind: string, choices?: PostProcessQuestion['choices']): PostProcessQuestion => ({
  questionKind,
  text: '测试提问',
  deadlineUnixMs: 1,
  choices,
})

describe('questionMatrix', () => {
  it('covers every known backend question kind', () => {
    const known = [
      'machine-mismatch',
      'calibration-not-a-model',
      'calibration-mode',
      'v6-z-calibration',
      'debug-plan',
      'tower-relocation',
      'no-sparse-tower',
      'material-notice',
      'support-notice',
      'tower-style-notice',
    ]
    expect([...QUESTION_MATRIX_KINDS].sort()).toEqual([...known].sort())
    for (const kind of known) {
      expect(questionMatrixEntry(kind).kind).toBe(kind)
    }
  })

  it('routes dynamic tone by facts', () => {
    const entry = questionMatrixEntry('material-notice')
    expect(toneOf(entry, context({ materialFacts: { notice: 'RaftMismatch' } as never }))).toBe(
      'danger',
    )
    expect(toneOf(entry, context({ materialFacts: { notice: 'Other' } as never }))).toBe('warn')
  })

  it('uses a new table row automatically without touching modal branches', () => {
    const future: QuestionMatrixEntry = {
      kind: 'future-question',
      titleKey: 'postproc.ask.towerTitle',
      tone: 'ask',
      glyph: 'spark',
      livePage: 'supportNote',
      keepLabelKey: 'postproc.choice.keep',
      historyBody: () => null,
    }
    const lookup = buildQuestionMatrix([...QUESTION_MATRIX, future])
    expect(lookup('future-question')).toBe(future)
    expect(lookup('future-question').livePage).toBe('supportNote')
    expect(lookup('future-question').tone).toBe('ask')
    expect(toneOf(lookup('unregistered'), context())).toBe('warn')
    expect(lookup('unregistered').livePage).toBe('note')
  })

  it('records answer labels through table overrides and generic fallback', () => {
    const force = question('tower-style-notice', [
      { id: 'force-print', label: '强制继续', accent: true },
    ])
    expect(
      answerLabelOf(
        questionMatrixEntry('tower-style-notice'),
        context({ towerStyle: 'slicer' }),
        force,
        'force-print',
      ),
    ).toBe('postproc.choice.continue')
    expect(
      answerLabelOf(
        questionMatrixEntry('tower-style-notice'),
        context({ towerStyle: 'cross' }),
        force,
        'force-print',
      ),
    ).toBe('强制继续')

    expect(
      answerLabelOf(
        questionMatrixEntry('debug-plan'),
        context(),
        question('debug-plan'),
        'keep',
      ),
    ).toBe('postproc.choice.debugKeep')
    expect(
      answerLabelOf(questionMatrixEntry('future-question'), context(), question('future-question'), 'keep'),
    ).toBe('postproc.choice.keep')
    expect(
      answerLabelOf(
        questionMatrixEntry('future-question'),
        context(),
        question('future-question'),
        'stop',
      ),
    ).toBe('postproc.choice.stop')
  })
})
