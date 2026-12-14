# 参数归属审计

依据：`docs/PARAMETER-INVENTORY.md` 的全量清单；参考 `docs/GLUE-SETTINGS-VS-PARAMS-2026-11-26.md` 两次历史提交的设计思路。只按**实际生效链路**判定，不按当前页面位置或历史命名判定；无法从代码确认的一律标 `待确认`，不擅自决定。

> **2026-12-14 修正**：审计标记不等于批准删除。原稿中的 `DELETE` 全部改为 `DELETE-CANDIDATE`（删除/退休候选），只登记证据，不进入执行。现有 120 个注册表参数、deprecated 字段、历史 TOML/fixtures 全部默认保留；未获明确批准，不删除任何字段或配置。

> **2026-12-14 正式原则**：同一业务功能只允许**一个可写权威来源**，且**功能状态必须由布尔开关 / 枚举承载，数值只表达真实数值**。不得为了减少控件把「关闭 / 跟随 / 自动 / 不覆盖 / 用旧设置」塞进数字 `0`；发现这类写法时新增显式开关拆开，旧字段保留为兼容读取，不直接删除。

## 0. 判据、保留原则与判定码

唯一归属判据：**跟机器/全局走、一开全盘生效的 → 设置；跟某份切片工艺走、随预设版本走的 → 修改参数。**

| 判定码 | 含义 |
| --- | --- |
| `KEEP-SET` | 留在设置（含客户端壳偏好） |
| `KEEP-PARAM` | 留在修改参数（预设工艺参数） |
| `MOVE→SET` | 权威来源迁往设置；旧字段按兼容保留，是否退休另议 |
| `MOVE→PARAM` | 权威来源迁往修改参数；旧字段按兼容保留，是否退休另议 |
| `MERGE` | 与另一字段合并为一个权威来源；候选登记，不直接删旧字段 |
| `DERIVE-CANDIDATE` | 推导候选，仅登记证据；未批准不改配置形态 |
| `DELETE-CANDIDATE` | 删除/退休候选，仅登记证据与影响范围；**未批准不执行** |
| `待确认` | 链路或业务边界未核实，需产品决策 |

保留原则与删除原则：

1. **保留原则**：120 个注册表参数默认全部保留，包括 `deprecated = true` 的参数；「弃用」只表示不建议新用，不等于无用，不等于可删除。
2. **行为保护**：不得为了统一规范改变原有默认值、量程、步进、处理逻辑、G-code 输出或切片结果；不得把原本合法的 `0` 改成关闭，也不得把原本表示关闭的 `0` 改成普通数值。
3. **去重原则**：发现同一业务含义多处配置时，先确定唯一权威来源；重复入口转为只读兼容或候选，**不直接删字段**。
4. **删除原则**：只有满足「完全无作用且无外部依赖」「已被完整替代且无独立使用场景」「明确批准退休」之一，并取得证据与人批准，才允许删除。本审计只提出 `DELETE-CANDIDATE`。
5. **历史配置**：旧预设、fixtures、快照、i18n 文案一律不擅自清理；即使字段退休，也要确认是否仍承担旧预设读取或历史数据识别职责。

补充规则：**一个业务含义只允许一个权威参数来源**。前端/后端默认值镜像不算第二来源，但必须一致；同一功能不得同时有布尔开关 + 数字阈值两个**可写**入口。

状态字段规则：布尔开关（或枚举档位）是「这一功能是否执行 / 走哪条路」的唯一判据；数值阈值只在开关判定为执行后表达程度。典型落地：M1.1 的 `bedGlueSpeedMmS` / `bedGluePreheatTempC` 分别配 `customBedGlueSpeedEnabled` / `customBedGluePreheatTempEnabled`；M1.2 的 `glue_edge_skip_margin` 配 `glue_edge_skip_enabled`，`0` 是真实阈值。旧字段只作兼容读取入口，不能与新字段同时生效——新开关缺席时用旧字段推导，新开关显式给出时以新字段为准。

## 1. 设置页 38 个 wire 字段

