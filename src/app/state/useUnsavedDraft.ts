/*
 * **客户端唯一的「有没有未保存改动」来源**。
 *
 * 统一问后端那份草稿摘要（`getPresetDraftSummary`）—— **它才是草稿的真相**，
 * 前端只展示、不重算。归类走 `draftSummary.ts` 的纯函数：真正未修改 / 存在修改 /
 * 无法确认三态。读取失败或还没读到是「无法确认」，**不是**没有草稿（`dirty:false`）；
 * 关窗守卫据此保守拦住，不会因为一次读失败把用户草稿默默丢掉。
 *
 * `draftState` 的代次（`useDraftRevision`）一到就重读：
 *   · 参数页改值 / 保存 / 放弃 → 发代次；
 *   · 预设页保存正文 / 放弃正文 → 发代次。
 *
 * 只管参数草稿：改名 / 删除 / 复制 / 备注 / 归属是立即执行的，不留下未保存状态。
 */
import { useEffect, useState } from 'react'

import { api, errorText } from '../../api'
import { draftReadFailed, draftViewOf, type DraftView } from './draftSummary'
import { useDraftRevision } from './draftState'

/**
 * 读一次草稿摘要并跟着代次刷新。
 * 读取失败留下 `unknown` + 原始原因（不退回干净）；下一次代次变化再重试。
 */
export function useUnsavedDraft(): DraftView {
  const revision = useDraftRevision()
  const [view, setView] = useState<DraftView>(() => ({
    kind: 'unknown',
    state: null,
    fileName: null,
    path: null,
    detail: null,
  }))

  useEffect(() => {
    let alive = true
    void api.getPresetDraftSummary().then(
      (summary) => {
        if (alive) setView(draftViewOf(summary))
      },
      (e: unknown) => {
        if (alive) setView(draftReadFailed(errorText(e)))
      },
    )
    return () => {
      alive = false
    }
  }, [revision])

  return view
}
