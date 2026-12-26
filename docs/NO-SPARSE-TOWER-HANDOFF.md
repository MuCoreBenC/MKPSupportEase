# 擦料塔：无稀疏层（MKP 自建擦料塔）— 交接

> 状态：已实现并定向验证（2026-12-23）。本文只记口径与落点；历史见 `git log`。

## 1. 需求口径

- 作用对象：**MKP 自建擦料塔**（本软件 `pass2` 生成/维护的涂胶擦嘴塔），不是切片器自带的 Prime tower。
- 开关：`wiping.tower_no_sparse_layers`（配置键 `TowerNoSparseLayers`，TOML `tower_no_sparse_layers`），
  中文名「擦料塔：无稀疏层（实验性）」，默认 **`false`**；老预设 / 老 IR 缺键按关处理。
  开关关着时新调度与改写一条都不执行，原有 golden 输出不变。
- 实验开关：`wiping.tower_no_sparse_support_purge`（配置键 `TowerNoSparseSupportPurge`，
  TOML `tower_no_sparse_support_purge`），中文名「擦料塔：无稀疏层优化离塔落点（实验性）」，
  默认 **`false`**，参数页紧跟无稀疏层开关、仅其开启时显示；老预设 / 老 IR 缺键按关。
  开启后在每个离塔层（无稀疏塔保留层）的当前层支撑体（Bambu 官方输出特征名是 `Support`，
  部分别的切片器是 `Support body`；绝不碰 `Support interface` / `Support transition` /
  `Support ironing` / `Ironing`）外轮廓上找一段平缓、无尖角/凹陷且**朝外开阔**的边界点，
  向下按参数寻找最多 `balcony_layers` 个同位置还有支撑体墙的层（开阳台时至少 2 层），逐层叠出
  从支撑内长出的 U/V 形倒金字塔短台阶：每层沿外法线打印 1、2、3… 条并排径向短臂（线距 0.38mm），
  每条臂向支撑内起笔 `balcony_inside`（默认 0.3mm）、穿墙向外短伸；外侧两臂在外端用沿墙短线封口
  成 U 形，内侧臂补齐为肋；底层外伸 0.55mm（若配置更短则取配置值）线性递增到最顶层
  `balcony_length`（默认 2.0mm）。离塔层做单条回擦线：从支撑内 `wipe_inside`（默认 0.3mm）起笔、
  穿过墙面到墙外 `wipe_length`（默认 2.0mm），少量挤出后回抽、原路退回、抬安全 Z。
  选点要求动态 footprint（最大臂展/长度/起笔内嵌再加 0.9mm 余量）无任何挤出线；模型/支撑面/过渡/
  熨烫在底台阶下方 0.8mm 到目标层上方 0.8mm 的整个竖直区间内都不得进入墙点与 footprint 邻域，
  并优先选择前向开放度更大的最外侧位置；同时避开已规划阳台、塔框与可打印边界。
  触发条件：目标层顶 `top_z` 减去当前压缩擦料塔顶 `tower_top_z` 达到
  `tower_no_sparse_support_min_height`（默认 20mm，0 表示不限制）才规划；高度接近时 Z 移动足够短，
  直接跳过保持原路径。
  按层占用：每个 Z 层最多落一处擦料台 / 回擦线 / 阳台台阶；同层多处候选按整层只选一个最优点，
  不再让多个目标层的倒金字塔在低层叠加出多处不同位置的台阶或擦料小段。短涂胶跳过层的擦料台
  优先保留在该层；其它目标的下方台阶只能占用尚未落计划的层，落空后按实际保留层自下而上重算
  台阶臂数与外伸，避让区域只记录实际采用的轮廓。
  擦料台与阳台台阶**解耦**：所有 `short_glue_skip` 层只要有满足擦料净空的支撑外缘就规划擦料台，
  不再以「能否叠出 ≥2 层下方小阳台」为前提（阳台与擦料台可同层并存，但台在目标层、台阶在下方层，
  同层仍只落一处）；擦料台在换笔/回补后立即输出，作为该层回模型后的第一段动作，先于任何
  `Support interface` / `Support transition` / `Support` 支撑打印。
- **写入改为行流模态状态机**（`pass2/support_machine.rs`）：单遍扫描 pass2 最终行序列，维护
  XY/Z、M82/M83 与 E、回抽状态和当前 feature；把支撑接近段（回抽 / M204 / G17 / G3 Z / 空走 /
  降 Z / 恢复挤出）缓冲成语义 token。命中带台阶的 Support 特征时改写成一次连续行程：回抽一次 →
  当前 Z 低于安全 Z 时先抬到安全 Z → 先水平快走到首个台阶/擦料台目标 XY → 再竖直下降到打印 Z →
  逐个访问本层所有台阶目标（起笔内嵌、参数化外伸、U 形封口；所有插入段统一写
  `; FEATURE: Support body` + `; LINE_WIDTH: <按喷嘴派生的线宽>`，台阶注释叫
  `;Support wipe pad` / `;MKP: wipe pad i/n ...`，不再出现 balcony 字样 ——
  `Support body` 是 Orca 系写法、Bambu 不认，因此这些擦料台被归进「未定义」而不混入
  「支撑」/「自定义」；缺 `; LINE_WIDTH:` 则预览会沿用上一段线宽导致忽粗忽细，
  实际挤出量由 E 决定不受影响）→
  直接从最后一步安全 Z 水平走到
  原接近段落点 → 竖直下降并复用原降 Z/恢复挤出 → 原 Support 打印；不在旧 XY 先降安全 Z、
  不写 XY 与大幅 Z 下降合并的斜线、不回上一特征位置、不写多余降 Z/恢复挤出/G92。
  M83 相对 E 下回抽/恢复挤出配对平衡；M82 绝对 E 维护坐标并在段尾用 G92 还原逻辑 E。
  无接近段的合成输入走最小 fallback（仍保留明确注释）。离塔单线也由同一状态机在
  `;Leaving Wiping Tower` 后按模态状态插入（保留 `;Support purge landing` 与 `;MKP: leave wipe ...`）。
  跳过塔层涂胶后回模型的首条同时带 X/Y/Z、无 E 的空走同样拆成“水平快走（显式带空走 F）→
  竖直下降 Z”，并在回补行后恢复空走速度，避免继承 E 轴慢速从高空斜落。
- 新参数（默认值/范围与注册表、`WipingConfig`、`TowerIr` 一致，老预设/旧 IR 缺键按默认）：
  - `wiping.tower_no_sparse_support_balcony`：bool，默认 true；关掉只打印离塔单线。
  - `wiping.tower_no_sparse_support_balcony_layers`：int，默认 5，范围 2~5。
  - `wiping.tower_no_sparse_support_balcony_length`：float，默认 2.0mm，范围 0~10.0（0 不向外伸）。
  - `wiping.tower_no_sparse_support_balcony_inside`：float，默认 0.3mm，范围 0~3.0。
  - `wiping.tower_no_sparse_support_balcony_speed`：float，默认 30mm/s，范围 5~300；小阳台台阶独立速度。
  - `wiping.tower_no_sparse_support_wipe_length`：float，默认 2.0mm，范围 0~10.0（0 不向外伸）。
  - `wiping.tower_no_sparse_support_wipe_inside`：float，默认 0.3mm，范围 0~3.0。
  - `wiping.tower_no_sparse_support_wipe_speed`：float，默认 30mm/s，范围 5~300；擦料线独立速度。
  - `wiping.tower_no_sparse_support_wipe_shape`：`i`（单线，默认）/ `u`（蛇形来回 W 折返，宽度与线距可调）。
  - `wiping.tower_no_sparse_support_wipe_width`：float，默认 1.6mm，范围 0.4~10；U 型擦料面横向宽度。
  - `wiping.tower_no_sparse_support_line_spacing`：float，默认 0.38mm，范围 0.1~2；阳台并排臂与 U 型折返线距。
  - `wiping.tower_no_sparse_support_extrude_scale`：float，默认 1.0，范围 0.2~5；乘在自动支撑挤出 E/mm 上的倍率。
  - `wiping.tower_no_sparse_support_skip_tower`：bool，默认 false；小面积涂胶不打塔，跳过该层塔片改在支撑擦料台擦。
  - `wiping.tower_no_sparse_support_skip_tower_seconds`：float，默认 5.0s，范围 0~120；涂胶估算时长低于此值才跳过（0 不跳过）。
  - `wiping.tower_no_sparse_support_skip_retract_mode`：`follow`（默认，保持原换笔大回抽/大回补）/ `custom`（跳过塔层用下面两项替换换笔前回抽与换笔后回补）。
  - `wiping.tower_no_sparse_support_skip_retract`：float，默认 -0.5mm，范围 -5~0（填负数回抽、越负抽得越多；0 = 不回抽）；custom 模式替换换笔前回抽量。
  - `wiping.tower_no_sparse_support_skip_prime`：float，默认 1.0mm，范围 0~10；custom 模式替换换笔后回补量（0 = 不回补）。
  - `wiping.tower_no_sparse_support_min_height`：float，默认 20.0mm，范围 0~100。
