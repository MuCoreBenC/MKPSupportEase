# 参数资产清单（全仓盘点）

盘点日期：2026-12-14。分支：`feat/preset-versioning-rework`。参考档案：`docs/GLUE-SETTINGS-VS-PARAMS-2026-11-26.md`。

本清单只记录**现状事实**，不做归属或语义的最终判定（判定见 `PARAMETER-OWNERSHIP-AUDIT.md`、`PARAMETER-SEMANTICS-SPEC.md`）。所有行号来自当前工作树；历史提交 `ba88d147`/`14135a91` 的改动均未应用。

> **2026-12-14 后续变更（本清单为盘点当日的快照，下面的数字是当时口径）**：M1.1 落地后 wire 增加 `customBedGlueSpeedEnabled` / `customBedGluePreheatTempEnabled`；M1.2 落地后注册表新增 `wiping.glue_edge_skip_margin`（上一笔）与 `wiping.glue_edge_skip_enabled`（本笔），注册表 `[[params]]` 现为 **122**（`toolhead.*` 23 + `wiping.*` 99），设置页 wire 相应增加。`client-defaults.toml` 增加两个自定义开关默认值；注册表现有 `glue_edge_skip_margin` 与 `glue_edge_skip_enabled`。当前判据以 `PARAMETER-SEMANTICS-SPEC.md` §7 与代码为准。
>
> **2026-12-26 边缘抬笔参数组重组**：注册表 `[[params]]` 现为 **142**（本次净 +1：移除 `wiping.glue_edge_skip_enabled`，新增 `wiping.glue_edge_enabled` 与 `wiping.glue_edge_lift_height`）。`wiping.glue_edge_enabled`（边缘抬笔：启用，父开关，默认 true）下挂三个子参数：`wiping.glue_edge_lines`（圈数）、`wiping.glue_edge_skip_margin`（最小余量，默认 1.0；0 = 整层不抬）、`wiping.glue_edge_lift_height`（高度，默认 2.0，范围 0.1~20）；旧 `glue_edge_lift` 保持退役字段只读兼容。界面文案不再使用「免抬」叫法；现行分组与语义以 `GLUE-HEIGHT-STATE-MACHINE.md` §4/§5/§8 与代码为准。

## 0. 盘点口径与计数

| 面 | 数量 | 权威源 |
| --- | --- | --- |
| 预设注册表 `[[params]]` | **120**（`toolhead.*` 23 + `wiping.*` 97） | `presets/registry/param_registry.toml` |
| 布局 section | 注册表 18 个 `[[tabs.sections]]`；客户端 catalog 报告 27 个 section（含 11 个无参数的 `component` 占位） | `presets/layout_schema.toml`；`src/app/params/paramRegistry.ts:13-16` |
| 设置页 wire 字段 | **38**，与 `PostprocPrefsWire` / `ResolvedPostprocPrefs` 一一对应 | `src/api/contract.ts:2883-3026`；`src/app/state/usePostprocPrefs.ts:136-206` |
| 客户端默认值键 | **31**（`[Prefs]` 16 + `[Client]` 15） | `presets/client-defaults.toml:16-53` |
| 工作台可写出厂键 | **31**（前端渲染 26，后端 `EDITABLE` 31） | `src-tauri/src/workbench/app/defaults.rs:68-264`；`src/workbench/views/DefaultsPage.tsx:55-128` |
| preferences limits | **5 组**（`zDwell` / `xyDwell` / `zLift` / `calibLift` / `underSupport`） | `src-tauri/src/ipc/prefs.rs:808-823` |

历史两次改动当前状态：注册表仍有 5 个旧键（`bed_glue_speed_mode`、`bed_glue_speed`、`glue_travel_speed_mode`、`glue_travel_speed`、`bed_glue_preheat_temp`）；`BedGlueSection` 仍只有两颗开关；`UnderSupportSection` 仍在；全仓无 `wiping.glue_edge_skip_margin`。证据见参考档案 `:47-54`。

## 1. 用户可修改入口

### 1.1 设置页 38 个 wire 字段

路径前缀：`src/app/settings/`；字段即 wire 名（camelCase）。

