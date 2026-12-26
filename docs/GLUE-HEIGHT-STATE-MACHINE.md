# 涂胶高度统一状态机（2026-12-19，2026-12-20 补路径连续性/行级来源，2026-12-20 三档收敛）

> **2026-12-20 起三档化（以此为准）**：`GlueTarget` 收敛为 `Land` / `Middle`；`GlueHeights` 为 `land_z` / `middle_z` / `travel_z`。`Land = 支撑层顶 + toolhead.z_offset`（不再叠加 `glue_z_offset` 下压）；`Middle = Land + inter_model_lift_height`（压模型、边缘带、段间/跨模型空驶共用）；`Travel` 沿用现有安全高度计算。旧的 `EdgeLift` / `ModelLift` 独立高度与 `EdgeLift` 参数退役；`glue_height.rs` 的 `decide_target` 只看 `glue_over_model`（收紧口径）与边缘带/支撑免抬。速度拆为两个独立参数：`Glue.ZDescendSpeed`（下降到支撑面，默认 50=涂胶速度，0=跟随涂胶速度）与 `Glue.ZLiftSpeed`（离开支撑面向上的抬起速度，默认 70）。下方 2026-12-19 的 `EdgeLift/ModelLift` 描述为历史记录。

> 状态：**已落地（M1–M4）并完成三份 51968.2 样本逐块验收（M5）；2026-12-20 补两项独立修复：
> 转移空走保留 G2/G3 圆弧 + clip_iface 完整保留补走线，以及行级 `PathSource` 仅对 Support ironing 免除 over_model。**
> 本文是涂胶高度判据、参数相互影响与测试口径的唯一说明；实现改动集中在
> `crates/postprocess/src/postproc/pass1/{arc_geom,edge_band,contact_region,delete_wipe,glue_height,glue_block,mod,model_iface,path_source,support_face,glue_trace}.rs`，
> 参数分组在 `presets/registry/param_registry.toml` + `presets/layout_schema.toml` 的 `glue_height` 组。
>
> **2026-12-20 第二批（局部材料关系判定 + 移动子段拆分）**：原来的「同层先查 model ⇒ 算压模型」
> 与「一行任一采样点命中 ⇒ 整行 Middle」已退役；现行判定见 §10（修订了 §4 表格里压模型一行的口径）。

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
| 支撑边缘 | 关闭 | Edge（边缘抬笔档） |
| 支撑边缘 | 开启且离下方支撑边界 ≥ 余量 | Land |
| 压着模型（Support interface / fallback / other 来源） | 关闭 | Middle（中间抬升档） |
| 压着模型（Support interface / fallback / other 来源） | 开启 | Middle（中间抬升档） |
| 压着模型（Support ironing 来源） | 任意 | 不进入 Middle；仍按边缘带给出 Edge 或 Land |
| 压着模型且属于边缘（非熨烫来源） | 任意 | Middle（模型优先） |
| 段间空驶 | 任意 | Hop（数值同 Middle） |
| 空驶结束进入涂胶 | 任意 | 恢复该段决策目标档 |
| 边缘带关闭（启用开关关 / 圈数 ≤ 0 / 有效高度 ≤ 0）且未压模型 | 任意 | Land |
| 接触区关闭（无接触索引，无压模型事实） | 任意 | 仅 Land / Edge |

对应代码：`glue_height.rs` 的 `decide_target` 与 `tests::decision_table_is_mechanical` 等单测逐格断言。
**来源豁免边界**：只有 `PathSource::SupportIroning` 通过 `exempt_from_model_lift()` 免除 `over_model`；`SupportInterface`、`Fallback`、`Other` 都继续执行模型保护。来源是**逐行**属性，不按层、不按模型组、不按整个 iface 统一豁免。

## 5. 参数相互影响矩阵

