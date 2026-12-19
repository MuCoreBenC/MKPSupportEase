# 涂胶高度统一状态机（2026-12-19）

> 状态：**已落地（M1–M4）并完成三份 51968.2 样本逐块验收（M5）**。
> 本文是涂胶高度判据、参数相互影响与测试口径的唯一说明；实现改动集中在
> `crates/postprocess/src/postproc/pass1/{arc_geom,edge_band,contact_region,glue_height,glue_block,mod,support_face}.rs`，
> 参数分组在 `presets/registry/param_registry.toml` + `presets/layout_schema.toml` 的 `glue_height` 组。

## 1. 为什么要重做

改一个开关（支撑免抬 / 边缘抬起高度 / 边缘带条数）会让另一处的 Z 反向变化。根因不是某个阈值调得不合适，而是三层缠在一起：

1. **几何被错切**：边缘带只认 `G1`，遇到 `G2/G3` 不更新笔位也不采样，圆弧后的 `G1` 被按旧坐标切成不存在的「假弦」；
2. **规则互相否决**：压模型抬升被挂在「笔已经被边缘带抬起」这个前提上，支撑免抬删掉边缘标记后，连压模型抬升一起取消；
3. **高度靠历史状态推**：`pen_is_up` 在块内存在压模型标记时把门槛设成模型档，Hop 数值与模型档相同会被判成「没抬起」，跳转后的涂胶弧不落笔；`edge_lift=0` 还连带把同面平飞从边缘档改成 Hop。

## 2. 现有（旧）状态转移图

```mermaid
stateDiagram-v2
    [*] --> LandedLand
    LandedLand --> LandedEdge: EDGE_RAISE 文本标记
    LandedEdge --> LandedLand: EDGE_NORMAL 文本标记
    LandedEdge --> LandedModel: over_model 且笔已高于 land
    LandedModel --> LandedEdge: 离开模型区
    LandedLand --> Hop: 跳转 / 段间平飞
    LandedEdge --> Hop: 跳转
    LandedModel --> Hop: 跳转
    Hop --> LandedLand: pen_is_up 成立才落笔
    Hop --> LandedEdge: 命中 EDGE_RAISE
    Hop --> LandedModel: 命中 over_model
    LandedLand --> Travel: 收笔 / 换笔
    LandedEdge --> Travel: 收笔 / 换笔
```

问题：`LandedModel` 的进入条件依赖笔已经高于 land；`Hop` 数值等于 `ModelLift` 时 `pen_is_up` 为假导致不落笔；`low_travel` 由 `edge_lift > 0` 决定；所有过渡依赖前序状态与数值比较。

## 3. 统一模型（三层）

```text
几何事实层：Curve(Line/Arc) 真实弧几何 -> MoveFacts { is_glue, on_edge, under_support_ok, over_model }
                    │
纯函数决策层：decide_target(facts, params) -> GlueTarget { Land, EdgeLift, ModelLift }
                    │
显式状态层：PenController { Travel | Hop | Landed(target) } -> 只在目标/状态变化处发 Z
```

- **几何事实层**：`arc_geom::Curve` 是唯一的直线/圆弧契约（`from/to/length/point_at/tangent_at/sub_curve/sub_move_line/sample_points`）；`parse_motion` 统一解析 G1/G2/G3，所有带 XY 的移动都推进笔位（含空走、负 E、解析失败的圆弧）。`edge_band::collect_moves` 把 G1/G2/G3 涂胶移动都纳入覆盖网格与切段，切段输出子曲线而不是直线；压模型判定 `segment_below_model_flags` 与下方支撑采集都沿真实弧采样。
- **纯函数决策层**：`glue_height::decide_target(&MoveFacts, &HeightParams)` 不看笔当前高度、不看前一条路径、不看文本标记。同一几何事实必得同一目标档。
- **显式状态层**：`glue_height::PenController` 只负责「从当前状态到目标状态要不要发一次 Z」。`reach(target)` 无条件进入 `Landed(target)`；`Hop` / `Travel` 只用于空驶与收笔，不决定下一段涂胶目标。

### 3.1 目标状态转移图