| 字段 | 入口与行号 | 类型 / 取值 | 当前链路 | 备注 |
| --- | --- | --- | --- | --- |
| `notifyOnFinish` | `PostprocModeSection.tsx:125` | Switch | DTO → `PostprocPrefs`；不进 IR | 通知偏好 |
| `uiMode` | `PostprocModeSection.tsx:148`（表 `:32-45`） | enum `silent`/`gui` | 同上 | 不进 IR |
| `autoTopOnAsk` | `PostprocModeSection.tsx:171` | Switch | 同上 | 不进 IR |
| `glueBottomEnabled` | `PostprocModeSection.tsx:185` | Switch | `apply_to_ir` 写 `ir.prefs.glue_bottom_enabled`；另特例写 `ir.state.glue_bottom_enabled`（`postproc_prefs.rs:69-70`） | 底面涂胶 |
| `suppressAmsUnload` | `PostprocModeSection.tsx:202` | Switch | `apply_to_ir` → `PrefsIr` | 退料屏蔽 |
| `directSkipLoad` | `PostprocModeSection.tsx:218` | Switch | 同上 | 直跳装料 |
| `directSkipBedLeveling` | `PostprocModeSection.tsx:233` | Switch | 同上 | 直跳调平 |
| `endStageRetractEnabled` | `PostprocModeSection.tsx:249` | Switch | 同上 | 收尾退料 |
| `autoTowerPosition` | `PostprocModeSection.tsx:281`（表 `:55-75`） | enum `ask`/`auto`/`off` | `apply_to_ir` → `PrefsIr`，旧布尔兼容 `de_tower_mode`（`app_state.rs:476-500`） | 撞塔三档 |
| `bedGlueEnabled` | `BedGlueSection.tsx:71-75` | Switch | `apply_to_ir` → `PrefsIr` | 热床预涂胶总开关 |
| `bedGlueAllModels` | `BedGlueSection.tsx:80-92` | Switch，仅 `bedGlueEnabled` 时显示 | 同上 | 所有模型首层也涂 |
| `underSupportEnabled` | `UnderSupportSection.tsx:68-72` | Switch | `apply_to_ir` → `PrefsIr`；`pass1/mod.rs:520-527` 仅开启时采集支撑 | 下方支撑余量（实验） |
| `underSupportMm` | `UnderSupportSection.tsx:75-93` | Number，step 0.05，limits `underSupport` 0–2 | `pass1/mod.rs:1334-1346` `max(0.0)` 构造网格 | 同上 |
| `forceCalibrationMode` | `CalibSection.tsx:111-115` | Switch | 不进 `apply_to_ir`；在 `ipc/prefs.rs`、`hook.rs`、`runtime/client_defaults.rs` 消费 | 只按外形认校准件 |
| `skipVibrationCalibration` | `CalibSection.tsx:125-129` | Switch | `apply_to_ir` → `PrefsIr` | mock 默认值漂移，见 §6 |
| `beginStageRetractEnabled` | `CalibSection.tsx:139-143` | Switch | `apply_to_ir` → `PrefsIr` | 开始阶段收笔 |
| `beginStageRetractZLiftMm` | `CalibSection.tsx:161-168` | Number，limits `zLift` 5–30 | `apply_to_ir` → `PrefsIr` | 出厂 5 |
| `calibrationSafeLiftMm` | `CalibSection.tsx:190-197` | Number，limits `calibLift` 6–20 | 同上 | 出厂 10 |
| `zCalibrationDwellSec` | `CalibSection.tsx:211-218` | Number，limits `zDwell` 1–20 | 同上 | 出厂 2 |
| `xyCalibrationDwellSec` | `CalibSection.tsx:231-238` | Number，limits `xyDwell` 1–10 | 同上 | 出厂 3 |
| `debugModeEnabled` | `DebugPrefsModal.tsx:197` | Switch | `apply_to_ir` 组装 `DebugIr` / `None`（`postproc_prefs.rs:78-102`） | 调试弹窗 |
| `debugMoveY` | `DebugPrefsModal.tsx:204` | Number | 同上 | 调试 |
| `debugCustomGcode` | `DebugPrefsModal.tsx:228,840,845` | String | 同上 | 调试 |
| `debugWaitX` | `DebugPrefsModal.tsx:275` | Number | 同上 | 调试 |
| `debugWaitY` | `DebugPrefsModal.tsx:282` | Number | 同上 | 调试 |
| `debugMountWaitX` | `DebugPrefsModal.tsx:292,294` | Number | 同上 | 调试 |
| `debugMountWaitY` | `DebugPrefsModal.tsx:304,306` | Number | 同上 | 调试 |
| `debugMountX` | `DebugPrefsModal.tsx:313` | Number | 同上 | 调试 |
| `debugMountY` | `DebugPrefsModal.tsx:328` | Number | 同上 | 调试 |
| `debugUnmountWaitX` | `DebugPrefsModal.tsx:338,340` | Number | 同上 | 调试 |
| `debugUnmountWaitY` | `DebugPrefsModal.tsx:350,352` | Number | 同上 | 调试 |
| `debugUnmountX` | `DebugPrefsModal.tsx:359` | Number | 同上 | 调试 |
| `debugUnmountY` | `DebugPrefsModal.tsx:374` | Number | 同上 | 调试 |
| `debugRepeat` | `DebugPrefsModal.tsx:385` | Number | 同上 | 调试 |
| `debugDwellSec` | `DebugPrefsModal.tsx:393,404` | Number | 后端 `0 → None` / `null → 2`（`app_state.rs:598-603,716-719`；`usePostprocPrefs.ts:184-192`） | **显式 0 = 关** |
| `debugUseTravelSpeed` | `DebugPrefsModal.tsx:411` | Switch | `apply_to_ir` → `DebugIr` | 调试 |
| `debugTravelSpeed` | `DebugPrefsModal.tsx:421` | Number | 同上 | 调试 |
| `debugSpeed` | `DebugPrefsModal.tsx:431` | Number | 同上 | 调试 |

