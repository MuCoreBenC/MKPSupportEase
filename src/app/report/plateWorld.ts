/*
 * 打印板规格查询（按机型取 `defaultPlateId` 对应的 `Plate`）。
 *
 * 从 `CollisionMap.tsx` 抽出来给无稀疏层多视图共用：整会话缓存一份目录查询，
 * 缓存认数据源代次（换源后重新查），拉不到时返回 `null`，画图方退回圆角矩形热床。
 */
import { useEffect, useState } from 'react'
import { api } from '../../api'
import type { Machine, Plate } from '../../api'
import { useCatalogRevision, useSourceRevision } from '../state/deliveryState'

export type PlateWorld = { machines: Machine[]; plates: Plate[] } | null

let plateWorld: { rev: string; promise: Promise<PlateWorld> } | null = null

export function plateWorldOnce(rev: string) {
  if (plateWorld !== null && plateWorld.rev === rev) return plateWorld.promise
  plateWorld = {
    rev,
    promise: Promise.all([api.getMachines(), api.getRuntimeCatalog()])
      .then(([machines, world]) => ({
        /* 机型的 `defaultPlateId` 住旧世界的 Machine 里（新世界的 catalog 那份没有） */
        machines,
        plates: world.plates ?? [],
      }))
      .catch((err) => {
        /* 拉不到就不画板（退回圆角矩形）—— 装饰缺席不拦着事实 */
        console.error('[plate-world] 目录拉取失败', err)
        return null
      }),
  }
  return plateWorld.promise
}

/** 某台机型的默认打印板；查不到 / 没配板 / 拉不到目录时返回 `null` */
export function useMachinePlate(machineType: string | null): Plate | null {
  const [plate, setPlate] = useState<Plate | null>(null)
  const sourceRevision = useSourceRevision()
  const catalogRevision = useCatalogRevision()
  useEffect(() => {
    let alive = true
    if (machineType === null) {
      setPlate(null)
      return undefined
    }
    void plateWorldOnce(`${sourceRevision}:${catalogRevision}`).then((w) => {
      if (!alive || w === null) return
      const m = w.machines.find((x) => x.id === machineType)
      const p =
        m?.defaultPlateId != null ? w.plates.find((x) => x.id === m.defaultPlateId) : undefined
      /* 新源里这台机型没登记板 ⇒ 也回「没板规格」，不让旧源的板继续挂着 */
      setPlate(p ?? null)
    })
    return () => {
      alive = false
    }
  }, [machineType, sourceRevision, catalogRevision])
  return plate
}
