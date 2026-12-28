# 参数治理重构计划（M0–M4，保留优先版）

范围：全仓用户可修改参数。依据：`PARAMETER-INVENTORY.md`、`PARAMETER-OWNERSHIP-AUDIT.md`、`PARAMETER-SEMANTICS-SPEC.md`。参考两次历史提交的设计原则，不搬代码。

> **2026-12-14 修正**：原计划把审计中的 `DELETE` 当成已批准删除，这是错误的。现修订为：120 个注册表参数、deprecated 字段、历史配置全部默认保留；`DELETE-CANDIDATE` 只登记证据，不执行。实施范围只含**明确的参数迁移**与**语义统一规则**，任何删除/退休必须单独批准。

> **2026-12-14 原则调整（已批准）**：功能状态一律由布尔开关 / 枚举承载，数值只表达真实数值。原 M1.1「`0` = 跟随预设」与 M1.2「`0` = 跟随旧设置」的过渡模型作废，改为显式开关。以**新提交追加**，不改写已落下的三个历史提交。

**本轮不执行**。边界：不推进 `publishSerial`、不打 tag、不写 `release.json`、不做软件发版；如改动注册表字节，按仓库既有 `presets` 流程生成/同步产物，但不进入发布动作。

## 0. 执行总原则

1. **保留原则**：现有参数默认保留，包括 `deprecated = true` 的参数、暂缺界面入口的字段、旧 TOML/fixtures/快照/i18n 文案。
2. **归属原则**：按「机器/全局 → 设置；切片工艺 → 修改参数」确定唯一权威来源；旧字段转为兼容读取，不直接删。
3. **语义原则**：**开关负责功能状态，数值只表达数值**；禁止用 `0` 表达关闭 / 跟随 / 自动 / 不覆盖。统一 `null`、默认值、关闭、自动推导的定义；不改变原有正常行为。
4. **去重原则**：先定唯一权威，再收敛重复可写入口；重复字段保留为候选，不直接删字段。
5. **删除原则**：只有明确证据 + 明确批准才允许删除；本计划不含任何已批准删除项。
6. **行为保护**：不得为统一结构改默认值、量程、步进、处理逻辑、G-code 输出或切片结果。

## M0：参数资产盘点

**状态：已完成**（本轮产出 `PARAMETER-INVENTORY.md`）。

- 涉及文件：`presets/registry/param_registry.toml`、`presets/client-defaults.toml`、`presets/layout_schema.toml`、`src/app/settings/**`、`src/app/params/**`、`src/api/contract.ts`、`src/app/state/usePostprocPrefs.ts`、`src-tauri/src/runtime/{app_state,postproc_prefs}.rs`、`src-tauri/src/ipc/prefs.rs`、`src-tauri/src/workbench/app/defaults.rs`、`crates/postprocess/src/ir/types.rs`、`crates/postprocess/src/{pipeline,postproc}/**`、`src/i18n/**`、`src/api/mockServer/data/**`、测试 fixtures。
- 具体改动：无（只读）。
- 前置条件：无。
- 验收标准：120 个注册表键、38 个设置字段、31 个客户端默认值键、31 个工作台可写键全部列名；重复/候选/未确认项单列。
- 验证证据：`PARAMETER-INVENTORY.md` §0–§6；`docs/GLUE-SETTINGS-VS-PARAMS-2026-11-26.md` 作为历史对照。

## M1：参数归属重构（仅明确迁移，不删除）

### M1.1 热床预涂胶：权威迁往设置，旧键保留