- 顺序与写入口径（`support_machine.rs`）：塔块区间（`;Prepare for next tower` / `;Tower_Layer_Gcode*` 到 `;Leaving Wiping Tower`）内的 Support 与刚离塔、`; update layer progress` 之前的恢复 FEATURE 都不消耗台阶/擦料台计划；台阶与擦料台只在该层真正的模型 Support 接近段改写，顺序固定为「塔片 → 离塔（离塔擦料）→ 模型支撑处小阳台/擦料台 → 原支撑落点」。
- 回抽配对：台阶/擦料台过渡只沿用模型支撑接近段自身、进出相等且 ≤2mm 的小回抽对；否则回退机器回抽/前推量；不把 custom 跳过塔回抽/回补重复套在每个台阶/擦料台上。小阳台/擦料台起点不再借用塔接近段的 6.5mm 回抽/回补。
- 线宽由喷嘴直径派生（`nozzle*1.05`，0.4 喷嘴约 0.42mm），线距/擦料宽度走参数；自动挤出基线取该层支撑 E/mm 中位数再乘挤出倍率。
- 小面积涂胶不打塔（只作用于无稀疏压缩塔的保留层）：`plan_compact_schedule` 在 `;MKP_BEGIN paint`→`;MKP_END paint` 之间按每行运动长度 / F 进给 + G4 等待（P 毫秒 / S 秒）估算涂胶秒数；该层有支撑特征且 0 < 估算秒数 < 阈值时跳过该层塔片（`CompactLayer.short_glue_skip`，不出塔片也不回塔擦嘴），`support_wipe` 为它规划支撑擦料台（U/I 形状同擦料线），在模型 Support 接近段插入；其它层塔高/碰撞口径不变。
- 跳过塔层的换笔回抽/回补：`short_glue_skip` 层在 `custom` 模式下，用 `skip_retract`（负值，如 -0.5；0 不回抽）/ `skip_prime`（正值）替换换笔前 `G1 E-{mkp_retract}` 与 `;Prepare for next tower` 后的回补（`mkp_extrude` / `refill_extrude_command`）；`0` 表示删除该笔；旧预设里的正数 `skip_retract` 读入时按幅值归一为负值。`follow`、非跳过层、开关关闭时保持原值。台阶/擦料台过渡仍以模型支撑接近段的小回抽对为准，不叠加 custom 值。
- 原 `wiping.tower_no_sparse_support_wipe_pick`（「离塔回擦选点方式」）参数暂保留在参数页/预设里
  兼容老预设，当前小阳台规划不读取它（选点改为按边界平缓度与支撑连续性自动挑）。
- 开启后：
  - 只在有换笔/涂胶事件的层（含底面涂胶层）保留并打印塔片；没有换笔/涂胶的层（稀疏层）不打印塔片。
  - 首层底盘固定保留；塔高只按保留层自身的层厚累加（压缩塔顶）。
  - 回塔擦嘴 / 塔片打印 / 离开塔全部按压缩塔顶与安全高度改写：先横移到塔上方，再在塔上下探/抬升，不在模型上方直接写低 Z。
- 碰撞：独立的**严格碰撞检测**判定“压缩后擦料塔 + 工具头 / X 杆 / 上盖”与**按层实际模型几何**是否干涉；
  原版 `postproc/disk/collision.rs` 一行未改，继续照常跑。**无稀疏层开启时，旧碰撞检测框 / 自动摆塔
  与 pass2 斜肋 / 护套底座外扩都按压缩塔顶高度算**（`CompactSchedule.final_top_z`），不按模型原始最大 Z；
  通过复制头部 `; max_z_height` 改为压缩塔顶调用原版检测，不改原函数语义。
  - 撞了之后按现有「智能塔位置」三档处理：`off` 停下、`auto` 自动挪塔、`ask` 先问；
    挪塔候选必须同时通过新净空规则与原版约束（占用格 / 可摆放区 / 禁区）复检；无安全位置或复检仍撞就停下。
  - 失败 / 询问都走独立通道与新文案码，并带 `noSparseTower` 记录进入 `_meta.json` 与报告页。
- 图示：报告页与失败/询问弹窗各有一组**独立分组**的三视角图（顶视轮廓图 / 侧面高度剖面 / 高度对比卡），
  沿用现有报告页与 `CollisionMap` 的配色（板绿、塔琥珀、模型灰、碰撞红），可点击放大。

### 3.3 分层工具头轮廓与顶视轮廓图（2026-12-21 第二轮）

- **A1 mini / A1 的净空判定改为「模型分层轮廓」**（`compact_tower/head_profile.rs`）：
  上游单档圆环（`extruder_clearance_max_radius = 73`，约 72.8mm 对称净空）换成按高度分档的
  **长方形**水平范围，扫掠范围 = 塔足迹 ⊕ 该档矩形（轴对齐矩形相加仍是长方形）：
  | 档位 id | 部件类别 | 最低高度 from_z (mm) | 相对喷嘴水平范围 X / Y (mm) |
  | --- | --- | --- | --- |
  | `hotend` | `nozzle` | 1.9 | −4.5…4.5 / −4.5…9.5 |
  | `shroud` | `toolhead` | 4.0 | −29.0…27.5 / −17.5…71.0 |
  | `body` | `toolhead` | 23.6 | −27.9…25.7 / −15.6…64.7 |
  | `beam` | `rod` | 头部 `height_to_rod` 封顶 **20**（头部 25 留 5mm 容错） | 板宽全宽 / +35.2…+57.1（相对喷嘴的横梁 Y） |
  - 来源：`/Users/wzy/projects/machine-motion` 的 A1 mini / A1 GLB 皮肤（`carriage.glb`、
    `hotend.glb`、`beam.glb`），以喷嘴针尖为原点、0.5mm 栅格投影取每格最低高度；
    两台差 1mm 来自 `MINI_SEAT_DZ = -1`，表内取更严一侧；3D 模型是外观级近似，**真机实测后改表校准**。
  - **X 杆容错（2026-12-21 第三轮）**：头部 `extruder_clearance_height_to_rod = 25` 实际按 **20mm** 判
    （`parse_header_clearance` 里 `rod_height = min(原始值, 20)`；头部若声明更小值仍取更小值），
    多留 5mm 容错；影响分层 `beam` 档、旧单档杆带判定、事实 `clearance.rodHeight` / `headLayers.beam.fromZ`
    与图示显示；回归用例 `rod_height_caps_at_20mm_and_margin_catches_23mm_rise`。
  - 与旧口径的差别：导风罩（低处最宽的一档）前后不对称（前 17.5 / 后 71），左右 29/27.5，
    正面和侧面比旧 72.8mm 圆环省空间；X 横梁在喷嘴后方 35.2…57.1（与 `dist_to_rod = 56.5` 交叉验证），
    不再对称覆盖塔前后；近塔 1.9mm 起有热端档，比旧喷嘴圈更贴近实物。
  - `front_extra`（`toolhead.offset_y`）仍只叠加在前侧（`shroud`/`body` 的 −Y 边），后侧/左右不变。
  - 没有分层表的机型（`head_profile_for` 未命中）逐字走原单档逻辑；G-code 头部 6 项净空字段
    缺失仍报 `E_NO_SPARSE_TOWER_001`。`state_collides_at` 与 `evaluate_collision` 共用
    `cell_threshold` 这一个出口。
  - 事实新增 `headLayers`（`id/part/fromZ/sweep`，serde default 兼容旧归档）；有分层时兼容字段
    `bodyRing` / `rodBand` 改写为主工具头档（导风罩）与 X 横梁扫掠框，旧界面也能画对大体范围。