另有非参数动作 `resetPostProcessState()`（`PostprocModeSection.tsx:306-339`），不计入参数。

### 1.2 客户端壳偏好（不在 38 项内）

| 字段 | 入口 | 说明 |
| --- | --- | --- |
| `theme` / `locale` | `PageSettings.tsx:1056-1060,1078-1082` | `api.setTheme` / `setLocale` |
| `slicer` | `PageSettings.tsx:671,1134-1144` | `useSlicerPref` |
| `guideShow` / `onboardShow` | `PageSettings.tsx:671-702` | 引导开关 |
| `autoCleanHistory` | `PageSettings.tsx:1099-1101` | 自动清历史 |
| `autoCheckUpdate` | `PageSettings.tsx:1110-1116,1746-1749` | 自动查更新 |
| `online` | `PageSettings.tsx:737,887-906` | 联网功能 |
| `copiesFollowCloud` | `PresetsSection.tsx:41-42` | 复制件跟随云端 |
| `autoCopyScript` / `autoUseAfterDownload` | `client-defaults.toml:49-50`；`DefaultsPage.tsx:109-113` | 预设行为 |
| `source` | `ClientPrefsSlice`（`contract.ts:3059-3069`） | 更新源，壳偏好 |

### 1.3 参数页 120 个注册表参数（完整键名）

渲染口径：`src/app/params/paramRegistry.ts:11-17`（名字、顺序、条数全来自 catalog）；`showWhen` 实现 `:73-78`；`zeroMeansAuto` 显示「自动 x.xx」见 `ParamRow.tsx:283-285`。

**`toolhead.*`（23）** — `presets/registry/param_registry.toml`

