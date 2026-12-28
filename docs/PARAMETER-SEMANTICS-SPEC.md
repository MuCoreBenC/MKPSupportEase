# 参数语义规范（0 / 空值 / 默认值 / 关闭 / 自动）

依据：`PARAMETER-INVENTORY.md`（元数据与行号）、`PARAMETER-OWNERSHIP-AUDIT.md`（归属判定）、`GLUE-SETTINGS-VS-PARAMS-2026-11-26.md`（两次历史提交）。本规范只定义**现状与应达成的统一口径**；未从代码确认的一律标 `待确认`。

> **2026-12-14 修正**：语义统一不得改变原有正常行为。不得把合法 `0` 改成关闭，不得把关闭 `0` 改成普通数值，不得擅自改默认值/量程/步进/处理逻辑/G-code。所有「目标」列里的迁移或收紧都是候选，需验证行为不变并获批准后才执行。

> **2026-12-14 正式原则：开关负责状态，数值负责数值。** 功能状态的唯一载体是布尔开关或枚举；数值参数只表达真实业务量。禁止「`0` = 关闭 / 跟随 / 自动 / 不覆盖 / 用旧设置」这类把功能状态塞进数字的写法。旧字段保留可读；但凡数值仍同时承担状态，必须新增显式开关拆开。少一个控件不构成理由，G-code 参数的清晰与可预测优先。

## 0. 总则

### 0.05 状态与数值分离（最高优先级）

- 一条规则：**功能是否执行 → 布尔开关；执行到什么程度 → 数值。**
- 禁止数值 `0` 兼任「关闭 / 跟随上一档 / 自动推导 / 不覆盖 / 用旧设置」；这类语义一律拆成显式字段，并在 DTO、IR、处理逻辑、界面四处用同一判据。
- 合法零值（`LiteralZero` / `NoEffect`，真实业务就是 0）保留为数值，不为了「统一」强行加开关；典型如 `bed_glue_wait_seconds = 0`（不等待）、`glue_sparse_ratio = 0`（不稀疏）。
- `Auto` / `Unset` / `Disabled` 三类**当前仍是现状**；本报告把它们逐项列为候选，只有经行为对照与明确批准（本轮已批准的 M1.1 / M1.2 见 `PARAMETER-REFACTOR-PLAN.md`）才拆成显式开关。未批准前不得擅自改判。
- 审计发现的具体命中项见本文 §7。

### 0.1 五种状态必须分开

| 状态 | 含义 | 不得混用为 |
| --- | --- | --- |
| 关闭功能 | 该机制整体不执行 | 数值零 |
| 数值为零 | 真实 0 参与计算 | 关闭 / 不设置 |
| 无额外作用 | 功能仍开，但这一格不产生补偿 | 关闭 |
| 未设置 | 用户没给，回落明确默认值或推导值 | 数值零 / 关闭 |
| 自动推导 | 由机器型号或其他参数算出，不是用户输入 | 未设置 |

### 0.2 语义码

| 码 | 定义 |
| --- | --- |
| `Disabled` | 0 明确表示关闭该功能 |
| `LiteralZero` | 0 是有效业务值，照常参与计算 |
| `NoEffect` | 0 表示不等待/不补偿，功能本身仍开启 |
| `Invalid` | 0 非法，量程下限必须 > 0 |
| `Auto` | 0 不读成 0.00，按 `autoValue` 算（当前仅 `toolhead.MKP_extrude`） |
| `Unset` | 0 或 `null` 表示没配，回落到明确默认值/机器推导值 |
| `N/A` | bool / enum / string，不适用数值零语义 |
| `待确认` | 代码未给出口径，禁止擅自规定；保留现状 |

### 0.3 统一关闭机制