| 参数 | 影响的事实 | 会改变的结果 | 不允许影响的结果 |
| --- | --- | --- | --- |
| `wiping.glue_edge_enabled` | 边缘抬笔总开关；关 ⇒ 有效高度 0，整组子参数隐藏且不抬 | 仅 Edge 档启用与下方支撑采集 | Middle 档、Hop |
| `wiping.glue_edge_lines` | 边缘带宽 = 圈数 × 实测线距（封顶短边/2） | 仅 `on_edge` 与 Edge 档 | Middle 档、Hop |
| `wiping.glue_edge_lift_height` | Edge 档高度（比涂胶高度高多少，mm）；缺键 2.0，≤ 0 不抬 | 仅 Edge 档高度/启用 | Middle 档、Hop |
| `wiping.glue_edge_skip_margin` | 边缘带里离下方支撑边界 ≥ 余量的段免抬；`0` ⇒ 全部免抬（整层不抬），越大被抬范围从外沿往内扩 | 仅边缘段 Edge → Land | Middle 档、Hop |
| `wiping.glue_contact_region_only` | 是否裁剪路径、是否建立接触索引 | 哪些路径发射、是否存在压模型事实 | 已存在 Middle 的优先级 |
| `wiping.glue_inter_model_lift_height` | Middle 与 Hop 共用的净空 | 两档的数值高度 | Land / Edge 基准 |

固定数值关系（`glue_block.rs` 的 `GlueHeights`）：
- `land_z` = 上一层顶 + `glue_z_offset` + 笔偏移；
- `edge_z` = `land_z` + 有效边缘抬笔高度（`glue_edge_lift_height`；旧预设无新开关时沿用中间抬升高度）；
- `middle_z`（`model_z` / `hop_z` 同值）= `land_z` + `glue_inter_model_lift_height`（数值共用，状态分离）；
- `travel_z` = 当前层顶 + `glue_z_lift_height`（首层用 `glue_z_lift_height_first_layers`）+ 笔偏移。

已固化边界：
- 支撑免抬只让 `under_support_ok` 为真，从而取消 Edge 档；`over_model` 独立判定并优先。
- `glue_edge_enabled = false` 或 `glue_edge_lines ≤ 0` 或有效高度 ≤ 0 只关闭 `edge_band_enabled`，不关闭压模型判定。
- 旧预设没有 `glue_edge_enabled` 时：有圈数（或旧百分比）就抬到中间抬升高度，免抬开关沿用旧 `glue_edge_skip_enabled`；新预设里该旧字段不再写出。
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

### 6.3.1 路径连续性与行级来源（2026-12-20）
- **转移空走后的圆弧保留**：`delete_wipe` / `delete_wipe_continuous` 的 `after_travel` 分支原来只认 `G1 XY E`，会把 Support ironing 的 `G2/G3`（含 `E0`）整段删掉，下一条 G1 的起点便接在转移空走终点，形成跨面假斜线。现在 `G1/G2/G3` 带 XY 且带 `E` 的移动都结束 `after_travel` 并进入通用处理保留。
- **clip_iface 输出笔位守卫**：`contact_region::clip_iface` 维护 `out_pen`；完整保留一行前若 `out_pen` 与该行真实起点 `m.curve.from()` 不一致（>1e-3mm），先补 `MARKER_ZJUMP_START` + `travel_move(from)` 再输出原行；部分裁剪与空走同步更新 `out_pen`；连续路径不额外插空走。
- **行级来源 `PathSource`**（`path_source.rs`）：`SupportIroning`（`Support ironing`/`Ironing` 的 `iface_ironing`）、`SupportInterface`（`Support interface` 的 `iface`/`iface_moisture`）、`Fallback`（`iface_fallback`）、`Other`（标记、空走、插入行、默认安全值）。
  - `model_iface::build_per_model_iface_with_sources` 按组返回逐行来源（moisture 组 SupportInterface、ironing 组 SupportIroning、组间标记 Other），不按层统一贴标签。
  - `PathBlock { lines, edge, source }` 三组等长；`edge_band::apply_sourced` / `apply_contact_sourced` 切段时子段继承原行来源；`clip_iface_with_sources` 保留/子弧继承来源、补出的 travel/marker 为 Other。
  - `glue_block::split_block_by_zjump`、sparse 过滤与 `MoveFacts` 保持对齐；`MoveFacts.source` 进入 `decide_target`，仅 `SupportIroning` 免除 `over_model`，不改变 EdgeLift/Hop/Land 决策。

