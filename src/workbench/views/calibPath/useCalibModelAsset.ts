/**
 * 校准路径页的数据源：从工作台资产库取模型（3MF），下载字节并解析成盘列表。
 *
 * 联动：
 *   · `assetsBus`（工作台内资产被改后 bump）与页面传入的 `tick`（外部改盘 / 窗口回焦后外壳递增）
 *     都会触发重拉清单与当前资产字节（`fetch` 带 `no-store`，拿到盘上新字节）。
 *   · 同一盘名重新解析后只是换了网格对象，由页面决定「保留用户线条」还是「重置默认线」。
 */
import { useCallback, useEffect, useState, useSyncExternalStore } from 'react'
import { assetUrl, wb, type AssetView } from '../../api'
import { assetsBus } from '../../assetsBus'
import { matchBoardKey } from './modelSpec'
import { parse3mfPlates, type PlateModel } from './mesh3mf'

export interface CalibModelInfo {
  assetId: string
  path: string
  bytes: number
  at: number
}

export interface CalibModelState {
  assets: AssetView[]
  assetId: string
  selectAsset: (id: string) => void
  plates: PlateModel[]
  plateIndex: number
  selectPlate: (i: number) => void
  loading: boolean
  error: string | null
  reload: () => void
  info: CalibModelInfo | null
}

const assetKeyOf = (a: AssetView | undefined | null): string =>
  a ? `${a.id} ${a.path}` : ''

/** 默认资产：优先多合一（含 Precise EASE1），否则第一份模型 */
function pickDefaultAsset(list: AssetView[], current: string): string {
  if (current && list.some((a) => a.id === current)) return current
  const combined = list.find((a) => a.path === 'models/Calibration_Combined.3mf' || a.id === 'calibration-combined')
  return combined?.id ?? list[0]?.id ?? ''
}

/** 默认盘：优先 EASE1，其次第一盘 */
function pickPreferredPlate(plates: PlateModel[], asset: AssetView | undefined, prevName: string | null): number {
  const key = assetKeyOf(asset)
  if (prevName) {
    const same = plates.findIndex((p) => p.name === prevName)
    if (same >= 0) return same
  }
  const ease = plates.findIndex(
    (p) => matchBoardKey(p.name, { W: p.W, H: p.H, zMax: p.zMax, assetKey: key }) === 'ease1',
  )
  return ease >= 0 ? ease : 0
}

export function useCalibModelAsset(tick?: number): CalibModelState {
  const busRev = useSyncExternalStore(assetsBus.subscribe, assetsBus.get)
  const [assets, setAssets] = useState<AssetView[]>([])
  const [assetId, setAssetId] = useState('')
  const [plates, setPlates] = useState<PlateModel[]>([])
  const [plateIndex, setPlateIndex] = useState(0)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [info, setInfo] = useState<CalibModelInfo | null>(null)
  const [nonce, setNonce] = useState(0)
  const [prevPlateName, setPrevPlateName] = useState<string | null>(null)

  const reload = useCallback(() => setNonce((n) => n + 1), [])
  const selectAsset = useCallback((id: string) => {
    setAssetId((cur) => (cur === id ? cur : id))
  }, [])
  const selectPlate = useCallback((i: number) => setPlateIndex(i), [])

  const asset = assets.find((a) => a.id === assetId)
  const assetPath = asset?.path ?? ''
  const assetFetchUrl = asset ? asset.url || `/assets/${asset.path}` : ''

  /* 1) 资产清单（模型类）；列没变时也要能用（保活页切回来 / 资产保存后 bump） */
  useEffect(() => {
    let cancelled = false
    void (async () => {
      try {
        const list = await wb.assets('model', null, null, null, null, null, null, null)
        if (cancelled) return
        const models = (list.assets || []).filter((a) => /\.3mf$/i.test(a.path) && a.present !== false)
        setAssets(models)
        setAssetId((cur) => pickDefaultAsset(models, cur))
      } catch (e) {
        if (cancelled) return
        setError(e instanceof Error ? e.message : String(e))
        setLoading(false)
      }
    })()
    return () => {
      cancelled = true
    }
  }, [busRev, tick, nonce])

  /* 2) 当前资产的字节 → 盘列表（依赖 url/path 字符串：清单重取但没换文件时不重复下载） */
  useEffect(() => {
    if (!assetId || !assetPath || !assetFetchUrl) return
    let cancelled = false
    setLoading(true)
    setError(null)
    void (async () => {
      try {
        const url = assetUrl(assetFetchUrl)
        const res = await fetch(url, { cache: 'no-store' })
        if (!res.ok) throw new Error(`读取 ${assetPath} 失败（HTTP ${res.status}）`)
        const buf = await res.arrayBuffer()
        if (cancelled) return
        const bytes = new Uint8Array(buf)
        const next = parse3mfPlates(bytes)
        if (cancelled) return
        setPlates(next)
        setPlateIndex(pickPreferredPlate(next, assets.find((a) => a.id === assetId), prevPlateName))
        setInfo({ assetId, path: assetPath, bytes: bytes.byteLength, at: Date.now() })
      } catch (e) {
        if (cancelled) return
        setError(e instanceof Error ? e.message : String(e))
      } finally {
        if (!cancelled) setLoading(false)
      }
    })()
    return () => {
      cancelled = true
    }
    // prevPlateName / assets 故意不进依赖：只在重拉时读「上一次选中的盘名」与当前资产名，
    // 避免「选择盘」或「清单对象换了引用」触发多余的下载
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [assetId, assetPath, assetFetchUrl, busRev, tick, nonce])

  /* 3) 记住当前选中盘名，供重拉后保持同一盘 */
  const currentPlateName = plates[plateIndex]?.name ?? null
  useEffect(() => {
    if (currentPlateName) setPrevPlateName(currentPlateName)
  }, [currentPlateName])

  return {
    assets,
    assetId,
    selectAsset,
    plates,
    plateIndex,
    selectPlate,
    loading,
    error,
    reload,
    info,
  }
}
