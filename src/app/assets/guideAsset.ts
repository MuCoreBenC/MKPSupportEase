/*
 * 引导图描述符：业务侧只按资产 id 取图，不认识完整链接。
 *
 * 资产台账给 `path`，目录的 `files[]` 给 SHA，远端地址只在 Rust 的 resolver 里算。
 * 因此这里产出的云图描述符只带 id / sha / LQIP，前端不拼 base，也不猜 URL。
 */

import type { CatalogAsset, RuntimeCatalogFile } from '../../api/contract'

export type GuideImageSource = string | CloudGuideImage

/** 一张走云端缓存的图。`sha256` 是缓存身份，LQIP 只用于铺底。 */
export interface CloudGuideImage {
  cloud: true
  assetId: string
  sha256: string
  fileName: string
  lqip: string | null
}

export interface GuideIndex {
  assets: Map<string, CatalogAsset>
  files: Map<string, RuntimeCatalogFile>
  lqip: Record<string, string>
}

/** 目录表在渲染期建一次索引，查图时不要每次扫全表。 */
export function buildGuideIndex(
  assets: readonly CatalogAsset[] | undefined,
  files: readonly RuntimeCatalogFile[] | undefined,
  lqip: Record<string, string> | undefined,
): GuideIndex {
  return {
    assets: new Map((assets ?? []).map((a) => [a.id, a])),
    files: new Map((files ?? []).map((f) => [f.path, f])),
    lqip: lqip ?? {},
  }
}

/**
 * 按 id 取一张引导图。
 *
 * - `bundled` 老资产：直接给本地 `/assets/<path>`（兼容旧目录）；
 * - 云端资产：必须有目录文件条目与 SHA，否则返回 `null`（缺图一路往下落，不白屏）；
 * - LQIP 缺失不是错误，描述符里留 `null`，界面就没有模糊底。
 */
export function guideImageSourceOf(index: GuideIndex, assetId: string): GuideImageSource | null {
  const asset = index.assets.get(assetId)
  if (asset === undefined || asset.type !== 'guide') return null
  if (asset.delivery === 'bundled') {
    return `/assets/${encodeURI(asset.path)}`
  }
  const path = `assets/${asset.path}`
  const file = index.files.get(path)
  if (file === undefined || file.kind !== 'guide' || file.sha256 === '') return null
  return {
    cloud: true,
    assetId,
    sha256: file.sha256,
    fileName: file.fileName,
    lqip: index.lqip[assetId] ?? null,
  }
}

/**
 * 按 id 取一张**描述图片**（资产库登记的 `image` / `guide` 类）。
 *
 * 与引导图同一套寻址：`bundled` 直接给本地 `/assets/<path>`（整机图等随包位图），
 * 云端条目必须有目录文件与 SHA，否则返回 `null`（缺图不白屏）。
 */
export function descriptionImageSourceOf(index: GuideIndex, assetId: string): GuideImageSource | null {
  const asset = index.assets.get(assetId)
  if (asset === undefined || (asset.type !== 'image' && asset.type !== 'guide')) return null
  if (asset.delivery === 'bundled') return `/assets/${encodeURI(asset.path)}`
  const path = `assets/${asset.path}`
  const file = index.files.get(path)
  if (file === undefined || file.sha256 === '') return null
  return {
    cloud: true,
    assetId,
    sha256: file.sha256,
    fileName: file.fileName,
    lqip: index.lqip[assetId] ?? null,
  }
}