- 一个功能只有一个**可写**启用判据。
- 若 0 有合法业务含义，不得用 0 兼作关闭；若 0 被规定为关闭，前端、DTO、IR、处理逻辑四处必须同一判据。
- 历史 `ba88d147` 用「`pass1` 不采集 + `edge_band::apply` 再挡一次」双层拦截，可作为范式，但**不得**据此把现有合法的 `underSupportMm = 0` 直接改成关闭。
- 前端量程只从后端 `limits` / 注册表取，禁止界面内另写一份（当前仅 5 组 limits，见 `ipc/prefs.rs:808-823`）。
- `null` / `None` 一律表示「未设置」，由 `resolved()` 回出厂值；不得把 `null` 当 0。

### 0.4 行为保护（硬约束）

- 本次语义统一只做**定义、登记、显示一致性与重复入口收敛**，不为了规范而改正常行为。
- 收紧量程（如把下限从 0 改成 10/30）会改变当前可输入范围：先列为候选，验证 G-code/切片结果不变并获批准后才执行。
- 属于 `Disabled` 的 0 不得改成 `LiteralZero`；属于 `LiteralZero` / `NoEffect` / `Auto` 的 0 不得改成 `Disabled`。
- 旧字段保留兼容读取；即使权威迁走，也不删历史配置、fixtures、快照或 i18n 文案，除非明确批准。

## 1. 设置页 38 个字段语义档案

默认值来自 `presets/client-defaults.toml`，量程来自 `app_state.rs` 常量与 `ipc/prefs.rs` limits；未转录的量程标「无 limits / 未转录」。「影响」列写最终消费点；不进 IR 的写客户端消费。「建议」列均为候选，不代表已批准执行。