- **图示重做（2026-12-21 第二轮修订：只留热床板与净空相关轮廓，不画机身）**：
  - 顶视图（`CompactTowerTopView.tsx`）：热床板 + 浅网格；蓝色长方形**工具头范围**（主工具头档，
    旧归档退回 `bodyRing`）；**X 轴横杆**改为**一根**实线横杆（实测 Y 厚 22mm × 板宽长）并在其上/下
    用虚线框标出它在塔足迹内的移动范围，不再画上下两根重复横杆或大面积半透明带；模型改成更浅的
    中性灰（与蓝色工具头区分）；碰撞红区、真实塔形、挪塔实线箭头与建议塔位保留；保留**喷嘴点**与
    **笔尖点**（相差 `front_extra` = `toolhead.offset_y`，−Y 前侧）及偏移标注；去掉机身外轮廓、热端内框。
  - 正视图（`CompactTowerFrontView.tsx`，X-Z）与左侧视图（`CompactTowerSideView.tsx`，Y-Z）：
    只画热床板/热床、塔、模型真实高度剪影（`frontProfile` / `sideProfile`）、碰撞红块；
    单个长方形工具头块（`headLayers` 合并外包，`orthoView.toolheadBlockOf`）；X 轴横杆与它的
    上下移动范围用虚线框（正视为全宽虚框，左侧视为 Y 向扫掠虚框）；不再画机身底座/立柱/顶梁/
    电机/喷嘴锥。左侧视按**用户左手侧视角**（热床前沿在右、后沿在左，`sx = a1 - y`），并同样标出
    喷嘴点 / 笔尖点与偏移值。
  - 原来的「高度对比卡」不再占一张图：三图上方一条紧凑结论栏（允许上升 / 实际高出 / 结论 +
    层号与 Z）；三图改为 顶视 / 正视 / 左侧视 三等列（紧凑弹窗仍是三缩略图、框高不变）。
  - 放大层统一用不透明卡片底（`.zoomedPanel` 走 `--bg-1`、`.zoomedView` 同底包圆角），不再出现
    透明叠在报告页上的观感；`orthoView.ts` 负责剪影/红块/塔块/工具头块/外框/横杆几何/点偏移，
    `machineOutline.ts` 已删除（不画机身）。
  - 标签/留白（2026-12-21 第三轮）：正/左视外框每边留白 `max(14mm, 行程*9%)`、上下各留 14mm，
    顶视标签按估算文字宽度夹在可打印区内；标签字号统一 6px，放大卡片上限 1040px、内边距 16px；
    `orthoView.fitLabelX` 防止贴边截断。
  - 碰撞/挪塔修复（2026-12-21 第三轮，用户 20:38 文件）：`ClearanceState` 的 1mm 格代表整格方块，
    分层档/喷嘴圈改用**格方块**与扫掠矩形求交/求最小距离（不再只判格中心，漏掉边缘 0.27mm 的
    高模型边角）；`prepare_compact_tower` 调 `find_safe_position` 改传压缩塔高 `compact_tower_height`
    而不是 `p1.stats.max_z_height`(141)，候选搜索与复检同一几何；新增回归用例
    `cell_touching_beam_sweep_by_fraction_is_detected_and_relocation_avoids_it` 与
    `model_growing_after_tower_stops_is_not_a_collision`（塔停后模型继续长高不算撞，锁住逐保留层口径）。
  - 事实新增 `frontProfile` / `sideProfile`（`Vec<[f64; 2]>`，serde default）：从 `ClearanceState.final_top`
    （只含模型）按 X 列 / Y 行取最高 Z，压成 ≤120 点折线（空列保留 0 当基线）；无模型/旧归档为空；
    仅命中碰撞时计算一次。
  - 新增四语文案（`compact.front.title` / `compact.left.title` / `compact.legend.*` /
    `compact.ortho.*` / `compact.top.nozzlePoint/penPoint/offsetValue` 等）；
  - `CompactTowerCompareView.tsx` 保留文件但不参与渲染；旧 `compact.compare.*` / `compact.clearance.*` 文案键仍保留供结论栏与说明页使用。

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
    无涂胶事件；头部配置读到 `CONFIG_BLOCK_END` / `EXECUTABLE_BLOCK_START`（大小写都认）或第一行
    实体 G-code 为止，不设固定 200 行上限）与纯规划；一层一记录，保留层用
    `tower::plan::plan_layer` 从上一压缩塔顶长到“上一塔顶 + 本层层厚”（超 `tower_slice_bounds` 上限自动拆片）。
  - `clearance.rs`：从 G-code 头部读 6 项净空字段（`extruder_clearance_dist_to_rod`、
    `height_to_rod`、`height_to_lid`、`max_radius`、`nozzle_height`、`z_hop/-list`，缺一项报
    `E_NO_SPARSE_TOWER_001` 并列出缺失键）；按 1mm 栅格扫出每格已打印模型高度；在每个保留层
    “进入该层、本层模型尚未打印”时把 `H(格) - 该层压缩塔顶` 并入
    `W(格) = max_保留层 rise`（挪塔搜索与最终事实共用这一张表）。
    - 喷嘴圈内（距塔壳 `< 3.8mm`）允许上升 0；
    - 工具头圈内（`< bodyRadius - 0.2`）允许上升不超过 `nozzle_height`；
    - 远处在杆 Y 带内允许上升不超过 `height_to_rod`（有效值封顶 20mm：头部常见 25 留 5mm 容错；`clearance::ROD_HEIGHT_CAP_MM`），否则不超过 `height_to_lid`。
    - 以上单档圆环口径现仅用于**没有模型分层表的机型**；A1 mini / A1 走 §3.3 的分层长方形轮廓。
    - **改装工具头前侧 Y 偏移**：预设 `[toolhead] offset_y`（IR `ir.toolhead.y_offset`）是喷嘴到
      笔尖/挂件的 −Y 前侧（俯视图下方）距离，工具头不是原厂对称包络。`front_extra =
      ir.toolhead.y_offset.max(0.0) + TOOLHEAD_FRONT_EXTRA_MARGIN_MM`，其中
      `TOOLHEAD_FRONT_EXTRA_MARGIN_MM` 先硬编码 **`0.0`** 占位（以后要加余量只改这一处）。
      `CompactClearanceParams.front_extra`（serde default，旧归档按 0）进事实；
      `tower_geometry` 保留 `hull` 不变，新增 `body_base`（只把 `hull.y_min` 下移
      `front_extra`），`body_ring = rounded_rect_polygon(&body_base, half_body)`，
      `cell_threshold` / `state_collides_at` 的工具头档统一改用 `dist_to_rect(..., &body_base)`；
      **−Y 前侧按「原有半净空 + offset_y」多伸，后侧 / X 向 / 喷嘴圈 / X 杆扫掠带 / 上盖不变**，
      偏移为 0 或负值时与旧对称几何完全等价；挪塔自动/询问复检随之自动生效。
  - `relocate.rs`：在可摆放区（打印区扣 `edgeZone`）内由粗到细搜索最近安全塔位；候选先过原版
    占用格 / 禁区约束，再过 `state_collides_at`。
- `crates/postprocess/src/postproc/pass2/mod.rs`：
  - 新增 `second_pass_with_schedule`（旧 `second_pass` 仍传 `None`）；
  - 开关打开时只按 schedule 输出保留层塔片，跳过稀疏层；`nominal_tower_height` / `last_tower_z`
    统一为压缩塔顶；
  - 塔片入口拆分 XY 横移与 Z（先到塔上方再降）；**塔内抬升只按压缩塔顶算、离开塔回模型
    仍抬到模型层高**（`current_layer_height + safe_z_offset`，由 `;Leaving Wiping Tower` 负责）：
    - 回塔擦嘴段后的 `;Ascend from compacted wipe` 抬到 `nominal_tower_height + safe_z_offset`
      （旧实现误用 `current_layer_height`，在无稀疏层下抬到模型层高，如 135.5 → 33.8）；
    - 斜肋/护套生成时传 `tower_safe_base = if compact { slice_z } else { current_layer_height }`
      作为 `next_model_z`，使 `;Safe Z` = 压缩片高 + 安全余量（旧实现取 max(片高, 模型层)，
      把塔内斜肋起笔抬到模型层高，如 135.5 → 34.0）；brim/rib/sheath 三种外结构同口径；
    - 离开塔回模型的 `G1 X.. Y.. Z{layer_top_z + safe_z_offset}` 保持不变（跨过模型所必需），
      如 135.5 仍保留；关闭开关时不进入任何 compact 分支，输出逐字节不变。
