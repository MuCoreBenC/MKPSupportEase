# 参数治理验收清单（保留优先版）

本清单用于两件事：① 验收本轮**审计交付物**是否完整；② 作为后续 M1–M4 执行时的验收底稿。打勾只代表「已核实并有证据」，不代表已改代码。

> **2026-12-14 修正**：原清单把审计标记 `DELETE` 当成已批准删除，已撤销。现统一为 `DELETE-CANDIDATE`（候选，不执行）。120 个注册表参数、deprecated 字段、历史 TOML/fixtures/快照/i18n 默认全部保留。

## 1. 本轮交付物自检

- [x] `PARAMETER-INVENTORY.md`：120 个注册表参数、38 个设置字段、31 个客户端默认值键、31 个工作台可写键全部列名。
- [x] `PARAMETER-OWNERSHIP-AUDIT.md`：逐项判定 `KEEP-SET` / `KEEP-PARAM` / `MOVE` / `MERGE` / `DERIVE-CANDIDATE` / `DELETE-CANDIDATE` / `待确认`；候选只登记证据，不是批准删除。
- [x] `PARAMETER-SEMANTICS-SPEC.md`：给出 `Disabled` / `LiteralZero` / `NoEffect` / `Invalid` / `Auto` / `Unset` / `N/A` / `待确认` 语义码，逐项落到参数；保留原有正常行为。
- [x] `PARAMETER-REFACTOR-PLAN.md`：M0–M4 里程碑，每项含文件、改动、前置条件、验收标准、验证证据；实施范围只含明确迁移与语义统一。
- [x] `PARAMETER-ACCEPTANCE-CHECKLIST.md`：本文件，含未确认项、待产品决策项与删除候选清单。
- [x] 未修改任何业务代码；唯一写入为 `docs/` 下的审计/计划文档。
- [x] 未执行预设发布、软件发版、tag 或 `release.json` 写入。
- [x] 没有任何参数、deprecated 字段或历史配置被删除或清理。

## 2. 覆盖性验收

| 检查 | 期望 | 现状 |
| --- | --- | --- |
| 注册表 `[[params]]` | 120（23 `toolhead.*` + 97 `wiping.*`） | 已列名，见 INVENTORY §1.3 |
| 设置页 wire 字段 | 38 | 已列名，见 INVENTORY §1.1 |
| 客户端默认值键 | 31（Prefs 16 + Client 15） | 已列名，见 INVENTORY §2.1 |
| 工作台可写键 | 31（前端 26 + 后端独有 5） | 已列名，见 INVENTORY §1.4 |
| 重复/候选项 | 热床预涂胶 5 键、支撑免抬 2 字段、无作用候选 2 键、deprecated 6 键 | 已列为候选并保留，见 OWNERSHIP §3.1、§5、§6.1 |
| 0 语义明确项 | 注册表 11 组 + 设置 4 组 | 已列，见 SEMANTICS §1、§3.1 |
| 未确认项 | 显式列出，不用推测补齐 | 见本文 §4 |
| 删除执行项 | **0 项** | 所有候选均未批准 |

## 3. 执行阶段验收（M1–M4）

### M1 归属重构（仅明确迁移）

- [ ] 设置页有速度（mm/s）与预热温度（°C）两格，量程来自后端 limits；注册表中 `bed_glue_speed_mode` / `bed_glue_speed` / `bed_glue_preheat_temp` **仍存在**并可读旧预设。
- [ ] `glue_travel_speed_mode` / `glue_travel_speed` 仍存在；是否改跟机型空驶速度按决策执行，不默认删除。
- [ ] `bed_glue_wait_seconds` 仍在修改参数，0 不输出 `G4`。
- [ ] 新支撑免抬参数落在修改参数；`UnderSupportEnabled` / `UnderSupportMm` 旧 wire 字段仍保留兼容；设置页块是否隐藏按决策执行，**不删文案**。
- [ ] 新参数 0 的语义按行为对照确认；原合法 0 未被擅自改判关闭。
- [ ] 8 个 `DELETE-CANDIDATE` 字段仍存在，保留理由与影响范围已登记；无擅自清理 layout/catalog/mock/fixtures/i18n/快照。
- [ ] 工作台独有 5 键按决策 3 补界面或标注退休候选，字段保留。

### M2 语义统一（登记与显示一致）

- [ ] 注册表有统一零值语义元数据；`zeroMeansAuto` 纳入同一体系。
- [ ] 前端不按 key 硬编码 0 的显示；`MKP_extrude` 仍显示「自动 x.xx」。
- [ ] 每个数值参数在 0 / null / min / max 四边界有测试；原合法 0 行为不变。
- [ ] `skipVibrationCalibration` mock 默认值与后端一致。
- [ ] `debugDwellSec` 的 0 语义在 UI 与后端一致且有用户可见后果文案，折回行为不变。
- [ ] 未确认参数保持 `待确认`；无批量填 `Disabled`。
- [ ] 默认值、量程、步进未被擅自收紧；收紧项均列为候选并完成行为对照与批准。

### M3 配置管理规则统一（非清理）

