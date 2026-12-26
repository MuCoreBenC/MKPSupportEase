/*
 * 客户端模态框的开发预览清单（只给 `/?modal=` 用，dev-only）。
 *
 * 这张表是唯一一份清单：清单页、单场景页都读它。`?pp=` 的后处理弹框不在这里重复做，
 * 只保留一条指过去的入口。
 *
 * renderable=true 的条目在 ModalPreview 里直接出画面：真组件优先，住在页面流程里的
 * 用同款假数据摆一版版面；false 的条目只给说明或跳转到已有的 ?pp= 预览。
 */
export type ModalGroup = 'simple' | 'mocked' | 'flow' | 'pp'

export interface ModalScene {
  id: string
  name: string
  note: string
  group: ModalGroup
  renderable?: boolean
  /** 已在 ?pp= 里可做时，给清单页一个跳转 */
  ppId?: string
}

export const MODAL_SCENES: ModalScene[] = [
  { id: 'about', name: '关于', note: '版本 / 构建 / 提交信息', group: 'mocked', renderable: true },
  { id: 'tutorial', name: '教程', note: '图左文右，可翻页；这里用纯文字', group: 'simple', renderable: true },
  { id: 'guide-image', name: '图片引导', note: '一句状态 + 步骤；这里用无图态', group: 'simple', renderable: true },
  { id: 'reslice-notice', name: '重新切片提醒', note: '保存成功后的提示 + 教程入口', group: 'mocked', renderable: true },
  { id: 'replace-legacy', name: '重建来源 · 确认', note: '旧版替换确认态', group: 'simple', renderable: true },
  { id: 'replace-legacy-done', name: '重建来源 · 完成', note: '替换结果 + 对比入口', group: 'simple', renderable: true },
  { id: 'text-diff', name: '参数文本差异', note: '左右逐行对比 + 编辑底栏', group: 'simple', renderable: true },
  { id: 'preset-transactions', name: '文件记录', note: '按日分组的下载/更新/复制/绑定记录', group: 'mocked', renderable: true },
  { id: 'placements', name: '放入切片器', note: '按切片器归组的落点', group: 'mocked', renderable: true },
  { id: 'history-snapshots', name: '历史版本', note: '可回看的云端快照', group: 'mocked', renderable: true },
  { id: 'debug-prefs', name: '开发者偏好', note: '调试锚点那组', group: 'mocked', renderable: true },
  { id: 'log-export', name: '导出诊断包', note: '时间窗与条数', group: 'mocked', renderable: true },
  { id: 'reset-postproc', name: '恢复后处理默认', note: '带清单的确认框', group: 'mocked', renderable: true },

  { id: 'param-sync', name: '逐参数采用（多参数）', note: '三组 + 滚动，参数很多时的版面', group: 'mocked', renderable: true },
  { id: 'param-sync-zero', name: '逐参数采用（0 项）', note: '新文案 + 变化概览 + 一颗按钮', group: 'mocked', renderable: true },
  { id: 'export-report', name: '导出报告', note: '文件清单与落点', group: 'mocked', renderable: true },
  { id: 'snapshot-params', name: '快照参数', note: '参数 + IR 两栏', group: 'mocked', renderable: true },
  { id: 'write-back-preset', name: '写回预设', note: '调试值写回用户预设', group: 'mocked', renderable: true },
  { id: 'clear-data', name: '清理数据确认', note: '按日期清理执行记录', group: 'mocked', renderable: true },
  { id: 'uninstall', name: '卸载确认', note: '可勾选一并删数据', group: 'mocked', renderable: true },
  { id: 'picker-drawer', name: '预设抽屉', note: '参数 / 首页 / 校准共用的选预设抽屉', group: 'mocked', renderable: true },
  { id: 'history-drawer', name: '历史抽屉', note: '参数页的历史版本抽屉', group: 'mocked', renderable: true },
  { id: 'bbs-drawer', name: 'BBS 预设抽屉', note: '切片器预设扫描结果', group: 'mocked', renderable: true },

  { id: 'preset-params', name: '预设内参数页', note: '整页参数编辑器嵌在框里', group: 'flow', renderable: true },
  { id: 'compare', name: '参数对比台', note: '多份预设并排对比 / 编辑', group: 'flow', renderable: true },
  { id: 'backup', name: '备份与恢复', note: '备份 / 恢复 + 系统目录框', group: 'flow', renderable: true },
  { id: 'editor', name: '编辑预设文件', note: '正文编辑 + 草稿 + 校验', group: 'flow', renderable: true },
  { id: 'delete-confirm', name: '删除确认', note: '预设页内联删除框', group: 'flow', renderable: true },
  { id: 'rename', name: '重命名', note: '预设页内联重命名框', group: 'flow', renderable: true },
  { id: 'import-result', name: '导入结果', note: '导入汇总结论', group: 'flow', renderable: true },
  { id: 'import-collision', name: '导入撞名', note: '导入时同名冲突', group: 'flow', renderable: true },
  { id: 'viewer', name: '正文查看', note: '本地 / 归档 / 交付正文', group: 'flow', renderable: true },
  { id: 'rebind', name: '重新绑定上游', note: '脱离预设重绑开发快照', group: 'flow', renderable: true },
  { id: 'taken-import', name: '下载撞名', note: '云端文件本地已有', group: 'flow', renderable: true },
  { id: 'recovery', name: '回收站', note: '恢复 / 永久删除', group: 'flow', renderable: true },
  { id: 'open-model', name: '打开机型', note: '首页 / 校准的内联框', group: 'flow', renderable: true },
  { id: 'unsaved-leave', name: '未保存离开', note: '草稿还没存就切走', group: 'flow', renderable: true },
  { id: 'preset-switch', name: '切换预设', note: '带草稿时切预设', group: 'flow', renderable: true },
  { id: 'tour-layer', name: '新手引导层', note: '锚点驱动的引导弹层', group: 'flow', renderable: true },

  { id: 'postprocess', name: '后处理弹框', note: '沿用已有的 ?pp= 预览，不在这里重复做', group: 'pp', ppId: 'result' },
]

export const MODAL_GROUPS: { id: ModalGroup; name: string; note: string }[] = [
  { id: 'simple', name: '可直接看', note: '不依赖后端，真组件直接摆' },
  { id: 'mocked', name: '少量假数据', note: '浏览器 mock 或最小 props 就能看' },
  { id: 'flow', name: '真流程里的框', note: '住在具体页面里，清单能列出，不伪造业务状态' },
  { id: 'pp', name: '后处理', note: '已有 ?pp=，不重复做' },
]

/** URL 里那一段 → 场景 id；序号按清单顺序，1 起。 */
export function resolveModalScene(raw: string | null): ModalScene | null {
  if (raw === null || raw === '' || raw === 'list') return null
  if (/^\d+$/.test(raw)) return MODAL_SCENES[Number(raw) - 1] ?? null
  return MODAL_SCENES.find((s) => s.id === raw) ?? null
}