- 旧碰撞框塔高口径（`compact_tower::estimate_compact_top_z` / `detect_tower_collision_for_compact`）：
  从原始 G-code 按“支撑界面层会换笔”补临时涂胶标记，走同一份 `plan_compact_schedule` 估出压缩塔顶；
  再把头部 `; max_z_height` 临时换成该高度调用原版 `detect_tower_collision`，
  于是 `tower_height` / `tower_bbox` / 自动摆塔候选都按压缩塔高算。关闭开关 / 门控跳过 / 调试 / 校准时不估算，
  逐字走原版。`prepare_compact_tower` 的严格净空几何与挪塔复检也改用同一压缩塔顶；
  pass2 的 `second_pass_with_schedule` 参数在无稀疏层时改为 `compact_schedule.final_top_z`，
  斜肋 / 护套底座不再按原始 141mm 外扩（141mm 时斜肋长度会多出约 8mm）。
- `crates/postprocess/src/pipeline/mod.rs`：pass1 之后、pass2 之前 `prepare_compact_tower` 做规划、
  严格碰撞检查与三档处理；新增 `process_with_ir_with_tower_asks` /
  `process_with_ir_deferred_print_time_with_tower_asks`（旧入口保持签名）。
- 挪塔后坐标同步（`compact_tower::rebase_tower_anchors`）：`prepare_compact_tower` 接收可变
  `pass1_lines`，实际挪塔且位移非零时，把每条 `;Prepare for next tower` 紧邻前的塔位定位 G1
  （带 X/Y、无 E，保留原小数位与尾注）按 `(dx, dy)` 平移，并同步改写
  `ir.state.bottom_glue_entries[].lines`。不挪塔或关闭开关时不走此分支（逐个字节不变）。
  这样 pass2 的擦嘴移动从新塔位出发，不再产生跨热床长移动，回填分摊（`spread_extrude`）
  也不会给跨床空驶挂上 `E`。
- 擦嘴段特征上下文（`pass2/mod.rs`）：无稀疏层（`self.compact.is_some()`）时，回塔擦嘴
  段前写 `; FEATURE: Inner wall`（与塔片同档内墙色），段尾恢复 `slicer_feature`；
  关闭开关时不进入此分支。Bambu 预览不再按上一层模型特征（每层不同）给擦嘴挤出线上色。
- 错误码与文案：`crates/postprocess/messages.toml` 新增
  `E_NO_SPARSE_TOWER_001/002/003`、`Q_NO_SPARSE_TOWER_001`、
  `N_NO_SPARSE_TOWER_001/002`、`W_NO_SPARSE_TOWER_001/002/003`。

### 3.2 归档 / 钩子 / 前端

- `_meta.json` 顶层新键 `noSparseTower`（`CompactTowerRecord`）：
`enabled/applied/skipReason/layersTotal/layersRetained/layersSkipped/firstLayerZ/compactedTopZ/layers/
collision/relocation`；失败时随错误带出并归档。`collision` 事实新增可选 `towerShape`（与旧碰撞
`collision.tower` 同形，后端 `CompactTowerGeometry.tower_shape` 生成，serde default 兼容旧归档）。
- `hook_ipc.rs`：新增 `QKIND_NO_SPARSE_TOWER`、`QuestionPayload.compact`（独立几何载荷）、
  `FinishedPayload.noSparseTower`；`ask_with_compact`。
- `hook.rs`：`ChannelTowerAsk` 按 `facts.kind` 选挪塔问句文案键（`forbidden` 说明压边缘带 / 禁区，
  `model` 说明撞模型，`prime-tower` / `both` / `wipe-tower-needed` 各有一句），文案都在 `messages.toml` 四语；
  问句同时写明 X/Y 是塔框左下角，避免“X=10 怎么还出界”的误解；按钮、倒计时与冲突点数不变。
  `ChannelCompactAsk` 实现 `CompactTowerAsk`；失败按记录映射
  `W_NO_SPARSE_TOWER_001/002/003`；成功消息使用 `N_NO_SPARSE_TOWER_*`。
- `archive.rs` / `ipc/report.rs` / `contract.ts`：`noSparseTower` 透传到报告。
- 图示（三视角、可点击放大）：
  - `src/app/report/plateWorld.ts`：从 `CollisionMap.tsx` 抽出的打印板规格查询与缓存
    （`plateWorldOnce` / `useMachinePlate`，按机型 `defaultPlateId` 取 `Plate`，认数据源代次）；
    `CollisionMap.tsx` 改为复用，渲染行为不变。
  - `src/app/report/CompactTowerTopView.tsx`：俯视图 —— 打印板 `Plate` SVG 轮廓为底（含板体轮廓、
    边缘余量环、网格；无板规格退回圆角矩形热床），叠加 X 杆扫掠带、模型真实轮廓、越界模型区、
    工具头/喷嘴净空圈、塔足迹与真实塔形（复用原 `TowerCoreSvg`：塔身黄/十字/「塔」字/斜肋/brim/
    护套，参数与 `CollisionMap` 同款；仅拿不到塔形数据时回退琥珀矩形）、冲突点；
    有 `relocation` 时画原塔位虚框、新塔位与旧→新箭头；询问屏画建议塔位虚框与箭头。
  - 塔形数据来源（`src/app/report/compactTower.ts` 的 `resolveTowerLook`）：优先事实 `towerShape`
    （弹窗、报告新旧记录都带），否则回退报告快照 `snapshot.ir.Wiping/Rib`，IR 缺字段再用
    `snapshot.params` 的 `wiping.outer_structure` / `wiping.rib_width` / `wiping.rib_extra_length` /
    `wiping.rib_fillet_wall` 兜底；都没有才退回矩形。`src/api/contract.ts` 已同步可选
    `towerShape` 与 `clearance.frontExtra`；`src/api/mock.ts` 的 `compact-ask` / `compact-fail`
    事实补上 `towerShape`（rib）与前侧扩展后的 `bodyRing`，预览与报告页同一套塔形。
  - `src/app/report/CompactTowerSideView.tsx`：侧面高度剖视 —— 面向普通用户：床面基线、
    压缩塔块、模型块、降到塔顶的喷嘴示意、X 杆允许线、上盖净空线、允许上升线/实际高出标注、
    碰撞层文字；高度轴只留 0 / 塔顶 / 模型顶三个刻度。
  - `src/app/report/CompactTowerCompareView.tsx`：高度对比卡 —— 大号数字与对比条展示
    「允许上升 vs 实际高出」，一句人话结论与碰撞部件/层号，列出本机四项净空参数。
  - `CompactTowerBoards.tsx`：三视角容器，每幅图包在按钮里点击打开 `ZoomLayer`
    （`createPortal` 到 body；弹窗内 `elevated` 压过模态框；滚轮/捏合缩放、拖动、Esc 关闭），
    每幅图独立图例，支持 `compact` 缩略图档；报告页与询问/失败弹窗共用。
  - `PageReport.tsx` 的 `no-sparse` 分组传 `machineType` / `record` / `snapshot`；
    `PostProcessModal.tsx` 询问/失败屏传 `machineType` 与 `record`（询问屏另传 `candidate`），
    失败默认落在说明页直接展示三视角图；`CompactTowerPanel.tsx` 说明页补通俗解释与本机净空表。
  - 配色沿用现有报告页/`CollisionMap` 体系：板绿底描边、塔琥珀、模型中性灰、碰撞红、
    X 杆扫掠带低饱和青蓝、净空圈灰紫虚线；全部走 CSS 变量，适配浅色/深色。
  - 文案：`src/i18n/{zh-CN,zh-TW,en,ja}.ts` 新增视图标题、图例、通俗标注、净空、放大按钮四语；
    `src/dev/ppScenes.ts` 与 `src/api/mock.ts` 更新 `?pp=compact-ask` / `?pp=compact-fail` 场景。
- 参数：`presets/registry/param_registry.toml`、`presets/layout_schema.toml`、
  `crates/preset/src/{model,build,validate,write}.rs`、IR `TowerIr.no_sparse_layers`（serde 默认 false）；
  产物由 `npm run presets -- generate --all` 重新生成（随包预设、测试夹具、交付快照、mock 注册表同步）。
- 开发预览：`?pp=compact-ask` / `?pp=compact-fail`（`src/dev/ppScenes.ts`、`src/api/mock.ts`）；
  `scripts/probes/pp-modal-height.mjs` 已加入两屏等高校验清单。

## 4. 机型与净空（官方调研）