| 项 | 动作 |
| --- | --- |
| `bed_glue_speed_mode` + `bed_glue_speed` | 设置页新增 `customBedGlueSpeedEnabled` 开关 + `bedGlueSpeedMmS` 数值（量程 0–100 / 默认 0，量程不改）；开关关闭时完全走预设链路，开启时按数值（含真实 `0`，不出现 `F0` 由量程与文案约束）。注册表两格**保留为兼容/历史字段**，不再作为新增权威 |
| `glue_travel_speed_mode` + `glue_travel_speed` | 段间横移改跟机型空驶速度为 `DERIVE-CANDIDATE`；**两格保留**，是否停止生效待行为对照与批准 |
| `bed_glue_preheat_temp` | 设置页新增 `customBedGluePreheatTempEnabled` 开关 + `bedGluePreheatTempC` 数值（量程 0–60 / 默认 0，量程不改），写 `M190`；注册表旧键**保留兼容** |
| `bed_glue_wait_seconds` | 保留在修改参数，不动（`0` 是真实「不等待」，不拆开关） |
| 子项披露 | 沿用 `bedGlueEnabled` 总开关展开；关闭隐藏全部子项。速度 / 温度由各自自定义开关披露数值框：开启显示、关闭隐藏（决策 4 已按此落实） |
| 旧盘兼容 | wire 缺少两个新开关时：历史数值为 `> 0` ⇒ 推导开关为开；否则为关。缺字段的旧机器行为逐字节不变 |

- 涉及文件：`src/app/settings/BedGlueSection.tsx`、`src/api/contract.ts`、`src/api/mock.ts`、`src/app/state/usePostprocPrefs.ts`、`src-tauri/src/runtime/{app_state,postproc_prefs}.rs`、`src-tauri/src/ipc/prefs.rs`、`crates/postprocess/src/ir/types.rs`、`crates/postprocess/src/pipeline/bed_glue.rs`、`src/i18n/{zh-CN,zh-TW,en,ja}.ts`、`src/workbench/views/DefaultsPage.tsx`、`src-tauri/src/workbench/app/defaults.rs`。`presets/registry/param_registry.toml` 与预设 TOML/fixtures **保留旧键**，仅在必要时改注释说明权威来源。
- 前置条件：决策 4 确认；G-code 行为对照通过；不推进发布序号。
- 验收标准：
  - 唯一可写权威在设置；注册表现有键仍存在且可被旧预设读取，不出现「新权威生效、旧字段丢失」。
  - `PrefsIr` 有 2 个新字段，`apply_to_ir` 一处桥接；前端量程读 `prefs.limits`。
  - 除批准的变化外，`F` / `M190` / `G4` 与改前一致；绝不输出 `F0`。
- 验证证据：`bed_glue.rs` 单测；`postproc_prefs.rs` 出厂镜像一致单测；同一份切片原版 G-code 改前/改后对照。

### M1.2 下方支撑免抬：权威迁往修改参数，旧字段保留

| 项 | 动作 |
| --- | --- |
| `underSupportEnabled` + `underSupportMm` | 新增 `wiping.glue_edge_skip_enabled` 布尔开关 + 既有 `wiping.glue_edge_skip_margin` 阈值作为权威；设置页两字段**保留为兼容读取**，不直接删除 wire/DTO/后端字段 |
| 设置页块 | `UnderSupportSection.tsx` **先保留**；待决策确认是否隐藏为「旧版兼容」或迁出。历史文案不清理 |
| DTO/后端 | `PostprocPrefs` / `PrefsIr` / wire 两字段保留；新开关与阈值从预设侧注入，旧字段仍可解析历史盘 |
| 判据 | `glue_edge_skip_enabled` 为开时才执行边缘带支撑免抬；`glue_edge_skip_margin` 的 `0` 是合法阈值，不再表示「跟随旧设置」。新开关缺席时按旧设置推导；两者不得同时生效 |