```mermaid
stateDiagram-v2
    [*] --> Travel
    Travel --> Hop: 段间空驶 / 跳转
    Hop --> LandedLand: 进入涂胶 reach(Land)
    Hop --> LandedEdge: 进入涂胶 reach(EdgeLift)
    Hop --> LandedModel: 进入涂胶 reach(ModelLift)
    LandedLand --> LandedEdge: 目标变为 EdgeLift
    LandedLand --> LandedModel: 目标变为 ModelLift
    LandedEdge --> LandedModel: 目标变为 ModelLift
    LandedEdge --> LandedLand: 目标变为 Land
    LandedModel --> LandedEdge: 目标变为 EdgeLift
    LandedModel --> LandedLand: 目标变为 Land
    LandedLand --> Hop: 离开涂胶去空驶
    LandedEdge --> Hop: 离开涂胶去空驶
    LandedModel --> Hop: 离开涂胶去空驶
    LandedLand --> Travel: 收笔 / 换笔
    LandedModel --> Travel: 收笔 / 换笔
    Hop --> Travel: 结束 / 换笔
```

实现约定：
- `PenState::Landed(target)` 只承载目标档语义；`reach` 即使遇到 `Hop` 数值等于 `ModelLift` 也必须切到 `Landed(ModelLift)` 并恢复涂胶速度 F（`ReachResult.entered_from_travel`）。
- 段间空驶统一在 `emit_travel_run` 里进入 `Hop`（`PenController::lift_for_travel` / `go_hop`），不再用 `same_face && edge_lift > 0` 决定平飞档。
- 空驶结束（`next_glue_target` 找到下一条涂胶移动）立刻 `reach_for_glue(target)` 落到目标档，不把 Hop 当成下一段落笔状态。
- 段首回位、多遍涂胶、组末等待、润笔全部走同一套 `PenController`；不再存在 `pen_is_up` / `pending_raise` / `cur_raised` / 文本标记。

## 4. 机械性高度决策表

| 几何状态 | 支撑免抬 | 应有结果 |
| --- | --- | --- |
| 普通支撑（内部） | 关闭 | Land |
| 普通支撑（内部） | 开启 | Land |
| 支撑边缘 | 关闭 | Edge Lift |
| 支撑边缘 | 开启且离下方支撑边界 ≥ 余量 | Land |
| 压着模型 | 关闭 | Model Lift |
| 压着模型 | 开启 | Model Lift |
| 压着模型且属于边缘 | 任意 | Model Lift（模型优先） |
| 段间空驶 | 任意 | Hop |
| 空驶结束进入涂胶 | 任意 | 恢复该段决策目标档 |
| 边缘带关闭（条数 ≤ 0 或抬起高度 ≤ 0）且未压模型 | 任意 | Land |
| 接触区关闭（无接触索引，无压模型事实） | 任意 | 仅 Land / Edge Lift |

对应代码：`glue_height.rs` 的 `decide_target` 与 `tests::decision_table_is_mechanical` 等单测逐格断言。

## 5. 参数相互影响矩阵

| 参数 | 影响的事实 | 会改变的结果 | 不允许影响的结果 |
| --- | --- | --- | --- |
| `wiping.glue_edge_lines` | 边缘带宽 = 条数 × 实测线距（封顶短边/2）与边缘带启用 | 仅 `on_edge` 与 Edge Lift | Model Lift、Hop |
| `wiping.glue_edge_lift` | Edge Lift 高度；≤ 0 时关闭边缘档 | 仅 Edge Lift 高度/启用 | Model Lift、Hop |
| `wiping.glue_edge_skip_enabled` | 下方支撑免抬是否生效 | 支撑边缘由 Edge Lift 变 Land | Model Lift、Hop |
| `wiping.glue_edge_skip_margin` | 免抬余量阈值（离上一层支撑边界距离） | 支撑边缘由 Edge Lift 变 Land | Model Lift、Hop |
| `wiping.glue_contact_region_only` | 是否裁剪路径、是否建立接触索引 | 哪些路径发射、是否存在压模型事实 | 已存在 Model Lift 的优先级 |
| `wiping.glue_inter_model_lift_height` | Model Lift 与 Hop 共用的净空 | 两档的数值高度 | Land / Edge Lift 基准 |

