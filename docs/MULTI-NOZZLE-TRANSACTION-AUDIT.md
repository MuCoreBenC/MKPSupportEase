# 多尺寸/多口径喷嘴全程事务调研（第一阶段）

> 状态：调研初稿（2026-12-27）。需要用户提供 0.6 / 0.8 等真实切片 G-code 后补齐实机样本验证。

## 1. 目标

把 0.2 / 0.4 / 0.6 / 0.8 mm 等喷嘴从「导入头 → 涂胶/擦料塔 → 首层 → 层中 → 离塔/收尾 → 时间估算/报告」当作一次完整事务：

- 输入头/切片器 profile 的事实只解析一次，所有模块读同一份不可变事实；
- 去掉按 0.4 喷嘴/0.2 层高写死的假设；
- 每个阶段使用输入事实计算流量、体积流量速度上限、线宽/线距、层高、回抽/补料和几何；
- 旧输入缺字段时走安全默认值，不改变旧 fixture 行为。

## 2. 已落地（本轮）

- 0.2 喷嘴首层塔：按输入头 `filament_max_volumetric_speed`（mm³/s）与 `initial_layer_speed` 封顶护套、斜肋和后续模板塔的挤出速度；首层塔只在首层 `; Z_HEIGHT / ; LAYER_HEIGHT` 之后发射并补层高元数据；模板线宽按喷嘴派生。
- 首层塔流量与切片器联动：`effective_first_layer_flow = tower_first_layer_flow × initial_layer_flow_ratio × filament_flow_ratio`；合成流量同时影响 E 和体积流量速度上限。
- 缓存/黄金：新增/更新 `tower_small_nozzle_order_caps.rs` 与 `golden_integrity.rs`，全量 postprocess 测试通过。

## 3. 当前硬编码/尺寸假设清单

