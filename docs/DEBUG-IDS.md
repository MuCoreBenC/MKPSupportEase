# 界面对象标识（data-debug-id）

> 本文件由 `node scripts/gen-debug-ids.mjs` 生成，不要手改。
> 源：`src/**/*.{ts,tsx}` 里的静态 `data-debug-id`；行号只作辅助定位，不是稳定身份。
> 查法见 `docs/BUG-INTAKE.md`。

| debug ID | 所属功能 | 所属页面 | 组件 | 文件 | 行号（辅助） |
|---|---|---|---|---|---|
| `calib.vision.open` | XY 笔尖视觉粗校准 | 校准 | PageCalib | `src/app/calib/PageCalib.tsx` | 922 |
| `calib.vision.photos` | XY 笔尖视觉粗校准 | 校准 | VisionCalibration | `src/app/calib/VisionCalibration.tsx` | 636 |
| `calib.vision.result` | XY 笔尖视觉粗校准 | 校准 | VisionCalibration | `src/app/calib/VisionCalibration.tsx` | 751 |
| `calib.vision.tutorial` | XY 笔尖视觉粗校准 | 校准 | TutorialButton | `src/app/calib/VisionCalibration.tsx` | 204 |
| `preset.compatibility.blocked` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 2487 |
| `preset.compatibility.compatible` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 2460 |
| `preset.compatibility.contract` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 1229 |
| `preset.compatibility.requirement` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 2476 |
| `preset.detail.card` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 1948 |
| `preset.detail.description` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | DescriptionBlock | `src/app/presets/DescriptionBlock.tsx` | 80 |
| `preset.detail.download.compatible` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 2419 |
| `preset.detail.history.open` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 2303 |
| `preset.detail.source` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 2075, 2323 |
| `preset.detail.update` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 2388 |
| `preset.detail.update.blocked` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 2407 |
| `preset.history.detail` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTransactionsModal | `src/app/presets/PresetTransactionsModal.tsx` | 239 |
| `preset.history.list` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTransactionsModal | `src/app/presets/PresetTransactionsModal.tsx` | 204 |
| `preset.history.locate` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | LocateControl | `src/app/presets/PresetHistoryDetail.tsx` | 78 |
| `preset.history.locate.clone` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTransactionsModal | `src/app/presets/PresetTransactionsModal.tsx` | 168 |
| `preset.history.param` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | UpdateItemRow | `src/app/presets/PresetHistoryDetail.tsx` | 153 |
| `preset.history.row` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTransactionsModal | `src/app/presets/PresetTransactionsModal.tsx` | 223 |
| `preset.history.summary` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTransactionsModal | `src/app/presets/PresetTransactionsModal.tsx` | 136 |
| `preset.history.update` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | UpdateDetailBlock | `src/app/presets/PresetHistoryDetail.tsx` | 229 |
| `preset.list.download` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CloudLocalAction | `src/app/presets/PresetTable.tsx` | 294 |
| `preset.list.download` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 1905 |
| `preset.list.edit` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 1746 |
| `preset.list.item` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 1384 |
| `preset.list.update` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CloudLocalAction | `src/app/presets/PresetTable.tsx` | 294 |
| `preset.list.update` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 1809, 1905 |
| `preset.list.update.blocked` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CloudLocalAction | `src/app/presets/PresetTable.tsx` | 247 |
| `preset.list.use` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PresetTable | `src/app/presets/PresetTable.tsx` | 1781 |
| `preset.source.branch` | 预设数据来源 | 设置 | PageSettings | `src/app/settings/PageSettings.tsx` | 2285 |
| `preset.source.selector` | 预设数据来源 | 设置 | PageSettings | `src/app/settings/PageSettings.tsx` | 2264 |
| `presets.compare.add` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 737 |
| `presets.compare.adopt` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 953 |
| `presets.compare.confirmsave` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 1234 |
| `presets.compare.discard` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 1113 |
| `presets.compare.onlydiff` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 728 |
| `presets.compare.redo` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 1103 |
| `presets.compare.removecolumn` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 849 |
| `presets.compare.save` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 1121 |
| `presets.compare.undo` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | CompareModal | `src/app/presets/CompareModal.tsx` | 1092 |
| `presets.page.select.compare` | 预设主链路（列表 / 详情卡 / 更新 / 使用 / 兼容 / 来源） | 预设 | PagePresets | `src/app/presets/PagePresets.tsx` | 5026 |
| `report.compact.boards` | 处理结果报告与图示 | 报告 | CompactTowerBoards | `src/app/report/CompactTowerBoards.tsx` | 312 |
| `report.compact.front` | 处理结果报告与图示 | 报告 | CompactTowerBoards | `src/app/report/CompactTowerBoards.tsx` | 347 |
| `report.compact.side` | 处理结果报告与图示 | 报告 | CompactTowerBoards | `src/app/report/CompactTowerBoards.tsx` | 356 |
| `report.compact.summary` | 处理结果报告与图示 | 报告 | CompactTowerBoards | `src/app/report/CompactTowerBoards.tsx` | 315 |
| `report.compact.top` | 处理结果报告与图示 | 报告 | CompactTowerBoards | `src/app/report/CompactTowerBoards.tsx` | 338 |
| `report.compact.zoom` | 处理结果报告与图示 | 报告 | CompactTowerBoards | `src/app/report/CompactTowerBoards.tsx` | 381 |
| `zoom.counter` | 缩放图层（比例指示） | 通用组件 | ZoomLayer | `src/components/zoom/ZoomLayer.tsx` | 595 |