| key | 行号 | key | 行号 |
| --- | --- | --- | --- |
| `MKP_retract` | 279 | `MKP_retract_speed` | 325 |
| `MKP_extrude` | 355 | `MKP_extrude_speed` | 387 |
| `MKP_extrude_spread` | 417 | `MKP_retract_at` | 443 |
| `custom_mount_gcode` | 469 | `custom_unmount_gcode` | 521 |
| `pen_mount_wait_x` | 571 | `pen_mount_wait_y` | 630 |
| `pen_mount_x` | 682 | `pen_mount_speed` | 741 |
| `pen_unmount_wait_x` | 800 | `pen_unmount_wait_y` | 859 |
| `pen_unmount_x` | 911 | `pen_unmount_speed` | 970 |
| `first_pen_revitalization_flag` | 1029 | `glue_z_offset` | 1055 |
| `offset.x` | 1085 | `offset.y` | 1144 |
| `offset.z` | 1202 | `prime_length` | 1258 |
| `speed_limit` | 1296 | | |

**`wiping.*`（97）** — `presets/registry/param_registry.toml`

| key | 行号 | key | 行号 |
| --- | --- | --- | --- |
| `disable_3rd_layer_clog_detect` | 1333 | `disable_front_cover_alarm` | 1361 |
| `disable_timelapse` | 1389 | `disk_stagger_angle` | 1417 |
| `disk_stagger_max_angle` | 1449 | `disk_stagger_mode` | 1481 |
| `disk_stagger_swing_mode` | 1509 | `fan_speed` | 1537 |
| `fast_tower_mode` | 1567 | `glue_inter_model_lift_height` | 1595 |
| `glue_pass_count` | 1625 | `glue_group_mode` | 1655 |
| `glue_group_gap` | 1681 | `glue_group_speed_mode` | 1713 |
| `glue_group_speed_threshold` | 1739 | `glue_group_speed_linear_end` | 1771 |
| `glue_group_speed_long` | 1803 | `glue_group_wait_mode` | 1835 |
| `glue_group_wait_seconds` | 1861 | `glue_group_wait_by_length_mode` | 1893 |
| `glue_group_wait_threshold` | 1921 | `glue_group_wait_linear_end` | 1953 |
| `glue_group_wait_long_seconds` | 1985 | `glue_sparse_ratio` | 2017 |
| `glue_z_compensation_bed_bl` | 2046 | `glue_z_compensation_bed_br` | 2078 |
| `glue_z_compensation_bed_fl` | 2110 | `glue_z_compensation_bed_fr` | 2142 |
| `glue_z_compensation_enabled` | 2174 | `glue_z_compensation_mode` | 2200 |
| `glue_z_compensation_patch_bl` | 2228 | `glue_z_compensation_patch_br` | 2260 |
| `glue_z_compensation_patch_fl` | 2292 | `glue_z_compensation_patch_fr` | 2324 |
| `glue_z_lift_height` | 2356 | `glue_z_lift_height_first_layers` | 2386 |
| `bed_glue_speed_mode` | 2418 | `bed_glue_speed` | 2444 |
| `glue_travel_speed_mode` | 2476 | `glue_travel_speed` | 2502 |
| `bed_glue_preheat_temp` | 2534 | `bed_glue_wait_seconds` | 2564 |
| `tower_pen_wipe_mode` | 2594 | `tower_pen_wipe_interval` | 2620 |
| `have_wiping_components` | 2652 | `ironing_coverage_threshold` | 2678 |
| `ironing_e_sum_limit` | 2708 | `ironing_mode` | 2740 |
| `ironing_keepout` | 2784 | `ironing_keepout_mode` | 2814 |
| `glue_edge_lines` | 2842 | `glue_edge_lift` | 2888 |
| `min_support_interface_enabled` | 2934 | `nozzle_cooling_flag` | 2960 |
| `outer_structure` | 2986 | `prime_enabled` | 3014 |
| `prime_every_layer` | 3046 | `prime_min_path_length` | 3074 |
| `prime_per_model` | 3106 | `prime_trigger_layers` | 3134 |
| `rib_extra_length` | 3166 | `rib_fillet_wall` | 3198 |
| `rib_width` | 3226 | `sheath_base_expand` | 3258 |
| `sheath_converge_layers` | 3290 | `sheath_enable_height` | 3322 |
| `sheath_wall_width` | 3354 | `small_feature_factor` | 3386 |
| `support_extrusion_multiplier` | 3415 | `swap_hop_height` | 3454 |
| `tower_custom_layer_height` | 3484 | `tower_smooth_transition` | 3512 |
| `tower_extrude_ratio` | 3540 | `tower_first_layer_flow` | 3587 |
| `tower_glue_layer_speed` | 3634 | `tower_rib_speed` | 3666 |
| `tower_rib_speed_value` | 3694 | `tower_safe_z_offset` | 3726 |
| `tower_sheath_speed` | 3758 | `tower_leave_wipe_speed` | 3790 |
| `tower_travel_speed` | 3823 | `tower_wipe_mode` | 3855 |
| `use_ironing_path` | 3883 | `user_dry_time` | 3909 |
| `wiper_x` | 3939 | `wiper_y` | 3973 |
| `wipetower_speed` | 4007 | `xy_calibration_mode` | 4039 |
| `z_calibration_mode` | 4065 | `tower_spiral_lift_speed` | 4091 |
| `tower_leave_transfer_speed` | 4121 | `tower_travel_accel_floor` | 4151 |
| `swap_spiral_accel` | 4181 | `swap_spiral_i` | 4211 |
| `swap_spiral_j` | 4241 | `wipe_retract_mode` | 4271 |
| `wipe_retract_amount` | 4301 | | |