| # | 位置 | 现状/假设 | 对 0.2 / 0.6 / 0.8 的影响 | 事务化方向 |
|---|---|---|---|---|
| 1 | `crates/postprocess/templates/tower_layer.gcode` | 模板路径按 0.4 喷嘴、0.2 层高写死（约 0.39 mm 线距、线宽约 0.386 mm）；pass2 只按 `slice_h / 0.2 × 用户倍率` 缩放 E | 0.2 喷嘴首层之外层宽超出喷嘴；0.6/0.8 喷嘴在同一组固定线上重复覆盖/堆料，后层可能过压或几何份额失真 | 模板路径按实际喷嘴线宽/层高重算，或由事务事实统一生成线距/线宽/E；不再只缩放 E |
| 2 | `pass2/mod.rs` 模板头 | 已改为 `LINE_WIDTH: nozzle * 1.25`，但路径间距与模板几何仍固定 | 注释与真实 E/间距可能不一致 | 与 #1 一并按 `nozzle_diameter`/`initial_layer_line_width` 生成 |
| 3 | `pass2/mod.rs` 首层流量 | 已联动 `initial_layer_flow_ratio × filament_flow_ratio`；后续模板/护套/斜肋仍只吃 `tower_extrude_ratio`，未统一考虑耗材流量比 | 用户若改耗材流量比，模型与塔后层比例不一致 | 事务事实统一决定各层是否乘 `filament_flow_ratio` / `print_flow_ratio`（需按切片器模型 G-code 口径验证） |
| 4 | `pass2/mod.rs` 头部解析 | 目前只解析 `filament_max_volumetric_speed`、`initial_layer_flow_ratio`、`filament_flow_ratio`；`print_flow_ratio` 未启用；其余头参数分散在 `pass1` 各处 | 0.6/0.8 的 profile 字段（线宽、速度、回抽、加速度、体积上限）可能未进入决策 | 抽出 `JobFacts`/`TowerHeaderFacts` 统一一次扫描，保留默认值并加单测 |
| 5 | `tower/constants.rs` | 大量几何常量固定（塔心/腔体边界、`RIB_BRIM_WIDTH=3`、`RIB_MAX_CHAMFER_WIDTH=3`、`RIB_FIRST_LAYER_SHEATH_SIZE=20`、`LINE_WIDTH_MULTIPLIER=1.25`、`SPIRAL_LIFT_*` 等） | 大喷嘴下护套/斜肋/离塔螺旋的圈数、宽度和过压阈值是否仍合适未验证 | 事务层按喷嘴/线宽参数化或至少计算并校验安全范围；不改默认语义时加矩阵测试 |
| 6 | `tower/sheath.rs`、`tower/rib.rs` | 首层 E 使用 `lh*spacing/filament_area*flow*user_ratio`；未把 `filament_flow_ratio` 传入；`rib` 首 3 层速度硬上限 `3000`/`5400` mm/min（由 pass2 体积上限进一步压） | 0.6/0.8 喷嘴首层在体积上限内可能仍被固定速度封顶/或过慢；流量口径不一致 | 速度上限改从 `JobFacts` 体积上限/首层速度计算，去掉固定经验阈值或只在缺少 profile 字段时兜底 |
| 7 | `pass2/mod.rs` 后续护套/斜肋 | 现在按体积流量封顶，但流量 `flow` 只按层高判定，`layer_count==0` 才吃首层流量 | 合片/首片被跳过或重定位时边界可能用到错误流量 | 事务上下文以实际 Z/片高/层类型决定 flow |
| 8 | `pass1/glue_block.rs` | `small_feature_factor` 固定乘 `toolhead.max_speed` 作为涂胶速度；`glue_sparse_ratio` 判据 `nozzle <= 0.2`；回抽/补料/分组速度与体积流量未按喷嘴计算 | 0.6/0.8 喷嘴涂胶速度/挤出体积与细喷嘴不同；稀疏阈值目前只针对 0.2 档 | 纳入 `JobFacts`（体积流量/线宽），按喷嘴档位与 profile 校验；保留 0.2 及以下稀疏语义 |
| 9 | `pass2` 涂胶/等待/擦嘴 | `tower_wipe_mode`、`tower_safe_z_offset`、`tower_leave_wipe_speed`、`wipe_retract_mode/amount` 等直接取预设值 | 大喷嘴出料多、离塔回抽/擦嘴量可能需要按喷嘴或 profile 验证 | 事务层登记“速度/回抽/补料”不变量，0.6/0.8 样本实机验证后决定是否给上限 |
| 10 | 小阳台/无稀疏层（`support_wipe.rs`） | 默认宽度/线距（如 U 型线宽 1.6、线距 0.38、小特征速度）固定或按 0.4 基准编排 | 0.6/0.8 喷嘴可能线宽过密/过疏，或速度超过体积上限 | 读取实际喷嘴线宽与 `max_volumetric_speed`，用矩阵测试校验 |
| 11 | `compact_tower` / 碰撞余量 | 余量默认 5 mm、落点/支撑轮廓判定按固定值 | 不同喷嘴外轮廓/回抽可能影响安全余量，但当前只要求不碰撞 | 进入事务检查表，按喷嘴外径/实际线宽确认；不改现有安全语义 |
| 12 | 收尾/换料 gcode | 输入头自带 change_filament / end gcode，后处理只重排/剥离；塔收尾在 `last_tower_z` 停止 | 大喷嘴可能挤出量更大，收尾回抽/擦嘴是否足够需实机样本验证 | 在样本核对项中验证；必要时由事实层计算收尾量 |
| 13 | 打印时间估算 | 按输出移动/速度统计，已自动反映塔限速后的 F | 无喷嘴 bug；但若事务层新增限速需确保时间估算重新扫描到新 F | 事务化后保持时间估计算法统一吃最终 G-code |

## 4. 全程阶段矩阵