- 涉及文件：`src/app/settings/UnderSupportSection.tsx`、`src/app/settings/PageSettings.tsx`、`src/api/contract.ts`、`src/api/mock.ts`、`src/app/state/usePostprocPrefs.ts`、`src-tauri/src/runtime/{app_state,postproc_prefs}.rs`、`src-tauri/src/ipc/prefs.rs`、`presets/registry/param_registry.toml`、`crates/postprocess/src/ir/types.rs`、`crates/postprocess/src/postproc/pass1/{mod,edge_band}.rs`、`src/i18n/**`、`src/workbench/views/DefaultsPage.tsx`、`src-tauri/src/workbench/app/defaults.rs`。
- 前置条件：决策 5（命名）确认；`0` 行为对照通过；新参数排在「边缘抬起高度」后、与边缘带条数共用 width 判据。
- 验收标准：新参数落在修改参数；旧设置字段仍可读写历史配置；0/0.5/2.0 三档行为与改前一致或按批准变化；不删字段、不清文案。
- 验证证据：真实样本回归（抬笔次数对照）；`fixtures/glue` 摘要；新旧盘兼容测试。

### M1.3 候选清单（登记，不执行）

- `DELETE-CANDIDATE`：`tower_pen_wipe_mode`、`tower_pen_wipe_interval`、`glue_z_compensation_enabled`、`sheath_base_expand`、`sheath_converge_layers`、`sheath_enable_height`、`sheath_wall_width`、`tower_sheath_speed`。原始证据见归属审计 §3.1；本阶段**全部保留**，只登记影响范围与保留理由。
- `DERIVE-CANDIDATE`：`offset.*`、`speed_limit`、`have_wiping_components`、`glue_travel_speed_*`。待决策，不擅自迁设置或改推导。
- `待确认`：3 个 `disable_*`、`xy/z_calibration_mode`、`glue_group_gap` 的语义与链路。
- 工作台 5 个后端可写但前端未渲染的键：默认保留，补界面或退休取决策 3。

## M2：数值语义统一（登记与显示一致，不改行为）

- 涉及文件：`presets/registry/param_registry.toml`（新增语义元数据）、`src-tauri/src/presetdata/registry.rs` 与 `src/api/contract.ts`（DTO 透传）、`src/components/field/{types,NumberField,FieldControl}.tsx`、`src/app/params/valueText.ts`、`src-tauri/src/runtime/{app_state,postproc_prefs}.rs`、`crates/postprocess/src/ir/{types,defaults}.rs`、`src/app/state/usePostprocPrefs.ts`。
- 具体改动：
  1. 注册表为数值参数增加**零值语义**字段（建议 `zeroSemantics = Disabled|LiteralZero|NoEffect|Invalid|Auto|Unset|待确认`），把现有 `zeroMeansAuto` / `autoValue` 纳入同一体系。
  2. 前端数字控件与 `valueText` 从该字段决定显示「关 / 自动 x.xx / 0.00」，禁止按 key 写死；显示只反映现有行为，不改变它。
  3. **不擅自收紧量程**：`bedGluePreheatTempC`、`bedGlueSpeedMmS`、`beginStageRetractZLiftMm`、`calibrationSafeLiftMm`、dwell 的现有下限保持；任何收紧列为候选并做 G-code 对照与批准。
  4. 修 `mock.ts:3895` 默认值漂移；`debugDwellSec` 的 0→`None`→显示 2 写成一句用户可见后果，不改变折回行为。
  5. 给全部参数逐项补 `zeroSemantics`；未确认前保留 `待确认`，不得批量填 `Disabled`，也不得改默认值。
- 前置条件：M1 完成；行为保护清单逐项核对；语义冲突修复不触及正常路径。
- 验收标准：
  - 同一功能只有一个可写启用判据；重复字段为兼容只读候选。
  - `null` / 0 / 默认值 / 自动推导四处判据一致；`zeroMeansAuto` 的 `MKP_extrude` 仍显示自动而不是 0.00。
  - 语义元数据进入 catalog 并可见；前端不再按 key 硬编码。
- 验证证据：`valueText.test.ts`、`crates/preset/tests/ranges.rs`、`postproc_prefs.rs` 镜像一致单测、边界值测试（0 / null / min / max）。