**按 `layout.sectionId` 可确认的分组**（依据 layout 行与 key 行顺序配对，其余见未确认项 3）：

| sectionId | 数量 | 参数 |
| --- | --- | --- |
| `custom_gcode` | 16 | 前 16 个 `toolhead.*`（`MKP_retract` … `pen_unmount_speed`） |
| `pen_revitalization` | 2 | `first_pen_revitalization_flag`、`prime_length` |
| `glue_params` | 23 | `glue_z_offset`、`glue_pass_count`、14 项 `glue_group_*`、5 项 `bed_glue_*`/`glue_travel_*`、`bed_glue_wait_seconds`、`tower_pen_wipe_*`×2、`small_feature_factor` |
| `space_offset` | 3 | `offset.x/y/z` |
| `motion` | 1 | `speed_limit` |
| `machine_specific` | 3 | `disable_3rd_layer_clog_detect`、`disable_front_cover_alarm`、`disable_timelapse` |
| `disk_action` | 4 | `disk_stagger_*` |
| `fan_control` | 1 | `fan_speed` |
| `safety_advanced` | 1 | `fast_tower_mode` |
| `z_lift` | 4 | `glue_inter_model_lift_height`、`glue_z_lift_height`、`glue_z_lift_height_first_layers`、`swap_hop_height` |
| `glue_z_compensation` | 10 | 4×`bed_*` + `enabled`/`mode` + 4×`patch_*` |
| `calibration` | 2 | `xy_calibration_mode`、`z_calibration_mode` |
| `leave_tower_dev` | 8 | `tower_spiral_lift_speed`、`tower_leave_transfer_speed`、`tower_travel_accel_floor`、`swap_spiral_accel/i/j`、`wipe_retract_mode/amount` |

**注册表元数据例外**：

- `zeroMeansAuto = true` + `autoValue` 仅 `toolhead.MKP_extrude`（`:363-379`）。
- `pinned = true`：`:1115,1174,1232,1321,2675`（3 个 offset、`speed_limit`、`have_wiping_components`）。
- `deprecated = true`：`:2194`（`glue_z_compensation_enabled`）、`:3284,3316,3348,3380`（4 个 `sheath_*`）、`:3784`（`tower_sheath_speed`）。
- `parentKey` / `showWhen` 大量存在（`:1281-1282,1440-1441,1472-1473,1500-1501,1528-1529,1586-1587,1705-1706,1763-1828,1885-2010,2069-2166,2219-2220,2251-2348,2409-2410,2467-2468,2525-2526,2643-2644,2731-2732,2833-2834,3005-3006,3065-3098` 等）。

### 1.4 工作台「默认配置」31 个后端可写键

后端 `EDITABLE`：`src-tauri/src/workbench/app/defaults.rs:68-264`；前端 `GROUPS`：`src/workbench/views/DefaultsPage.tsx:55-128`；量程写在 `NUM_META:131-137`，枚举 `CHOICES:145-172`。

