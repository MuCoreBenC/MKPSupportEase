/**
 * 字节数写成人话（`5.2 MB`）—— 设置页备份与清理的占用统计共用。
 *
 * 备份 / 清理能到几百 MB（执行归档几件套），所以到 GB 也往上走 —— 两位小数够看。
 */
export function sizeText(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
  return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`
}
