/*
 * 加投影进度的**阶段中文**（2026-12-03）。
 *
 * 后端的 `step` 是稳定串（`frame.rs` 的 `FrameProgress`），给人看的字只翻这一次；
 * 加投影弹窗与调参台共用——两处各写一份，改一处就会有一边显示英文键名。
 */
export const FRAME_STAGE_LABEL: Record<string, string> = {
  decode: '读图',
  resize: '缩放',
  mask: '切圆角',
  shadow: '铺阴影',
  compose: '合成',
  encode: '编码',
  done: '收尾',
}

/** 进度条旁边那句：`42% · 铺阴影` */
export function frameProgressText(prog: { step: string; fraction: number } | null): string {
  if (prog === null) return '正在准备…'
  const percent = Math.round(Math.max(0, Math.min(1, prog.fraction)) * 100)
  return `${percent}% · ${FRAME_STAGE_LABEL[prog.step] ?? '渲染'}`
}