| 字段 | 判定 | 理由 / 证据 |
| --- | --- | --- |
| `notifyOnFinish` | KEEP-SET | 通知偏好，不进 IR（`postproc_prefs.rs:13-16`） |
| `uiMode` | KEEP-SET | 界面模式，不进 IR |
| `autoTopOnAsk` | KEEP-SET | 顶栏行为，不进 IR |
| `glueBottomEnabled` | KEEP-SET | 全局底面涂胶开关，写 `ir.prefs` 与 `ir.state`（`postproc_prefs.rs:51-70`） |
| `suppressAmsUnload` | KEEP-SET | 机器退料行为，全局生效 |
| `directSkipLoad` | KEEP-SET | 机器动作跳过，全局生效 |
| `directSkipBedLeveling` | KEEP-SET | 机器动作跳过，全局生效 |
| `endStageRetractEnabled` | KEEP-SET | 收尾退料，全局机器行为 |
| `autoTowerPosition` | KEEP-SET | 撞塔策略，机器级全局行为；旧布尔兼容见 `app_state.rs:476-500` |
| `bedGlueEnabled` | KEEP-SET | 热床预涂胶总开关，全局危险操作 |
| `bedGlueAllModels` | KEEP-SET | 与总开关同一功能族，条件披露（`BedGlueSection.tsx:80-92`） |
| `underSupportEnabled` | **MOVE→PARAM + MERGE（候选）** | 实际改变边缘带抬笔路径（`pass1/mod.rs:520-527,1334-1346`），随工艺走；旧 wire 字段先保留兼容，是否退休待批准 |
| `underSupportMm` | **MOVE→PARAM + MERGE（候选）** | 同上；合并为单一阈值属候选方案，现有 `0` 行为未确认前不得改 |
| `forceCalibrationMode` | KEEP-SET | 只在 hook 侧认校准件（`hook.rs:1284,1657,1931`），不进 `apply_to_ir` |
| `skipVibrationCalibration` | KEEP-SET | 机器校准行为，全局生效（默认值漂移另见 §5） |
| `beginStageRetractEnabled` | KEEP-SET | 机器收笔行为，全局生效 |
| `beginStageRetractZLiftMm` | KEEP-SET | 机器收笔高度，全局生效 |
| `calibrationSafeLiftMm` | KEEP-SET | 机器校准净空，全局生效 |
| `zCalibrationDwellSec` | KEEP-SET | 机器校准停留，全局生效 |
| `xyCalibrationDwellSec` | KEEP-SET | 机器校准停留，全局生效 |
| `debugModeEnabled` | KEEP-SET | 调试工具，全局；组装 `DebugIr` / `None` |
| `debugMoveY` | KEEP-SET | 调试工具 |
| `debugCustomGcode` | KEEP-SET | 调试工具 |
| `debugWaitX` | KEEP-SET | 调试工具 |
| `debugWaitY` | KEEP-SET | 调试工具 |
| `debugMountWaitX` | KEEP-SET | 调试工具 |
| `debugMountWaitY` | KEEP-SET | 调试工具 |
| `debugMountX` | KEEP-SET | 调试工具 |
| `debugMountY` | KEEP-SET | 调试工具 |
| `debugUnmountWaitX` | KEEP-SET | 调试工具 |
| `debugUnmountWaitY` | KEEP-SET | 调试工具 |
| `debugUnmountX` | KEEP-SET | 调试工具 |
| `debugUnmountY` | KEEP-SET | 调试工具 |
| `debugRepeat` | KEEP-SET | 调试工具 |
| `debugDwellSec` | KEEP-SET | 调试工具；`0` 折成 `None`、`null` 回出厂（语义见规范） |
| `debugUseTravelSpeed` | KEEP-SET | 调试工具 |
| `debugTravelSpeed` | KEEP-SET | 调试工具 |
| `debugSpeed` | KEEP-SET | 调试工具 |

## 2. 客户端壳偏好（不在 38 项内）

全部 `KEEP-SET`：`theme`、`locale`、`slicer`、`guideShow`、`onboardShow`、`autoCleanHistory`、`autoCheckUpdate`、`online`、`copiesFollowCloud`、`autoCopyScript`、`autoUseAfterDownload`、`source`。理由：只影响客户端外观/流程/更新，不进 G-code，随用户不随预设切换。证据：`PageSettings.tsx:1056-1082,671-702,1099-1116,737,887-906`、`PresetsSection.tsx:41-42`、`contract.ts:3059-3069`。

## 3. 注册表 120 个参数