| 键 | 前端渲染 | 证据 |
| --- | --- | --- |
| `Theme`、`Locale` | 是 | `DefaultsPage.tsx:60` |
| `Slicer`、`GuideShow`、`OnboardShow` | 是 | `:66` |
| `NotifyOnFinish`、`UiMode`、`AutoTopOnAsk`、`GlueBottomEnabled`、`AutoTowerPosition` | 是 | `:72` |
| `ForceCalibrationMode`、`SkipVibrationCalibration`、`BeginStageRetractEnabled`、`BeginStageRetractZLiftMm`、`CalibrationSafeLiftMm`、`ZCalibrationDwellSec`、`XyCalibrationDwellSec` | 是 | `:81-89` |
| `UnderSupportEnabled`、`UnderSupportMm` | 是 | `:97` |
| `BedGlueEnabled`、`BedGlueAllModels` | 是 | `:103` |
| `AutoUseAfterDownload`、`CopiesFollowCloud`、`AutoCopyScript` | 是 | `:112` |
| `AutoCleanHistory` | 是 | `:120` |
| `AutoCheckUpdate` | 是 | `:126` |
| `SuppressAmsUnload`、`DirectSkipLoad`、`DirectSkipBedLeveling`、`EndStageRetractEnabled` | **否** | 后端 `defaults.rs:128-150` |
| `Online` | **否** | 后端 `defaults.rs:258-263` |

## 2. 默认值与量程

### 2.1 `presets/client-defaults.toml`（31 键）

`[Prefs]`（16，进 G-code / `PrefsIr::default()`）：`GlueBottomEnabled=false:17`、`UnderSupportEnabled=true:18`、`UnderSupportMm=0.5:19`、`SkipVibrationCalibration=true:20`、`SuppressAmsUnload=true:21`、`DirectSkipLoad=true:22`、`DirectSkipBedLeveling=true:23`、`EndStageRetractEnabled=true:24`、`BeginStageRetractEnabled=true:25`、`BeginStageRetractZLiftMm=5:26`、`CalibrationSafeLiftMm=10:27`、`ZCalibrationDwellSec=2:28`、`XyCalibrationDwellSec=3:29`、`BedGlueEnabled=false:30`、`BedGlueAllModels=false:31`、`AutoTowerPosition="ask":32`。

`[Client]`（15，只进客户端壳，`:34-53`）：`Theme="system":39`、`Locale="system":40`、`Slicer="system":41`、`GuideShow=true:42`、`OnboardShow=true:43`、`NotifyOnFinish=true:44`、`UiMode="gui":45`、`AutoTopOnAsk=true:46`、`ForceCalibrationMode=false:47`、`CopiesFollowCloud=false:48`、`AutoCopyScript=true:49`、`AutoUseAfterDownload=true:50`、`AutoCleanHistory=true:51`、`AutoCheckUpdate=true:52`、`Online=true:53`。

注意 `:36` 注释称 `[Prefs]`「与上面那 12 项同一条纪律」，实际列了 16 项（未确认项 8）。

### 2.2 后端出厂镜像与量程

`src-tauri/src/runtime/app_state.rs`：`Z_DWELL=2/1/20:674-676`、`XY_DWELL=3/1/10:679-681`、`UNDER_SUPPORT_MM=0.5/0/2:684-686`、`BEGIN_STAGE_RETRACT_Z_LIFT=5/5/30:693-695`、`CALIBRATION_SAFE_LIFT=10/6/20:702-704`、`DEBUG_WAIT_X=20:710`、`DEBUG_MOUNT_X=267:711`、`DEBUG_UNMOUNT_X=276:712`、`DEBUG_SPEED=10000:713`、`DEBUG_TRAVEL_SPEED=20000:715`、`DEBUG_DWELL_SEC_DEFAULT=2:719`。

`ResolvedPostprocPrefs`（`:732-788`）38 个确定值；`resolved()`（`:540-627`）负责 `null → 出厂` 与 clamp。`PostprocPrefs`（`:286-446`）38 个 `Option<T>`，serde camelCase。

## 3. DTO 与桥接