调研日期：2026-12-21。对象是 Bambu Studio 的 No sparse layers（无稀疏层擦料塔）与
OrcaSlicer 的 Extruder Clearance。

- [Bambu Studio 2.8.2.60 版本说明](https://wiki.bambulab.com/zh/software/bambu-studio/release/release-note-2-8-2-60)
  （英文：[Public Release Note](https://wiki.bambulab.com/en/software/bambu-studio/release/release-note-2-8-2-60)）：
  只在开发者模式里把它列为实验性选项，说明该功能要求擦料塔与模型保持合适的相对位置，
  回模型时更长的 Z 轴移动可能增加渗料或拉丝。**全文没有 P1/P2 等机型的禁用列表、
  固件门槛或“模型超过 X mm 禁用”的高度阈值。**
- [OrcaSlicer Wiki · Extruder Clearance](https://www.orcaslicer.com/wiki/printer_settings/basic%20information/printer_basic_information_extruder_clearance)：
  明确 `extruder_clearance_dist_to_rod` 同时决定逐件打印的安全距与**无稀疏层擦料塔的
  X 杆扫掠带**；`extruder_clearance_height_to_rod` / `extruder_clearance_height_to_lid` /
  `extruder_clearance_max_radius` / `nozzle_height` 是机型自身的净空参数。
- 官方机型配置值示例（`height_to_lid` / `height_to_rod` / `max_radius` / `dist_to_rod`）：

| 机型 | 上盖净空 | X 杆净空 | 工具头最大半径 | 杆距 |
| --- | --- | --- | --- | --- |
| P1P / P1S / X1C（继承父配置） | 90 mm | 见继承档 | 68 mm | 见继承档 |
| P2S | 141.5 mm | 32.5 mm | 72 mm | 36.5 mm |
| A1 | 256 mm | 25 mm | 73 mm | 56.5 mm |
| A1 mini | 180 mm | — | — | — |
| H2D | 201 mm | 47.4 mm | 96 mm | 50 mm |

- 结论：**没有官方“P1/P2 超过某高度就禁用无稀疏层”的规定。** 本功能判定碰撞时
  直接读 G-code 头部的 `extruder_clearance_*` / `nozzle_height`（缺项报
  `E_NO_SPARSE_TOWER_001`），按各机型实际净空逐层判；封闭机型（P1P/P1S/X1C 等）
  盖板与工具头净空更小、更容易被判为碰撞，因此触发挪塔/停下，而不是被硬性禁用。
- 界面做法（不修改预设源 / 注册表，避免不必要的发布链变动）：
  - 侧面剖视图与高度对比卡显示本机四项净空（上盖净空 / X 杆净空 / 工具头半径 / 喷嘴高度）；
  - `CompactTowerPanel` 说明页补通俗解释与净空表；
  - 净空表下用一句提示说明「P1P / P1S / X1C 等封闭机型净空更小，更容易被判为碰撞」。
  - 示例（`?pp=compact-fail` 的 mock 与 A1 档）：允许上升 4.00 mm、实际高出 103.30 mm，
    第 653 层（Z 139.4 mm）撞工具头。

## 5. 验证记录

- `cargo test -p mkpse-postprocess --test compact_tower` → 13 passed（含 `rebase_tower_anchors`
  坐标重定位：双轴/单轴、小数位与注释保留、带 E 不动、缺标记、零位移、底涂块列表；新增
  工具头前侧净空：offset 23/27 只向下多伸 offset、0/负值与对称几何等价、杆带/喷嘴圈不变、
  前侧扩展带内模型判 toolhead 碰撞且挪塔搜索避开）。
- `cargo test -p mkpse-postprocess --test pipeline_compact_tower` → 16 passed（关档停下、自动挪塔、
  询问挪塔/拒绝；自动挪塔后每条 `;Prepare for next tower` 前锚点落在新塔位附近、全篇带 E 的
  G1 无跨床长段、擦嘴段切塔特征并恢复切片器特征；Y 偏移 23 下前侧扩展区碰撞/自动挪塔
  复检通过、无偏移同布局不撞；rib / brim / sheath 三档塔内 `;Ascend from compacted wipe`、
  斜肋/护套 `;Safe Z` 均不超过压缩塔顶 + 安全余量，而 `;Leaving Wiping Tower` 仍抬到模型层高；
  离塔小阳台：两个离塔层各提前 5 层叠台阶（状态机改写支撑接近段，最后直接到原支撑落点，
  不回旧位置/不写 G92），顶层参数化单线从支撑内到墙外；关阳台只出单线；自定义层数/长度/
  起笔内嵌生效；最小高出塔高阈值跳过；Bambu `Feature: Support` 与 `Support body` 均命中；
  左侧被模型墙堵住时换边、不穿墙；关开关 / 关无稀疏层 / 无支撑体均不插）。
- `cargo test -p mkpse-postprocess --lib support_wipe` → 9 passed（参数化 U 形短臂+单线规划、
  关阳台无下层支撑也规划单线、自定义层数/长度/内嵌、塔高阈值、下方不足两层不规划、被堵换边、
  上方/夹层模型避让、区域裁剪/矩形相交）。
- `cargo test -p mkpse-postprocess --lib support_machine` → 6 passed（标准接近段改写无回旧位置/无 G92、
  非 Support 逐字不变、无接近段 fallback、同层多台阶、M82 绝对 E 还原、离塔单线相对 E）。
- 真实样本默认参数（阳台开、5 层、长度 2.0/内嵌 0.3、单线 2.0/内嵌 0.3、最小高出塔高 20mm）：
  大样本 209 个离塔层规划出 61 个回擦、215 个台阶块（低于 20mm 高度差的层被阈值跳过）；
  00:09 小样本 29 个离塔层因高度差不足 20mm 全部跳过（0 回擦/0 台阶块），符合高度接近不需插入的口径。
- `cargo test -p mkpse-preset --lib` → 87 passed（含新参数缺省值与注册表范围校验）。
- 原版回归：`golden_g2`、`pipeline_tower_ask`、`glue_refill`（默认关逐字节）通过；
  `mkp-support-ease` 的 `hook` / `hook_ipc` / `archive` / `ipc::report` / `presetdata::registry` 通过。
- 预设产物：`npm run presets -- generate --all` 完成，`npm run presets -- diff` 无差异；
  `presets verify` 提示“已按当前源重算但未发布”（按约定不执行发布命令）。新参数
  `wiping.tower_no_sparse_support_wipe_pick` 已随 `generate --all` 写入 9 份预设、`catalog.json`、
  `manifest.json`、`src-tauri` 随包目录、workbench 快照与夹具；mock 注册表/布局同步补条目；
  `check-catalog-compat` 通过。
- 夹具：`tests/fixtures/config/A1.toml` 用 ignored 派生器按 `build9/A1-standard.json` 刷新，
  写入 `NoSparseLayers = false` 并补齐此前已有的字段漂移；`pipeline` / `pipeline_compact_tower` 通过。
- 前端：`npx tsc -b --force`、改动文件 eslint、改动 CSS stylelint、`npm run check:i18n`、
  `npm run debug-ids`、`check-file-truth`、`check-catalog-compat`、`check-no-factory-defaults`、
  `check-data-spaces`、`check-copy`、`check:policy`、`vitest run src/app/report src/app/postprocess src/api` 通过。
  全仓 `npm run lint` 在既有 `src/app/settings/BackupModal.module.css` 的重复选择器处被 stylelint 挡住（非本功能改动）。
- 弹窗等高探针：`scripts/probes/pp-modal-height.mjs` 已加入 `compact-ask` / `compact-fail`；
  `compact-fail` 的标题按真实弹窗改为「后处理结果」。
  浅色 1200 与深色 1080 两档实测：`result` / `relocate` / `compact-ask` / `compact-fail` 均为 500×412，
  等高不跳动。`extras` 的 slot-vs-facts 检查改为只在当前页确实挂了两栏事实表（`.groups`）时比对
  （挪塔询问屏默认是 `RelocateNote` 说明页，没有 `.groups`，旧判据把整页 140px 误算成留空）；
  修正后脚本整体退出码 0（`ok: true`）。
- 图示放大层走查（dev server + playwright）：`?pp=compact-ask` 与 `?pp=compact-fail` 三幅图
  逐个点击放大、滚轮缩放、Esc 收起均通过。走查发现放大层走 portal 到 body、不在 `.wrap` 里，
  `--ct-*` 配色变量没落到 `.zoomed`，放大图里板/塔/模型退成默认黑色；已把 `.zoomed` 加进
  配色变量的两档作用域（浅色 / 深色）。
- 新增判据：`compact_tower` 13 passed（新增压缩塔高估算：压缩顶 0.6mm，旧碰撞框按压缩塔高更小，关闭开关逐字走原版）；
  `pipeline_compact_tower` 9 passed（新增 `max_z_height=141` 时斜肋长度回到对角线基准、ExtraLen≈0，证明不再按原始高度外扩）；
  `mkp-support-ease` 的 `relocation_question_key_follows_the_real_reason` 通过（五类 `facts.kind` 各选对应文案键）。
- 前端新增 `src/app/report/compactTower.test.ts`（`partKey` / `shiftOf` / 塔形解析 `towerLookFromShape` /
  `towerLookOf` / `resolveTowerLook` 纯判据 + 三视角与净空文案四语非空与占位符一致）；
  `vitest run src/app/report src/app/postprocess src/api` 12 文件 75 条通过。
- 无稀疏层抬升修复（2026-12-21 真机 `51968.14_20261221_141300.gcode` 第 226089–226103、
  226162–226173 等 182 个保留层）：修复后塔内不再出现 `Z135.5` 这类模型层高；
  擦嘴后抬升按压缩塔顶 + 安全余量（约 33.8）、斜肋/护套 Safe Z 按压缩片高 + 安全余量（约 34.0）；
  `;Leaving Wiping Tower` 仍保留模型层高 + 安全余量（135.5，跨回模型所必需）。
- 顺序/速度/形状/跳过塔改造（2026-12-22，真机 `51968.14_20261222_112819.gcode`）：
  - 原因核实：旧实现把第 22 层擦料塔自己的 `; FEATURE: Support` 当成模型支撑接近段，
    在去塔前插入小阳台并复用了塔接近段 6.5mm 回抽/回补（20627–20642）。
  - 定向验证：`cargo test -p mkpse-postprocess --lib` 570 passed（新增/更新：
    `support_machine` 9 passed 含塔内 Support 跳过、顺序在离塔之后、0.4 配平对、自定义 0.5/1.0 跳过塔擦料台、
    U 型 9 段蛇形折线；`support_wipe` 13 passed 含 U 型宽度/线距蛇形、挤出倍率、长度 0 退化、短涂胶层转擦料台、
    线宽随喷嘴与 0~10 长度范围；`compact_tower::schedule` 2 passed 含按进给与等待估时、开关/支撑门槛）。
  - `cargo test -p mkpse-postprocess --test compact_tower` 19 passed；
    `pipeline_compact_tower` 17 passed（新增 `short_glue_skips_tower_slice_and_prints_serpentine_pad`）；
    `pipeline_tower_ask` 10 passed；`pipeline` / `glue_refill` / `golden_g2` 通过。
  - `cargo test -p mkpse-preset` 全绿（`--lib` 87 passed，含新参数默认值/范围/枚举）；
    `npm run presets -- generate --all` 重写 9 份预设与交付快照，`presets diff` 0 差异；
    `check-catalog-compat`、`check-file-truth`、`check-artifact-boundary`、`check-data-spaces` 通过；
    `presets verify` 仅提示「已生成未发布」（按约定不执行正式发布）。

## 6. 统一擦料塔事务（2026-12-22）

方向：擦料塔的调度、碰撞判定、挪塔候选、复检与应用收进 `postproc::tower_txn` 一条事务链；管线在 pass1 之后（`Step::Collision` 已排在 `Step::Pass1` 之后）一次完成，不再先跑旧检测再跑无稀疏层检测。

- `TowerTxnRecord`（归档顶层 `towerTxn`，报告/弹窗/钩子统一读这一份）：`enabled/applied/compression/skipReason/layersTotal/layersRetained/layersSkipped/skippedTowerLayers/firstLayerZ/compactedTopZ/layers/collision/relocation`。
- `collision`：`mode=compact`（压缩分层净空事实 `compact`）或 `mode=legacy`（原版俯视碰撞事实 `legacy`）+ `candidate/current/towerHeight/conflictCount`；`relocation` 记 `choice/from/to/movedMm/verified/before`。
- 决策：`off` 停下；`ask` 一次询问（单回调 `TowerTxnAsk` / 问句仍用 `tower-relocation`，`geo.txn` 带统一记录）；`auto` 直接挪；候选由 `find_safe_position`（压缩）/`auto_tower_position`（非压缩）算出，挪后只用同一判据复检；通过后统一 `rebase_tower_anchors`。
- 跳过塔片：`short_glue_skip` 层不生成塔片、不回塔擦嘴，不进入净空栅格逐层采样 / 碰撞事实，也不增加塔高；`TowerTxnRecord.skippedTowerLayers` 记录层数。
- P 系列（P1S/P1P/P1SC/P1C/P2S）：`head_profile.rs` 归为 `family = "p"`，不依赖 3D 模型分层；`build_head_layers` 按 `max_radius` 生成**整块工具头 XY 范围**一档（前侧叠加 `front_extra`），`from_z` 固定 **20.0 mm**（`P_SERIES_CLEARANCE_MM`）；作用范围是整个热床（可打印区），任何位置模型高出压缩塔顶 20mm 即判撞（保守，避免撞顶盖）；不单独按 X 轴横杆 Y 带，X1C 仍走旧单档规则。事实新增 `profileFamily`（`"a"/"p"/""`）。
- 图示：A 系列保留分层工具头 + X 轴横杆；P 系列隐藏横杆带、按整个热床范围画并标 20mm，说明页补 `compact.clearance.pSeriesNote` 四语。标签按保守字宽（CJK 1.02em / ASCII 0.66em + 余量）与加大图框留白定位，保证括号等尾部完整显示。
- 前端：`src/app/report/towerTxn.ts` 统一适配 `towerTxn` 与旧 `noSparseTower`/`collision`/`relocation`；报告与后处理弹窗走同一视图，旧归档兼容。
- 验证：`compact_tower` 21 passed（新增 P 系列整范围固定 20mm、跳过塔片无碰撞）；`pipeline_compact_tower` 17 passed；`pipeline_tower_ask` 10 passed；`pipeline` 8 passed；`hook::tests` 31 passed；`vitest run src/app/report src/app/postprocess src/api` 92 passed；`tsc -b --force`、改动文件 eslint、`check:i18n` 通过。

### 6.1 挪塔事务复检与标签避让（2026-12-22 第二轮）

- **单一判据**：`compact_tower::clearance` 新增 `evaluate_at`（干净位置也返回可画图的完整事实）、`tower_geometry_at(ir, pos, ...)`；`state_collides_at` 改为与 `evaluate_collision` 共用 `cell_threshold`，并用行向稀疏表（`row_sparse`）做层扫掠矩形的 `w` 最大值查询，候选搜索与复检不再各判一套。
- **候选枚举**：`compact_tower::relocate::search_safe_positions` 返回按到原位距离排序的已验证候选（粗网格 + 最近若干候选 1mm 细搜）；`find_safe_position` 兼容入口取第一个。后续“不设默认位置、自动见缝插针找塔位”复用该入口。
- **事务化应用/回滚**：`tower_txn::execute_compact` 对每个候选先用同一判据预判，再在 `pass1_lines` 工作副本上改位/rebase/重建净空状态完成完整复检；通过才提交 IR 塔位与锚点行并写入 `final_facts`（干净）与 `verified=true`；失败候选回滚并尝试下一候选，全部失败报 `E_NO_SPARSE_TOWER_003`、`relocation.choice="unavailable"` / `to=null`，不留仍撞落位。旧非压缩路径复检失败也恢复原塔位。
- **统一记录**：`TowerTxnRecord` / `CompactTowerRecord` 新增可选 `finalFacts`（最终落位图示事实）、`finalCollision`（候选全拒时最后一次复检仍撞事实）、`verified`（最终复检结论）与 `skippedTowerLayers`；旧归档缺字段仍可读。成功挪塔后弹窗/报告用 `finalFacts` 画最终位置并在摘要栏显示“挪后复检：无碰撞”（`compact.compare.clean` 四语），不再把挪前红区当新位置；`towerTxn.ts` 的 `collisionFree` 负责切换。
- **标签避让**：新增 `src/app/report/labelLayout.ts`（保守估宽包围盒、贪心多偏移避让、夹在图框内），顶/正/左视与放大层统一接入；修复“高出 …（允许 …）”压住“工具头”、压缩塔/偏移/原塔位/新塔位/建议塔位叠压及右括号截断；干净落位不显示红字碰撞标注。
- **验证**：`compact_tower` 22 passed（新增候选/完整判据一致与贴边后方模型拒绝、搜索候选逐一复检干净）；`pipeline_compact_tower` 19 passed（新增仍撞答案被拒换下一安全候选、P 系列整床无安全位不落位）；`pipeline_tower_ask` 10 passed；前端 `vitest`（report/postprocess/api）全绿；`labelLayout` 三语避让/不越界测试；`?pp=compact-ask` / `compact-fail` 放大层三视图量测无标签重叠/越界（`ALL LABELS OK`）。
- 报告页修正：新统一记录成功后 `compactRecordOfTxn` 保留 `relocation` 元数据（弹窗/图示由 `collisionFree` 抑制旧位箭头），报告“无稀疏层”分组按 `towerTxn.collision.compact` 显示挪前碰撞、按 `relocation` 显示挪塔结果；缺 `relocation` 时的行标签改用 `report.noSparse.relocationLabel`，不再把带占位符的整句模板放进窄列导致挤压竖排；`.grpSum` 增加可换行/最小宽度约束。

### 6.2 安全余量 / 真实模型轮廓 / 跳过层零塔位运动（2026-12-23）

- 参数：`wiping.tower_no_sparse_clearance_margin`，float，单位 mm，默认 5.0，范围 5–50；配置键 `TowerNoSparseClearanceMargin`，TOML/JSON `tower_no_sparse_clearance_margin`；范围校验由注册表驱动，旧配置缺键走 5.0。
- 参数同步：`presets/registry/param_registry.toml`、`presets/layout_schema.toml`、`crates/preset/src/{model,build,validate,write}.rs`、`TowerIr`，并用 `npm run presets -- generate --all` 刷新 9 份预设、交付快照、随包 catalog 与测试夹具；mock 注册表 JSON 同步新增条目。
- 余量判定：`CompactClearanceParams.collision_margin` 进入 `clearance.rs` 的统一 `cell_threshold`；分层工具头 sweep 四边外扩 `margin`，喷嘴环阈值 `nozzle_limit + margin`，旧单档本体距离与 X 杆 Y 带同样外扩；`state_collides_at` 与 `evaluate_at` 共用同一判定；候选搜索的 occupancy 查询也用外扩后的塔框；P 系列整床 20mm 口径不变。
- 模型轮廓：压缩事务 `tower_txn::execute_compact` 每次只调用一次 `model_footprint`，把 `outlines / boxes / polygons` 写入 `CompactTowerCollisionFacts`（新增 `modelOutlines`、`modelBoxes`、`collisionMargin`）；`TowerTxnOutcome` / `ProcessResult` 携带该 `ModelFootprint`，hook 的报告 `modelMap` 走新增 `model_map_from_footprint` 复用，旧归档缺字段退回 `modelPolygons`。
- 跳过层零塔位运动：`compact_tower::strip_skipped_tower_anchors` 在构建净空状态前删除短涂胶跳过层紧邻 `;Prepare for next tower` 的纯 `G1 X/Y` 塔位锚点；pass2 主循环在跳过层还抑制 `;Shielding Nozzle` 与 `;Lower pentip` 的塔位动作，保留支撑擦料台与换笔补料；非跳过层、开关关闭时逐字节不变。
- 前端：`contract.ts` 补可选字段；`compactTower.ts` 新增 `modelPolysOf / marginOf / expandRect`；顶视图优先画 `modelOutlines`，工具头范围外加余量虚线外环和 `安全余量 {v} mm` 标注，图例新增余量边界项；四语文案同步；mock 数据补真实轮廓与 5mm 余量。
- 定向验证：`cargo test -p mkpse-postprocess --test compact_tower`（23 passed）、`--test pipeline_compact_tower`（20 passed）、`--test pipeline_tower_ask`（10 passed）、`--lib compact_tower::clearance`（5 passed）；`cargo test -p mkpse-preset --lib`（87 passed）；前端 `tsc -b --force`、改动文件 eslint/stylelint、`check:i18n`、`vitest run src/app/report src/app/postprocess src/api`（104 passed）、`presets diff` 0 差异、`check:data` 与目录兼容/文件真源检查通过。未提交、未推送。

### 6.3 展示字段与图示视觉调整（2026-12-23 第二轮）

- 干净状态不再显示复检结论：`CompactTowerBoards` 在 `collisionFree` 时不渲染结论栏（`compact.compare.clean` 已删除）；报告页无稀疏层分组优先从 `towerTxn.collision.compact` / `relocation.before` 取真实挪前碰撞事实，没有触发碰撞时不渲染“碰撞 / 没有检测到碰撞”行；挪塔行去掉“复检 通过”，只有 `verified === false` 时追加复检未通过行。
- 展示字段（不参与碰撞判定）：`CompactClearanceParams` 新增 `pen_offset_x / pen_offset_y / pen_offset_z`（`parse_header_clearance` 从 `ir.toolhead` 灌入，旧归档 serde 默认 0）；`CompactTowerCollisionFacts` 新增 `model_raster`（`attach_model_geometry` 复用已在手上的 `ModelFootprint.raster`，不重新扫描）。
- 正/侧视图：保留矩形工具头，新增尖锥形喷嘴轮廓（尖端 = 喷嘴高度，底边贴工具头底面）；新增笔的轮廓与上下行程（下端落到喷嘴下方 `penOffsetZ`，上端到工具头顶）；`orthoView` 新增 `penOffsetsOf / nozzleConeOf / penShapeOf / modelLayerLines`，旧记录从快照 IR / 参数回退，缺 Z 偏移不画；图例新增“喷嘴”“笔”四语项。
- 模型走线纹理试验：顶视图有 `modelRaster` 时复用 `rasterScreenRect` 叠报告同款走线图；正/侧视图按当前剪影 `clipPath` 叠低对比度分层线纹理；旧归档无数据保持原轮廓/等高块。若后续视觉反馈认为正/侧纹理不合适，可只移除 `modelLayerLines` 绘制，保留顶视图走线图。
- 定向验证：`cargo test -p mkpse-postprocess --test compact_tower --test pipeline_compact_tower`；前端 `tsc -b --force`、改动文件 eslint/stylelint、`check:i18n`、`vitest run src/app/report`；浏览器预览检查报告页干净行已消失、正/侧视图喷嘴/笔/纹理及文本无叠压。

### 6.4 笔尖虚线行程与正/侧真实走线投影（2026-12-23 第三轮）

- 笔轮廓：`PenShape` 增加 `travelTopZ = min(highTipZ, lowTipZ + PEN_TRAVEL_MM)`（`PEN_TRAVEL_MM = 10` 仅示意行程）。正/侧视图笔改为两段：上段（`travelTopZ..highTipZ`）实线笔身，下段（`lowTipZ..travelTopZ`）虚线行程并在底端收尖；`layout` 不变，仅前端绘制，不参与碰撞判定。
- 左侧视图移除压在喷嘴/塔顶处的 `circle.nozzlePoint`，保留偏移尺寸线与“偏移 XXmm”标注；顶视点标记不动。
- 真实正/侧投影：`ModelFootprint` 新增 `front_raster`（X-Z）与 `side_raster`（Y-Z）；新增 `model_footprint_with_projections` 仅在 `tower_txn::execute_compact` 调用，沿用同一遍 G-code 扫描与过滤/配色/抽层规则，`finish` 裁空白后编码 PNG；普通 `model_footprint` 保持只出顶视图，不增加报告地图等路径开销。
- 事实/契约：`CompactTowerCollisionFacts` 新增 `front_raster`、`side_raster`（`#[serde(default)]` 旧归档 `None`），`attach_model_geometry` 一并灌入；`contract.ts` 增加 `frontRaster`、`sideRaster`；mock 数据补样例。
- 前端：删除 `modelLayerLines` 假横线与 `.orthoModelLines`；`orthoView.ts` 新增 `projectionRectOf` 输出机器坐标矩形与侧视镜像标记；正/侧视图在剪影 `clipPath` 内绘制真实走线投影 `<image>`（侧视按镜像水平翻转），外轮廓描边保留；无投影的旧归档只画原剪影/等高块。CSS 新增 `.orthoProjection`、`.penTravel`，移除旧 `.penRange`。
- 验证：Rust 定向 `cargo test -p mkpse-postprocess --test compact_tower --test pipeline_compact_tower`；前端 `tsc -b --force`、改动 eslint/stylelint、`vitest run src/app/report`、`check:i18n`；浏览器预览核对正/侧投影呈现层叠走线、笔上实线下虚线尖头、侧视白色圆点消失、SVG 文字无重叠。

### 6.5 跳过塔回抽替换、按层单阳台与先水平后下降（2026-12-23 第四轮）

- 跳过塔层的自定义回抽/回补改为**替换原换笔大回抽/回补**：`short_glue_skip` 层在 `custom` 模式下，换笔区（`;MKP_BEGIN swap`..`;MKP_END swap`）内唯一纯 E 负回抽改为 `skip_retract`（负值，与 `MKP_retract` 同号；越负抽得越多），回补行程改为 `skip_prime`（正值）；`0` 删除该笔；保留原速度/格式。读入旧预设时正数 `skip_retract` 归一为负值，旧 IR 缺键默认 -0.5。`follow`、非跳过层、开关关闭时原样不动。原台阶/擦料台过渡不再套用 custom 值，恢复只沿用模型支撑接近段配平小回抽对（或 `Style` 回退量）。
- 阳台/擦料台按 Z 层占用：`build_balcony_plan` 保持候选搜索与安全检查，但同一 Z 层最多保留一处（擦料台 / 回擦线 / 台阶合计）；先为短涂胶目标层保留擦料台，再向未占用层分配下方台阶；落空时按实际保留层重算 `line_count` / `reach`，避让 `extras` 只记实际轮廓。
- 移动顺序统一：改写接近段/台阶/擦料台时不在旧 XY 先降安全 Z；当前 Z 低于安全 Z 才抬升，随后先 `G1 X Y F{travel}` 水平快走，再竖直下降打印。跳过塔层涂胶后回模型的首条合并 X/Y/Z 空走拆成水平快走（显式带空走 F，必要时先抬到安全 Z）与竖直下降 Z；回补行后恢复空走速度。
- 定向验证：`cargo test -p mkpse-postprocess --lib support_wipe`（15 passed）、`--lib support_machine`（16 passed）、`--test pipeline_compact_tower`（21 passed）、`--test compact_tower`（23 passed）；`cargo test -p mkpse-preset --lib`（88 passed）、`--test load_ir --test ranges` 通过；`cargo clippy -p mkpse-postprocess --all-targets -- -D warnings` 与 `cargo clippy -p mkpse-preset --all-targets -- -D warnings` 通过；`npm run check:data` 5/5、`npm run check:artifacts` 通过；改 `presets/registry/param_registry.toml`（含 `skip_retract` 改为负值默认 -0.5 / 范围 -5~0）后走 `presets generate --all` + `presets credentials`，`presets diff` 0 差异、`presets verify --allow-unpublished` 一致（严格 `verify` 仅提示「已按当前源重算、尚未发布」，本分支不推进发布）。

### 6.6 插入段注释改名擦料台、统一 FEATURE 与线宽（2026-12-23 第五轮）

- `support_machine.rs` 插入的三类段（台阶、跳过塔擦料台、离塔擦料线）统一：`; FEATURE: Support body` + 紧跟 `; LINE_WIDTH: <line_width>`（`Style.line_width` 由 `support_wipe::line_width_for_nozzle` 按喷嘴口径派生，0.4 → 0.42），使 Bambu 预览粗细一致；实际挤出量由 E/mm 决定，不受该注释影响。
  - 分类取舍：`Support body` 是 Orca 系写法、Bambu 不认，因此这些擦料台被归进「未定义」而不是混进「支撑」或「自定义」（作者裁决：宁可进「未定义」，也不要算进支撑/自定义）；曾试 `Support`（归支撑）与 `Custom`（归自定义）均被否。
- 台阶注释由 `;Support balcony step` / `;MKP: balcony step ...` 改为 `;Support wipe pad` / `;MKP: wipe pad ...`，不再出现 balcony 字样；`;Support purge landing` 与 `;MKP: skip tower pad` / `;MKP: leave wipe` 保持。
- `is_support_purge_feature` / `is_support_feature` 仍认 `Support` 与 `Support body`，本程序写出的插入段与切片器输入兼容同一口径。
- 定向验证：`cargo test -p mkpse-postprocess --lib support_machine`（16 passed）、`--test pipeline_compact_tower`（21 passed）、`cargo clippy -p mkpse-postprocess --all-targets -- -D warnings`。

### 6.7 擦料台与阳台解耦、换笔回补后立即输出（2026-12-23 第六轮）

- 问题（样本 `51968.14_20261223_161441.gcode` layer 224 / z=25.6）：涂胶结束 `;MKP_END swap` → `;Prepare for next tower` → `G1 E1`（custom 回补）→ 回模型 `G1 X113.749 Y114.393` → `; FEATURE: Support interface` 直接打支撑面；该层擦料台被推到 `Support interface` / `Support transition` 之后的 `Support body` 接近段才打，且全文件 236 个跳过塔层仅 97 处 `;MKP: skip tower pad`（约 139 层漏打）。
- 根因：`build_balcony_plan` 把 `pads_by_layer` 的规划绑死在 `find_balcony_steps`（要求 ≥2 层下方阳台台阶 + 净空），规划不出阳台就连擦料台一起丢；`rewrite_step_tours` 只在 `is_support_feature`（`Support` / `Support body`）处消费 pad，晚于涂胶后首个 `Support interface` / `Support transition`。
- 改动：`build_balcony_plan` 逐目标层独立按擦料净空（`environment_ok` + 擦料线自身净空）选擦料台点，写 `pads_by_layer` 并占用本层，与阳台台阶可行性解耦；阳台仍走 `find_balcony_steps`，第二遍台阶跳过 `occupied` 层；`rewrite_skip_controls` 接收 `pads`，在跳过层换笔/回补后立即 `emit_retract` + `emit_pad` + `emit_unretract` 输出擦料台（净 E 为 0、先水平快走再竖直下降、结束抬安全 Z），使擦料台成为回模型第一段动作；`rewrite_step_tours` 保留对未消费 pad 的兜底消费，兼容合成输入与既有单测。
- 覆盖边界：仅 `short_glue_skip` 层生成 `pads_by_layer`；打塔片的层仍沿用离塔擦料线逻辑，不需要这个小擦料台。同层最多一处约束保留，擦料台优先。
- 定向验证：`cargo test -p mkpse-postprocess --lib support_wipe`（16 passed）、`--lib support_machine`（18 passed）、`--test pipeline_compact_tower`（21 passed）、`--test compact_tower`（23 passed）；`cargo fmt --all -- --check`、`cargo clippy -p mkpse-postprocess --all-targets -- -D warnings` 通过。新增用例：`short_glue_skip_plans_pad_even_without_balcony_steps`（阳台叠不出仍规划擦料台）、`skip_pad_emitted_right_after_refill_before_any_support`（回补后立即输出、先于 Support、先水平后竖直、抬安全 Z）、`skip_pad_restores_modal_feature_for_native_moves`（擦料台后还原原模态 FEATURE）、集成层对 `;Prepare for next tower` 到擦料台之间不得出现 Support 特征的断言。真实样本 `51968.14_20261223_161441_original.gcode` 用 IR 快照跑新内核：`;MKP: skip tower pad` 由 97 增至 221，221/221 全部先于 `; FEATURE: Support interface`，layer 224（z=25.6）紧跟 `G1 E1 F1500.0` 回补输出擦料台；未落 pad 的 Prepare 段为打塔层或无可用支撑外缘者。
- 模态 FEATURE 还原（样本 `51968.14_20261223_172604.gcode`）：Bambu 的 `; FEATURE:` 是模态的，擦料台写完 `; FEATURE: Support body`（归「未定义」）后若不还原，紧随其后的原生支撑走线会一直继承 `Support body` 被误算进「未定义」（layer 8 的 13456 行原生走线即如此，约 4.1mm E/层）。`rewrite_skip_controls` 跟踪原行流模态 FEATURE，擦料台块结束后补回进入擦料台前的那个 FEATURE（如 `Support`），让原生走线回到原本分类；擦料台自身仍保持 `Support body` 进「未定义」。真实样本核对：原生走线 `X131.233 Y50.343` 往前最近 FEATURE 已由 `Support body` 变回 `Support`，`Support body` 段挤出由 560.1mm 降至 439.5mm（仅剩擦料台/阳台自身）。
