import { describe, expect, it } from 'vitest'

import { planDraftWrites } from './draftWrite'

const savedValueOf = (key: string) => `saved:${key}`

describe('planDraftWrites —— 新增字段草稿写入 / 撤回白名单', () => {
  const fileKeys = new Set(['toolhead.offset.x'])
  const addedFields = new Set(['wiping.sparse_layer_off'])

  it('已有键：写入值不带插入白名单；回退成 undefined 写保存值', () => {
    expect(
      planDraftWrites({
        patch: { 'toolhead.offset.x': '-1.5' },
        addedFields,
        fileKeys,
        savedValueOf,
      }),
    ).toEqual({
      edits: [{ paramKey: 'toolhead.offset.x', value: '-1.5' }],
      allowInsertKeys: [],
      removeKeys: [],
    })

    expect(
      planDraftWrites({
        patch: { 'toolhead.offset.x': undefined },
        addedFields,
        fileKeys,
        savedValueOf,
      }),
    ).toEqual({
      edits: [{ paramKey: 'toolhead.offset.x', value: 'saved:toolhead.offset.x' }],
      allowInsertKeys: [],
      removeKeys: [],
    })
  })

  it('云端新增字段：写入时带插入白名单', () => {
    expect(
      planDraftWrites({
        patch: { 'wiping.sparse_layer_off': 'true' },
        addedFields,
        fileKeys,
        savedValueOf,
      }),
    ).toEqual({
      edits: [{ paramKey: 'wiping.sparse_layer_off', value: 'true' }],
      allowInsertKeys: ['wiping.sparse_layer_off'],
      removeKeys: [],
    })
  })

  it('云端新增字段回退 / 改回原值：撤回插入，不把兜底值写进草稿', () => {
    expect(
      planDraftWrites({
        patch: { 'wiping.sparse_layer_off': undefined },
        addedFields,
        fileKeys,
        savedValueOf,
      }),
    ).toEqual({
      edits: [],
      allowInsertKeys: ['wiping.sparse_layer_off'],
      removeKeys: ['wiping.sparse_layer_off'],
    })
  })

  it('新增字段已经写进文件（保存后重读）⇒ 按普通已有键处理', () => {
    const afterSave = new Set(['toolhead.offset.x', 'wiping.sparse_layer_off'])
    expect(
      planDraftWrites({
        patch: { 'wiping.sparse_layer_off': undefined },
        addedFields,
        fileKeys: afterSave,
        savedValueOf,
      }),
    ).toEqual({
      edits: [{ paramKey: 'wiping.sparse_layer_off', value: 'saved:wiping.sparse_layer_off' }],
      allowInsertKeys: [],
      removeKeys: [],
    })
  })

  it('非本地文件 / 键表未知（fileKeys = null）⇒ 不启用插入 / 撤回', () => {
    expect(
      planDraftWrites({
        patch: { 'wiping.sparse_layer_off': 'true' },
        addedFields,
        fileKeys: null,
        savedValueOf,
      }),
    ).toEqual({
      edits: [{ paramKey: 'wiping.sparse_layer_off', value: 'true' }],
      allowInsertKeys: [],
      removeKeys: [],
    })
  })
})