| 字段 | 类型 / 默认 / 范围 | 0 语义 | 空值语义 | 启用判据 | 影响 | 建议（候选） |
| --- | --- | --- | --- | --- | --- | --- |
| `notifyOnFinish` | bool / true / — | N/A | `null` → true | 值即判据 | 通知 | 保留 |
| `uiMode` | enum `silent`/`gui` / `gui` | N/A | `null` → `gui` | 值即判据 | 界面 | 保留 |
| `autoTopOnAsk` | bool / true | N/A | `null` → true | 值即判据 | 顶栏 | 保留 |
| `glueBottomEnabled` | bool / false | N/A | `null` → false | `ir.prefs` + `ir.state` | 底面涂胶 | 保留；注意特例双写 |
| `suppressAmsUnload` | bool / true | N/A | `null` → true | 值即判据 → `PrefsIr` | 退料 | 保留 |
| `directSkipLoad` | bool / true | N/A | `null` → true | 同上 | 装料跳过 | 保留 |
| `directSkipBedLeveling` | bool / true | N/A | `null` → true | 同上 | 调平跳过 | 保留 |
| `endStageRetractEnabled` | bool / true | N/A | `null` → true | 同上 | 收尾退料 | 保留 |
| `autoTowerPosition` | enum `ask`/`auto`/`off` / `ask` | N/A | `null` → `ask` | 值即判据 | 撞塔策略 | 保留；旧布尔兼容不删 |
| `bedGlueEnabled` | bool / false | N/A | `null` → false | 总开关 | 热床预涂胶整段 | 保留；子项条件披露待确认 |
| `bedGlueAllModels` | bool / false | N/A | `null` → false | `bedGlueEnabled` 为真 | 涂胶范围 | 保留 |
| `underSupportEnabled` | bool / true | N/A | `null` → true | 值即判据 → `PrefsIr` | `pass1` 是否采集支撑 | 保留；迁修改参数为候选 |
| `underSupportMm` | number / 0.5 / 0–2 / step 0.05 | 当前 `LiteralZero`（min=0，代码 `max(0.0)`）；改为 `Disabled` 是候选 | `null` → 0.5 | `underSupportEnabled` 且阈值生效 | 支撑网格判定 | **保留现有 0 行为**；合并需行为对照与批准 |
| `forceCalibrationMode` | bool / false | N/A | `null` → false | hook 侧判据 | 校准件识别 | 保留 |
| `skipVibrationCalibration` | bool / true | N/A | `null` → true | 值即判据 | 振动校准跳过 | 保留；修 mock 默认值漂移 |
| `beginStageRetractEnabled` | bool / true | N/A | `null` → true | 值即判据 | 开始阶段收笔 | 保留 |
| `beginStageRetractZLiftMm` | number / 5 / 5–30 | `Invalid`（min=5，0 不可达） | `null` → 5 | 值即判据 | 收笔抬升 | 保留；不改量程 |
| `calibrationSafeLiftMm` | number / 10 / 6–20 | `Invalid`（min=6） | `null` → 10 | 值即判据 | 校准净空 | 保留；不改量程 |
| `zCalibrationDwellSec` | number / 2 / 1–20 | `Invalid`（min=1） | `null` → 2 | 值即判据 | Z 校准停留 | 保留；不改量程 |
| `xyCalibrationDwellSec` | number / 3 / 1–10 | `Invalid`（min=1） | `null` → 3 | 值即判据 | XY 校准停留 | 保留；不改量程 |
| `debugModeEnabled` | bool / 未转录 | N/A | `null` → 关 | 真才组装 `DebugIr` | 调试 G-code | 保留或降级为工具，待决策 |
| `debugMoveY` | number / 未转录 / 无 limits | `待确认` | `待确认` | `debugModeEnabled` | 调试 | 待确认，保留 |
| `debugCustomGcode` | string / 未转录 | N/A | `null` → 空串（显式传 null 保留） | 同上 | 调试 | 待确认，保留 |
| `debugWaitX` | number / 20 / 无 limits | `待确认` | `null` → 20 | 同上 | 调试 | 待确认，保留 |
| `debugWaitY` | number / 未转录 / 无 limits | `待确认` | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugMountWaitX` | number / 未转录 / 无 limits | `待确认` | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugMountWaitY` | number / 未转录 / 无 limits | `待确认` | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugMountX` | number / 267 / 无 limits | `待确认` | `null` → 267 | 同上 | 调试 | 待确认，保留 |
| `debugMountY` | number / 未转录 / 无 limits | `待确认` | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugUnmountWaitX` | number / 未转录 / 无 limits | `待确认` | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugUnmountWaitY` | number / 未转录 / 无 limits | `待确认` | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugUnmountX` | number / 276 / 无 limits | `待确认` | `null` → 276 | 同上 | 调试 | 待确认，保留 |
| `debugUnmountY` | number / 未转录 / 无 limits | `待确认` | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugRepeat` | number / 未转录 / 无 limits | `待确认` | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugDwellSec` | number / 2 / 无 limits | **`Disabled`**：0 折成 `None` | `null` → 2（`usePostprocPrefs.ts:184-192`） | 同上 | 调试 | 保留；只统一说明文案 |
| `debugUseTravelSpeed` | bool / 未转录 | N/A | `待确认` | 同上 | 调试 | 待确认，保留 |
| `debugTravelSpeed` | number / 20000 / 无 limits | `待确认` | `null` → 20000 | 同上 | 调试 | 待确认，保留 |
| `debugSpeed` | number / 10000 / 无 limits | `待确认` | `null` → 10000 | 同上 | 调试 | 待确认，保留 |

## 2. 客户端壳偏好

`theme` / `locale` / `slicer` / `guideShow` / `onboardShow` / `autoCleanHistory` / `autoCheckUpdate` / `online` / `copiesFollowCloud` / `autoCopyScript` / `autoUseAfterDownload` / `source`：bool 类 `false` 即关、enum/string 类 `null` → 出厂值，`0` 不适用。默认值见 `client-defaults.toml:39-53`。不进 G-code。全部保留。

## 3. 注册表 120 项零值语义分类

默认值/量程/步进以 `PARAMETER-INVENTORY.md` 的全量键名 + 行号为准（未完整转录的项不得视为无默认值）。下表只给语义判定；120 项全部保留。

### 3.1 已明确