### 6.4 发射器（`glue_block.rs`）
- 逐行 `MoveFacts` 由 `PathBlock.edge` + `model_flags` 合成；目标由 `decide_target` 纯函数给出。
- `write_glue_lines` 只做：遇到涂胶行 → `reach_for_glue(target)` → 发线；遇到空走/跳转 → `emit_travel_run`（只进 Hop）→ 结束后 `reach_for_glue(next_glue_target)`；不再有 `pen_is_up` / `pending_raise` / `cur_raised`。
- 段间平飞统一 Hop；`active_idx == 0` 首段从换笔后的 `Travel` 平飞到段起点。
- 保留原有组标记/组速度/组等待/小面积低位停留/润笔/多遍/换笔回抽语义；小面积低位长度按目标为 Land 的曲线弧长累计。
- 空涂胶块修复（`cc21a448`）逻辑原样保留，未混入本批行为改动。

## 7. 验收与测试（M5）

### 7.1 自动化测试
- 单测（`cargo test -p mkpse-postprocess --lib`，共 518 条）：
  - `glue_height::tests`：决策表穷举、支撑免抬不取消模型档、边缘带关闭不关闭模型档、接触区关闭边界、Hop→ModelLift 数值相同仍恢复涂胶速度、空驶与涂胶高度独立、Support ironing 免除 over_model 但保留边缘档、非熨烫来源保留模型保护；
  - `edge_band::tests`：圆弧切段路径连续且总长守恒、只有圆弧的闭环进入边缘网格、假弦回归、逐行来源切段继承；
  - `glue_block` 测试：压模型标记按真实圆弧采样（半圆弧经过模型线，按弦会漏判）、端到端 `emit_glue_block` 仅 SupportIroning 免发模型档而 SupportInterface/Fallback/Other 保留模型档、`split_block_by_zjump` 来源对齐；
  - `model_iface::tests`：逐模型混合合并的逐行来源（SupportInterface / SupportIroning / Other）；
  - `contact_region::tests`：输出笔位守卫、连续完整行不多发空走、部分裁剪后接完整行、裁剪后来源对齐；
  - `delete_wipe::tests`：WIPE_END 转移空走后保留 G2/G3（含 Support ironing E0）圆弧（普通版 + 连续版）；
  - 原有 174902/183934/51968 相关判据在带样本时继续运行。
- 集成：`glue_contact_region`（14 条全绿，含关闭态 golden 逐字节 sha `4633a3…` 与 `ironing_source_exempts_model_lift_end_to_end`）、`golden_g1/g2/g3`、`glue_refill`、`glue_paint_clearance` 全绿。
- 真实样本逐块验收：`MKP_HEIGHT_SAMPLES=1 cargo test -p mkpse-postprocess --test glue_real_samples_height -- --nocapture`
  （目录可用 `MKP_HEIGHT_SAMPLE_DIR` / `MKP_HEIGHT_SAMPLE_DIR_1220` 指定；缺样本自动跳过）。期望分布（移动行按最近 `G1 Z` 计）：

| 样本 | z=1.3 | z=1.5 | z=1.7 | z=2.3 |
| --- | --- | --- | --- | --- |
| 223005（边缘开/免抬关） | 5.15×6, 5.65×19, 7.4×2 | 5.35×2, 5.85×18, 7.6×2 | 5.55×7, 6.05×20, 7.8×2 | 6.15×31, 8.4×7 |
| 223324（免抬开 0.05） | 5.15×25, 7.4×2 | 5.35×20, 7.6×2 | 5.55×27, 7.8×2 | 6.15×31, 8.4×7 |
| 223613（边缘关） | 5.15×19, 7.4×2 | 5.35×16, 7.6×2 | 5.55×19, 7.8×2 | 6.15×31, 8.4×7 |

其中 7.4/7.6/7.8/8.4 的行均为段间空驶（Hop），不是涂胶移动停在 Hop；三份设置下空驶高度一致。
`2026-12-20` 对照（`001652` 熨烫开 / `002008` 熨烫关）：paint 块均 18 个，高于 Land 的涂胶行均为 0；001652 `z=2.7` 块原从空走点 `(127.825,92.473)` 直连 `(126.254,85.291)` 的 7.3mm 假斜线已变为 `G2 X125.585 Y108.621` 接 `G1 X125.354 Y108.291`。