- `src/api/contract.ts`：`ResolvedPostprocPrefs:2883-2967`（38）、`PostprocPrefsWire:2976-3026`（38，`?: T | null`）、`PostprocPrefsView:3078-3109`（`raw`/`resolved`/`factory`，factory 20 项）、`ClientPrefsSlice:3059-3069`（8）。
- `src/app/state/usePostprocPrefs.ts`：乐观合并覆盖 38 字段（`:136-206`）、`merge():73-75`、失败回滚 `:218-222`。
- `src-tauri/src/ipc/prefs.rs`：`get_postproc_prefs:716-826`（raw/resolved/factory/limits）、`set_postproc_prefs:832-843`（整格覆盖，`null` = 回出厂）。
- `src-tauri/src/runtime/postproc_prefs.rs:50-103`：`apply_to_ir` 写 `ir.prefs` 17 项 + `ir.state.glue_bottom_enabled` 特例 + `DebugIr` 整组。**不进 IR**：`notifyOnFinish`、`uiMode`、`autoTopOnAsk`、`forceCalibrationMode`（后三者另有消费链）。
- 一致性单测：`postproc_prefs.rs:115-183`（两处默认集一致）、`:185-205`、`:207-229`、`:231+`（每个 pref 落到 IR）。

## 4. IR 结构与实际消费

### 4.1 IR

`crates/postprocess/src/ir/types.rs`：

- `ToolheadIr:88-104`：`x/y/z_offset`、`max_speed = speed_limit*60`、`custom_mount/unmount_gcode`、`glue_z_offset`、`prime_length`、`mkp_retract`、`first_pen_revitalization_flag`。
- `WipingIr:108-176`：`preferred_mode`、`wiper_x/y`、`fan_speed`、`small_feature_factor`、`tower_extrude_ratio`、`user_dry_time`、`support_extrusion_multiplier`、`outer_structure`、`Tower` 子结构等。
- `GlueIr:333-421`：涂胶工艺项 + `bed_glue_speed_mode/speed`、`glue_travel_speed_mode/speed`、`bed_glue_preheat_temp`、`bed_glue_wait_seconds`、`tower_pen_wipe_mode/interval`、`z_comp_*` 等。
- `PrefsIr:731-791`：17 项后处理偏好；默认经 `client_prefs_default():801-807` 从同一份 `client-defaults.toml` 读入（`:816-828`）。
- `PrimeIr:425-432`、`SheathIr:436-441`、`RibIr:445-450`、`MachineIr:454-475`。

### 4.2 消费与 0 语义线索（仅证据）

| 参数 | 0 语义线索 | 证据 |
| --- | --- | --- |
| `toolhead.MKP_extrude` | 0 = 自动（回抽绝对值 +0.5） | `registry:363-379`；`ParamRow.tsx:283-285` |
| `wiping.glue_edge_lines` | 0 = 关，输出字节不变 | `registry:2850-2857`；`edge_band.rs:36`；`types.rs:335` |
| `wiping.glue_edge_lift` | 0 = 关（不抬） | `registry:2896-2907`；`types.rs:342-347` |
| `wiping.bed_glue_wait_seconds` | 0 = 不等，不输出 `G4` | `registry:2572-2585`；`bed_glue.rs:532-538` |
| `wiping.bed_glue_preheat_temp` | UI min=30；代码把 `<=0` 当未配、退回 50 | `registry:2546-2556`；`bed_glue.rs:158-164` |
| `debugDwellSec` | 0 = 关（折成 `None`）；`null` = 出厂 2 秒 | `app_state.rs:598-603,716-719`；`usePostprocPrefs.ts:184-192` |
| `underSupportMm` | min=0 允许；当前无「0=关」文案 | `app_state.rs:684-686`；注册表无 `glue_edge_skip_margin` |
| `wiping.glue_group_gap` | 注释称 0 在 `build` 已折回默认（代码位置未确认） | `types.rs:353-355` |
| 6 个 machine 字段 / `tower_extrude_ratio` / `leave_wipe_speed` / `mkp_*_speed` | `0`/`<=0` = 没配，回落硬编码默认 | `crates/postprocess/src/ir/defaults.rs:26-65` |
| `filament.slicer` | 无 0 语义；任意值被无条件覆写为 `BambuStudio` | `ir/defaults.rs:69` |

