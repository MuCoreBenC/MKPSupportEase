/*
 * 一张引导图 / 描述图的状态机：内存缓存 → 取图 → 成功淡入 / 失败留旧图或等待位重试。
 *
 * 抽自 `GuideImage.tsx`，供引导图与详情卡的版本描述图片共用同一份取图与缓存逻辑。
 */
import { useCallback, useEffect, useRef, useState } from 'react'

import { api } from '../../api'
import type { GuideImageSource } from '../assets/guideAsset'
import { displayFor, hasLoaded, loadGuideImage, sourceKeyOf } from './guideImageStore'

export function useGuideImage(source: GuideImageSource) {
  const key = sourceKeyOf(source)
  const [attempt, setAttempt] = useState(0)
  /*
   * 画面上的这一张是谁：**换图（翻页）在这一帧就换掉**，不等 effect ——
   * 否则会先画一帧上一页的图，看着又是一次闪。
   */
  const [shown, setShown] = useState(() => ({ key, display: displayFor(source) }))
  if (shown.key !== key) setShown({ key, display: displayFor(source) })
  const display = shown.display

  const sourceRef = useRef(source)
  sourceRef.current = source

  useEffect(() => {
    let alive = true
    const current = sourceRef.current
    if (typeof current === 'string') return () => { alive = false }

    /* 内存里已经有这一张（渲染期就是从它开始画的）⇒ 不用再问后端 */
    if (attempt === 0 && hasLoaded(current)) return () => { alive = false }

    setShown((prev) =>
      prev.key === key && prev.display.phase === 'loading'
        ? prev
        : { key, display: { phase: 'loading', src: null, fresh: false } },
    )

    void loadGuideImage(current)
      .then((next) => {
        if (alive) setShown({ key, display: next })
      })
      .catch(() => {
        if (!alive) return
        /* 取不到时先问一句"本机还有什么"：有上一张就显示上一张，没有才是失败 */
        void api
          .getAssetState(current.assetId)
          .then((state) => {
            if (!alive) return
            setShown({
              key,
              display:
                state.staleDataUrl !== null
                  ? { phase: 'stale', src: state.staleDataUrl, fresh: true }
                  : { phase: 'failed', src: null, fresh: false },
            })
          })
          .catch(() => {
            if (alive) setShown({ key, display: { phase: 'failed', src: null, fresh: false } })
          })
      })
    return () => {
      alive = false
    }
  }, [key, attempt])

  const retry = useCallback(() => setAttempt((n) => n + 1), [])
  return { display, retry }
}