## M3：配置管理规则统一（非清理）

- 涉及文件：M1/M2 全部文件，加 `src/api/mockServer/data/**`、`src/i18n/**`、`workbench/.snapshots/**`、`workbench/built.json`、`preset-data/*/delivery/**`、`docs/PARAM-EFFECT-LEDGER.md`。
- 具体改动：
  1. 建立**唯一权威来源**规则：同一业务含义只登记一个权威项；重复字段标为兼容/候选，不删除。
  2. 默认值/量程/步进统一由注册表 + 后端镜像 + 生成器维护；界面 limits 只从后端读；工作台 `NUM_META` 与后端 `Spec` 对账，**对账不改行为**。
  3. 建立长期闸：新增参数必须填归属与零值语义；同一业务键不得同时成为注册表与 `client-defaults.toml` 的权威；`DELETE-CANDIDATE` 只登记，不进入清理流程。
  4. 历史配置（旧 TOML/fixtures/快照/i18n）保留；如需退休，另起经批准的任务。
- 前置条件：M1、M2 完成；决策 1–6 已关闭。
- 验收标准：无「同一业务含义两个可写权威入口」；参数定义可追溯；`presets check` / `presets diff` / `presets verify` 通过（按既有工作流，不发布）。
- 验证证据：`npm run lint`、`presets check/diff/verify`、唯一权威映射表。

## M4：完整验收

| 验收项 | 方法 | 通过标准 |
| --- | --- | --- |
| 参数归属 | 对照 `PARAMETER-OWNERSHIP-AUDIT.md` 逐项查 UI/注册表/后端位置 | 每项唯一权威；候选字段保留且有标注 |
| 行为保护 | 改前/改后 G-code、切片结果对照 | 仅出现经批准的迁移变化；无意外差异 |
| 参数读写一致性 | `get/set_postproc_prefs` 往返；前端 DTO 与后端结构字段数一致 | 字段保留；null 回出厂 |
| 0 / null 边界 | 每个数值参数跑 0、null、min、max | 与 `zeroSemantics` 一致；原合法 0 未被改坏 |
| 设置/预设隔离 | 切换预设前后对比设置值；切换设置前后对比预设 TOML | 互不影响 |
| 真实切片样本 | 同一原版跑 0/0.5/2.0 等档 | 抬笔次数/路径与改前或批准目标一致 |
| 候选保留扫描 | 全仓检索 `DELETE-CANDIDATE` 字段 | 全部仍存在；无擅自删除 |
| 构建闸 | `npm run lint`、`npm run version:check`、相关模块测试 | 全绿；不触发发布 |

## M5：全量零值状态审计（2026-12-14，登记）

- 覆盖：120 个注册表参数 + 38 个设置字段 + 6 个 IR 机器字段。
- 结果：除 M1.1 / M1.2 外另发现 13 组数值承担状态的候选（`PARAMETER-SEMANTICS-SPEC.md` §7.2）和 9 组登记不一致（`§7.3`）。
- 处置：只登记证据、证据路径与建议类别；**不擅自改行为**。合法字面零（`bed_glue_wait_seconds`、`glue_sparse_ratio`、`rib_extra_length`）明确保持现状。
- 已实施：仅 M1.1（显式自定义开关）与 M1.2（显式启用开关）。

## 执行顺序与回滚

1. M2 先做语义**登记与显示一致性**，把现有行为钉死，避免迁移时误改 0。
2. M5 全量审计登记候选；M1.2、M1.1 按已批准的显式开关方案重构，旧字段保留。
3. M3 固化规则，M4 验收。`DELETE-CANDIDATE` 与 M5 候选项始终不进入执行。

回滚按里程碑粒度：`git revert` 对应提交；预设产物按 `presets generate` 回归，不手工改 catalog/manifest。任何一步出现「新目录已生效、旧版本已丢」类风险，停在原地按 `docs/PRESET-WORKFLOW.md` 处理。
