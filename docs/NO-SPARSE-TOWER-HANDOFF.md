# 擦料塔：无稀疏层（MKP 自建擦料塔）— 交接

> 状态：已实现并定向验证（2026-12-21）。本文只记口径与落点；历史见 `git log`。

## 1. 需求口径

- 作用对象：**MKP 自建擦料塔**（本软件 `pass2` 生成/维护的涂胶擦嘴塔），不是切片器自带的 Prime tower。
- 开关：`wiping.tower_no_sparse_layers`（配置键 `TowerNoSparseLayers`，TOML `tower_no_sparse_layers`），
  中文名「擦料塔：无稀疏层（实验性）」，默认 **`false`**；老预设 / 老 IR 缺键按关处理。
  开关关着时新调度与改写一条都不执行，原有 golden 输出不变。
- 开启后：
  - 只在有换笔/涂胶事件的层（含底面涂胶层）保留并打印塔片；没有换笔/涂胶的层（稀疏层）不打印塔片。
  - 首层底盘固定保留；塔高只按保留层自身的层厚累加（压缩塔顶）。
  - 回塔擦嘴 / 塔片打印 / 离开塔全部按压缩塔顶与安全高度改写：先横移到塔上方，再在塔上下探/抬升，不在模型上方直接写低 Z。
- 碰撞：独立的**严格碰撞检测**判定“压缩后擦料塔 + 工具头 / X 杆 / 上盖”与**按层实际模型几何**是否干涉；
  原版 `postproc/disk/collision.rs` 一行未改，继续照常跑。
  - 撞了之后按现有「智能塔位置」三档处理：`off` 停下、`auto` 自动挪塔、`ask` 先问；
    挪塔候选必须同时通过新净空规则与原版约束（占用格 / 可摆放区 / 禁区）复检；无安全位置或复检仍撞就停下。
  - 失败 / 询问都走独立通道与新文案码，并带 `noSparseTower` 记录进入 `_meta.json` 与报告页。
- 图示：报告页与失败/询问弹窗各有一组**独立分组**的两幅图（俯视图 + 高度剖视图），
  专属配色为琥珀橙 / 青 / 紫，与旧碰撞红色体系分开。

## 2. 上游参考（2026-12-21 浅克隆到 `.scratch/upstream/`，不提交）

- BambuStudio `bambulab/BambuStudio` @ `e80c5de`（2026-12-16）
  - `src/libslic3r/GCode/WipeTower.cpp`：`wipe_tower_sparse_layers_skipped`、`wipe_tower_layer_is_sparse`、
    `compute_compacted_wipe_tower_z`。
  - `src/libslic3r/Print.hpp` / `Print.cpp`：`CompactedTowerZone` / `CompactedTowerClearance`、
    塔足迹外扩螺旋包络、喷嘴锥（4mm） / 本体（`extruder_clearance_max_radius`） / X 杆（高度 + Y 带
    `0.5*extruder_clearance_dist_to_rod`） / 上盖高度、矮物体例外（`nozzle_height`）、逐层 `rise` 判定。
  - `src/libslic3r/GCode.cpp`：压缩塔下探 crash guard（先到塔上方再降；换料 gcode 抬回层高后挤出前再降）。
- OrcaSlicer `SoftFever/OrcaSlicer` @ `6cd7183`（2026-12-20）：同一套压缩层高与紧凑塔净空规则，交叉核对；
  其额外 `wipe_tower_sparse_layers_combination` 本次不做。

## 3. 本仓实现

### 3.1 内核

- `crates/postprocess/src/postproc/compact_tower/`
  - `schedule.rs`：门控（开关、`use_towers`、校准、按层、平滑延时摄影 `timelapse_type=1`、包裹检测、
    无涂胶事件）与纯规划；一层一记录，保留层用 `tower::plan::plan_layer` 从上一压缩塔顶长到
    “上一塔顶 + 本层层厚”（超 `tower_slice_bounds` 上限自动拆片）。
  - `clearance.rs`：从 G-code 头部读 6 项净空字段（`extruder_clearance_dist_to_rod`、
    `height_to_rod`、`height_to_lid`、`max_radius`、`nozzle_height`、`z_hop/-list`，缺一项报
    `E_NO_SPARSE_TOWER_001` 并列出缺失键）；按 1mm 栅格扫出每格已打印模型高度；在每个保留层
    “进入该层、本层模型尚未打印”时把 `H(格) - 该层压缩塔顶` 并入
    `W(格) = max_保留层 rise`（挪塔搜索与最终事实共用这一张表）。
    - 喷嘴圈内（距塔壳 `< 3.8mm`）允许上升 0；
    - 工具头圈内（`< bodyRadius - 0.2`）允许上升不超过 `nozzle_height`；
    - 远处在杆 Y 带内允许上升不超过 `height_to_rod`，否则不超过 `height_to_lid`。
  - `relocate.rs`：在可摆放区（打印区扣 `edgeZone`）内由粗到细搜索最近安全塔位；候选先过原版
    占用格 / 禁区约束，再过 `state_collides_at`。
- `crates/postprocess/src/postproc/pass2/mod.rs`：
  - 新增 `second_pass_with_schedule`（旧 `second_pass` 仍传 `None`）；
  - 开关打开时只按 schedule 输出保留层塔片，跳过稀疏层；`nominal_tower_height` / `last_tower_z`
    统一为压缩塔顶；
  - 塔片入口拆分 XY 横移与 Z（先到塔上方再降）；回塔擦嘴与 Shielding 擦完后先抬到
    `current_layer_height + safe_z_offset` 再横移。