固定数值关系（`glue_block.rs` 的 `GlueHeights`）：
- `land_z` = 上一层顶 + `glue_z_offset` + 笔偏移；
- `edge_z` = `land_z` + `glue_edge_lift`；
- `model_z` = `hop_z` = 当前层顶 + `glue_inter_model_lift_height` + 笔偏移（数值共用，状态分离）；
- `travel_z` = 当前层顶 + `glue_z_lift_height`（首层用 `glue_z_lift_height_first_layers`）+ 笔偏移。

已固化边界：
- 支撑免抬只让 `under_support_ok` 为真，从而取消 Edge Lift；`over_model` 独立判定并优先。
- `glue_edge_lines ≤ 0` 或 `glue_edge_lift ≤ 0` 只关闭 `edge_band_enabled`，不关闭压模型判定。
- `glue_contact_region_only = false` 时没有 `contact_index` → `over_model` 恒为假（矩阵中的旧口径边界）。

## 6. 模型与算法细节

### 6.1 圆弧契约（`arc_geom.rs`）
- `Curve::{Line{from,to}, Arc(ArcPath)}`；`ArcPath` 保留圆心/半径/起止角/带符号扫角（G2 负、G3 正，整圆乘 `P` 圈数）。
- `Curve::sub_curve(t0,t1)` / `Curve::sub_move_line(t0,t1,e)`：直线重算端点；圆弧重算相对新起点的 I/J 并保留方向；E 按弧长比例分摊。
- `Curve::sample_points(step,max_samples)`：按弧长等分，含首尾点；所有几何判定（边缘带网格、压模型、下方支撑、面片归属）都用它或等价的真实曲线点，不再按弦近似。

### 6.2 边缘带（`edge_band.rs`）
- `collect_moves` 接受 G1/G2/G3 非负 E 涂胶移动；**所有**带 XY 的 G1/G2/G3（含空走、负 E、解析失败弧）推进 `cur`。解析失败的圆弧只推进笔位、不切段、不猜几何。
- `EdgeGrid` 包围盒与覆盖格子按真实曲线采样；`split_edge_pieces` 按弧长参数在边缘/内部的交界处二分切分，输出 `PathBlock { lines, edge: Vec<EdgeFact> }`。
- `EdgeFact { on_edge, under_support_ok }` 与行一一对应，不再生成 `;EDGE_RAISE` / `;EDGE_NORMAL` 文本标记；距离场/带宽/薄块免抬/≤2mm 短段免抬规则保留。
- `apply` / `apply_contact` 的返回值改为结构化 `PathBlock`；`lines<=0 || lift<=0` 原样返回且事实全否。

### 6.3 压模型与下方支撑（`glue_block.rs` / `mod.rs` / `contact_region.rs` / `support_face.rs`）
- `segment_below_model_flags` 用 `parse_motion` + `Curve::sample_points(0.5, 4096)` 沿真实弧采样，不再把 `G2/G3` 起终点当直线；`below_material_is_model` 口径保持（向下扫层、同层模型优先、支撑半宽膨胀）。
- 下方支撑覆盖采集 `mod.rs` 用 `parse_motion` 推进笔位，圆弧按 0.25mm 弧长采样成小段写入 `UnderGrid`；轮廓圆弧的覆盖不再被算成直弦。
- 接触区裁剪 `contact_region.rs` 复用统一 `Curve`，圆弧裁剪与子弧 I/J 重算口径不变。
- 支撑面面片 `support_face::face_of_segment` 改按真实曲线采样归类。

### 6.4 发射器（`glue_block.rs`）
- 逐行 `MoveFacts` 由 `PathBlock.edge` + `model_flags` 合成；目标由 `decide_target` 纯函数给出。
- `write_glue_lines` 只做：遇到涂胶行 → `reach_for_glue(target)` → 发线；遇到空走/跳转 → `emit_travel_run`（只进 Hop）→ 结束后 `reach_for_glue(next_glue_target)`；不再有 `pen_is_up` / `pending_raise` / `cur_raised`。
- 段间平飞统一 Hop；`active_idx == 0` 首段从换笔后的 `Travel` 平飞到段起点。
- 保留原有组标记/组速度/组等待/小面积低位停留/润笔/多遍/换笔回抽语义；小面积低位长度按目标为 Land 的曲线弧长累计。
- 空涂胶块修复（`cc21a448`）逻辑原样保留，未混入本批行为改动。

## 7. 验收与测试（M5）