| 阶段 | 必须满足的不变量 | 当前状态 |
|---|---|---|
| 开始/导入 | 头事实只读解析一次；缺失/0/多值有默认；模型原始路径不被改写 | 部分满足（pass2 塔 facts 已加；全头事实待统一） |
| 首层塔 | 位于首层 `CHANGE_LAYER → Z_HEIGHT → LAYER_HEIGHT` 后；E 按有效流量；速度 ≤ `initial_layer_speed` 与体积流量上限；层高/线宽元数据正确 | 已修（0.2/0.4 验证；0.6/0.8 待样本） |
| 首层涂胶 | 涂胶速度 ≤ 事实上限；稀疏判据 `0 < nozzle <= 0.2`；不改变模型路径 | 稀疏/速度已有单测；大喷嘴待样本 |
| 层中塔片模板 | 模板 E/线距/线宽与 nozzle 匹配；主路径/拐角速度 ≤ 体积流量上限；层高过渡正确 | 模板几何仍固定，待改造 |
| 层中护套/斜肋 | 首层/后续层流量口径一致；速度封顶使用相同事实；回抽/补料不超限 | 速度封顶已有；流量口径待统一 |
| 涂胶分组/等待 | 分组速度/等待时间可预测；不因 nozzle/line width 误触发 | 现有功能；需多口径回归 |
| 碰撞/定位/无稀疏层 | 归位/小阳台/擦料线不碰撞，速度/挤出受事实约束 | 现有测试；需多口径回归 |
| 离塔/换笔/收尾 | 安全抬升、回抽/补料、AMS 卸料、end gcode 不被改动；塔停在最后胶层 | 现有输出验证；大喷嘴实机样本待核 |
| 报告/时间估算 | 与最终 G-code 字节一致的口径；统计塔高/事件正确 | 现有测试；限速后重新核对 |

## 5. 建议的统一事实（`JobFacts`）

由输入头在 pass1 入口一次扫描并传给 pass2（避免每个模块各自解析；不改变冻结 IR JSON 字段）：

- 身份/材料：`slicer_version`、`filament_type`、`filament_diameter`（当前常量 1.75，未来可选）、`nozzle_diameter`；
- 几何/层高：`initial_layer_print_height`、`layer_height`、`min_layer_height`、`max_layer_height`、`initial_layer_line_width`、`line_width`、`support_line_width`、`support_interface_line_width`；
- 流量/体积上限：`filament_max_volumetric_speed`、`initial_layer_flow_ratio`、`filament_flow_ratio`、`print_flow_ratio`（参与与否待模型 E 反算确认）、`first_layer_speed`、`outer_wall_speed`、`support_interface_speed`、`default_acceleration`、`initial_layer_acceleration`；
- 擦料塔：`wipe_tower_print_speed` / `prime_tower_max_speed`、`prime_tower_acceleration`、`filament_retraction_length` 等（按头字段存在才启用）；
- 派生：`first_layer_spacing`、`layer_spacing`、`first_layer_volume_per_mm`、`layer_volume_per_mm`、`max_feed_for_volume`、`effective_first_layer_flow`。

默认规则：缺失/非正按当前既有常量；多值（多耗材）取与当前路径一致或最保守值并写测试；旧 fixture 字节不变。

## 6. 需要用户提供的样本（0.6 / 0.8 及更多）

为了不凭猜测改大喷嘴行为，请提供（原始输入 G-code + 当前软件处理后的输出/预设，或至少原始输入）：

1. **0.6 mm 喷嘴**：一件与现有 `MKP_support_test_models` 相近的模型（PETG/PLA 各一份更好），包含同层/变层高、塔擦料、涂胶。
2. **0.8 mm 喷嘴**：同上；若常用粗层高（如 0.4/0.5/0.3）请给典型档。
3. 若方便，再给一份 **0.2 mm 新配置**（含切片器 `首层流量比 = 0.94` 的当前 profile）以及对应的 `original.gcode`，用于复核首层流量联动实机结果。
4. 每份尽量保留完整输入头（`; CONFIG_BLOCK_START … ; CONFIG_BLOCK_END`）、首层 + 至少 5 个中间层 + 最后一层的 G-code；以及使用的 MKP 预设 TOML。

