/*
 * **后处理弹框的预览场景清单**（只给 `/?pp=` 用，dev-only）。
 *
 * 浏览器里到不了真钩子那一趟，所以 `src/api/mock.ts` 按 URL 里的名字造一份假快照。
 * 这张表是**唯一一份清单**：清单页（`/?pp=list`）、`mock.ts` 的组装、探针认的都是它。
 *
 * 序号也认：`/?pp=3` = 下面第 3 个。加场景只往这里加一条，别在别处再列一遍。
 */
export interface PpScene {
  /** URL 里的名字：`/?pp=<id>` */
  id: string
  /** 清单页那一行的标题 */
  name: string
  /** 一句话：这一屏在看什么 */
  note: string
}

export const PP_SCENES: PpScene[] = [
  { id: 'run', name: '处理中', note: '进度 hero + 两栏事实（还没结果）' },
  { id: 'mismatch', name: '机型不匹配', note: '琥珀警告卡，等回答' },
  { id: 'material-mixed', name: '多槽耗材', note: '琥珀提醒，说明页列每槽材料' },
  { id: 'material-raft', name: '筏层用错耗材', note: '红色危险提醒，说明页解释为什么要同材料' },
  { id: 'calib', name: '校准件：选择跑法', note: '绿卡 + 两颗选项按钮' },
  { id: 'debug-ask', name: '收落笔点位测试（确认）', note: '琥珀卡 + 信息两栏，点说明看调试动作' },
  { id: 'relocate', name: '撞塔那一问', note: '两幅俯视图 + 说明页' },
  { id: 'result', name: '处理结果', note: '四格读数 + 两栏事实' },
  { id: 'vh', name: '可变层高', note: '层高那一格给范围' },
  { id: 'debug', name: '调试结果', note: '信息默认，点说明看调试动作 / 测试范围' },
  { id: 'relocate-done', name: '已自动挪塔', note: '两幅俯视图 + 挪塔表' },
  { id: 'relocate-fail', name: '挪塔后仍然相撞', note: '挪了但复检不过：说明页那句是红的' },
  { id: 'warn', name: '内核警告', note: '警告 ↔ 信息' },
  { id: 'glue', name: '热床预涂胶', note: '结果屏默认落在警告页' },
  { id: 'fail', name: '处理失败', note: '红卡 + 两栏事实' },
  { id: 'stop', name: '已停止', note: '柔和内影那一版' },
  { id: 'collision', name: '碰撞失败', note: '红卡默认页 + 碰撞说明' },
  { id: 'compact-ask', name: '无稀疏层碰撞·问句', note: '三视角缩略图（俯视/侧面/高度对比，可点开放大）+ 独立说明页' },
  { id: 'compact-fail', name: '无稀疏层碰撞·停下', note: '默认说明页展示三视角与挪塔复检/停下原因' },
  { id: 'compact-moved', name: '无稀疏层碰撞·已自动挪塔', note: '左右两张压缩塔俯视图（挪前 → 挪后）+ 挪塔信息' },
  { id: 'compact-unavailable', name: '无稀疏层碰撞·无安全塔位', note: '超时有候选 vs 板上无位置：失败陈述按原因分派' },
  { id: 'boundary-fail', name: '越界失败·说明页', note: '红卡 + 越界俯视图，默认说明页' },
  { id: 'calib-not-model', name: '校准盘不是校准模型', note: '琥珀问句，按普通模型继续' },
  { id: 'fail-warn', name: '失败带内核警告', note: '红卡 + 警告页' },
  { id: 'warn-multi', name: '多条内核警告', note: '一张卡里两段话' },
  { id: 'debug-custom', name: '调试：自定义动作', note: '说明页只报行数' },
  { id: 'calib-unknown', name: '未知校准件·去设置', note: '页脚多一颗去设置' },
  { id: 'relocate-warn', name: '已挪塔又带警告', note: '信息 ↔ 说明 ↔ 警告' },
  { id: 'ask-error', name: '答晚了·逃生', note: '点答复报错，红字 + 停止并关闭' },
  { id: 'replay', name: '回放', note: '回放副标题 + 关闭回放' },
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
