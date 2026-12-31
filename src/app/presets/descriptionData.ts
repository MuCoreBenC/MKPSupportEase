/*
 * 把目录里的机型 / 版本描述数据整理成详情卡要用的形状。
 *
 * 一个汇总行可能命中多个版本（共用同一份文件）：按版本 id 去重后依次合并
 * 描述、地址与图片；工作台没给任何内容则返回 null，详情卡整块不渲染。
 */

export interface DescriptionData {
  /** 中 / 英 / 繁 / 日已按界面语言摊开的描述正文 */
  description: string
  /** http(s) 模型地址；非法或没写为 null */
  url: string | null
  /** 资产库 assetId 列表 */
  images: readonly string[]
}

const isHttpUrl = (url: string | null | undefined): url is string =>
  typeof url === 'string' && /^https?:\/\//i.test(url.trim())

export function descriptionDataOf(
  machines: readonly {
    id: string
    versions: readonly {
      id: string
      description?: string | null
      descriptionUrl?: string | null
      descriptionImages?: string[]
    }[]
  }[],
  machineId: string,
  versionIds: readonly string[] | undefined,
): DescriptionData | null {
  if (versionIds === undefined || versionIds.length === 0) return null
  const machine = machines.find((m) => m.id === machineId)
  if (machine === undefined) return null
  const seen = new Set<string>()
  const descriptions: string[] = []
  const urls: string[] = []
  const images: string[] = []
  for (const vid of versionIds) {
    if (seen.has(vid)) continue
    seen.add(vid)
    const v = machine.versions.find((x) => x.id === vid)
    if (v === undefined) continue
    const text = (v.description ?? '').trim()
    if (text !== '') descriptions.push(text)
    if (isHttpUrl(v.descriptionUrl)) {
      const url = v.descriptionUrl.trim()
      if (!urls.includes(url)) urls.push(url)
    }
    for (const id of v.descriptionImages ?? []) {
      const clean = id.trim()
      if (clean !== '' && !images.includes(clean)) images.push(clean)
    }
  }
  if (descriptions.length === 0 && urls.length === 0 && images.length === 0) return null
  return {
    description: descriptions.join('\n'),
    url: urls[0] ?? null,
    images,
  }
}