### 3.1 明确改判的项（旧字段一律保留）

| key | 判定 | 理由 / 证据 |
| --- | --- | --- |
| `wiping.bed_glue_speed_mode` | **MOVE→SET + MERGE（候选）** | 与 `bed_glue_speed` 是同一业务含义的「档位 + 值」两格；历史 `14135a91` 论证走笔速度是全局偏好（`registry:2418`；`bed_glue.rs:715,789`）。权威迁设置；旧键保留为兼容/历史字段 |
| `wiping.bed_glue_speed` | **MOVE→SET + MERGE（候选）** | 同上，收敛成一格 mm/s（`registry:2444`）；旧键保留 |
| `wiping.glue_travel_speed_mode` | **DERIVE-CANDIDATE（待确认，保留）** | 段间横移可跟机型空驶速度（`registry:2476`；`bed_glue.rs:791-795`；历史 `:31`）；是否改为推导须先验证 G-code 行为不变 |
| `wiping.glue_travel_speed` | **DERIVE-CANDIDATE（待确认，保留）** | 同上（`registry:2502`） |
| `wiping.bed_glue_preheat_temp` | **MOVE→SET（候选，旧键保留）** | 预热温度是机器热床行为（`registry:2534`；`bed_glue.rs:158-164`；历史 `:29`）；权威迁设置，旧键保留兼容 |
| `wiping.bed_glue_wait_seconds` | KEEP-PARAM | 涂胶后等待属于工艺节奏，随预设走（`registry:2564`；`bed_glue.rs:532-538`） |
| `wiping.tower_pen_wipe_mode` | **DELETE-CANDIDATE（不执行，保留）** | 注册表与 IR 均有，但 `crates/postprocess/src` 全仓仅命中 `ir/types.rs:410`；IR 注释「预留，不产生动作」（`:408-413`）。保留字段；待确认是否仍服务旧预设识别 |
| `wiping.tower_pen_wipe_interval` | **DELETE-CANDIDATE（不执行，保留）** | 同上（`types.rs:413`） |
| `wiping.glue_z_compensation_enabled` | **MERGE 候选（不执行，保留）** | `deprecated = true`（`registry:2194`），与 `mode` 表达同一开关语义；**deprecated 不等于无用**，保留字段与旧数据兼容 |
| `wiping.sheath_base_expand` | **DELETE-CANDIDATE（不执行，保留）** | `deprecated = true`（`registry:3284`）；保留，待确认独立使用场景 |
| `wiping.sheath_converge_layers` | **DELETE-CANDIDATE（不执行，保留）** | `deprecated = true`（`registry:3316`） |
| `wiping.sheath_enable_height` | **DELETE-CANDIDATE（不执行，保留）** | `deprecated = true`（`registry:3348`） |
| `wiping.sheath_wall_width` | **DELETE-CANDIDATE（不执行，保留）** | `deprecated = true`（`registry:3380`） |
| `wiping.tower_sheath_speed` | **DELETE-CANDIDATE（不执行，保留）** | `deprecated = true`（`registry:3784`） |
| `toolhead.MKP_extrude` | KEEP-PARAM | `zeroMeansAuto = true` + `autoValue`（`registry:363-379`）；`0` = 自动，不是关闭，语义见规范 |

### 3.2 待产品决策的项（不擅自判定）

| key | 疑点 | 证据 |
| --- | --- | --- |
| `toolhead.offset.x/y/z` | `pinned = true`；是机器硬件偏移还是可随预设改的工艺偏移？若随机器走应迁设置或内部推导 | `registry:1085,1144,1202,1115,1174,1232`；`ToolheadIr:88-104` |
| `toolhead.speed_limit` | `pinned = true`；`IR max_speed = speed_limit*60`，像机器能力上限，可能应内部推导 | `registry:1296,1321`；`types.rs:88-104` |
| `wiping.have_wiping_components` | `pinned = true`；像机器能力标志，可能应内部推导 | `registry:2652,2675` |
| `wiping.disable_3rd_layer_clog_detect` | 机器专属检测开关；未见 IR 同名字段，需确认实际消费链 | `registry:1333` |
| `wiping.disable_front_cover_alarm` | 同上 | `registry:1361` |
| `wiping.disable_timelapse` | 同上 | `registry:1389` |
| `wiping.xy_calibration_mode` / `z_calibration_mode` | 校准行为，可能是机器级全局而非工艺 | `registry:4039,4065` |
| `wiping.glue_group_gap` | 注释称 `0` 在 `build` 已折回默认，代码位置未定位；语义需钉死但不得改行为 | `types.rs:353-355` |