- [ ] 无「同一业务含义两个可写权威入口」；重复字段标为兼容/候选且保留。
- [ ] 默认值/量程/步进只有注册表 + 后端镜像 + 生成器，界面无第二份。
- [ ] 历史配置（TOML/fixtures/快照/i18n）未被清理；候选字段全仓仍可检出。
- [ ] `presets check` / `diff` / `verify` 通过，无未看过的差异。
- [ ] `npm run lint`、`npm run version:check` 全绿。

### M4 实证验收

- [ ] 设置切换不改预设 TOML；预设切换不改设置值。
- [ ] 同一份切片原版跑 0/0.5/2.0 等档，抬笔次数与改前或批准目标一致。
- [ ] 改前/改后 G-code diff 只含已批准的迁移变化，无意外差异。
- [ ] 参数页 UI 字段数与 catalog 条数一致；候选字段有标注而非被清除。

## 4. 未确认项（本轮不补猜测）

来自 `PARAMETER-INVENTORY.md` §6：

1. 注册表 120 项计数由键名枚举得出，正则 `count` 未能交叉验证。
2. `layout_schema.toml` 完整 section/item 计数未枚举；未确认 120 键是否每个都有对应 `items`，catalog 27 个 section 的精确来源未确认。
3. `wiping.*` 中 `have_wiping_components`、`glue_ironing_*`、`sheath_*`、`rib_*` 等的 `layout.sectionId` 未逐行配对。
4. 120 项的逐项 `configKey/tomlKey/jsonKey/defaultValue/min/max/step/unit` 全表未转录；只有键名 + 行号，补齐前不得视为「无默认值」。
5. `forceCalibrationMode` 在 `hook.rs` 的具体判据、`ipc/prefs.rs` 其他 `set*` 命令字段未逐行读取。
6. `glue_group_gap` 的「0 折回默认」代码位置未定位。
7. i18n 只核了 `settings.glue.*` / `settings.under.*`；参数页 `params.*` 文案键未做全量失效/重复比对。
8. `client-defaults.toml:36` 注释数字 12 与实际 16 项不符，需确认是否历史口径残留。

来自 `PARAMETER-SEMANTICS-SPEC.md` §6：

9. 注册表其余参数的 0 语义未逐项钉死；一律保留现状。
10. 18 个 debug 字段中未转录的默认值/量程与 0 语义。
11. 空串与 `null` 是否需要在 DTO 层显式建模。
12. `Auto = Derived` 的机器推导值是否有统一注册表字段；若无，新增前必须先定义推导来源。

来自 `PARAMETER-OWNERSHIP-AUDIT.md` §3.2、§6：

13. 3 个 `offset`、`speed_limit`、`have_wiping_components`、3 个 `disable_*`、`xy/z_calibration_mode` 是否机器级/可推导。
14. 8 项 `DELETE-CANDIDATE` 是否有独立使用场景或旧预设识别职责；未确认前一律保留。

## 5. 待产品决策（需人拍板，AI 不擅自决定）

| # | 决策点 | 默认建议（非结论） | 影响 |
| --- | --- | --- | --- |
| 1 | `offset.*` / `speed_limit` / `have_wiping_components` 是否属机器级配置 | 按实际链路确认后再定；不先动 | M1.3 |
| 2 | 18 个 debug 字段算「用户参数」还是「开发者工具」 | 本次按设置保留；若定位工具调整访问限制，不删历史配置 | M0 口径、M2 |
| 3 | 工作台 5 个后端可写但前端未渲染的键 | 默认保留；有实际用途则补界面，否则标注退休候选 | M1.3 |
| 4 | 热床预涂胶总开关关闭时是否仍显示速度/温度框 | 沿用 `14135a91` 的条件披露，先做行为对照 | M1.1 |
| 5 | 支撑免抬新参数名 | 沿用历史 `glue_edge_skip_margin`；用户可见文案按术语表，不自造 | M1.2 |
| 6 | 8 项 `DELETE-CANDIDATE` 及任何 deprecated 字段是否批准删除/退休 | **默认不批准，全部保留**；只有逐项证据 + 明确批准才执行 | M1.3、M3、M4 |

## 6. 最终可回答性

对任意一个用户可修改参数，执行完 M1–M4 后必须能从以下五份文档唯一回答：

| 问题 | 答案所在 |
| --- | --- |
| 放在哪里、由谁管理 | `PARAMETER-OWNERSHIP-AUDIT.md` + `PARAMETER-INVENTORY.md` |
| 什么情况下生效 | `PARAMETER-INVENTORY.md` 生效链路 + `PARAMETER-SEMANTICS-SPEC.md` 启用判据 |
| `0` 代表什么（现状，不得擅改） | `PARAMETER-SEMANTICS-SPEC.md` |
| 没设置时怎么办 | `PARAMETER-SEMANTICS-SPEC.md` 空值语义 + `client-defaults.toml` 出厂值 |
| 最终影响什么 | `PARAMETER-INVENTORY.md` IR/处理链 + M4 G-code 对照证据 |

若某一项在五份文档中无法定位到唯一答案，视为验收未通过，需回到对应里程碑补齐。