### 7.2 关键修复对照
- 旧假斜线坐标 `X119.335 Y108.918`、`X119.237 Y109.064` 在三份新产物中均消失；
- 223005 z=1.7 的边界弧由旧 7.8（弦近似误判压模型）回到 6.05（边缘档）；
- 223324/223613 的 z=1.5 / z=2.3 圆弧不再停在 7.6/8.4，落回 5.35/6.15；
- 223613 关掉边缘带后的涂胶高度分布与 223324（支撑免抬）一致，不再因 `edge_lift=0` 改变空驶/落笔逻辑；
- 2026-12-20 追加：`delete_wipe` 修复后 001652 原先 3 条压模型的高胶线（22280/22281/24284）消失（高胶线 3→0）；clip_iface 输出笔位守卫兜底完整保留行；五份样本在来源豁免前后输出一致（0 条 ModelLift 涂胶行），来源豁免由 `ironing_source_exempts_model_lift_end_to_end` 夹具单独证明（SupportIroning 落回 Land，SupportInterface 对照层仍抬到 ModelLift）。

## 8. 前端参数分组

- 参数页「涂胶」tab 下新增分组 `glue_height`（涂胶高度与避让），顺序：
  1. `wiping.glue_contact_region_only`（仅在模型接触区域涂胶；同时启用压模型抬升）
  2. `wiping.glue_edge_enabled`（边缘抬笔：启用；父开关，关闭整组隐藏且不抬）
  3. `wiping.glue_edge_lines`（边缘抬笔：圈数；子参数，`parentKey` / `showWhen` 依赖上一格开启）
  4. `wiping.glue_edge_skip_margin`（边缘抬笔：最小余量；子参数，`0` = 全部不抬）
  5. `wiping.glue_edge_lift_height`（边缘抬笔：高度；子参数，默认 2.0mm，范围 0.1~20）
  6. `wiping.glue_inter_model_lift_height`（模型间与空驶抬升高度）
- 组说明直接给出核心承诺：支撑免抬只取消边缘档，不取消压模型抬升；空驶高度不代表涂胶高度，进入涂胶会恢复目标档。
- 注册表/布局为源，生成物由 `npm run presets -- generate --all` 刷新；mock 演示快照不参与构建。

## 9. 不变量（改代码前先看）
- 目标档只由 `decide_target` 决定；别处不得再按 Z 数值反推目标或写第二套判据。仅 `PathSource::SupportIroning` 可经 `exempt_from_model_lift()` 取消 `over_model`；不得按层/模型组/整份 iface 统一豁免，`SupportInterface` 与 `Fallback` 必须继续受模型保护。
- `PathBlock.lines / edge / source` 必须等长且同步切段；插入的跳转、空走一律 `PathSource::Other`（不豁免）。
- 边缘带只输出结构化 `PathBlock`；不得恢复 `;EDGE_RAISE / ;EDGE_NORMAL` 文本标记传递高度。
- 任何消费 G2/G3 的几何判定都必须走 `Curve` 采样；禁止再按起终点弦近似。
- 转移空走后的 G2/G3 涂胶弧（含 Support ironing E0）必须保留；`clip_iface` 完整保留移动前必须确认输出笔位等于 `m.curve.from()`，不一致先补 travel，不允许连接旧笔位与新终点的虚假直线。
- 空涂胶块修复与验收（`glue_contact_region.rs` 相关用例）保持独立，不随高度/来源重构改写。

## 10. 局部材料关系判定与移动子段拆分（2026-12-20 第二批）

### 10.1 为什么换掉「同层先查 model」

`51968.5_20261220_154505` 的 `paint z=53.4` 块暴露了旧口径的两个问题：

1. `below_material_impl` 在同一层**先查 model 再查 support**：支撑面层（53.2）上的小 `Outer wall`
   环（原行 329054–329105 / 330467–330524，宽 0.42、半宽 0.21）与 `Support interface` 涂胶路径
   在 XY 上真实相交，于是一个采样点碰到模型就覆盖了同位置实际存在的支撑胶囊，整条支撑面路径
   被判压模型；
2. `segment_model_flags` 按「一行任一采样点命中 ⇒ 整行 `glue_over_model=true`」汇总，一条
   0.8–1.6mm 的胶线只要擦到边界就整行升到 `Middle`，即使绝大部分在支撑上。

**不能简单把同层查询顺序翻成「support 优先」**：支撑与模型确实同层重叠时仍要如实识别，
真正压在模型上的路径（如 `51968.2` 的两条压模型胶线、`221741` 穿过模型的前导空走）也不能被放低。

### 10.2 局部事实（每个采样点，`contact_region::classify_glue_point`）