| key | 0 语义 | 依据 | 处理（候选，不删不改行为） |
| --- | --- | --- | --- |
| `toolhead.MKP_extrude` | **`Auto`** | `registry:363-379` `zeroMeansAuto` + `autoValue` | 保留；前端显示「自动 x.xx」 |
| `wiping.glue_sparse_ratio` | `LiteralZero`（0 不稀） | `registry:2025` | 保留 |
| `wiping.ironing_keepout` | **`Disabled`**（0 关闭） | `registry:2792` | 保留；判据与文案一致 |
| `wiping.glue_edge_enabled` | `N/A`（父开关；关 = 边缘抬笔有效高度 0） | `registry`；`build.rs` | 保留；门控圈数/最小余量/高度与下方支撑采集 |
| `wiping.glue_edge_lines` | **`Disabled`**（0 = 不抬） | `registry`；`edge_band.rs` | 保留；只定边缘带范围，实际抬哪些还看最小余量 |
| `wiping.glue_edge_skip_margin` | **`LiteralZero`**（0 = 全部免抬 / 整层不抬；越大被抬范围从外沿往内扩） | `registry`；`edge_band.rs` | 保留；仅在边缘抬笔启用时生效 |
| `wiping.glue_edge_lift_height` | **`Invalid`**（下限 0.1；显式 0 按不抬处理） | `registry`；`build.rs`；`glue_block.rs` | 保留；缺键默认 2.0mm，只作用于 Edge 档 |
| `wiping.rib_extra_length` | `NoEffect`（0 不延伸） | `registry:3174` | 保留 |
| `wiping.bed_glue_wait_seconds` | `NoEffect`（0 不等，不输出 `G4`） | `registry:2572`；`bed_glue.rs:532-538` | 保留 |
| `wiping.bed_glue_preheat_temp` | `Unset` 兜底（代码 `<=0` → 50，UI min=30） | `registry:2546-2556`；`bed_glue.rs:158-164` | 权威迁设置为候选；收紧下限需行为对照与批准 |
| `wiping.bed_glue_speed` / `glue_travel_speed` | `Unset` 兜底（自定义档 0 → 退回涂胶/空驶速度） | `bed_glue.rs` 测试 `glue_feed_*` | 速度收敛为单值为候选；`glue_travel_speed` 改推导为候选；旧键保留 |
| `wiping.glue_group_gap` | `Unset`（注释称 0 折回注册表默认） | `types.rs:353-355` | 定位折回代码并钉死判据；不改行为 |
| `tower_extrude_ratio` / `tower_leave_wipe_speed` / `MKP_retract_speed` / `MKP_extrude_speed` / `speed_limit` | `Unset`（`<=0` → 硬编码默认/机器速度） | `ir/defaults.rs:26-65` | 保留；是否改推导待决策 |
| `filament.slicer` | N/A（无 0 语义，任意值被覆写） | `ir/defaults.rs:69` | 非注册表参数，记录以排除误解 |

### 3.2 其余参数：语义待逐项钉死

以下参数在注册表中有定义，但本轮未从代码确认 0 的语义，**禁止**按「0=关闭」一刀切；一律保留现状并按 `待确认` 处理：

- **距离 / 偏移 / 高度 / 补偿类**（倾向 `LiteralZero` 或 `NoEffect`，不得默认关闭）：`toolhead.offset.x/y/z`、`glue_z_offset`、`glue_z_lift_height`、`glue_z_lift_height_first_layers`、`glue_inter_model_lift_height`、`swap_hop_height`、`tower_safe_z_offset`、`glue_z_compensation_bed_bl/br/fl/fr`、`glue_z_compensation_patch_bl/br/fl/fr`、`tower_custom_layer_height`、`user_dry_time`、`wiper_x/y`。
- **速度 / 倍率 / 流量类**（0 可能为 `Invalid` 或 `Unset`，不得当关闭）：`MKP_retract_speed`、`MKP_extrude_speed`、`speed_limit`、`fan_speed`、`glue_group_speed_*`、`tower_*_speed`、`wipetower_speed`、`swap_spiral_*`、`tower_travel_accel_floor`、`support_extrusion_multiplier`、`small_feature_factor`。
- **数量 / 次数 / 周期类**（0 可能为 `Disabled` 或 `LiteralZero`，需看链路）：`glue_pass_count`、`prime_every_layer`、`prime_trigger_layers`、`disk_stagger_*`、`glue_group_wait_*`、`tower_first_layer_flow`、`ironing_*`、`rib_*`、`sheath_*`（含 deprecated 项，全部保留）。
- **模式 / 枚举 / 开关类**：`N/A`；`0` 不适用，须核对是否存在用数字 0 冒充枚举值的旧数据，不擅自清理。
- **字符串 / G-code 类**：`N/A`；空串语义另行确认，不套用 `null`。

