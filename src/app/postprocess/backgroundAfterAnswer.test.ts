import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

import type { PostProcessRun } from '../../api/contract'
import {
  postProcessQuestionKey,
  questionAnsweredFor,
  questionOpenFor,
} from './usePostProcessRun'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..')
const read = (file: string): string => readFileSync(resolve(ROOT, file), 'utf8')

const runWithQuestion = {
  question: {
    questionKind: 'tower-relocation',
    text: '挪塔？',
    deadlineUnixMs: 1000,
  },
} as PostProcessRun

describe('已作答但钩子尚未清 question 时点后台运行', () => {
  it('标记已作答后 questionOpen=false、questionAnswered=true，允许收起后台', () => {
    const key = postProcessQuestionKey(runWithQuestion.question!)
    expect(questionOpenFor(runWithQuestion, null)).toBe(true)
    expect(questionAnsweredFor(runWithQuestion, null)).toBe(false)
    expect(questionOpenFor(runWithQuestion, key)).toBe(false)
    expect(questionAnsweredFor(runWithQuestion, key)).toBe(true)
    // 换了下一问就重新变回待回答
    const next = {
      ...runWithQuestion,
      question: {
        questionKind: 'tower-relocation',
        text: '下一问',
        deadlineUnixMs: 2000,
      },
    } as PostProcessRun
    expect(questionOpenFor(next, key)).toBe(true)
    expect(questionAnsweredFor(next, key)).toBe(false)
  })

  it('提交答复会打标记；后台运行不再被旧问句挡住', () => {
    const modal = read('src/app/postprocess/PostProcessModal.tsx')
    expect(modal).toContain('view.markQuestionAnswered?.()')
    expect(modal).toContain('view.questionAnswered !== true')
    expect(modal).toContain('closeWithMorph(target, fallback)')
    const hook = read('src/app/postprocess/usePostProcessRun.ts')
    expect(hook).toContain('answeredQuestionKey')
    expect(hook).toContain('markQuestionAnswered')
    expect(hook).toContain('questionOpenFor(run, answeredQuestionKey)')
    expect(hook).toContain('questionAnsweredFor(run, answeredQuestionKey)')
  })
})
