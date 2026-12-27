import { describe, expect, it } from 'vitest'

import { errorBrief } from './errors'
import type { AppError } from './contract'

function appError(message: string, messageCode?: string): AppError {
  return {
    code: 'NOT_SUPPORTED',
    message,
    traceId: '-',
    ...(messageCode === undefined ? {} : { messageCode }),
  }
}

describe('errorBrief', () => {
  it('剥掉全角括号的长码，只留下人话', () => {
    expect(
      errorBrief(appError('切片器配置：云端无可用版本（E_CATALOG_RELEASE_UNAVAILABLE_001）', 'E_CATALOG_RELEASE_UNAVAILABLE_001')),
    ).toBe('切片器配置：云端无可用版本')
  })

  it('半角括号也剥掉（IPC 包装层两处拼法）', () => {
    expect(
      errorBrief(appError('切片器配置：云端无可用版本 (E_CATALOG_RELEASE_UNAVAILABLE_001)', 'E_CATALOG_RELEASE_UNAVAILABLE_001')),
    ).toBe('切片器配置：云端无可用版本')
  })

  it('尾注对不上就不猜，原样返回', () => {
    expect(
      errorBrief(appError('切片器配置：云端无可用版本', 'E_CATALOG_RELEASE_UNAVAILABLE_001')),
    ).toBe('切片器配置：云端无可用版本')
  })

  it('没有 messageCode 就走 errorText', () => {
    expect(errorBrief(appError('出了点问题'))).toBe('出了点问题')
    expect(errorBrief(new Error('前端自己抛的'))).toBe('前端自己抛的')
  })
})