## 4. 工作台出厂值字段

工作台是同一权威参数的出厂值编辑入口，语义随目标参数；所有字段默认保留。`UnderSupportEnabled` / `UnderSupportMm` 随 §1 迁出仅为候选，旧出厂字段保留兼容。`NUM_META`（`DefaultsPage.tsx:131-137`）写死量程，须与后端 `Spec` 和 `client-defaults.toml` 对齐，禁止第三份定义；对齐不得改现有默认行为。

## 5. 必须修复的语义冲突（不改变正常行为）

1. `skipVibrationCalibration`：`mock.ts:3895` resolved=false 与 factory/后端默认 true 不一致（`mock.ts:3942`、`client-defaults.toml:20`）。按后端统一 mock，不删字段。
2. `underSupportMm`：当前允许 0 且代码 `max(0.0)`；历史提案把 0 定为关闭支撑识别。必须先在 UI、wire、IR、`pass1`/`edge_band` 四处核对现有行为，再决定是否收敛；未确认前**不得**直接改判 `Disabled`。
3. `bed_glue_preheat_temp`：UI 下限 30，但代码把 `<=0` 当未配置；迁设置时是否收紧下限须先做 G-code 对照并获批准。
4. `debugDwellSec`：0 折成 `None` 后 UI 又显示 2，语义是「关」还是「回默认」必须写成一句用户可见后果，不改变现有折回行为。
5. `zeroMeansAuto`：`toolhead.MKP_extrude` 的 0 是自动值，不能因为「全局规范」改成关闭；这是「0 不能一刀切」的实证。

## 6. 待确认清单

1. §3.2 全部参数的 0 语义需按 `PARAMETER-INVENTORY.md` 行号逐项读注册表 `desc` 与实际消费点后补齐；本轮不补猜测。
2. 18 个 debug 字段中未转录的默认值/量程与 0 语义。
3. `glue_group_gap` 的折回代码位置。
4. 空串（G-code / 模式字符串）与 `null` 的区别是否需要在 DTO 层显式建模。
5. `Auto = Derived` 的机器推导值目前是否有统一注册表字段；若没有，新增字段前须先定义推导来源，不允许前端现算。
6. 任何 `0` 语义调整是否改变 G-code/切片结果；未做行为对照不得执行。

## 7. 全局审计：数值 0 承担功能状态的命中项（2026-12-14）

来源：`code-explorer` 对 120 个注册表参数与设置字段的只读审计。原则见 §0.05。**本表只登记，除 M1.1 / M1.2 外不实施改动**；每项均保留原字段与历史配置。

### 7.1 已批准实施（M1.1 / M1.2）

| 字段 | 现状判据 | 新模型 |
| --- | --- | --- |
| `bedGlueSpeedMmS` | `> 0` 覆盖预设，`0` 跟随（`bed_glue.rs:85`；`BedGlueSection.tsx:113`） | 新增 `customBedGlueSpeedEnabled` 开关；开关开才用数值 |
| `bedGluePreheatTempC` | 设置 `>0` → 覆盖，预设 `>0` → 跟随，否则 50（`bed_glue.rs:169`） | 新增 `customBedGluePreheatTempEnabled` 开关；开关开才用数值 |
| `glue_edge_skip_margin` | `0` = 全部免抬（整层不抬，合法阈值）；越大被抬范围从外沿往内扩 | 由父开关 `glue_edge_enabled` 统一门控；旧预设无新开关时仍沿用旧 `glue_edge_skip_enabled` 与旧设置推导 |

