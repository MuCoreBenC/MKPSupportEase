/**
 * 校准路径页的数据源：从工作台资产库取模型（3MF），下载字节并解析成盘列表。
 *
 * 联动：
 *   · `assetsBus`（工作台内资产被改后 bump）与页面传入的 `tick`（外部改盘 / 窗口回焦后外壳递增）
 *     都会触发重拉清单与当前资产字节（`fetch` 带 `no-store`，拿到盘上新字节）。
 *   · **同名盘**（多合一第 5 / 7 盘都叫 `校准模型-wPlane.005.stl`）重拉时必须按
 *     `plateId / objectId` 保持选中，不能按盘名找第一个 —— 否则窗口一回焦就把盘 7 跳回盘 5。
 *   · 重拉后字节完全相同（拖动窗口 / 回焦触发，文件没变）时不刷新盘列表、不闪“读取网格”。
 */
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from 'react'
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

/** 重拉后用来保持选中盘的稳定身份（盘名可能重复，plateId/objectId 才唯一）。 */
export interface PlateIdentity {
  assetId: string
  plateId: number | null
  objectId: string
  name: string
}

const assetKeyOf = (a: AssetView | undefined | null): string =>
  a ? `${a.id} ${a.path}` : ''

/** 默认资产：优先多合一（含 Precise EASE1），否则第一份模型 */
function pickDefaultAsset(list: AssetView[], current: string): string {
  if (current && list.some((a) => a.id === current)) return current
  const combined = list.find((a) => a.path === 'models/Calibration_Combined.3mf' || a.id === 'calibration-combined')
  return combined?.id ?? list[0]?.id ?? ''
}

/**
 * 重拉盘列表后选哪一盘：
 * 1) 同一资产且知道上一盘身份 ⇒ 先按 plateId（+盘名）找，再按 objectId 找；
 *    同名盘只有唯一一份时才退回按名字匹配；绝不把同名盘 7 误认成盘 5。
 * 2) 首开 / 换资产 ⇒ 优先 EASE1，其次第一盘。
 */
export function pickPreferredPlate(
  plates: PlateModel[],
  asset: AssetView | undefined,
  prev: PlateIdentity | null,
  assetId?: string,
): number {
  const key = assetKeyOf(asset)
  if (prev) {
    const prevAsset = prev.assetId
    const sameAsset = assetId === undefined ? true : prevAsset === assetId
    if (sameAsset) {
      if (prev.plateId != null) {
        const byPlate = plates.findIndex((p) => p.plateId === prev.plateId && p.name === prev.name)
        if (byPlate >= 0) return byPlate
      }
      const byObject = plates.findIndex((p) => p.objectId === prev.objectId && p.name === prev.name)
      if (byObject >= 0) return byObject
      const byName = plates
        .map((p, i) => (p.name === prev.name ? i : -1))
        .filter((i) => i >= 0)
      if (byName.length === 1) return byName[0]
    }
  }
  const ease = plates.findIndex(
    (p) => matchBoardKey(p.name, { W: p.W, H: p.H, zMax: p.zMax, assetKey: key }) === 'ease1',
  )
  return ease >= 0 ? ease : 0
}

function bytesEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.byteLength !== b.byteLength) return false
  for (let i = 0; i < a.byteLength; i++) {
    if (a[i] !== b[i]) return false
  }
  return true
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

  /* 供重拉 effect 读取最新选中盘身份 / 当前资产（不把选择放进 effect 依赖，避免每次换盘都重下载） */
  const platesRef = useRef<PlateModel[]>([])
  platesRef.current = plates
  const plateIndexRef = useRef(0)
  plateIndexRef.current = plateIndex
  const assetIdRef = useRef('')
  assetIdRef.current = assetId
  const assetsRef = useRef<AssetView[]>([])
  assetsRef.current = assets
  /* 上一次成功下载的资产字节：窗口回焦 / 拖动触发 tick 时字节没变就完全不动状态 */
  const lastFetchRef = useRef<{ key: string; bytes: Uint8Array } | null>(null)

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
    const key = `${assetId}|${assetFetchUrl}`
    const prevPlate = platesRef.current[plateIndexRef.current] ?? null
    const prevIdentity: PlateIdentity | null = prevPlate
      ? {
          assetId: assetIdRef.current,
          plateId: prevPlate.plateId,
          objectId: prevPlate.objectId,
          name: prevPlate.name,
        }
      : null
    const alreadyLoaded = platesRef.current.length > 0
    const last = lastFetchRef.current
    /* 已有内容且是同一份资产 ⇒ 后台静默校验，不闪「正在读取网格…」 */
    const silent = alreadyLoaded && last !== null && last.key === key
    if (!silent) {
      setLoading(true)
      setError(null)
    }
    void (async () => {
      try {
        const url = assetUrl(assetFetchUrl)
        const res = await fetch(url, { cache: 'no-store' })
        if (!res.ok) throw new Error(`读取 ${assetPath} 失败（HTTP ${res.status}）`)
        const buf = await res.arrayBuffer()
        if (cancelled) return
        const bytes = new Uint8Array(buf)
        const prev = lastFetchRef.current
        if (prev !== null && prev.key === key && bytesEqual(prev.bytes, bytes)) {
          /* 文件没变：什么都不 set，选中盘 / 正在编辑的内容原样保留 */
          if (!cancelled) setLoading(false)
          return
        }
        const next = parse3mfPlates(bytes)
        if (cancelled) return
        lastFetchRef.current = { key, bytes }
        setPlates(next)
        setPlateIndex(
          pickPreferredPlate(next, assetsRef.current.find((a) => a.id === assetId), prevIdentity, assetId),
        )
        setInfo({ assetId, path: assetPath, bytes: bytes.byteLength, at: Date.now() })
        setError(null)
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
    // 选中盘 / 资产对象故意不进依赖：只在重拉时读最新身份，避免换盘触发额外下载
  }, [assetId, assetPath, assetFetchUrl, busRev, tick, nonce])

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