### 7.1 自动化测试
- 单测（`cargo test -p mkpse-postprocess --lib`，共 508 条）：
  - `glue_height::tests`：决策表穷举、支撑免抬不取消模型档、边缘带关闭不关闭模型档、接触区关闭边界、Hop→ModelLift 数值相同仍恢复涂胶速度、空驶与涂胶高度独立；
  - `edge_band::tests`：圆弧切段路径连续且总长守恒、只有圆弧的闭环进入边缘网格、假弦回归；
  - `glue_block` 测试：压模型标记按真实圆弧采样（半圆弧经过模型线，按弦会漏判）；
  - 原有 174902/183934/51968 相关判据在带样本时继续运行。
- 集成：`glue_contact_region`（13 条全绿，含关闭态 golden 逐字节 sha `4633a3…`）、`golden_g1/g2/g3`、`glue_refill`、`glue_paint_clearance` 全绿。
- 真实样本逐块验收：`MKP_HEIGHT_SAMPLES=1 cargo test -p mkpse-postprocess --test glue_real_samples_height -- --nocapture`
  （目录可用 `MKP_HEIGHT_SAMPLE_DIR` 指定；缺样本自动跳过）。期望分布（移动行按最近 `G1 Z` 计）：

| 样本 | z=1.3 | z=1.5 | z=1.7 | z=2.3 |
| --- | --- | --- | --- | --- |
| 223005（边缘开/免抬关） | 5.15×6, 5.65×19, 7.4×2 | 5.35×2, 5.85×18, 7.6×2 | 5.55×7, 6.05×20, 7.8×2 | 6.15×31, 8.4×6 |
| 223324（免抬开 0.05） | 5.15×25, 7.4×2 | 5.35×20, 7.6×2 | 5.55×27, 7.8×2 | 6.15×31, 8.4×6 |
| 223613（边缘关） | 5.15×19, 7.4×2 | 5.35×16, 7.6×2 | 5.55×19, 7.8×2 | 6.15×31, 8.4×6 |

其中 7.4/7.6/7.8/8.4 的行均为段间空驶（Hop），不是涂胶移动停在 Hop；三份设置下空驶高度一致。

### 7.2 关键修复对照
- 旧假斜线坐标 `X119.335 Y108.918`、`X119.237 Y109.064` 在三份新产物中均消失；
- 223005 z=1.7 的边界弧由旧 7.8（弦近似误判压模型）回到 6.05（边缘档）；
- 223324/223613 的 z=1.5 / z=2.3 圆弧不再停在 7.6/8.4，落回 5.35/6.15；
- 223613 关掉边缘带后的涂胶高度分布与 223324（支撑免抬）一致，不再因 `edge_lift=0` 改变空驶/落笔逻辑。

## 8. 前端参数分组

- 参数页「涂胶」tab 下新增分组 `glue_height`（涂胶高度与避让），顺序：
  1. `wiping.glue_contact_region_only`（仅在模型接触区域涂胶；同时启用压模型抬升）
  2. `wiping.glue_edge_lines`（边缘带条数）
  3. `wiping.glue_edge_lift`（边缘抬起高度）
  4. `wiping.glue_edge_skip_enabled`（启用边缘带支撑免抬）
  5. `wiping.glue_edge_skip_margin`（边缘带支撑免抬余量；`showWhen` 依赖上一格开启）
  6. `wiping.glue_inter_model_lift_height`（模型间与空驶抬升高度）
- 组说明直接给出核心承诺：支撑免抬只取消边缘档，不取消压模型抬升；空驶高度不代表涂胶高度，进入涂胶会恢复目标档。
- 注册表/布局为源，生成物由 `npm run presets -- generate --all` 刷新；mock 演示快照不参与构建。

## 9. 不变量（改代码前先看）
- 目标档只由 `decide_target` 决定；别处不得再按 Z 数值反推目标或写第二套判据。
- `PenController` 状态迁移只能走 `lift_for_travel / go_hop / reach / force`；不得按 Z 数值判断「是否抬起」。
- 边缘带只输出结构化 `PathBlock`；不得恢复 `;EDGE_RAISE / ;EDGE_NORMAL` 文本标记传递高度。
- 任何消费 G2/G3 的几何判定都必须走 `Curve` 采样；禁止再按起终点弦近似。
- 空涂胶块修复与验收（`glue_contact_region.rs` 810–934 行）保持独立，不随高度重构改写。