### 3.3 其余参数：KEEP-PARAM（默认保留）

以下参数未列入 §3.1/§3.2，按现有归属**保留在修改参数**。逐项消费到最终 G-code 的细粒度核对未完成不代表已验证，见验收清单的链路验收项。

`toolhead.*`（17）：`MKP_retract`、`MKP_retract_speed`、`MKP_extrude_speed`、`MKP_extrude_spread`、`MKP_retract_at`、`custom_mount_gcode`、`custom_unmount_gcode`、`pen_mount_wait_x`、`pen_mount_wait_y`、`pen_mount_x`、`pen_mount_speed`、`pen_unmount_wait_x`、`pen_unmount_wait_y`、`pen_unmount_x`、`pen_unmount_speed`、`first_pen_revitalization_flag`、`glue_z_offset`、`prime_length`。

`wiping.*`（其余项）：`disk_stagger_angle`、`disk_stagger_max_angle`、`disk_stagger_mode`、`disk_stagger_swing_mode`、`fan_speed`、`fast_tower_mode`、`glue_inter_model_lift_height`、`glue_pass_count`、`glue_group_mode`、`glue_group_speed_mode`、`glue_group_speed_threshold`、`glue_group_speed_linear_end`、`glue_group_speed_long`、`glue_group_wait_mode`、`glue_group_wait_seconds`、`glue_group_wait_by_length_mode`、`glue_group_wait_threshold`、`glue_group_wait_linear_end`、`glue_group_wait_long_seconds`、`glue_sparse_ratio`、`glue_z_compensation_bed_bl/br/fl/fr`、`glue_z_compensation_mode`、`glue_z_compensation_patch_bl/br/fl/fr`、`glue_z_lift_height`、`glue_z_lift_height_first_layers`、`ironing_coverage_threshold`、`ironing_e_sum_limit`、`ironing_mode`、`ironing_keepout`、`ironing_keepout_mode`、`glue_edge_lines`、`glue_edge_lift`、`min_support_interface_enabled`、`nozzle_cooling_flag`、`outer_structure`、`prime_enabled`、`prime_every_layer`、`prime_min_path_length`、`prime_per_model`、`prime_trigger_layers`、`rib_extra_length`、`rib_fillet_wall`、`rib_width`、`small_feature_factor`、`support_extrusion_multiplier`、`swap_hop_height`、`tower_custom_layer_height`、`tower_smooth_transition`、`tower_extrude_ratio`、`tower_first_layer_flow`、`tower_glue_layer_speed`、`tower_rib_speed`、`tower_rib_speed_value`、`tower_safe_z_offset`、`tower_leave_wipe_speed`、`tower_travel_speed`、`tower_wipe_mode`、`use_ironing_path`、`user_dry_time`、`wiper_x`、`wiper_y`、`wipetower_speed`、`tower_spiral_lift_speed`、`tower_leave_transfer_speed`、`tower_travel_accel_floor`、`swap_spiral_accel`、`swap_spiral_i`、`swap_spiral_j`、`wipe_retract_mode`、`wipe_retract_amount`。

## 4. 工作台 31 个可写键

工作台是**出厂值编辑器**，不是第二套参数体系；其归属必须跟随对应客户端参数。所有键默认保留。