### 7.2 仅登记候选（本轮不改行为）

| 字段 / 参数 | 命中形态 | 证据 | 处理 |
| --- | --- | --- | --- |
| `wiping.bed_glue_speed` / `glue_travel_speed`（custom 档） | `custom > 0` 才生效，`0` 回落到涂胶速度 | `bed_glue.rs:70` | 候选：与 `*_mode` 枚举共用一处判据，待批准 |
| `wiping.glue_z_lift_height_first_layers` / `glue_z_lift_height` | 两级 `>0` 兜底，`0` 跟下一档 / 6mm | `bed_glue.rs:107` | 候选：明确 `Unset` 语义并登记推导来源 |
| `wiping.glue_inter_model_lift_height` | `>0` 取值，`0` 回退 2mm | `bed_glue.rs:130` | 候选：收紧下限为候选，需行为对照 |
| `wiping.glue_edge_lines` / `glue_edge_lift_height` / `glue_edge_enabled` | 启用开关显式门控整组；圈数 `<=0` 或有效高度 `<=0` 关闭边缘带 | `registry`；`build.rs`；`edge_band.rs`；`glue_block.rs` | 已落地：旧 `glue_edge_lift` 退役只读；旧预设无新开关时沿用中间抬升高度 |
| `wiping.ironing_coverage_threshold` | `0` 为「重叠即覆盖」独立分支，choices 写「关闭」=0 | `model_iface.rs:263`；`mod.rs:1150,1217` | 候选：拆枚举档位 |
| `wiping.wipe_retract_amount` | `==0` 自动取 0.38 | `types.rs:249`；`build.rs:181` | 候选：登记 `Auto` 推导来源 |
| `toolhead.MKP_extrude` | `0` = 自动（登记 `Auto`，一致但违反新原则） | `build.rs:507`；`valueText.ts:121` | 候选：保留现状，显示「自动」 |
| `toolhead.MKP_retract_speed` / `MKP_extrude_speed` | `<=0` 用内核默认 25 | `build.rs:531,534`；`defaults.rs:60,63` | 候选：登记 `Unset` 推导 |
| IR 机器字段 6 项（travel_speed / nozzle_diameter / first_layer_height / typical_layer_height / retract_length / wall_print_speed） | `==0.0` 即未填，统一兜底 | `ir/defaults.rs:27-44` | 候选：属于 IR 内部，非注册表，保留 |
| `wiping.ironing_keepout` | `>0` 才启用扩展抑制，`showWhen gt 0` | `build.rs:261`；`model_iface.rs:306`；`registry:2905` | 候选：数值与显示开关共存，待批准 |
| `debugDwellSec` | UI 有 Switch，后端把显式 0 折成 None | `DebugPrefsModal.tsx:390,806`；`app_state.rs:604-608` | 候选：已用布尔，仅文案需说清后果 |
| `wiping.bed_glue_wait_seconds` / `rib_extra_length` / `glue_sparse_ratio` | 字面零 / 不生效，登记与代码一致 | `registry:2656,3310,2090` | 保持现状（真实零值，非状态） |
| `zeroSemantics = "Invalid"` | 120 项未使用 | `param_registry.toml` | 保持现状 |

### 7.3 zeroSemantics 登记与实际判据不一致（仅登记）

`glue_edge_skip_margin` 已登记为 `LiteralZero`（0 = 全部免抬/整层不抬）；`ironing_coverage_threshold`（`Unknown` 实为独立分支）、`glue_inter_model_lift_height`（`Unknown` 实为回退）、`glue_z_lift_height*` / `bed_glue_speed*` / `bed_glue_preheat_temp`（`Unknown`/`Unset` 实为兜底）、`wipe_retract_amount`（`Unknown` 实为自动）、`glue_edge_lines` / `ironing_keepout`（`Disabled` 与代码一致但数字承载关闭）仍待各自的行为对照与批准后再按 §0.05 拆分。`glue_edge_lift` 已退役（只读兼容旧预设，不再写出）。