收到样本前的阶段交付：完成上述 #1/#2/#3 的自动化测试矩阵（用已有 A1 样本与合成头事实），实机校验等样本到达后逐项追加。

## 7. 分阶段实施顺序

1. **P0（本轮已完成）**：0.2 / 0.4 当前修复与首层流量联动、黄金、全量测试。
2. **P1**：用户确认前端参数分组表格 → 修改布局/文案/生成物。
3. **P2（需样本）**：`JobFacts` 统一头解析（先接入 pass2 塔+涂胶，保持旧 fixture 字节）；按样本核对 0.6/0.8 首层/中间/离塔；改造固定模板几何/流量口径/省缺速度阈值；补 `multi_nozzle_transaction.rs` 矩阵与黄金说明。
4. **P3**：全阶段日志/诊断摘要（有效流量、封顶次数、体积上限来源）与报告字段，失败边界测试。

## 8. 风险与不做的事

- 不把 `MachineIr`/`FilamentIr` 新增 serde 字段破坏冻结 IR JSON 反序列化闸门；
- 不在未验证前凭喷嘴尺寸改模型原路径/用户默认值；
- 不覆盖工作区已有校准类脏改动；不提交、不推送。

## 9. 真实样本与本轮模板改造结果（2026-12-27）

### 9.1 用户提供的真实样本

- 0.2 喷嘴：`user/gcode_history/2026-12-27/12204.0_20261227_153744`（PETG，首层 0.1，层高 0.06，`initial_layer_flow_ratio=0.94`、`filament_flow_ratio=0.94`、`filament_max_volumetric_speed=1`、`initial_layer_speed=16`）。
  - 输出首层塔顺序正确，首层 F960；首层 E 已按 MKP 1.2 × 切片器 0.94 × 耗材 0.94 缩放，实测验证流量联动。
  - 最小事实片段：`crates/postprocess/tests/fixtures/multi_nozzle/nozzle_02_header.txt`。
- 0.6 喷嘴：`user/gcode_history/2026-12-27/12204.0_20261227_153816`（PETG，首层 0.3，层高 0.42，`initial_layer_flow_ratio=0.94`、`filament_flow_ratio=0.94`、`filament_max_volumetric_speed=13`、`initial_layer_speed=35`）。
  - 首层塔 F2100、线宽 0.750；但后续模板原先仍按 0.4 的固定约 0.39mm 线距/线宽输出，0.6 喷嘴（线宽约 0.62~0.75）会重叠压料；首层供料方向本身正确。
  - 最小事实片段：`crates/postprocess/tests/fixtures/multi_nozzle/nozzle_06_header.txt`。

### 9.2 本轮修复

- `tower/template.rs` 新增 `get_wiping_gcode_lines_for_nozzle`：0.4 喷嘴继续逐字节使用嵌入静态模板（既有黄金/测试不动）；其它喷嘴按 `nozzle/0.4` 缩放同一拓扑（两条嵌套方形回路 + 四条辐条）的回路间距、坐标与 E，同时保持 20×20 塔体占位不膨胀。
- `pass2` 模板体积流量按 `nozzle/0.4` 缩放后计算速度上限，避免宽线宽模板低估体积流量而超限。
- `tests/multi_nozzle_transaction.rs` 验证 0.2/0.6 真实头事实、0.4 模板逐字节不变、0.6 模板线距/挤出量放大且坐标不越界；0.8 样本到达后补同一矩阵。
- 当前仍未完成：0.8 真实实机样本回归；后续继续检查 0.6/0.8 的涂胶、离塔、尾部回抽与打印时间报告。