| 键 | 判定 | 理由 |
| --- | --- | --- |
| `Theme`、`Locale`、`Slicer`、`GuideShow`、`OnboardShow`、`NotifyOnFinish`、`UiMode`、`AutoTopOnAsk`、`ForceCalibrationMode`、`CopiesFollowCloud`、`AutoCopyScript`、`AutoUseAfterDownload`、`AutoCleanHistory`、`AutoCheckUpdate`、`Online` | KEEP-SET（出厂值编辑） | 对应客户端壳偏好 |
| `GlueBottomEnabled`、`AutoTowerPosition`、`SuppressAmsUnload`、`DirectSkipLoad`、`DirectSkipBedLeveling`、`EndStageRetractEnabled` | KEEP-SET（出厂值编辑） | 对应全局机器行为 |
| `BeginStageRetractEnabled`、`BeginStageRetractZLiftMm`、`CalibrationSafeLiftMm`、`ZCalibrationDwellSec`、`XyCalibrationDwellSec`、`SkipVibrationCalibration` | KEEP-SET（出厂值编辑） | 对应全局校准行为 |
| `BedGlueEnabled`、`BedGlueAllModels` | KEEP-SET（出厂值编辑） | 与设置页同一权威来源 |
| `UnderSupportEnabled`、`UnderSupportMm` | **保留；随 §1 迁移候选** | 工作台出厂值块先保留，是否随新参数退休待批准 |

`SuppressAmsUnload`、`DirectSkipLoad`、`DirectSkipBedLeveling`、`EndStageRetractEnabled`、`Online` 后端可写但前端未渲染（`defaults.rs:128-150,258-263`；`DefaultsPage.tsx` 无命中）：属于**入口缺失候选**，默认保留字段，补界面或退休需决策。

## 5. 重复来源与唯一权威判定

| 业务含义 | 当前多处 | 判定（不删字段） |
| --- | --- | --- |
| 热床预涂胶走笔速度 | 注册表 2 格 + `GlueIr` 2 字段 + 预设 TOML/fixtures + 设置 1 格 | 唯一权威迁往设置：`customBedGlueSpeedEnabled` 开关 + `bedGlueSpeedMmS` 数值；旧键保留为兼容/历史字段，是否退休待批准 |
| 热床预热温度 | 注册表 1 格 + `GlueIr` + 预设 TOML + 设置 1 格 | 唯一权威迁往设置：`customBedGluePreheatTempEnabled` 开关 + `bedGluePreheatTempC` 数值；旧键保留 |
| 下方支撑免抬 | 设置 2 格 + wire/app_state/client-defaults + i18n 6 键×四语 + 注册表 1 格 | 唯一权威为修改参数：`glue_edge_skip_enabled` 开关 + `glue_edge_skip_margin` 阈值（`0` 为真实值）；旧设置字段保留兼容读取，不与之同时生效 |
| `glue_z_compensation_enabled` vs `mode` | 注册表两格，前者 deprecated | 权威候选为 `mode`；前者保留，合并待批准 |
| `skipVibrationCalibration` 默认值 | `mock.ts:3895` resolved=false；factory/后端/`client-defaults.toml:20` true | 同一权威源镜像不一致，属缺陷；按后端统一 mock，不删字段 |
| 参数默认值/量程 | `client-defaults.toml` + `app_state.rs` 常量 + `mock.ts` + `contract.ts` limits | 允许镜像，但必须由生成器/单测咬合；禁止界面另写一份 |

## 6. 待产品决策与删除候选清单

### 6.1 删除/退休候选（均未批准，不执行）

`tower_pen_wipe_mode`、`tower_pen_wipe_interval`、`glue_z_compensation_enabled`、`sheath_base_expand`、`sheath_converge_layers`、`sheath_enable_height`、`sheath_wall_width`、`tower_sheath_speed`。原始证据见 §3.1；每一项的保留理由也必须登记：可能服务旧预设读取、历史数据识别或独立使用场景。未获明确批准，不删字段、不清理 fixtures/快照/i18n。

### 6.2 产品决策清单

1. §3.2 的 8 组参数：是否为机器级配置、是否可推导，需产品确认后再决定是否迁设置/改推导。
2. 调试弹窗 18 个字段是否属于「用户可修改参数」还是「开发者工具」：本次按设置保留，若定位为工具应调整访问限制但不删历史配置。
3. 工作台 5 个后端可写但前端未渲染的键：补界面或退休，默认保留字段。
4. 热床预涂胶总开关 `bedGlueEnabled` 与新设置速度/温度的关系：总开关关闭时是否仍显示数值框（历史 `14135a91` 采用条件披露，需确认沿用）。
5. 支撑免抬新参数名是否沿用历史 `wiping.glue_edge_skip_margin`；用户可见文案按术语表，不自造。
6. **任何删除/退休是否批准**：默认答案为「不批准，全部保留」；只有逐项给出证据与影响范围并获明确批准，才进入执行。