- `crates/postprocess/src/pipeline/mod.rs`：pass1 之后、pass2 之前 `prepare_compact_tower` 做规划、
  严格碰撞检查与三档处理；新增 `process_with_ir_with_tower_asks` /
  `process_with_ir_deferred_print_time_with_tower_asks`（旧入口保持签名）。
- 错误码与文案：`crates/postprocess/messages.toml` 新增
  `E_NO_SPARSE_TOWER_001/002/003`、`Q_NO_SPARSE_TOWER_001`、
  `N_NO_SPARSE_TOWER_001/002`、`W_NO_SPARSE_TOWER_001/002/003`。

### 3.2 归档 / 钩子 / 前端

- `_meta.json` 顶层新键 `noSparseTower`（`CompactTowerRecord`）：
  `enabled/applied/skipReason/layersTotal/layersRetained/layersSkipped/firstLayerZ/compactedTopZ/layers/
  collision/relocation`；失败时随错误带出并归档。
- `hook_ipc.rs`：新增 `QKIND_NO_SPARSE_TOWER`、`QuestionPayload.compact`（独立几何载荷）、
  `FinishedPayload.noSparseTower`；`ask_with_compact`。
- `hook.rs`：`ChannelCompactAsk` 实现 `CompactTowerAsk`；失败按记录映射
  `W_NO_SPARSE_TOWER_001/002/003`；成功消息使用 `N_NO_SPARSE_TOWER_*`。
- `archive.rs` / `ipc/report.rs` / `contract.ts`：`noSparseTower` 透传到报告。
- 图示：
  - `src/app/report/CompactTowerBoards.tsx`：俯视图（模型轮廓、塔体/包络、喷嘴圈、工具头圈、
    X 杆扫掠带、越界区、冲突点）+ 高度剖视图（模型高度、压缩塔顶曲线、喷嘴/杆危险线、碰撞层）。
  - `PageReport.tsx` 新增独立分组 `no-sparse`；`PostProcessModal.tsx` 新增无稀疏层问句/失败分支，
    失败默认落在说明页直接展示两幅图；`CompactTowerPanel.tsx` 负责说明与倒计时。
- 参数：`presets/registry/param_registry.toml`、`presets/layout_schema.toml`、
  `crates/preset/src/{model,build,validate,write}.rs`、IR `TowerIr.no_sparse_layers`（serde 默认 false）；
  产物由 `npm run presets -- generate --all` 重新生成（随包预设、测试夹具、交付快照、mock 注册表同步）。
- 开发预览：`?pp=compact-ask` / `?pp=compact-fail`（`src/dev/ppScenes.ts`、`src/api/mock.ts`）；
  `scripts/probes/pp-modal-height.mjs` 已加入两屏等高校验清单。

## 4. 验证记录

- `cargo test -p mkpse-postprocess --test compact_tower` → 6 passed。
- `cargo test -p mkpse-postprocess --test pipeline_compact_tower` → 5 passed（关档停下、自动挪塔、询问挪塔/拒绝）。
- `cargo test -p mkpse-postprocess --lib diag::` → 29 passed（新消息码/占位符/全语言）。
- `cargo clippy -p mkpse-postprocess --all-targets -- -D warnings`、`mkpse-preset`、`mkp-support-ease` 通过。
- 原版回归：`golden_g2`、`pipeline_tower_ask`、`glue_refill`（默认关逐字节）通过；
  `mkp-support-ease` 的 `hook` / `hook_ipc` / `archive` / `ipc::report` / `presetdata::registry` 通过。
- 预设产物：`npm run presets -- generate --all` 完成，`npm run presets -- diff` 无差异；
  `presets check` 仅 `git/clean` 阻断（工作区未提交），`presets verify` 提示“已按当前源重算但未发布”
  （按约定不执行发布命令）。
- 夹具：`tests/fixtures/config/A1.toml` 用 ignored 派生器按 `build9/A1-standard.json` 刷新，
  写入 `NoSparseLayers = false` 并补齐此前已有的字段漂移；`pipeline` / `pipeline_compact_tower` 通过。
- 前端：`npx tsc -b --force`、改动文件 eslint、改动 CSS stylelint、`npm run check:i18n`、
  `npm run debug-ids`、`check-file-truth`、`check-catalog-compat`、`check-no-factory-defaults`、
  `check-data-spaces`、`check-copy`、`check:policy`、`vitest run src/app/report src/app/postprocess src/api` 通过。
  全仓 `npm run lint` 在既有 `src/app/settings/BackupModal.module.css` 的重复选择器处被 stylelint 挡住（非本功能改动）。
- 弹窗等高探针：`scripts/probes/pp-modal-height.mjs` 已加入 `compact-ask` / `compact-fail`；
  `compact-fail` 的标题按真实弹窗改为「后处理结果」（此前探针一直等「后处理进度」而超时）。
  浅色 1200 与深色 1080 两档实测：`result` / `relocate` / `compact-ask` / `compact-fail` 均为 500×412，
  等高不跳动；完整探针脚本仍需在有 dev server 的终端跑一遍收口。