`fill_defaults()`（`ir/defaults.rs:26-70`）中 `== 0.0` 兜底：`travel_speed→150:27`、`nozzle_diameter→0.4:30`、`first_layer_height→0.2:33`、`typical_layer_height→0.2:36`、`retract_length→0.4:39`、`wall_print_speed→60:42`。

### 4.3 可见但未落地 / 存在于 TOML 但未进 IR

- `tower_pen_wipe_mode` / `tower_pen_wipe_interval`：注册表 `:2594,2620` 与 `GlueIr:410,413`，但 `crates/postprocess/src` 全仓仅命中 `ir/types.rs` 两行；IR 注释「预留，不产生动作」`types.rs:408-413`。
- `wiping.disable_*`、`ironing_*`、`z/x_calibration_mode`、`outer_structure`、`rib_*`、`sheath_*` 等在注册表；`WipingIr`/`GlueIr` 只覆盖其中一部分（如 `disable_3rd_layer_clog_detect` 未见同名字段）。
- `forceCalibrationMode` 不进 `apply_to_ir`，但被 `hook.rs` 等消费（另一条链）。

## 5. 重复、遗留、失效

1. **热床预涂胶**：注册表 5 个旧键（`registry:2418,2444,2476,2502,2534`）+ `GlueIr` 5 字段（`types.rs:389-404`）+ 预设 TOML/fixture 仍在写；设置页只有两颗开关；`client-defaults.toml:30-31` 只有开关默认值。
2. **下方支撑免抬**：设置页与 wire 仍在（`UnderSupportSection.tsx:68-93`、`contract.ts:2895-2897,2982-2985`）；`glue_edge_skip_margin` 不在注册表；现役相邻参数是 `glue_edge_lines`/`glue_edge_lift`（`registry:2842,2888`）。
3. **mock 默认值漂移**：`mock.ts:3895` 的 `skipVibrationCalibration` resolved=false，与同文件 factory `:3942` 及后端/`client-defaults.toml:20` 的 true 不一致。
4. **i18n 应退未退**：四语仍保留 `settings.glue.*`（6 键）与 `settings.under.*`（6 键）：`zh-CN.ts:234-247`、`en.ts:222-235`、`ja.ts:224-237`、`zh-TW.ts` 亦命中。
5. **mock/fixtures 残留**：`src/api/mockServer/data/param_registry.json:2964-3017,3062-3115` 含旧档位键；`crates/postprocess/tests/fixtures/**` 多份预设含旧键（约 20 个文件）。`workbench/built.json:1-57` 未发现旧参数名。

## 6. 未能确认 / 需进一步查证

1. 注册表 120 个 `[[params]]` 由完整键名枚举得出；工具的锚定正则 `count` 返回 0，不能做交叉验证。
2. `layout_schema.toml` 完整 section/item 计数未枚举；未确认 120 键是否每个都有对应 `items`，catalog 27 个 section 的精确来源未确认。
3. `wiping.*` 中 `have_wiping_components`、`glue_ironing_*`、`sheath_*`、`rib_*` 等键的 `layout.sectionId` 未逐行配对，§1.3 分组表只列可确认部分。
4. 120 个参数的逐项 `configKey/tomlKey/jsonKey/defaultValue/min/max/step/unit` 全表未完整转录；本清单给出全量键名与行号，可按行号补齐，未补齐项不得视为“无默认值/无量程”。
5. `forceCalibrationMode` 在 `hook.rs` 的具体判据、`ipc/prefs.rs` 其他 `set*` 命令字段未逐行读取。
6. `glue_group_gap` 的「0 折回默认」实际代码位置未定位。
7. i18n 只核了 `settings.glue.*` / `settings.under.*`；参数页 `params.*` 大量文案键的失效/重复未做全量比对。
8. `client-defaults.toml:36` 注释数字（12）与实际条目（16）不符，需确认是否为历史口径残留。

本清单为盘点底稿，不含归属/语义结论；结论与重构动作见后续三份文档。
