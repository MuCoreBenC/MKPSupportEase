/*
 * **后处理弹框的预览场景清单**（只给 `/?pp=` 用，dev-only）。
 *
 * 浏览器里到不了真钩子那一趟，所以 `src/api/mock.ts` 按 URL 里的名字造一份假快照。
 * 这张表是**唯一一份清单**：清单页（`/?pp=list`）、`mock.ts` 的组装、探针认的都是它。
 *
 * 序号也认：`/?pp=3` = 下面第 3 个。加场景只往这里加一条，别在别处再列一遍。
 * 场景按 `group` 分组展示（调参台读 `PP_GROUPS`）；数组顺序即序号，分组只决定画面排布，
 * 不打乱顺序 —— 所以新场景一律追加到末尾，已有序号不变。
 */
export type PpGroup = 'flow' | 'done' | 'fail'

export interface PpScene {
  /** URL 里的名字：`/?pp=<id>` */
  id: string
  /** 清单页那一行的标题 */
  name: string
  /** 一句话：这一屏在看什么 */
  note: string
  /** 调参台里归到哪一组 */
  group: PpGroup
}

export const PP_GROUPS: { id: PpGroup; name: string }[] = [
  { id: 'flow', name: '进行中 · 问句' },
  { id: 'done', name: '成功 · 结果' },
  { id: 'fail', name: '失败 · 停止' },
]

export const PP_SCENES: PpScene[] = [
  { id: 'run', name: '处理中', note: '进度 hero + 两栏事实（还没结果）', group: 'flow' },
  { id: 'mismatch', name: '机型不匹配', note: '琥珀警告卡，等回答', group: 'flow' },
  { id: 'material-mixed', name: '多槽耗材', note: '琥珀提醒，说明页列每槽材料', group: 'flow' },
  { id: 'material-raft', name: '筏层用错耗材', note: '红色危险提醒，说明页解释为什么要同材料', group: 'flow' },
  { id: 'calib', name: '校准件：选择跑法', note: '绿卡 + 两颗选项按钮', group: 'flow' },
  { id: 'debug-ask', name: '收落笔点位测试（确认）', note: '琥珀卡 + 信息两栏，点说明看调试动作', group: 'flow' },
  { id: 'relocate', name: '撞塔那一问', note: '两幅俯视图 + 说明页', group: 'flow' },
  { id: 'result', name: '处理结果', note: '四格读数 + 两栏事实', group: 'done' },
  { id: 'vh', name: '可变层高', note: '层高那一格给范围', group: 'done' },
  { id: 'debug', name: '调试结果', note: '信息默认，点说明看调试动作 / 测试范围', group: 'done' },
  { id: 'relocate-done', name: '已自动挪塔', note: '两幅俯视图 + 挪塔表', group: 'done' },
  { id: 'relocate-fail', name: '挪塔后仍然相撞', note: '挪了但复检不过：说明页那句是红的', group: 'fail' },
  { id: 'warn', name: '内核警告', note: '警告 ↔ 信息', group: 'done' },
  { id: 'glue', name: '热床预涂胶', note: '结果屏默认落在警告页', group: 'done' },
  { id: 'fail', name: '处理失败', note: '红卡 + 两栏事实', group: 'fail' },
  { id: 'stop', name: '已停止', note: '柔和内影那一版', group: 'fail' },
  { id: 'collision', name: '碰撞失败', note: '红卡默认页 + 碰撞说明', group: 'fail' },
  { id: 'compact-ask', name: '无稀疏层碰撞·问句', note: '三视角缩略图（俯视/侧面/高度对比，可点开放大）+ 独立说明页', group: 'flow' },
  { id: 'compact-fail', name: '无稀疏层碰撞·停下', note: '默认说明页展示三视角与挪塔复检/停下原因', group: 'fail' },
  { id: 'compact-moved', name: '无稀疏层碰撞·已自动挪塔', note: '左右两张压缩塔俯视图（挪前 → 挪后）+ 挪塔信息', group: 'done' },
  { id: 'compact-unavailable', name: '无稀疏层碰撞·无安全塔位', note: '超时有候选 vs 板上无位置：失败陈述按原因分派', group: 'fail' },
  { id: 'boundary-fail', name: '越界失败·说明页', note: '红卡 + 越界俯视图，默认说明页', group: 'fail' },
  { id: 'calib-not-model', name: '校准盘不是校准模型', note: '琥珀问句，按普通模型继续', group: 'flow' },
  { id: 'fail-warn', name: '失败带内核警告', note: '红卡 + 警告页', group: 'fail' },
  { id: 'warn-multi', name: '多条内核警告', note: '一张卡里两段话', group: 'done' },
  { id: 'debug-custom', name: '调试：自定义动作', note: '说明页只报行数', group: 'done' },
  { id: 'calib-unknown', name: '未知校准件·去设置', note: '页脚多一颗去设置', group: 'fail' },
  { id: 'relocate-warn', name: '已挪塔又带警告', note: '信息 ↔ 说明 ↔ 警告', group: 'done' },
  { id: 'ask-error', name: '答晚了·逃生', note: '点答复报错，红字 + 停止并关闭', group: 'fail' },
  { id: 'replay', name: '回放', note: '回放副标题 + 关闭回放', group: 'done' },
  { id: 'calib-old', name: '校准件较旧', note: '处理成功，说明页纯文字提示命中历史/出厂旧档表', group: 'done' },
  { id: 'support-layers-one', name: '支撑设置：顶部接触面 0 层', note: '红色危险提醒，说明页用箭头列当前值与建议值', group: 'flow' },
  { id: 'support-settings-warn', name: '支撑设置：层数 / Z 距离 / 线距', note: '琥珀提醒，说明页用箭头列当前值与建议值', group: 'flow' },
]

/**
 * URL 里那一段 → 场景 id。
 *
 * - 数字（`3`）按清单顺序取，1 起；
 * - 名字原样返回（`mock.ts` 认不出就当没有）；
 * - `list` / 空 ⇒ `null`（清单页由 `main.tsx` 单独分流，不走这一条）。
 */
export function resolvePpScene(raw: string | null): string | null {
  if (raw === null || raw === '' || raw === 'list') return null
  if (/^\d+$/.test(raw)) return PP_SCENES[Number(raw) - 1]?.id ?? null
  return raw
}
