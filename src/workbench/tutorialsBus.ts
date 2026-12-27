/*
 * 图片教程改动后的刷新信号。
 *
 * 教程既能在「图片教程」页改，也能从标注台选图卡片的「编辑文案」改；
 * 两处都直接写 `presets/tutorials.toml`，写完 `bump()` 让还挂着的页面重新取一份。
 * 与 `assetsBus` 同一条做法（模块级版本号 + useSyncExternalStore）。
 */

let rev = 0
const listeners = new Set<() => void>()

export const tutorialsBus = {
  subscribe(fn: () => void): () => void {
    listeners.add(fn)
    return () => listeners.delete(fn)
  },
  get(): number {
    return rev
  },
  bump(): void {
    rev += 1
    for (const fn of listeners) fn()
  },
}