只读**实际胶囊半宽**（`model_half = line_width/2`、`support_half = 实测支撑半宽`），不叠加膨胀：

| 字段 | 含义 |
|---|---|
| `support_same` | 支撑面层（`support_z`）同层有支撑胶囊实际覆盖该点 |
| `model_same` | 支撑面层同层有模型胶囊实际覆盖该点 |
| `model_below` / `support_below` | 严格低于 `support_z` 的第一层有材料层，在该点的是模型还是支撑（实际半宽命中） |
| `model_above` | 高于 `support_z` 的第一层有材料层在该点是模型（正常接触面，**仅诊断，不触发抬升**） |
| `near_model_inflated` | 只落在模型胶囊的膨胀带（`model_half + support_half`）内、不在实际占位内（**仅提示，不算冲突**） |
| `nearest_model` / `nearest_support` | 最近命中胶囊的层 / 特征 / 原始行号 / 距离 / 半宽 |
| `conflict` + `reason` | 是否触发 `Middle` 及稳定理由码 |

### 10.3 机械性规则表

| 同层支撑实际覆盖 | 同层模型实际覆盖 | 下方第一层材料 | 局部目标 | reason |
|---|---|---|---|---|
| 有 | 无 | 任意 | Land | `on_support` |
| 有 | 有 | 任意 | **Middle** | `model_same_height_overlap` |
| 无 | 有 | 任意 | **Middle** | `model_same_height` |
| 无 | 无 | 模型 | **Middle** | `model_below` |
| 无 | 无 | 支撑 | Land | `support_below` |
| 无 | 无 | 无材料 | Land | `no_material` |
| 解析失败 / 几何未知 | — | — | **Middle（保守）** | 由 `segment_model_flags` 直接置冲突 |

- 只在膨胀邻域内命中：`near_model_inflated=true` 写进诊断，目标仍按上表（通常是 `on_support` → Land）。
- 上方模型（`model_above`）是支撑面要接触的 overhang，不是障碍；不参与冲突。
- `PathSource::SupportIroning` 仍按 §4 豁免模型冲突（`decide_target` 不变）。

### 10.4 局部汇总 → 移动子段

1. `segment_model_flags` 逐行调用 `curve_has_glue_conflict`：**只看曲线内部采样点（不含两端点）**，
   避免把刚拆出来、端点正好贴在冲突边界上的干净子段又判回 Middle；
2. `split_segments_for_local_heights` 对每条涂胶移动按 0.1mm 采样 + 20 次二分求 `t` 边界
   （`classify_glue_runs`），得到同目标区间；同时存在冲突与干净区间时，用 `Curve::sub_move_line`
   拆成多条子移动（直线重算端点、圆弧重算相对新起点的 I/J、E 按弧长/参数比例分摊），原 `EdgeFact`
   与 `PathSource` 继承；`SupportIroning` 行不拆；
3. 后续仍走原有逐行 `decide_target` → `PenController`：几何层只负责分类，状态机只负责执行。
   同一原始行拆成不同高度时，会在子段交界处原地发 `G1 F4200 / G1 Z… / G1 F3000`（不产生横移）；
4. 每一行/每一子段的判定（含局部命中材料、原行号、输出行号）写入 `_diag.json`，
   `embed_diag` 开启时同时在 G-code 里写 `;SupportEase block=/move=` 注释；详见
   [`KERNEL-SNAPSHOT-DIAG.md`](KERNEL-SNAPSHOT-DIAG.md)。

### 10.5 51968.5 样本验收

`51968.5_20261220_154505` 的 `paint z=53.4` 块（`glue_face_continuity.rs`）：

- 原 10 段中，`375549–375559` / `375575–375588` 不再整行停在 `Middle 59.3`：长线拆成
  Land 子段 + 真正与同层模型外墙实际占位重叠的局部 Middle 子段；
- 该块涂胶长度分布：Land 约 6.22mm（20 条子移动）> Middle 约 4.80mm（10 条子移动）；
  纯支撑/仅膨胀邻近处全部 Land，真实重叠处仍保留 Middle；
- `51968.2`（2 条压模型胶线 + 1 条前导空走）与 `221741`（前导空走穿模型）判据保持；
- 关闭 `contact_region_only` 时 `split_segments_for_local_heights` 不执行，输出逐字节不变。
