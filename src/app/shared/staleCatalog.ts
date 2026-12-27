/*
 * 交付校验失败那一句"内容对不上"的**判据**（配套内容区说明在 `StaleCatalogHelp.tsx`）。
 *
 * 内容区那块说明**按码出现**，不按文案猜 —— 同一句"内容对不上"有两种成因，
 * 只有目录版本不同这一档给说明；另一种（文件真坏）不给。
 *
 * 与 `NoteBar` 那套一样（`note.ts` 出判据、`.tsx` 出件）：常量与纯函数住这一份，
 * 于是那个 `.tsx` 只导出组件（eslint `react-refresh` 那条）。
 */

import type { UiError } from '../../api/errors'

/**
 * **目录版本不同的码**。与 Rust `runtime/delivery::sha_mismatch_code` 的那个字面量
 * **逐字一致**，改一处就得改另一处。
 */
export const STALE_CATALOG_CODE = 'E_DELIVERY_STALE_001'

/** 这条错是不是"目录版本不同" —— 是才给内容区说明；不是就别乱说。 */
export function isStaleCatalogError(e: UiError | null): boolean {
  return e !== null && e.code === STALE_CATALOG_CODE
}
