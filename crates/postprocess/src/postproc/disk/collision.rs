//! 碰撞检测（对照 disk/collision.go 逐行）。诊断（logInfo）在原口径是旁路输出，
//! Rust 侧结果结构体已经携带全部字段，调用方自取。

use crate::ir::Ir;
use crate::postproc::geom::{self, BBox as GBBox, MoveDirection, Polygon};
use crate::postproc::tower::calculate_tower_bbox;
use crate::postproc::tower::constants::{TOWER_INNER_BOUND, TOWER_OUTER_BOUND};
use serde::{Deserialize, Serialize};

/// **给记录用的冲突点上限**（2026-10-18）。
///
/// 检测本身按文件长短取 200 / 500，那份是"算建议"用的；写进 `_meta.json` 的只留
/// 前 200 个 —— 报告页要的是"撞在哪一片"，不是逐点复刻（一份记录不该被几百个
/// 坐标撑大，而 200 个点足够画出分布）。
const CONFLICT_POINT_CAP: usize = 200;

/// 轴对齐框（mm）—— 事实里的几何一律用它（camelCase 进 `_meta.json`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Box4 {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

impl Box4 {
    fn of(b: &GBBox) -> Self {
        Self {
            x_min: b.x_min,
            x_max: b.x_max,
            y_min: b.y_min,
            y_max: b.y_max,
        }
    }

    /// 点是否落在框内（含 tol 毫米容差，给格网取整留余量）。
    fn contains(&self, x: f64, y: f64, tol: f64) -> bool {
        x >= self.x_min - tol
            && x <= self.x_max + tol
            && y >= self.y_min - tol
            && y <= self.y_max + tol
    }
}

/// **报告页那张「走线投影」**：板内挤出线按 `cell_mm` 栅格化后编成 PNG（透明底）。
///
/// 画布把它当一张静态图贴上去 —— 打开记录不读 G-code、不做几何计算。
/// 走线是位图不是矢量：一份 115MB 产物的挤出线段有 234 万条，矢量化后 JSON 会到 MB 级。
///
/// 画法是「密度图」：模型段与支撑段各记一份覆盖计数，按最大值归一化后映射成
/// 8 档不透明度 —— 密的地方深、边缘浅，才看得出层次（逐笔 alpha 叠加几十次就成一块实心）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRaster {
    /// 图片左下角在**机器坐标**里的位置（mm）
    pub x_min: f64,
    pub y_min: f64,
    /// 一格多少毫米（0.2 起，板大到超过像素上限时按比例放大）
    pub cell_mm: f64,
    pub width: u32,
    pub height: u32,
    /// PNG 的 base64（`data:image/png;base64,` 后面那一段）
    pub png_base64: String,
}

/// **画塔用的那几个参数**（2026-10-18）—— 不是句子，是几何。
///
/// 报告页拿它按参数页同一套算法画出塔的真实形状（塔身 / 斜肋 / 护套），
/// 于是"图上这块"与"判据按这块算"是同一件事实的两个说法。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TowerShape {
    /// `brim` / `rib` / `sheath`（`ir.wiping.outer_structure`）
    pub outer_structure: String,
    /// 塔身边长 mm（`TOWER_OUTER_BOUND - TOWER_INNER_BOUND`，与参数页同一个数）
    pub body_mm: f64,
    pub rib_width: f64,
    pub rib_extra_length: f64,
    pub rib_fillet_wall: bool,
    pub sheath_base_expand: f64,
}

/// **碰撞事实**（2026-10-18）：撞的是谁、建议往哪挪多少、撞在哪、几何长什么样。
///
/// 只装**数据**与**已经渲染好的那句建议**（建议正文从 `messages.toml` 来，码在
/// `advice_code`）—— 内核不认识"界面"，也不拼别的句子。上层（`src-tauri`）原样
/// 落进 `_meta.json` 的 `collision` 一格。
/*
 * ★ `Deserialize` 是**后来才要的**（2026-10-18 挪塔那一问要把这一整份几何随问句
 * 发给界面、界面那份契约也要能读回来）；所以 `kind` / `target` 用 `String` 而不是
 * `&'static str`（借来的字符串借不进反序列化）。**JSON 一字不变** —— 它们本来就是
 * 写出去的字符串。
 */
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollisionFacts {
    /// 撞的是谁：`model` / `prime-tower` / `both` / `forbidden` / `wipe-tower-needed`
    pub kind: String,
    /// 建议挪谁：`model` / `wipe-tower`
    pub target: String,
    /// 方向（中文；算不出方向时是空串 —— 那时看 `target` 走"挪塔"那句）
    pub direction: String,
    pub required_move_x: f64,
    pub required_move_y: f64,
    pub conflict_count: i64,
    /// 冲突点采样（mm，机器坐标；封顶 [`CONFLICT_POINT_CAP`]）
    pub conflict_points: Vec<[f64; 2]>,
    /// **判据用的塔包围盒**（含外围结构扩展；左下角 = `wiper_x` / `wiper_y`）
    pub tower_bbox: Box4,
    /// 模型挤出点的整体包围盒（禁区那一档没有 ⇒ 全 0 框，界面按 `kind` 判）。
    /// **"挪模型"的建议方向按它算**；画图用下面的 `model_boxes`。
    pub model_bbox: Box4,
    /// **每个模型各自的包围盒**（2026-10-18）：按占用格连通块切出来的，图上画成
    /// 一个个框。空数组 = 旧记录 / 这一档没算（界面退回 `model_bbox`）。
    pub model_boxes: Vec<Box4>,
    /// **每个模型各自的轮廓**（凸包，≤24 边；机器坐标，同一块里的点）。
    ///
    /// 俯视图画的是它 —— 矩形四个角会把模型旁边的空算进去，看着像早就撞上了。
    /// 空数组（旧记录 / 稀疏到不足 3 个点）⇒ 界面退回 `model_boxes` 的矩形。
    #[serde(default)]
    pub model_polygons: Vec<Vec<[f64; 2]>>,
    /// **每个模型的真实外形**（内凹保留；与报告页 `modelMap.modelOutlines` 同一套算法）。
    ///
    /// 画图画它；空数组（旧记录 / 退化块）⇒ 界面退回 `model_polygons` 的凸包。
    #[serde(default)]
    pub model_outlines: Vec<Vec<[f64; 2]>>,
    /// **走线投影**（报告页贴的那张 PNG）；旧记录 / 空 ⇒ `None`
    #[serde(default)]
    pub model_raster: Option<ModelRaster>,
    /// 可打印区外接框（mm，机器坐标）：**gcode 里切片器写下的 `; printable_area` 优先**
    /// （[`printable_area_of`]），gcode 没写才退回机型 toml 的 `min_x…max_y`
    pub printable: Box4,
    pub tower: Option<TowerShape>,
    /// 机型额外禁区（通常为空）
    pub forbidden_zones: Vec<Vec<[f64; 2]>>,
    /// 建议那句的**码**（`E_GCODE_COLLISION_002/003/004`）
    pub advice_code: String,
    /// 建议那句的**正文**（表里渲染好的，一个字都不在这里拼）
    pub advice_text: String,
    /// **建议挪动的箭头**（俯视图画"往哪边、挪多少"）：起点 = 挪谁的中心（机器坐标），
    /// 位移 = **带符号** mm（沿 `MoveDirection::delta()` × 距离；禁区档的 MTV 本来就带符号）。
    /// 位移为零 = 没有方向可画（"挪不开"那一档）。
    pub arrow_from: [f64; 2],
    pub arrow_vec: [f64; 2],
}

/// 第 6 步撞了之后"要不要问人"的那条缝 —— **内核只认这一条**。
///
/// 内核不知道界面、通道、归档这些东西的存在：谁想在 `Step::Collision` 停下来问人，
/// 就实现这个 trait，从 `pipeline::process_with_ir_with_tower_ask` 递进来。
/// **没人递 = 原行为一字不差**（直接 `Err(Collision)`）。
pub trait TowerAsk {
    /// 问一次。
    ///
    /// - `facts`：这一趟的碰撞事实（撞了多少、建议往哪、几何）；
    /// - `candidate`：内核自动摆出来的位置（`None` = 板上没有不撞的地方）；
    /// - `current`：现在的塔框左下角（机器坐标）；
    /// - `tower_height_mm`：这一趟的塔高（登记用，内核不复算）。
    fn ask(
        &mut self,
        facts: &CollisionFacts,
        candidate: Option<[f64; 2]>,
        current: [f64; 2],
        tower_height_mm: f64,
    ) -> TowerAskOutcome;

    /// **复检回告**：内核拿改完之后的 IR 又跑了一遍 `detect_tower_collision`。
    ///
    /// `after = None` = 干净（可以继续）；`Some(facts)` = 仍然撞（连"撞了多少"一起给）。
    /// ★ 判据由内核算，回调说了不算。默认空实现 —— 只想知道"要不要挪"的实现方不必覆写。
    fn verified(&mut self, _after: Option<&CollisionFacts>) {}
}

/// 那一问的答复 —— **三条路必须分开**（作者 2026-10-18：`Option<[f64; 2]>` 分不清
/// "用户取消 / 没有可用位置 / 交互失败"，混成一个 `None` 会让取消被当成碰撞、被记成成功）。
#[derive(Debug, Clone, PartialEq)]
pub enum TowerAskOutcome {
    /// 挪到这儿（塔框左下角，机器坐标）—— 内核会复检，通过才继续
    Moved([f64; 2]),
    /// 用户不挪（自己去挪模型）/ 超时没人答 / 界面上没有这一问 ⇒ 这一趟按"撞了"收场
    Declined,
    /// 用户按了停止 ⇒ **取消**（不是碰撞失败；外层的归档不得记成成功）
    Cancelled,
    /// 交互本身坏了（通道断了 / 界面退回）⇒ 明确失败，不假装没事
    Failed { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CollisionType {
    #[default]
    None,
    Model,
    PrimeTower,
    Both,
    /// 擦料塔落在机型额外禁区内
    Forbidden,
    /// 模型无足够空间，建议调整擦料塔
    WipeTowerNeeded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdjustmentTarget {
    #[default]
    Model,
    WipeTower,
}

#[derive(Debug, Clone, Copy)]
pub struct MoveAttempt {
    pub direction: MoveDirection,
    pub move_x: f64,
    pub move_y: f64,
    pub collision: bool,
    pub out_of_bounds: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CollisionResult {
    pub has_collision: bool,
    pub conflict_count: i64,
    pub direction: MoveDirection,
    pub direction_cn: String,
    pub required_move_x: f64,
    pub required_move_y: f64,
    pub collision_type: CollisionType,
    pub adjustment_target: AdjustmentTarget,
    pub attempts: Vec<MoveAttempt>,
    /// 实际冲突点采样（调试/模拟用）
    pub conflict_points: Vec<[f64; 2]>,
    /// **判据用的塔包围盒**（2026-10-18：要带出门给报告页画图，所以存下来）
    pub tower_bbox: Option<GBBox>,
    /// 模型挤出点的整体包围盒（禁区那一档没有）
    pub model_bbox: Option<GBBox>,
    /// **每个模型各自的包围盒**（按占用格的连通块算；报告页画成一个个框）。
    /// `model_bbox` 仍然保留：它是"整体一块"，给"挪模型"的建议方向用。
    pub model_boxes: Vec<GBBox>,
    /// **每个模型各自的轮廓**（凸包，≤24 边）—— 旧记录的兜底，矩形再退一层
    pub model_polygons: Vec<Vec<[f64; 2]>>,
    /// **每个模型的真实外形**（内凹保留）—— 俯视图画的是它
    pub model_outlines: Vec<Vec<[f64; 2]>>,
    /// **走线投影**（报告页贴的那张 PNG）
    pub model_raster: Option<ModelRaster>,
    /// **箭头起点**：真正撞上的那个模型的中心（作者 2026-10-18：「这个箭头应该从具体的
    /// 哪个模型指出去的才对」）——`None` = 没有模型块吃到冲突点（原塔撞 / 禁区那一档），
    /// 那时退回整体框中心。
    pub arrow_origin: Option<[f64; 2]>,
    /// 避让用的**占用格**（板内挤出点，2mm 一格）—— 自动摆塔按它判"会不会压到东西"。
    /// 不进 `facts`（那是对外形状），只在这一层用。
    pub occupancy: Occupancy,
    /// 这一趟的**塔高**（= gcode 里最高的 Z，mm）。斜肋外墙的"最小底深随高度涨"
    /// 就靠它（见 `MIN_DEPTH_PER_HEIGHT`）—— 少了它，高塔的底座会被算小（2026-10-18 真机。
    /// 作者：「挪动后的还是碰撞了，因为斜肋外墙随着高度会变大，下面会比较大」）。
    pub tower_height: f64,
    /// **热床按 gcode 判**（2026-10-18 作者定的口径）：切片器在 CONFIG_BLOCK 里写下的
    /// `; printable_area` 多边形的外接框。`None` = 这份 gcode 没写（老文件 / 其它切片器）
    /// ⇒ `facts` 退回机型 toml 的维度。
    pub printable: Option<Box4>,
}

/// 塔避让用的**占用格**（2026-10-18）。
///
/// 为什么不是包围盒：真机上「撞没撞」是**逐个挤出点**判的，而自动摆塔过去只避
/// `model_bbox`（板内点的 AABB）—— 两套样本，于是"挪完还撞"（作者真机，
/// `.5926.1.gcode`：冲突 149351 个点、建议向右挪 40.4mm，挪了还撞）。
///
/// 现在把**同一批挤出点**（板内那些，塔框本来也不许出板）打进 2mm 的格子里，
/// 自动摆塔按格子判"这个位置会不会压到东西"：与 detect 同一份样本、比 AABB 精确，
/// 而且原擦料塔 / 支撑 / 清料段的点天然都在里面（它们也是挤出点）。
#[derive(Debug, Clone)]
pub struct Occupancy {
    cell: f64,
    origin_x: f64,
    origin_y: f64,
    cols: usize,
    rows: usize,
    bits: Vec<bool>,
}

impl Default for Occupancy {
    fn default() -> Self {
        Self {
            cell: 2.0,
            origin_x: 0.0,
            origin_y: 0.0,
            cols: 0,
            rows: 0,
            bits: Vec::new(),
        }
    }
}

impl Occupancy {
    /// 按打印范围（板子）开一张格网；`cell` 是格边长（mm，<=0 时取 2.0）。
    pub fn new(bed: &Box4, cell: f64) -> Self {
        let cell = if cell > 0.0 { cell } else { 2.0 };
        let cols = (((bed.x_max - bed.x_min) / cell).ceil() as usize).max(1);
        let rows = (((bed.y_max - bed.y_min) / cell).ceil() as usize).max(1);
        Self {
            cell,
            origin_x: bed.x_min,
            origin_y: bed.y_min,
            cols,
            rows,
            bits: vec![false; cols * rows],
        }
    }

    /// 打一个点（板外的点直接忽略 —— 塔框也不许出板，永远碰不到它们）。
    pub fn mark(&mut self, x: f64, y: f64) {
        if self.cols == 0 || self.rows == 0 {
            return;
        }
        let cx = ((x - self.origin_x) / self.cell).floor();
        let cy = ((y - self.origin_y) / self.cell).floor();
        if cx < 0.0 || cy < 0.0 {
            return;
        }
        let (cx, cy) = (cx as usize, cy as usize);
        if cx >= self.cols || cy >= self.rows {
            return;
        }
        self.bits[cy * self.cols + cx] = true;
    }

    /// 打一个点，并把周围一圈也打上。
    ///
    /// 细格采样用：相邻挤出线之间只有 0.4mm 左右的缝，不补这一圈，每条填充线会各自
    /// 成一个连通块，轮廓就碎成几十条。外扩一格在缩略图上不可见。
    fn mark_thick(&mut self, x: f64, y: f64) {
        let step = self.cell;
        for dx in -1..=1 {
            for dy in -1..=1 {
                self.mark(x + dx as f64 * step, y + dy as f64 * step);
            }
        }
    }

    /// 沿一段直线把中间经过的格子也打上（细格不能只标终点 —— 一段长移动中间会漏空，
    /// 轮廓就在那里断开）。
    pub fn mark_line(&mut self, from: (f64, f64), to: (f64, f64)) {
        let dx = to.0 - from.0;
        let dy = to.1 - from.1;
        let len = (dx * dx + dy * dy).sqrt();
        /* 半格一步：相邻采样点之间的中点不会落回同一个格 */
        let steps = (len / (self.cell * 0.5)).ceil().max(1.0);
        let steps = steps as usize;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            self.mark_thick(from.0 + dx * t, from.1 + dy * t);
        }
    }

    /// 这个框碰到任何一个被占的格子 ⇒ `true`。
    /// 上界按"框盖到的最后一个格子"取（`floor`），下界同理 —— 与打点用的同一套取整，
    /// 不会出现"点打进去了、框却查不到"。
    pub fn overlaps(&self, b: &GBBox) -> bool {
        if self.bits.is_empty() {
            return false;
        }
        let clamp = |v: f64, hi: usize| -> usize {
            if v <= 0.0 {
                0
            } else if v >= hi as f64 {
                hi - 1
            } else {
                v as usize
            }
        };
        let x0 = clamp(((b.x_min - self.origin_x) / self.cell).floor(), self.cols);
        let x1 = clamp(((b.x_max - self.origin_x) / self.cell).floor(), self.cols);
        let y0 = clamp(((b.y_min - self.origin_y) / self.cell).floor(), self.rows);
        let y1 = clamp(((b.y_max - self.origin_y) / self.cell).floor(), self.rows);
        for y in y0..=y1 {
            let row = y * self.cols;
            for x in x0..=x1 {
                if self.bits[row + x] {
                    return true;
                }
            }
        }
        false
    }

    /// 把占用格切成**四连通块**（每块 = 一个模型：点密到连成一片 ⇒ 同一件东西；
    /// 中间隔着空 ⇒ 两件）。返回每块占的格子坐标。
    ///
    /// 单格也算一块（一个孤立的挤出点仍是板上的一件东西；真实切片里基本见不到 ——
    /// 一份 gcode 的点密到"每个模型一大片连通"，这里不额外过滤，宁可多画一个 2mm 小框，
    /// 也不许把"稀疏但真实"的样例切成零个框）。
    fn components(&self) -> Vec<Vec<(usize, usize)>> {
        let mut out: Vec<Vec<(usize, usize)>> = Vec::new();
        if self.bits.is_empty() {
            return out;
        }
        let mut seen = vec![false; self.bits.len()];
        let mut stack: Vec<(usize, usize)> = Vec::new();
        for cy in 0..self.rows {
            for cx in 0..self.cols {
                let idx = cy * self.cols + cx;
                if !self.bits[idx] || seen[idx] {
                    continue;
                }
                seen[idx] = true;
                stack.push((cx, cy));
                let mut cells = Vec::new();
                while let Some((x, y)) = stack.pop() {
                    cells.push((x, y));
                    let neighbours = [
                        (x.wrapping_sub(1), y),
                        (x + 1, y),
                        (x, y.wrapping_sub(1)),
                        (x, y + 1),
                    ];
                    for (nx, ny) in neighbours {
                        if nx >= self.cols || ny >= self.rows {
                            continue;
                        }
                        let i = ny * self.cols + nx;
                        if self.bits[i] && !seen[i] {
                            seen[i] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
                out.push(cells);
            }
        }
        /*
         * 碎点过滤（2026-10-18 作者：「包围盒有点不干净」）：板上有大块（≥8 格）时，
         * 1-2 格的孤点算噪声（回抽 / 清料的零头）—— 留着会在轮廓旁边画出小方块，
         * 看着像脏东西。**全是小块时不滤**（稀疏 G-code 宁可多画，也不许画成零块）。
         */
        if out.len() > 1 {
            let largest = out.iter().map(Vec::len).max().unwrap_or(0);
            if largest >= 8 {
                out.retain(|cells| cells.len() > 2);
            }
        }
        out
    }

    /// 格子中心（机器坐标）
    fn cell_center(&self, (cx, cy): (usize, usize)) -> [f64; 2] {
        [
            self.origin_x + (cx as f64 + 0.5) * self.cell,
            self.origin_y + (cy as f64 + 0.5) * self.cell,
        ]
    }

    /// **冲突点落在哪个连通块最多** ⇒ 那一块的中心（机器坐标）。
    ///
    /// 箭头起点要"从具体的哪个模型指出去"（作者 2026-10-18）——之前的起点是**所有模型
    /// 的整体框中心**，模型分成两三堆时那个点常常落在中间的空白里，箭头看着凭空出现。
    /// 一个冲突点都没落进任何块（原塔撞 / 禁区那一档）⇒ `None`，调用方退回整体框中心。
    fn conflict_center(&self, points: &[[f64; 2]]) -> Option<[f64; 2]> {
        if points.is_empty() || self.bits.is_empty() {
            return None;
        }
        let components = self.components();
        if components.is_empty() {
            return None;
        }
        /* 格 → 属于第几块（一次线性建表，冲突点最多几百个，别做嵌套遍历） */
        let mut comp_of = vec![usize::MAX; self.bits.len()];
        for (i, cells) in components.iter().enumerate() {
            for &(cx, cy) in cells {
                comp_of[cy * self.cols + cx] = i;
            }
        }
        let mut counts = vec![0usize; components.len()];
        for p in points {
            let cx = ((p[0] - self.origin_x) / self.cell).floor();
            let cy = ((p[1] - self.origin_y) / self.cell).floor();
            if cx < 0.0 || cy < 0.0 {
                continue;
            }
            let (cx, cy) = (cx as usize, cy as usize);
            if cx >= self.cols || cy >= self.rows {
                continue;
            }
            let i = comp_of[cy * self.cols + cx];
            if i != usize::MAX {
                counts[i] += 1;
            }
        }
        let mut best: Option<(usize, usize)> = None;
        for (i, &n) in counts.iter().enumerate() {
            if n == 0 {
                continue;
            }
            /* 显式 match：MSRV 1.77 没有 `Option::is_none_or` */
            let better = match best {
                Some((bn, _)) => n > bn,
                None => true,
            };
            if better {
                best = Some((n, i));
            }
        }
        let (_, index) = best?;
        let b = self.bbox_of(&components[index]);
        Some([(b.x_min + b.x_max) / 2.0, (b.y_min + b.y_max) / 2.0])
    }

    /// 一块格子的外接框（机器坐标）
    fn bbox_of(&self, cells: &[(usize, usize)]) -> GBBox {
        let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0usize, usize::MAX, 0usize);
        for &(x, y) in cells {
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        GBBox {
            x_min: self.origin_x + x0 as f64 * self.cell,
            x_max: self.origin_x + (x1 as f64 + 1.0) * self.cell,
            y_min: self.origin_y + y0 as f64 * self.cell,
            y_max: self.origin_y + (y1 as f64 + 1.0) * self.cell,
        }
    }

    /// **每个模型各自的包围盒**（2026-10-18 作者：「看起来确实不是大包围盒，那你需要
    /// 做出来，分开的独立的包围盒」）。图上优先画 [`Self::polygons`]；这个是兜底与
    /// "整块在不在板内"那类判据用。
    pub fn boxes(&self) -> Vec<GBBox> {
        self.components()
            .iter()
            .map(|cells| self.bbox_of(cells))
            .collect()
    }

    /// **每个模型各自的轮廓**（2026-10-18 作者：「能不能真的做成俯视图，多边形的，
    /// 可以用 12 边形，或者 24 边形」）。
    ///
    /// 外接矩形的四个角会把"模型旁边的空"也算进去 —— 图上看着像早就撞上了。
    /// 这里交的是这一块点的**凸包**（保证包住全部点：碰撞示意图不许比真实占地小），
    /// 顶点超过 [`MODEL_POLY_MAX_POINTS`] 时按"最没信息量的那个角"逐个削掉。
    ///
    /// ★ **一块都不丢**：点稀到凸包只有一两个顶点（稀疏 G-code / 孤点）时，退回这一块
    /// 自己的小矩形 —— 界面上"少一个模型"比"多一个方角"更容易被当成 bug。
    pub fn polygons(&self) -> Vec<Vec<[f64; 2]>> {
        self.components()
            .iter()
            .map(|cells| {
                let points: Vec<[f64; 2]> = cells.iter().map(|&c| self.cell_center(c)).collect();
                let hull = crate::postproc::disk::wipe::convex_hull(&points);
                if hull.len() >= 3 {
                    return simplify_polygon(hull, MODEL_POLY_MAX_POINTS);
                }
                let b = self.bbox_of(cells);
                vec![
                    [b.x_min, b.y_min],
                    [b.x_max, b.y_min],
                    [b.x_max, b.y_max],
                    [b.x_min, b.y_max],
                ]
            })
            .collect()
    }

    /// **每个模型的真实外形**（2026-11-23）。
    ///
    /// 与 [`Self::polygons`] 的分工：那个交**凸包**（碰撞那几张示意图用它 —— 图宁可大一点，
    /// 也不许看起来"明明没碰到"）；这个交**贴着实心走一圈**的轮廓，内凹留着。
    /// L 形件用凸包画出来是一块斜切的梯形：凹口被填平，塔明明蹲在缺口里，图上却像压在
    /// 实体上。
    ///
    /// 做法：把这一块的格子放进集合，只在「实心 ↔ 空」的邻接边上放一条有向边
    /// （实心在左 ⇒ 外环逆时针），沿边首尾相接走成闭环，取**面积最大**的那一环
    /// （内孔不要：俯视图要回答的是"这件东西占地多大"，不是"它中间有没有孔"）。
    ///
    /// ★ **一块都不许丢**：走不出闭环（孤点 / 退化）就退回这一块的凸包，再不行退回矩形。
    pub fn outlines(&self) -> Vec<Vec<[f64; 2]>> {
        self.components()
            .iter()
            .map(|cells| {
                if let Some(poly) = self.outline_of(cells) {
                    return poly;
                }
                let points: Vec<[f64; 2]> = cells.iter().map(|&c| self.cell_center(c)).collect();
                let hull = crate::postproc::disk::wipe::convex_hull(&points);
                if hull.len() >= 3 {
                    return simplify_polygon(hull, MODEL_OUTLINE_MAX_POINTS);
                }
                let b = self.bbox_of(cells);
                vec![
                    [b.x_min, b.y_min],
                    [b.x_max, b.y_min],
                    [b.x_max, b.y_max],
                    [b.x_min, b.y_max],
                ]
            })
            .collect()
    }

    /// 一块格子的外边界闭环（格角坐标 → 机器坐标，已整形）；走不出来给 `None`。
    fn outline_of(&self, cells: &[(usize, usize)]) -> Option<Vec<[f64; 2]>> {
        use std::collections::{HashMap, HashSet};

        let filled: HashSet<(i64, i64)> =
            cells.iter().map(|&(x, y)| (x as i64, y as i64)).collect();
        let is_filled = |x: i64, y: i64| filled.contains(&(x, y));

        /* 有向边：起点格角 → 终点格角。实心一侧永远在前进方向的左边。 */
        let mut next: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
        for &(cx, cy) in cells {
            let (x, y) = (cx as i64, cy as i64);
            if !is_filled(x, y - 1) {
                next.entry((x, y)).or_default().push((x + 1, y));
            }
            if !is_filled(x + 1, y) {
                next.entry((x + 1, y)).or_default().push((x + 1, y + 1));
            }
            if !is_filled(x, y + 1) {
                next.entry((x + 1, y + 1)).or_default().push((x, y + 1));
            }
            if !is_filled(x - 1, y) {
                next.entry((x, y + 1)).or_default().push((x, y));
            }
        }

        let mut used: HashSet<((i64, i64), (i64, i64))> = HashSet::new();
        let mut starts: Vec<(i64, i64)> = next.keys().copied().collect();
        starts.sort();
        let mut rings: Vec<Vec<(i64, i64)>> = Vec::new();
        for start in starts {
            while let Some(ends) = next.get(&start) {
                let Some(&first) = ends.iter().find(|to| !used.contains(&(start, **to))) else {
                    break;
                };
                let mut ring = vec![start];
                let mut to = first;
                used.insert((start, to));
                while to != start {
                    ring.push(to);
                    let continue_at = next
                        .get(&to)
                        .and_then(|ends| ends.iter().find(|n| !used.contains(&(to, **n))).copied());
                    let Some(nxt) = continue_at else {
                        ring.clear();
                        break;
                    };
                    used.insert((to, nxt));
                    to = nxt;
                }
                if ring.len() >= 3 {
                    rings.push(ring);
                }
            }
        }

        /* 取面积最大的一环（孔洞比外环小；格角坐标是整数，叉积用整数累加不会漂）。 */
        let best = rings.into_iter().max_by(|a, b| {
            ring_area2(a)
                .abs()
                .partial_cmp(&ring_area2(b).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let poly: Vec<[f64; 2]> = best
            .iter()
            .map(|&(gx, gy)| {
                [
                    self.origin_x + gx as f64 * self.cell,
                    self.origin_y + gy as f64 * self.cell,
                ]
            })
            .collect();
        if poly.len() < 3 {
            return None;
        }
        let simplified = simplify_polygon(poly, MODEL_OUTLINE_MAX_POINTS);
        (simplified.len() >= 3).then_some(simplified)
    }
}

/// 闭合环的有向面积 ×2（逆时针为正）。格角坐标是整数，这条算式只用来比大小。
fn ring_area2(ring: &[(i64, i64)]) -> f64 {
    let mut sum = 0i64;
    for i in 0..ring.len() {
        let (x1, y1) = ring[i];
        let (x2, y2) = ring[(i + 1) % ring.len()];
        sum += x1 * y2 - x2 * y1;
    }
    sum as f64
}

/// 模型轮廓最多几条边（作者给的上限：12 或 24 —— 取细的那一档，
/// 既不像矩形，也不至于把 2mm 格网的锯齿全画出来）
const MODEL_POLY_MAX_POINTS: usize = 24;

/// 报告页轮廓那张格网的格边长（mm）。
///
/// 2mm 格走出来的斜边是一节一节的台阶，缩略图上就是锯齿；0.5mm 的台阶小于下面的
/// 平滑容差，抹完之后是真实外形。**只给 `outlines` 用**，碰撞判据仍吃 2mm 格。
const OUTLINE_CELL_MM: f64 = 0.5;

/// 报告页轮廓最多几个点。
///
/// 细格走出来的环比 2mm 格长得多；仍按 24 削会把直角也削成斜边，所以单独给一档。
const MODEL_OUTLINE_MAX_POINTS: usize = 72;

/// 轮廓平滑的容差（mm）：小于它的起伏当锯齿抹掉。
///
/// 取 1.6 —— 2mm 格网走出来的"楼梯"（单步起伏 ≤ 半格对角线 ≈ 1.4mm）正好被抹平，
/// 真实拐角（远大于它的）留着。代价是轮廓最多往里收 1.6mm；**判"撞没撞"仍然按逐个
/// 占用格来**，图只是示意，所以这点内收不影响结论。
const MODEL_POLY_EPSILON_MM: f64 = 1.6;

/// 点到直线（过 a、b）的距离
fn point_line_distance(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-9 {
        return ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
    }
    ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len
}

/// Douglas–Peucker：把"近似一条线"的中间点去掉。
fn rdp(points: &[[f64; 2]], eps: f64) -> Vec<[f64; 2]> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let a = points[0];
    let b = points[points.len() - 1];
    let mut index = 0usize;
    let mut worst = 0.0f64;
    for (i, p) in points.iter().enumerate().take(points.len() - 1).skip(1) {
        let d = point_line_distance(*p, a, b);
        if d > worst {
            worst = d;
            index = i;
        }
    }
    if worst <= eps {
        return vec![a, b];
    }
    let mut left = rdp(&points[..=index], eps);
    let right = rdp(&points[index..], eps);
    left.pop();
    left.extend(right);
    left
}

/// 轮廓整形：① 先抹锯齿（RDP，闭合环要从最远两点切开）；② 还超 `max_points` 个顶点
/// 就按面积贡献继续削（Visvalingam）。
///
/// 为什么第 ② 步不是等距采样：等距会把尖角（模型的鼻子、爪子）削平，而"看着像撞了"
/// 正是那个角造成的 —— 削最平的角，形状才留得住。
fn simplify_polygon(poly: Vec<[f64; 2]>, max_points: usize) -> Vec<[f64; 2]> {
    let original = poly.clone();
    let mut poly = poly;
    if poly.len() >= 4 {
        let start = poly[0];
        let mut far = 0usize;
        let mut best = -1.0f64;
        for (i, p) in poly.iter().enumerate().skip(1) {
            let d = (p[0] - start[0]).powi(2) + (p[1] - start[1]).powi(2);
            if d > best {
                best = d;
                far = i;
            }
        }
        let mut head = rdp(&poly[..=far], MODEL_POLY_EPSILON_MM);
        let mut tail_points = poly[far..].to_vec();
        tail_points.push(start);
        let mut tail = rdp(&tail_points, MODEL_POLY_EPSILON_MM);
        head.pop(); // 与 tail 首点重复（far）
        tail.pop(); // 回到起点的那一点
        head.extend(tail);
        /* 退化成一条线（点几乎共线）⇒ 不抹，交给下面的限顶点 */
        if head.len() >= 3 {
            poly = head;
        }
    }
    if poly.len() < 3 {
        return original;
    }
    while poly.len() > max_points {
        let n = poly.len();
        let mut worst = 1usize;
        let mut worst_area = f64::INFINITY;
        for i in 1..n - 1 {
            let a = poly[i - 1];
            let b = poly[i];
            let c = poly[i + 1];
            let area = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs();
            if area < worst_area {
                worst_area = area;
                worst = i;
            }
        }
        poly.remove(worst);
    }
    poly
}

/// **模型在板上占的那一块**（2026-10-27 作者：「把它模型的包围盒也显示出来，就是后处理
/// 的时候碰撞检测的那个显示的一样的，复用的」）。
///
/// 这是"模型俯视几何"的**唯一出口** —— 碰撞检测（[`detect_tower_collision_all_layers`]）
/// 与报告页那几张"只有塔没有碰撞"的图都从这里拿，所以图上那块模型永远与碰撞判据是
/// 同一批点、同一套切法。
///
/// 四档数据一次给全：
/// - `bbox`：所有板内模型点的整体外接框（`None` = 板上没有模型点）。
///   ★ 不含切片器的 prime tower（那段是切片器自己的塔，不是用户模型）。
/// - `boxes`：按 2mm 占用格连通块切出来的**一个一个框**。
/// - `polygons`：同批点的凸包（≤24 边），碰撞示意图用它。
/// - `outlines`：同批格的**真实外形**（内凹保留，≤24 点），报告页模型图用它。
///
/// 边界口径与碰撞检测逐字一致（不许在这里另立一套）：
/// - **床 = 打印范围**（gcode 的 `; printable_area` 优先，没写退回机型维度）；
/// - **板外的挤出不算模型**（清料 / 擦拭在 X<0 那段也带挤出 —— 拿它算会把框拽出板外）；
/// - `FEATURE: Prime tower` 之后的点归切片器那座塔，不算模型。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModelFootprint {
    pub bbox: Option<GBBox>,
    pub boxes: Vec<GBBox>,
    pub polygons: Vec<Vec<[f64; 2]>>,
    pub outlines: Vec<Vec<[f64; 2]>>,
    /// 走线投影（报告页贴的那张图）；一个像素都没画到 ⇒ `None`
    pub raster: Option<ModelRaster>,
    /// 正视走线投影（X-Z；仅按需生成，旧调用方不含该层时为空）
    pub front_raster: Option<ModelRaster>,
    /// 左侧走线投影（Y-Z；仅按需生成，旧调用方不含该层时为空）
    pub side_raster: Option<ModelRaster>,
}

impl ModelFootprint {
    /// 图上"有没有东西可画"：全空 ⇒ 这份 gcode 里一个板内模型点都没有。
    pub fn is_empty(&self) -> bool {
        self.bbox.is_none()
            && self.boxes.is_empty()
            && self.polygons.is_empty()
            && self.outlines.is_empty()
    }

    /// 把这一份几何灌进一份**对外事实**（报告页画图读的就是这三个键）。
    pub fn apply_to(&self, facts: &mut CollisionFacts) {
        facts.model_bbox = self.bbox.map(|b| Box4::of(&b)).unwrap_or_default();
        facts.model_boxes = self.boxes.iter().copied().map(|b| Box4::of(&b)).collect();
        facts.model_polygons = self.polygons.clone();
        facts.model_raster = self.raster.clone();
    }

    /// 同 [`Self::apply_to`]，灌进内核自己的检测结果（`detect_tower_collision` 那一路）。
    fn apply_to_result(&self, result: &mut CollisionResult) {
        result.model_bbox = self.bbox;
        result.model_boxes = self.boxes.clone();
        result.model_polygons = self.polygons.clone();
        result.model_outlines = self.outlines.clone();
        result.model_raster = self.raster.clone();
    }
}

/// **给报告页画图用的那份碰撞事实**（2026-10-27）：只有板子与模型，没有塔、没有冲突。
///
/// 用来回答作者那一问 ——「我希望把它模型的包围盒也显示出来，就是后处理的时候碰撞检测的
/// 那个显示的一样的，复用的」。所以它**不自己算任何几何**：床与模型都问
/// [`model_footprint`]，禁区沿用 IR（`Machine.ForbiddenZones`，机型表填进去的）。
///
/// `None` = 这份 G-code 里一个板内模型点都没有（读不动 / 空文件）—— 调用方不写这一格，
/// 报告页就不摆图（与"没给就不摆"同一条，不画编出来的图）。
pub fn model_map_facts(content: &[String], ir: &Ir) -> Option<ModelMapFacts> {
    let foot = model_footprint(content, ir);
    model_map_from_footprint(&foot, content, ir)
}

/// 用已算好的 [`ModelFootprint`] 构造报告事实（同一趟压缩事务与报告页共用同一份轮廓）。
pub fn model_map_from_footprint(
    foot: &ModelFootprint,
    content: &[String],
    ir: &Ir,
) -> Option<ModelMapFacts> {
    if foot.is_empty() {
        return None;
    }
    Some(ModelMapFacts {
        printable: printable_area_of(content).unwrap_or(Box4 {
            x_min: ir.machine.min_x,
            x_max: ir.machine.max_x,
            y_min: ir.machine.min_y,
            y_max: ir.machine.max_y,
        }),
        model_boxes: foot.boxes.iter().map(Box4::of).collect(),
        model_polygons: foot.polygons.clone(),
        model_outlines: foot.outlines.clone(),
        model_raster: foot.raster.clone(),
        forbidden_zones: ir
            .machine
            .forbidden_zones
            .iter()
            .map(|zone| zone.iter().map(|p| [p[0], p[1]]).collect())
            .collect(),
    })
}

/// `_meta.json` 里**模型俯视几何**那一格（2026-10-27）：报告页的擦料塔俯视图拿它画
/// "模型在板上占哪一块"，与碰撞那一屏同一个画法。
///
/// 为什么单独一格、不复用 `collision`：成功那趟 `collision` 恒为 `null`（撞了就走不到
/// 成功出口），而作者要看的恰恰是**成功那趟**的板子上模型在哪。
/// 为什么是"事实"不是"图"：记录里存事实（几何 + 数字），画法住界面（`CollisionMap`）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelMapFacts {
    pub printable: Box4,
    #[serde(default)]
    pub model_boxes: Vec<Box4>,
    /// 凸包（与碰撞那一屏同一份；旧记录 / 旧界面的兜底）
    #[serde(default)]
    pub model_polygons: Vec<Vec<[f64; 2]>>,
    /// **真实外形**（内凹保留，≤24 点；2026-11-23）。空数组 = 旧记录 ⇒ 界面退回凸包。
    #[serde(default)]
    pub model_outlines: Vec<Vec<[f64; 2]>>,
    /// **走线投影**（报告页贴的那张 PNG）；旧记录 / 空 ⇒ `None` ⇒ 不画这一层
    #[serde(default)]
    pub model_raster: Option<ModelRaster>,
    #[serde(default)]
    pub forbidden_zones: Vec<Vec<[f64; 2]>>,
}

impl ModelMapFacts {
    /// 反查成画布要的那份（`kind` / 塔 / 冲突全是空 ⇒ `CollisionMap` 只画板子与模型）。
    pub fn as_collision(&self) -> CollisionFacts {
        CollisionFacts {
            printable: self.printable,
            model_boxes: self.model_boxes.clone(),
            model_polygons: self.model_polygons.clone(),
            model_outlines: self.model_outlines.clone(),
            model_raster: self.model_raster.clone(),
            forbidden_zones: self.forbidden_zones.clone(),
            ..CollisionFacts::default()
        }
    }
}

/// 扫一遍 G-code，交出模型在板上的俯视几何（见 [`ModelFootprint`]）。
///
/// 一次全文件线性扫描（与碰撞检测同一批点）；调用方给不出床就用机型维度。
pub fn model_footprint(content: &[String], ir_data: &Ir) -> ModelFootprint {
    let printable = printable_area_of(content);
    let bed = bed_of(ir_data, printable);
    model_footprint_in(content, &bed, false)
}

/// 同 [`model_footprint`]，并额外生成正/侧向走线投影（无稀疏层图示用）。
pub fn model_footprint_with_projections(content: &[String], ir_data: &Ir) -> ModelFootprint {
    let printable = printable_area_of(content);
    let bed = bed_of(ir_data, printable);
    model_footprint_in(content, &bed, true)
}

/// 走线投影的栅格化器（见 [`ModelRaster`]）。
///
/// 一次扫描里顺手画：每段挤出按 Bresenham 落格。
///
/// **画什么、画多重**（2026-11-25 定）：
/// - 墙线（外/内墙等）与支撑**每一层都画**：支撑段本来就少，按层抽会漏掉只在某几层
///   出现的支撑块；墙线是模型的形状，叠多少层都不会糊；
/// - 填充按 [`RASTER_FILL_LAYER_STEP`] 抽层（层内全画，线距才会和真实打印一致）；
/// - 每个像素另记模型 / 支撑的**最高 Z**：支撑不高于模型时它在下面，只留很淡的底纹。
struct RasterBuilder {
    cell: f64,
    x_min: f64,
    y_min: f64,
    width: u32,
    height: u32,
    /// 每个像素被墙线 / 填充 / 支撑各压过几次（**密度**，不是 alpha 叠加）
    wall: Vec<u16>,
    fill: Vec<u16>,
    support: Vec<u16>,
    /// 模型（墙 + 填充）/ 支撑各自在这个像素上的最高 Z；`-1` = 没有
    model_z: Vec<f32>,
    support_z: Vec<f32>,
    /// 第几层（遇到切片器的层标记才 +1；没有标记的文件退回“Z 变就 +1”）
    layer_index: i64,
    /// 这份 G-code 没有层标记 ⇒ 按 Z 变化分层
    use_z_layers: bool,
    last_z: f64,
}

/// 一段走线属于哪一类（墙 / 填充 / 支撑）
#[derive(Clone, Copy, PartialEq, Eq)]
enum RasterKind {
    Wall,
    Fill,
    Support,
}

/// 一格多少毫米（0.4mm 的走线在 0.15mm 格里才分得开，0.3 会把两条并成一条粗线）
const RASTER_CELL_MM: f64 = 0.15;
/// 一张图最多多少像素（板再大就放大格距，不许把 meta 撑爆）
const RASTER_MAX_PX: u32 = 1280;
/// 填充隔几层画一层（墙与支撑每层都画；层内不再抽段，否则线距不均）
const RASTER_FILL_LAYER_STEP: i64 = 2;
/// 墙 / 填充 / 支撑三档颜色
const RASTER_WALL_RGBA: [u8; 3] = [58, 68, 84];
const RASTER_FILL_RGBA: [u8; 3] = [140, 150, 165];
const RASTER_SUPPORT_RGBA: [u8; 3] = [16, 185, 129];

impl RasterBuilder {
    fn new(bed: &Box4, use_z_layers: bool) -> Self {
        let span = (bed.x_max - bed.x_min).max(bed.y_max - bed.y_min);
        let cell = (span / RASTER_MAX_PX as f64).max(RASTER_CELL_MM);
        let width = (((bed.x_max - bed.x_min) / cell).ceil() as u32).clamp(1, RASTER_MAX_PX);
        let height = (((bed.y_max - bed.y_min) / cell).ceil() as u32).clamp(1, RASTER_MAX_PX);
        let n = (width * height) as usize;
        Self {
            cell,
            x_min: bed.x_min,
            y_min: bed.y_min,
            width,
            height,
            wall: vec![0; n],
            fill: vec![0; n],
            support: vec![0; n],
            model_z: vec![-1.0; n],
            support_z: vec![-1.0; n],
            /* 有层标记：第一段内容（裙边 / 首层）属于第 0 层；
            没标记：第一次 Z 变化才把层号推到 0 */
            layer_index: if use_z_layers { -1 } else { 0 },
            use_z_layers,
            last_z: f64::NAN,
        }
    }

    /// 切片器写下一条层标记（`; CHANGE_LAYER` / `;LAYER_CHANGE` / `;LAYER:`）
    fn next_layer(&mut self) {
        self.layer_index += 1;
    }

    /// 一段挤出线（机器坐标 → 格坐标，Bresenham 步进）。
    fn line(&mut self, from: (f64, f64), to: (f64, f64), z: f64, kind: RasterKind) {
        if self.use_z_layers
            && z.is_finite()
            && (self.last_z.is_nan() || (z - self.last_z).abs() > 0.01)
        {
            self.layer_index += 1;
            self.last_z = z;
        }
        let draw_fill = self.layer_index % RASTER_FILL_LAYER_STEP == 0;
        let ax = ((from.0 - self.x_min) / self.cell).floor() as i32;
        let ay = ((from.1 - self.y_min) / self.cell).floor() as i32;
        let bx = ((to.0 - self.x_min) / self.cell).floor() as i32;
        let by = ((to.1 - self.y_min) / self.cell).floor() as i32;
        let dx = (bx - ax).abs();
        let sx = if ax < bx { 1 } else { -1 };
        let dy = -(by - ay).abs();
        let sy = if ay < by { 1 } else { -1 };
        let mut err = dx + dy;
        let (mut x, mut y) = (ax, ay);
        loop {
            if x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32 {
                let i = (y as u32 * self.width + x as u32) as usize;
                /* 最高 Z 永远记：填充不画的那一层，也要参与“谁在上面”的判断 */
                match kind {
                    RasterKind::Wall => {
                        self.wall[i] = self.wall[i].saturating_add(1);
                        self.model_z[i] = self.model_z[i].max(z as f32);
                    }
                    RasterKind::Fill => {
                        if draw_fill {
                            self.fill[i] = self.fill[i].saturating_add(1);
                        }
                        self.model_z[i] = self.model_z[i].max(z as f32);
                    }
                    RasterKind::Support => {
                        self.support[i] = self.support[i].saturating_add(1);
                        self.support_z[i] = self.support_z[i].max(z as f32);
                    }
                }
            }
            if x == bx && y == by {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// 编成 PNG + base64；一个像素都没画到 ⇒ `None`（不写一张空白图）
    fn finish(self) -> Option<ModelRaster> {
        /* 整板 1280² 里模型只占一角：先找有内容的范围，裁掉空白再编码 */
        let (mut x0, mut x1, mut y0, mut y1) = (u32::MAX, 0u32, u32::MAX, 0u32);
        for y in 0..self.height {
            for x in 0..self.width {
                let i = (y * self.width + x) as usize;
                if self.wall[i] != 0 || self.fill[i] != 0 || self.support[i] != 0 {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        if x0 > x1 || y0 > y1 {
            return None;
        }
        let width = x1 - x0 + 1;
        let height = y1 - y0 + 1;
        /* 密度归一化：压得最多的地方最深、边缘浅 */
        let wall_max = self.wall.iter().copied().max().unwrap_or(0) as f32;
        let fill_max = self.fill.iter().copied().max().unwrap_or(0) as f32;
        let sup_max = self.support.iter().copied().max().unwrap_or(0) as f32;
        let mut img = image::RgbaImage::new(width, height);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = (y * self.width + x) as usize;
                if self.wall[i] == 0 && self.fill[i] == 0 && self.support[i] == 0 {
                    continue;
                }
                /* 从下往上叠：支撑 → 填充 → 墙。支撑被模型盖住时只留很淡的底纹；
                支撑高过模型（露出模型边缘的那圈）才算“在上面”。 */
                let mut pm = [0.0f32; 3];
                let mut a = 0.0f32;
                if self.support[i] > 0 {
                    let t = (self.support[i] as f32 / sup_max.max(1.0)).sqrt();
                    let under = self.model_z[i] >= 0.0 && self.support_z[i] <= self.model_z[i];
                    let alpha = if under {
                        0.10 + 0.06 * t
                    } else {
                        0.26 + 0.30 * t
                    };
                    over(&mut pm, &mut a, RASTER_SUPPORT_RGBA, quantize_alpha(alpha));
                }
                if self.fill[i] > 0 {
                    let t = (self.fill[i] as f32 / fill_max.max(1.0)).sqrt();
                    over(
                        &mut pm,
                        &mut a,
                        RASTER_FILL_RGBA,
                        quantize_alpha(0.10 + 0.14 * t),
                    );
                }
                if self.wall[i] > 0 {
                    let t = (self.wall[i] as f32 / wall_max.max(1.0)).sqrt();
                    over(
                        &mut pm,
                        &mut a,
                        RASTER_WALL_RGBA,
                        quantize_alpha(0.34 + 0.44 * t),
                    );
                }
                if a <= 0.0 {
                    continue;
                }
                /* 未预乘的颜色 = 累积色 ÷ 累积 alpha */
                let rgb = [
                    (pm[0] / a).clamp(0.0, 255.0) as u8,
                    (pm[1] / a).clamp(0.0, 255.0) as u8,
                    (pm[2] / a).clamp(0.0, 255.0) as u8,
                ];
                /* PNG 第 0 行在顶部，位图第 0 行是机器 y_min（底部）—— 写的时候翻过来 */
                img.put_pixel(
                    x - x0,
                    height - 1 - (y - y0),
                    image::Rgba([rgb[0], rgb[1], rgb[2], (a * 255.0).round() as u8]),
                );
            }
        }
        let mut png = Vec::new();
        use base64::Engine as _;
        use image::ImageEncoder as _;
        image::codecs::png::PngEncoder::new_with_quality(
            &mut png,
            image::codecs::png::CompressionType::Best,
            image::codecs::png::FilterType::Adaptive,
        )
        .write_image(img.as_raw(), width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
        Some(ModelRaster {
            x_min: self.x_min + x0 as f64 * self.cell,
            y_min: self.y_min + y0 as f64 * self.cell,
            cell_mm: self.cell,
            width,
            height,
            png_base64: base64::engine::general_purpose::STANDARD.encode(&png),
        })
    }
}

/// 正/侧向走线投影：横轴是 X 或 Y，纵轴是 Z；与顶视 `RasterBuilder` 同色系同抽层规则。
struct ProjectionRasterBuilder {
    cell: f64,
    h_min: f64,
    z_min: f64,
    width: u32,
    height: u32,
    wall: Vec<u16>,
    fill: Vec<u16>,
    support: Vec<u16>,
    layer_index: i64,
    use_z_layers: bool,
    last_z: f64,
}

impl ProjectionRasterBuilder {
    fn new(h_min: f64, h_max: f64, z_max: f64, use_z_layers: bool) -> Self {
        let h_span = (h_max - h_min).max(1.0);
        let z_span = z_max.max(1.0);
        let cell = (h_span.max(z_span) / RASTER_MAX_PX as f64).max(RASTER_CELL_MM);
        let width = ((h_span / cell).ceil() as u32).clamp(1, RASTER_MAX_PX);
        let height = ((z_span / cell).ceil() as u32).clamp(1, RASTER_MAX_PX);
        let n = (width * height) as usize;
        Self {
            cell,
            h_min,
            z_min: 0.0,
            width,
            height,
            wall: vec![0; n],
            fill: vec![0; n],
            support: vec![0; n],
            layer_index: if use_z_layers { -1 } else { 0 },
            use_z_layers,
            last_z: f64::NAN,
        }
    }

    fn next_layer(&mut self) {
        self.layer_index += 1;
    }

    fn line(&mut self, h1: f64, h2: f64, z: f64, kind: RasterKind) {
        if self.use_z_layers
            && z.is_finite()
            && (self.last_z.is_nan() || (z - self.last_z).abs() > 0.01)
        {
            self.layer_index += 1;
            self.last_z = z;
        }
        let draw_fill = self.layer_index % RASTER_FILL_LAYER_STEP == 0;
        let ax = ((h1 - self.h_min) / self.cell).floor() as i32;
        let az = ((z - self.z_min) / self.cell).floor() as i32;
        let bx = ((h2 - self.h_min) / self.cell).floor() as i32;
        let bz = az;
        let dx = (bx - ax).abs();
        let sx = if ax < bx { 1 } else { -1 };
        let dy = -(bz - az).abs();
        let sy = if az < bz { 1 } else { -1 };
        let mut err = dx + dy;
        let (mut x, mut y) = (ax, az);
        loop {
            if x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32 {
                let i = (y as u32 * self.width + x as u32) as usize;
                match kind {
                    RasterKind::Wall => self.wall[i] = self.wall[i].saturating_add(1),
                    RasterKind::Fill => {
                        if draw_fill {
                            self.fill[i] = self.fill[i].saturating_add(1);
                        }
                    }
                    RasterKind::Support => self.support[i] = self.support[i].saturating_add(1),
                }
            }
            if x == bx && y == bz {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    fn finish(self) -> Option<ModelRaster> {
        let (mut x0, mut x1, mut y0, mut y1) = (u32::MAX, 0u32, u32::MAX, 0u32);
        for y in 0..self.height {
            for x in 0..self.width {
                let i = (y * self.width + x) as usize;
                if self.wall[i] != 0 || self.fill[i] != 0 || self.support[i] != 0 {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        if x0 > x1 || y0 > y1 {
            return None;
        }
        let width = x1 - x0 + 1;
        let height = y1 - y0 + 1;
        let wall_max = self.wall.iter().copied().max().unwrap_or(0) as f32;
        let fill_max = self.fill.iter().copied().max().unwrap_or(0) as f32;
        let sup_max = self.support.iter().copied().max().unwrap_or(0) as f32;
        let mut img = image::RgbaImage::new(width, height);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = (y * self.width + x) as usize;
                if self.wall[i] == 0 && self.fill[i] == 0 && self.support[i] == 0 {
                    continue;
                }
                let mut pm = [0.0f32; 3];
                let mut a = 0.0f32;
                if self.support[i] > 0 {
                    let t = (self.support[i] as f32 / sup_max.max(1.0)).sqrt();
                    over(
                        &mut pm,
                        &mut a,
                        RASTER_SUPPORT_RGBA,
                        quantize_alpha(0.24 + 0.30 * t),
                    );
                }
                if self.fill[i] > 0 {
                    let t = (self.fill[i] as f32 / fill_max.max(1.0)).sqrt();
                    over(
                        &mut pm,
                        &mut a,
                        RASTER_FILL_RGBA,
                        quantize_alpha(0.12 + 0.16 * t),
                    );
                }
                if self.wall[i] > 0 {
                    let t = (self.wall[i] as f32 / wall_max.max(1.0)).sqrt();
                    over(
                        &mut pm,
                        &mut a,
                        RASTER_WALL_RGBA,
                        quantize_alpha(0.34 + 0.44 * t),
                    );
                }
                if a <= 0.0 {
                    continue;
                }
                let rgb = [
                    (pm[0] / a).clamp(0.0, 255.0) as u8,
                    (pm[1] / a).clamp(0.0, 255.0) as u8,
                    (pm[2] / a).clamp(0.0, 255.0) as u8,
                ];
                img.put_pixel(
                    x - x0,
                    height - 1 - (y - y0),
                    image::Rgba([rgb[0], rgb[1], rgb[2], (a * 255.0).round() as u8]),
                );
            }
        }
        let mut png = Vec::new();
        use base64::Engine as _;
        use image::ImageEncoder as _;
        image::codecs::png::PngEncoder::new_with_quality(
            &mut png,
            image::codecs::png::CompressionType::Best,
            image::codecs::png::FilterType::Adaptive,
        )
        .write_image(img.as_raw(), width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
        Some(ModelRaster {
            x_min: self.h_min + x0 as f64 * self.cell,
            y_min: self.z_min + y0 as f64 * self.cell,
            cell_mm: self.cell,
            width,
            height,
            png_base64: base64::engine::general_purpose::STANDARD.encode(&png),
        })
    }
}

/// 8 档量化：alpha 连续变化会让 PNG 几乎压不动，分档后体积能小一半
fn quantize_alpha(a: f32) -> f32 {
    (a.clamp(0.0, 1.0) * 8.0).round() / 8.0
}

/// 把一图层叠到已累积的（预乘色, 总 alpha）上；`a` 是这一层的不透明度
fn over(pm: &mut [f32; 3], out_a: &mut f32, color: [u8; 3], a: f32) {
    if a <= 0.0 {
        return;
    }
    for c in 0..3 {
        pm[c] = color[c] as f32 * a + pm[c] * (1.0 - a);
    }
    *out_a = a + *out_a * (1.0 - a);
}

/// 切片器的层标记（Bambu / Orca：`; CHANGE_LAYER`；Prusa：`;LAYER_CHANGE`；Cura：`;LAYER:`）
fn is_layer_mark(line: &str) -> bool {
    crate::gcode::has_slicer_comment_prefix(line, "CHANGE_LAYER")
        || crate::gcode::has_slicer_comment_prefix(line, "LAYER_CHANGE")
        || crate::gcode::has_slicer_comment_prefix(line, "LAYER:")
}

/// 同 [`model_footprint`]，但床由调用方给（碰撞检测那一趟手里已经有一份可打印区，
/// 不必再解析一遍 `; printable_area`）。
fn model_footprint_in(content: &[String], bed: &Box4, projections: bool) -> ModelFootprint {
    /* 判据那一份（框 / 凸包 / 碰撞）仍吃 2mm 格、只标终点 —— 一格都没动 */
    let mut occ = Occupancy::new(bed, 2.0);
    /* 报告页轮廓那一份：0.5mm 格 + 按线段采样，出来的才是 G-code 的真实投影 */
    let mut outline_occ = Occupancy::new(bed, OUTLINE_CELL_MM);
    /* 报告页贴的那张走线图：同一遍扫描里顺手画。
    没有层标记的文件（少见）才退回按 Z 变化分层 */
    let has_layer_marks = content.iter().any(|l| is_layer_mark(l));
    let mut raster = RasterBuilder::new(bed, !has_layer_marks);
    let z_max = if projections {
        max_z_of(content).max(1.0)
    } else {
        0.0
    };
    let mut front = projections
        .then(|| ProjectionRasterBuilder::new(bed.x_min, bed.x_max, z_max, !has_layer_marks));
    let mut side = projections
        .then(|| ProjectionRasterBuilder::new(bed.y_min, bed.y_max, z_max, !has_layer_marks));
    let mut bbox: Option<GBBox> = None;
    let mut in_prime_tower = false;
    /* 上一段挤出的终点（细格按线段采样用）；被跳过的点也要更新，下一段不能从更早的位置连过来 */
    let mut prev: Option<(f64, f64)> = None;
    /* 当前 Z（模态：行里没写就沿用上一行）—— 位图按层抽样 */
    let mut cur_z = 0.0;
    /* 当前 feature（小写）：位图要分开支撑（绿）与填充（抽样） */
    let mut feature = String::new();
    for line in content {
        let trimmed = line.trim();
        if has_layer_marks && is_layer_mark(trimmed) {
            raster.next_layer();
            if let Some(f) = front.as_mut() {
                f.next_layer();
            }
            if let Some(sd) = side.as_mut() {
                sd.next_layer();
            }
            continue;
        }
        if crate::gcode::has_slicer_comment_prefix(trimmed, "FEATURE") {
            in_prime_tower =
                crate::gcode::has_slicer_comment_prefix(trimmed, "FEATURE: Prime tower");
            if let Some((_, rest)) = trimmed.split_once(':') {
                feature = rest.trim().to_ascii_lowercase();
            }
            continue;
        }
        let z = if trimmed.contains('Z') {
            motion_z(trimmed)
        } else {
            None
        };
        if let Some(z) = z {
            cur_z = z;
        }
        let Some((x, y)) = motion_xy(line) else {
            continue;
        };
        /* 空走 / 抬 Z：下一段挤出不和这一段连（连了就等于把空走也画进轮廓） */
        if is_extrusion_move(line).is_none() {
            prev = None;
            continue;
        }
        /* 虚拟挤出（E0.001）是给 BBS 撑包围盒的假移动，不是模型几何 ——
        它落在锚点 (100,100) 这类位置上，收进来会在轮廓外多一个尖 */
        if in_prime_tower || crate::gcode::virtual_extrude::is_tagged(line) {
            prev = Some((x, y));
            continue;
        }
        /* 板外的挤出不算模型 —— 与碰撞检测同一条闸（见那里的长注） */
        if x < bed.x_min || x > bed.x_max || y < bed.y_min || y > bed.y_max {
            prev = Some((x, y));
            continue;
        }
        let from = prev.unwrap_or((x, y));
        outline_occ.mark_line(from, (x, y));
        /* 支撑单独上绿；填充按层抽样（层内全画，线距才是真实打印的线距）。
        塔的走线不单列一档：塔框按塔位放宽一圈，与塔重叠的模型走线会一起落进框内
        （撞塔那一趟正是这种情况），整块模型就被染成了塔的颜色。 */
        let kind = if feature.contains("support") {
            RasterKind::Support
        } else if feature.contains("infill")
            || feature.contains("surface")
            || feature.contains("bridge")
            || feature.contains("skin")
        {
            RasterKind::Fill
        } else {
            RasterKind::Wall
        };
        raster.line(from, (x, y), cur_z, kind);
        if let Some(f) = front.as_mut() {
            f.line(from.0, x, cur_z, kind);
        }
        if let Some(sd) = side.as_mut() {
            sd.line(from.1, y, cur_z, kind);
        }
        prev = Some((x, y));
        occ.mark(x, y);
        bbox = Some(match bbox {
            Some(b) => GBBox {
                x_min: b.x_min.min(x),
                x_max: b.x_max.max(x),
                y_min: b.y_min.min(y),
                y_max: b.y_max.max(y),
            },
            None => GBBox {
                x_min: x,
                x_max: x,
                y_min: y,
                y_max: y,
            },
        });
    }
    ModelFootprint {
        bbox,
        boxes: occ.boxes(),
        polygons: occ.polygons(),
        outlines: outline_occ.outlines(),
        raster: raster.finish(),
        front_raster: front.and_then(|f| f.finish()),
        side_raster: side.and_then(|s| s.finish()),
    }
}

/// 越界那一趟的**一块模型**（2026-11-19）。
///
/// 与 [`ModelFootprint`] 的差别是"要画的就是越界那块"决定的：
/// - 点**不按板裁**（`model_footprint_in` 会把板外的挤出点丢掉，等于把要画的东西裁没了）；
/// - 每块带一个 `shift`：把这一块挪进允许范围的最小平移。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundaryPiece {
    /// 凸包（≤24 边，**喷嘴坐标**，与切片器所见同一个位置）
    pub polygon: Vec<[f64; 2]>,
    /// 这一块的框（mm，**喷嘴坐标**）
    pub bbox: Box4,
    /// 建议位移（mm，含符号）：`[0, 0]` = 模型与涂胶路径都在允许范围里
    pub shift: [f64; 2],
    /// 这一块真的有涂胶笔画吗？界面只给有涂胶的块画笔尖轮廓与红色越界区。
    pub has_glue: bool,
}

/// 把一块挪进 `limit` 的最小平移；按 0.1mm **向外**取整（与消息里那个数是同一份）。
fn shift_into(b: &Box4, limit: &Box4) -> [f64; 2] {
    let out = |v: f64| -> f64 {
        if v > 0.0 {
            crate::postproc::geom::ceil_to_01(v)
        } else if v < 0.0 {
            -crate::postproc::geom::ceil_to_01(-v)
        } else {
            0.0
        }
    };
    let dx = if b.x_min < limit.x_min {
        limit.x_min - b.x_min
    } else if b.x_max > limit.x_max {
        limit.x_max - b.x_max
    } else {
        0.0
    };
    let dy = if b.y_min < limit.y_min {
        limit.y_min - b.y_min
    } else if b.y_max > limit.y_max {
        limit.y_max - b.y_max
    } else {
        0.0
    };
    [out(dx), out(dy)]
}

/// **越界那一趟每块模型的俯视几何**（2026-11-19）。
///
/// 与 [`model_map_facts`] 的分工：那个按板裁点、画"模型在板上占哪块"；这里**不裁**，
/// 板外那截正是报告页要标红的东西。同一批样本、同一套连通块/凸包（[`Occupancy`]），
/// 只换格网范围：**实测范围 ∪ 允许范围**（`mark` 会丢格网外的点，格网小了越界点就没了）。
///
/// 轮廓点是 G-code 原坐标（喷嘴坐标）。`pen` 有值代表判据在涂胶路径上（笔尖坐标）。
///
/// `offender` 是内核真正判超界的那一点（判据坐标系）：只有它所在的那一块给位移与箭头，
/// 位移量按这一点算，不按整块包围盒推。早检没有单点时退回按模型包围盒算。
pub fn model_pieces_beyond(
    content: &[String],
    ir: &Ir,
    limit: &Box4,
    pen: Option<(f64, f64)>,
    offender: Option<(f64, f64)>,
) -> Vec<BoundaryPiece> {
    /* 一、收点：与碰撞检测同一批样本（带 E 的模型移动；切片器自己的擦料塔不算） */
    let mut points: Vec<[f64; 2]> = Vec::new();
    /* 真正会生成涂胶笔画的 FEATURE（支撑面 / 熨烫）—— 不是所有模型都有涂胶 */
    let mut glue_points: Vec<[f64; 2]> = Vec::new();
    let mut in_prime_tower = false;
    let mut in_glue_feature = false;
    for line in content {
        let trimmed = line.trim();
        if crate::gcode::has_slicer_comment_prefix(trimmed, "FEATURE") {
            in_prime_tower =
                crate::gcode::has_slicer_comment_prefix(trimmed, "FEATURE: Prime tower");
            in_glue_feature = crate::gcode::markers::GLUE_CONTINUOUS_FEATURES
                .iter()
                .any(|name| trimmed.contains(&format!("FEATURE: {name}")));
            continue;
        }
        let Some((x, y)) = is_extrusion_move(line) else {
            continue;
        };
        if in_prime_tower {
            continue;
        }
        points.push([x, y]);
        if in_glue_feature {
            glue_points.push([x, y]);
        }
    }
    if points.is_empty() {
        return Vec::new();
    }

    /* 二、格网：实测范围 ∪ 允许范围 ∪ 机型范围，四周各留一格（越界点必须进得来） */
    const CELL: f64 = 2.0;
    let (mut x0, mut x1) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY);
    for [x, y] in &points {
        x0 = x0.min(*x);
        x1 = x1.max(*x);
        y0 = y0.min(*y);
        y1 = y1.max(*y);
    }
    let grid = Box4 {
        x_min: x0.min(limit.x_min).min(ir.machine.min_x) - CELL,
        x_max: x1.max(limit.x_max).max(ir.machine.max_x) + CELL,
        y_min: y0.min(limit.y_min).min(ir.machine.min_y) - CELL,
        y_max: y1.max(limit.y_max).max(ir.machine.max_y) + CELL,
    };
    let mut occ = Occupancy::new(&grid, CELL);
    for [x, y] in &points {
        occ.mark(*x, *y);
    }

    /* 三、逐块搬出来（boxes 与 polygons 都由同一批连通块生成，顺序一一对应）。
     *
     * ★ 几何是**喷嘴坐标**：切片器里看到的是什么位置，图上就是什么位置。
     * ★ 位移按这一块里**真正出界的涂胶点**算：同一块多个点取各轴需要更大的那一份；
     *   别的块只要没有涂胶点出界就不给箭头，不拿整块包围盒 + 笔偏移去推。
     * ★ 早检没有 pen / 涂胶点，才退回按整块模型包围盒算。 */
    let offender_nozzle = offender.map(|(x, y)| match pen {
        Some((dx, dy)) => (x - dx, y - dy),
        None => (x, y),
    });
    let shift_of_point = |x: f64, y: f64| {
        let (px, py) = match pen {
            Some((dx, dy)) => (x + dx, y + dy),
            None => (x, y),
        };
        shift_into(
            &Box4 {
                x_min: px,
                x_max: px,
                y_min: py,
                y_max: py,
            },
            limit,
        )
    };
    occ.boxes()
        .iter()
        .zip(occ.polygons())
        .map(|(b, poly)| {
            let bbox = Box4 {
                x_min: b.x_min,
                x_max: b.x_max,
                y_min: b.y_min,
                y_max: b.y_max,
            };
            let mut out_shifts: Vec<[f64; 2]> = Vec::new();
            for [x, y] in &glue_points {
                if bbox.contains(*x, *y, 0.5) {
                    let s = shift_of_point(*x, *y);
                    if s != [0.0, 0.0] {
                        out_shifts.push(s);
                    }
                }
            }
            if let Some((nx, ny)) = offender_nozzle
                && bbox.contains(nx, ny, 0.5)
            {
                let s = shift_of_point(nx, ny);
                if s != [0.0, 0.0] && !out_shifts.contains(&s) {
                    out_shifts.push(s);
                }
            }
            let further = |a: f64, b: f64| if a.abs() >= b.abs() { a } else { b };
            let shift = if !out_shifts.is_empty() {
                out_shifts.iter().fold([0.0, 0.0], |acc, s| {
                    [further(acc[0], s[0]), further(acc[1], s[1])]
                })
            } else if pen.is_none() {
                shift_into(&bbox, limit)
            } else {
                [0.0, 0.0]
            };
            let has_glue = glue_points.iter().any(|[x, y]| bbox.contains(*x, *y, 0.5))
                || offender_nozzle.is_some_and(|(x, y)| bbox.contains(x, y, 0.5));
            BoundaryPiece {
                polygon: poly.clone(),
                shift,
                bbox,
                has_glue,
            }
        })
        .collect()
}

/// `DetectTowerCollision`：检测擦料塔包围盒与模型/原塔挤出点的冲突。
/// `UseTowers=false` 时直接返回空结果（无 MKP 擦料塔，跳过检测）。
pub fn detect_tower_collision(content: &[String], ir_data: &Ir) -> CollisionResult {
    let mut result = CollisionResult::default();

    if !ir_data.tower.use_towers {
        return result;
    }

    /* 热床按 gcode 判（见 [`printable_area_of`]）—— 放在所有早退之前，
    禁区那一档的事实同样要带得出门 */
    result.printable = printable_area_of(content);

    /*
     * ★★ **塔高 = 这份 gcode 最高的 Z**（2026-10-18）。斜肋外墙的底座随高度变大
     * （`MIN_DEPTH_PER_HEIGHT` 那张表），少了这个数，碰撞框会按"最矮的塔"算 ——
     * 于是自动摆出来的位置看着不撞、真印起来底座压模型。作者真机踩到过。
     */
    result.tower_height = max_z_of(content);
    /*
     * 避让用的占用格：**与"撞没撞"同一批挤出点**（板内），见 [`Occupancy`]。
     * 单独扫一遍（几十毫秒）—— 比把它塞进下面那条多层循环清楚得多。
     */
    let bed = bed_of(ir_data, result.printable);
    result.occupancy = occupancy_of(content, &bed);
    let tower_bbox = calculate_tower_collision_bbox(ir_data, result.tower_height);

    result.tower_bbox = Some(tower_bbox);
    let tower_poly: Polygon = vec![
        vec![tower_bbox.x_min, tower_bbox.y_min],
        vec![tower_bbox.x_max, tower_bbox.y_min],
        vec![tower_bbox.x_max, tower_bbox.y_max],
        vec![tower_bbox.x_min, tower_bbox.y_max],
    ];

    for zone in &ir_data.machine.forbidden_zones {
        if geom::polygons_intersect(&tower_poly, zone) {
            result.has_collision = true;
            result.collision_type = CollisionType::Forbidden;
            result.conflict_count = 1;
            result.direction_cn = "擦料塔位置落在机型额外禁区内".to_string();
            let (dx, dy) = geom::min_translation_vector(&tower_poly, zone);
            result.required_move_x = dx;
            result.required_move_y = dy;
            return result;
        }
    }

    /*
     * **塔框整块落在打印范围内**：与 [`auto_tower_position`] 共用 [`placement_bed`]，
     * 判的和摆的是同一条边。边缘带（`edgeZone`）不再收 —— 塔可以贴到热床边上，
     * 与参数页 X/Y 允许范围 `[0, 床 - 塔]` 一致；塔框超出打印范围仍归 `Forbidden`，
     * 建议句与自动挪塔都走现成那条路。
     */
    let place = placement_bed(ir_data, &bed);
    let push = |min: f64, max: f64, lo: f64, hi: f64| -> f64 {
        if min < lo {
            lo - min
        } else if max > hi {
            hi - max
        } else {
            0.0
        }
    };
    let push_x = push(tower_bbox.x_min, tower_bbox.x_max, place.x_min, place.x_max);
    let push_y = push(tower_bbox.y_min, tower_bbox.y_max, place.y_min, place.y_max);
    if push_x != 0.0 || push_y != 0.0 {
        result.has_collision = true;
        result.collision_type = CollisionType::Forbidden;
        result.conflict_count = 1;
        result.direction_cn = "擦料塔压在板子边缘带上".to_string();
        result.required_move_x = push_x;
        result.required_move_y = push_y;
        return result;
    }

    detect_tower_collision_all_layers(
        content,
        &tower_bbox,
        ir_data,
        result.printable,
        result.tower_height,
        &result.occupancy,
    )
}

impl CollisionResult {
    /// **把检测结论变成"能带出门"的一份事实**（2026-10-18）。
    ///
    /// 建议那句按 `collision_type` / `adjustment_target` 挑码，正文由 `messages.toml`
    /// 渲染 —— 这里只给参数（方向 / X / Y），一个字都不拼。
    pub fn facts(&self, ir: &Ir) -> CollisionFacts {
        let kind = match self.collision_type {
            CollisionType::None => "none",
            CollisionType::Model => "model",
            CollisionType::PrimeTower => "prime-tower",
            CollisionType::Both => "both",
            CollisionType::Forbidden => "forbidden",
            CollisionType::WipeTowerNeeded => "wipe-tower-needed",
        };
        let target = match self.adjustment_target {
            AdjustmentTarget::Model => "model",
            AdjustmentTarget::WipeTower => "wipe-tower",
        };
        let (advice_code, advice_text) = self.advice();
        /*
         * **箭头**（2026-10-18 作者：「图片能不能做上引导移动的箭头呢」）：
         * 起点画在"挪谁"的中心 —— 挪模型 = 模型框中心，挪塔（禁区 / 挪不开）= 塔框中心；
         * 位移沿 `MoveDirection::delta()` 的单位分量 × 距离（禁区档的 MTV 本来就带符号）。
         * 位移为零 = 没有方向（挪不开那一档），前端就不画。
         */
        let center_of = |b: Option<GBBox>| match b {
            Some(b) => [(b.x_min + b.x_max) / 2.0, (b.y_min + b.y_max) / 2.0],
            None => [0.0, 0.0],
        };
        /*
         * 起点：**撞上的那个模型**（冲突点落在哪个连通块就取哪个的中心），
         * 没有就退回整体框中心。终点一直是"整体框中心 + 位移"的语义 ——
         * 建议句里说的"往右上挪多少"是按它算的，箭头只是起步点更贴近现场。
         */
        let model_center = self
            .arrow_origin
            .unwrap_or_else(|| center_of(self.model_bbox));
        let (arrow_from, arrow_vec) = match self.collision_type {
            CollisionType::Forbidden => (
                center_of(self.tower_bbox),
                [self.required_move_x, self.required_move_y],
            ),
            CollisionType::None | CollisionType::WipeTowerNeeded => (model_center, [0.0, 0.0]),
            _ => {
                let (dx, dy) = self.direction.delta();
                (
                    model_center,
                    [dx * self.required_move_x, dy * self.required_move_y],
                )
            }
        };
        CollisionFacts {
            kind: kind.to_owned(),
            target: target.to_owned(),
            direction: self.direction_cn.clone(),
            required_move_x: self.required_move_x,
            required_move_y: self.required_move_y,
            conflict_count: self.conflict_count,
            conflict_points: self
                .conflict_points
                .iter()
                .take(CONFLICT_POINT_CAP)
                .copied()
                .collect(),
            tower_bbox: self.tower_bbox.map(|b| Box4::of(&b)).unwrap_or_default(),
            model_bbox: self.model_bbox.map(|b| Box4::of(&b)).unwrap_or_default(),
            model_boxes: self.model_boxes.iter().map(Box4::of).collect(),
            model_polygons: self.model_polygons.clone(),
            model_outlines: self.model_outlines.clone(),
            model_raster: self.model_raster.clone(),
            printable: self.printable.unwrap_or(Box4 {
                x_min: ir.machine.min_x,
                x_max: ir.machine.max_x,
                y_min: ir.machine.min_y,
                y_max: ir.machine.max_y,
            }),
            tower: Some(TowerShape {
                outer_structure: ir.wiping.outer_structure.clone(),
                body_mm: TOWER_OUTER_BOUND - TOWER_INNER_BOUND,
                rib_width: ir.rib.width,
                rib_extra_length: ir.rib.extra_length,
                rib_fillet_wall: ir.rib.fillet_wall,
                sheath_base_expand: ir.sheath.base_expand,
            }),
            forbidden_zones: ir
                .machine
                .forbidden_zones
                .iter()
                .map(|zone| zone.iter().map(|p| [p[0], p[1]]).collect())
                .collect(),
            advice_code,
            advice_text,
            arrow_from,
            arrow_vec,
        }
    }

    /// 建议那句：码 + 正文（正文由 `messages.toml` 渲染）。
    ///
    /// 三条，按 `collision_type` 分：禁区 ⇒ 挪塔（_004）；算得出方向 ⇒ 挪模型（_002）；
    /// 三个候选方向都挪不开 ⇒ 改塔位置（_003）。
    fn advice(&self) -> (String, String) {
        /* 数字进模板要字符串（表里 `params` 那一档），一位小数够用 ——
        建议里的"至少几毫米"本来就是取整过的 `ceil_to_01`。 */
        let one_dp = |v: f64| format!("{:.1}", v.abs());
        /* 只列**真的要动**的那个轴（2026-10-18）：单轴方向下另一个轴是 0，
        旧模板固定写 `X 至少 …，Y 至少 …`，屏幕上就是 "Y 至少 0.0mm" 的噪音。
        分量表放 `amounts` 一个参数里，句子仍只在 `messages.toml` 有一份。 */
        let amounts = |x: f64, y: f64| -> String {
            let xs = if x.abs() > 0.0 {
                Some(format!("X 至少 {}mm", one_dp(x)))
            } else {
                None
            };
            let ys = if y.abs() > 0.0 {
                Some(format!("Y 至少 {}mm", one_dp(y)))
            } else {
                None
            };
            match (xs, ys) {
                (Some(x), Some(y)) => format!("{x}，{y}"),
                (Some(x), None) => x,
                (None, Some(y)) => y,
                (None, None) => "0mm".to_string(),
            }
        };
        let (code, params): (&str, Vec<(&str, String)>) = match self.collision_type {
            CollisionType::Forbidden => (
                "E_GCODE_COLLISION_004",
                vec![(
                    "amounts",
                    amounts(self.required_move_x, self.required_move_y),
                )],
            ),
            CollisionType::WipeTowerNeeded => ("E_GCODE_COLLISION_003", Vec::new()),
            _ => {
                if self.adjustment_target == AdjustmentTarget::Model
                    && !self.direction_cn.is_empty()
                {
                    (
                        "E_GCODE_COLLISION_002",
                        vec![
                            ("direction", self.direction_cn.clone()),
                            (
                                "amounts",
                                amounts(self.required_move_x, self.required_move_y),
                            ),
                        ],
                    )
                } else {
                    ("E_GCODE_COLLISION_003", Vec::new())
                }
            }
        };
        let refs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();
        (code.to_string(), crate::diag::messages::text(code, &refs))
    }
}

/// 打印范围（板子）：gcode 的 `; printable_area` 优先，没写退回机型维度。
/// （`detect` 与自动摆塔必须用同一份 —— 两处各算一次就是"两套床"。）
fn bed_of(ir_data: &Ir, printable: Option<Box4>) -> Box4 {
    printable.unwrap_or(Box4 {
        x_min: ir_data.machine.min_x,
        x_max: ir_data.machine.max_x,
        y_min: ir_data.machine.min_y,
        y_max: ir_data.machine.max_y,
    })
}

/// 把所有**板内挤出点**打进占用格（[`Occupancy`]）。
/// 与 `detect_tower_collision_all_layers` 里"算不算一个点"同一套判据：
/// G0/G1 + 带 `E` + 有 X/Y。
pub fn occupancy_of(content: &[String], bed: &Box4) -> Occupancy {
    let mut occ = Occupancy::new(bed, 2.0);
    for line in content {
        let mut it = line.split_whitespace();
        let Some(cmd) = it.next() else { continue };
        if cmd != "G0" && cmd != "G1" {
            continue;
        }
        let (mut x, mut y, mut has_e, mut has_x, mut has_y) = (0.0f64, 0.0f64, false, false, false);
        for tok in it {
            if tok == ";" {
                break;
            }
            let mut chars = tok.chars();
            let Some(axis) = chars.next() else { continue };
            let rest = chars.as_str();
            match axis {
                'X' => {
                    if let Ok(v) = rest.parse::<f64>() {
                        x = v;
                        has_x = true;
                    }
                }
                'Y' => {
                    if let Ok(v) = rest.parse::<f64>() {
                        y = v;
                        has_y = true;
                    }
                }
                'E' => has_e = true,
                _ => {}
            }
        }
        if !(has_e && has_x && has_y) {
            continue;
        }
        if x < bed.x_min || x > bed.x_max || y < bed.y_min || y > bed.y_max {
            continue;
        }
        occ.mark(x, y);
    }
    occ
}

/// 这份 gcode 里**最高的 Z**（mm）= 这一趟的塔高（塔跟模型一样高）。
/// 只认 G0/G1 行里以 `Z` 开头的那个数；读不到 ⇒ 0（退回"最矮的塔"，与旧行为一致）。
pub fn max_z_of(content: &[String]) -> f64 {
    /*
     * ★ 先认切片器自报的那一行（`; max_z_height: 245.60`）—— 它是**模型的真实最高层**，
     * 比扫 G0/G1 稳：弧线（G2/G3）抬 Z、只写 `G1 F…` 换层的写法都会漏。
     * 读不到才退回逐行扫。
     */
    for line in content {
        let Some(rest) = line.trim().strip_prefix("; max_z_height:") else {
            continue;
        };
        if let Ok(z) = rest.trim().parse::<f64>() {
            return z;
        }
    }
    let mut top = 0.0f64;
    for line in content {
        let mut it = line.split_whitespace();
        let Some(cmd) = it.next() else { continue };
        if cmd != "G0" && cmd != "G1" {
            continue;
        }
        for tok in it {
            if tok == ";" {
                break;
            }
            /* MSRV 1.77 没有 let-chains ⇒ 拆成 `let … else` + `max`（也别招 clippy） */
            let Some(rest) = tok.strip_prefix('Z') else {
                continue;
            };
            if let Ok(z) = rest.parse::<f64>() {
                top = top.max(z);
            }
        }
    }
    top
}

/// **热床（可打印区）按 gcode 判**（2026-10-18 作者定的口径）。
///
/// 切片器在 CONFIG_BLOCK 里亲手写下了热床多边形（A1 mini：
/// `; printable_area = 0x0,180x0,180x180,0x180`）。它是"这一趟 gcode 到底认为床多大"
/// 的**当事人**，比机型 toml 更贴这一份文件 —— 取它的外接框。gcode 没写才退回 toml。
///
/// ★ 只读声明、不改判据：检测里"挪塔出界"的床框仍取 `ir.machine`（两者都来自同一个
/// 机型定义，通常恒等；改判据是另一件事，不趁这一刀）。
pub fn printable_area_of(content: &[String]) -> Option<Box4> {
    for line in content {
        let Some(rest) = line.trim().strip_prefix("; printable_area") else {
            continue;
        };
        let Some(value) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        let mut bbox: Option<Box4> = None;
        for pt in value.trim().split(',') {
            let (x, y) = pt.trim().split_once('x')?;
            let x: f64 = x.trim().parse().ok()?;
            let y: f64 = y.trim().parse().ok()?;
            bbox = Some(match bbox {
                Some(mut b) => {
                    b.x_min = b.x_min.min(x);
                    b.x_max = b.x_max.max(x);
                    b.y_min = b.y_min.min(y);
                    b.y_max = b.y_max.max(y);
                    b
                }
                None => Box4 {
                    x_min: x,
                    x_max: x,
                    y_min: y,
                    y_max: y,
                },
            });
        }
        /* 只有一个 CONFIG_BLOCK：读到（无论解析成没成）就收手 */
        return bbox;
    }
    None
}

/// 一行里的 Z（模态值由调用方维护）；`;` 之后不看。
fn motion_z(line: &str) -> Option<f64> {
    let code = line.split(';').next().unwrap_or(line);
    let bytes = code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'Z' {
            let start = i + 1;
            let mut end = start;
            if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
                end += 1;
            }
            let mut dot = false;
            while end < bytes.len() {
                match bytes[end] {
                    b'0'..=b'9' => end += 1,
                    b'.' if !dot => {
                        dot = true;
                        end += 1;
                    }
                    _ => break,
                }
            }
            if end > start {
                return code[start..end].parse().ok();
            }
        }
        i += 1;
    }
    None
}

/// 一条运动行的终点（G0/G1/G2/G3 且带 X/Y；有没有 E 不管）。NumStrip 取 [1]/[2]。
fn motion_xy(line: &str) -> Option<(f64, f64)> {
    let trimmed = line.trim();
    let is_motion = [("G0", 3), ("G1", 3), ("G2", 3), ("G3", 3)]
        .iter()
        .any(|(pfx, _)| {
            // 零分配等价形态（Task 18.2）：原 starts_with(&format!("{pfx} "))×2
            // 是每行两次堆分配；语义 = pfx 后紧跟空格或制表符
            trimmed
                .strip_prefix(pfx)
                .is_some_and(|r| r.starts_with(' ') || r.starts_with('\t'))
        });
    if !is_motion {
        return None;
    }
    let code_end = 2;
    let rest = &trimmed[code_end..];
    if !rest.contains('X') || !rest.contains('Y') {
        return None;
    }
    let nums = num_strip(trimmed);
    if nums.len() >= 3 {
        Some((nums[1], nums[2]))
    } else {
        None
    }
}

/// `isExtrusionMove`：运动行且含 " E"。
fn is_extrusion_move(line: &str) -> Option<(f64, f64)> {
    if !line.trim().contains(" E") {
        return None;
    }
    motion_xy(line)
}

/// ir.NumStrip 的本模块内联（独立副本避免跨层引用）。
///
/// 与 ir::defaults::num_strip 的唯一差别：这里要解析运动坐标，**前导小数点必须
/// 当小数**（圆弧/短移常写 `Y.534`、`X-.5`）。旧写法把 `.` 当分隔符丢掉，
/// `.534` 会读成 `534`，坐标被抛出热床后下一段轮廓就会跨床拉出长白线。
fn num_strip(line: &str) -> Vec<f64> {
    let mut result = Vec::with_capacity(8);
    let mut buf = String::with_capacity(64);
    let mut has_dot = false;
    let mut leading_dot = false;
    fn flush(
        buf: &mut String,
        has_dot: &mut bool,
        leading_dot: &mut bool,
        out: &mut Vec<f64>,
    ) {
        if !buf.is_empty()
            && buf.as_str() != "-"
            && buf.as_str() != "."
            && let Ok(v) = buf.parse::<f64>()
        {
            out.push(v);
        }
        buf.clear();
        *has_dot = false;
        *leading_dot = false;
    }
    for c in line.bytes() {
        if c == b'-' && buf.is_empty() {
            buf.push('-');
        } else if c.is_ascii_digit() {
            if leading_dot {
                if buf.is_empty() {
                    buf.push('0');
                } else if buf.as_str() == "-" {
                    buf.push('0');
                }
                buf.push('.');
                leading_dot = false;
            }
            buf.push(c as char);
        } else if c == b'.' && !has_dot {
            if buf.is_empty() || buf.as_str() == "-" {
                leading_dot = true;
            } else {
                buf.push('.');
            }
            has_dot = true;
        } else {
            flush(&mut buf, &mut has_dot, &mut leading_dot, &mut result);
        }
    }
    flush(&mut buf, &mut has_dot, &mut leading_dot, &mut result);
    result
}

/* ---------- 自动摆塔（2026-10-18 作者定的口径） ---------- */

/// `wiper_x` / `wiper_y` 的**内核量程**（照 `preset/validate.rs` 那一栏：WiperX
/// `-40..260`、WiperY `0..265`）。按机型的注册表更严，但自动摆放那一步还要与
/// **打印范围**（板子）取交集，交集通常比注册表还紧 ⇒ 用这一档就够，也不必在
/// 内核这一层回头去读注册表。
const WIPER_X_MIN: f64 = -40.0;
const WIPER_X_MAX: f64 = 260.0;
const WIPER_Y_MIN: f64 = 0.0;
const WIPER_Y_MAX: f64 = 265.0;

/// **可摆放区** = 打印范围本身；塔可以贴到热床边上，不再往里收 `edgeZone`。
///
/// 这是"塔能放哪"的**唯一**出口：自动摆塔（挑位置）与碰撞检测（判要不要挪）
/// 都走它，两个入口共用一条边，才不会出现"判的是一套、摆的是另一套"。
fn placement_bed(_ir_data: &Ir, bed: &Box4) -> Box4 {
    *bed
}

/// **自动摆塔**（2026-10-18 作者定的口径：模型与塔相撞时，自动挑一个不撞的塔位置，
/// 画出来给用户确认；**只改这一趟的 `wiper_x` / `wiper_y`，不落盘**）。
///
/// 算法（作者选的"区间内网格搜索"）：在允许的 `wiper_x` / `wiper_y` 区间里按网格扫，
/// 挑**离原位最近**、且 ① 塔框整个落在**可摆放区**（打印范围）内
/// ② 不与占用格（模型 / 支撑 / 原塔的挤出点）相交 ③ 不与机型禁区相交 的那一个。
/// `None` = 整块板都摆不下 —— 那就只剩"自己挪模型 / 改工艺"两条路，由上层说。
pub fn auto_tower_position(
    ir_data: &Ir,
    bed: &Box4,
    occupancy: &Occupancy,
    forbidden: &[Vec<Vec<f64>>],
    tower_height: f64,
) -> Option<[f64; 2]> {
    /* 塔框按**这一趟的塔高**算（斜肋底座会随高度变大，见 `tower_height` 的注释） */
    let cur = calculate_tower_collision_bbox(ir_data, tower_height);
    let w = cur.x_max - cur.x_min;
    let h = cur.y_max - cur.y_min;
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    /* 检测那边用的是同一个函数 —— 摆出来的位置必然过得了复检 */
    let bed = &placement_bed(ir_data, bed);
    let lo_x = bed.x_min.max(WIPER_X_MIN);
    let hi_x = bed.x_max.min(WIPER_X_MAX) - w;
    let lo_y = bed.y_min.max(WIPER_Y_MIN);
    let hi_y = bed.y_max.min(WIPER_Y_MAX) - h;
    if hi_x < lo_x || hi_y < lo_y {
        return None;
    }
    /* 步长取塔短边的四分之一：细到不会漏掉一条缝，粗到不至于把整块板扫成几万次 */
    let step = (w.min(h) / 4.0).max(0.5);
    let orig = [ir_data.wiping.wiper_x, ir_data.wiping.wiper_y];
    let mut best: Option<(f64, [f64; 2])> = None;
    let mut x = lo_x;
    while x <= hi_x + 1e-9 {
        let mut y = lo_y;
        while y <= hi_y + 1e-9 {
            if tower_fits(x, y, w, h, bed, occupancy, forbidden) {
                let d = (x - orig[0]).powi(2) + (y - orig[1]).powi(2);
                /* 显式 match：MSRV 1.77 没有 `Option::is_none_or`，
                `map_or(true, …)` 又要挨 clippy 那一刀 */
                let nearer = match best {
                    Some((bd, _)) => d < bd - 1e-9,
                    None => true,
                };
                if nearer {
                    best = Some((d, [x, y]))
                }
            }
            y += step;
        }
        x += step;
    }
    best.map(|(_, p)| p)
}

/// [`auto_tower_position`] 的"照事实那一档"（钩子那一侧用这个）：床取 `facts.printable`
/// （就是俯视图画的那块板 —— 与图上看到的是同一件事实），禁区取 IR 上那份，
/// 模型框取 `model`（`None` = 这一趟没有模型包围盒，比如禁区那一档 ⇒ 只避禁区）。
pub fn auto_tower_position_for_facts(
    ir_data: &Ir,
    facts: &CollisionFacts,
    occupancy: &Occupancy,
    tower_height: f64,
) -> Option<[f64; 2]> {
    auto_tower_position(
        ir_data,
        &facts.printable,
        occupancy,
        &ir_data.machine.forbidden_zones,
        tower_height,
    )
}

/// 塔摆在 `(x, y)`（**左下角**）行不行：整个在打印范围内、不碰模型、不在禁区。
fn tower_fits(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    bed: &Box4,
    occupancy: &Occupancy,
    forbidden: &[Vec<Vec<f64>>],
) -> bool {
    let b = GBBox {
        x_min: x,
        x_max: x + w,
        y_min: y,
        y_max: y + h,
    };
    if b.x_min < bed.x_min || b.x_max > bed.x_max || b.y_min < bed.y_min || b.y_max > bed.y_max {
        return false;
    }
    /*
     * 与 detect **同一批点**：占一格就算撞 —— 不再拿"板内点的 AABB"当替身
     * （包围盒看不见模型轮廓、原擦料塔、支撑；挪完照撞就是这么来的）。
     */
    if occupancy.overlaps(&b) {
        return false;
    }
    let poly = vec![
        vec![b.x_min, b.y_min],
        vec![b.x_max, b.y_min],
        vec![b.x_max, b.y_max],
        vec![b.x_min, b.y_max],
    ];
    !forbidden
        .iter()
        .any(|zone| geom::polygons_intersect(&poly, zone))
}

fn detect_tower_collision_all_layers(
    content: &[String],
    tower_bbox: &GBBox,
    ir_data: &Ir,
    printable: Option<Box4>,
    tower_height: f64,
    occupancy: &Occupancy,
) -> CollisionResult {
    /* 判据用的塔框跟着结论一起出门（报告页画俯视图要它）；热床框同样带上
    （gcode 里写了 `; printable_area` 就听 gcode 的，见 [`printable_area_of`]） */
    let mut result = CollisionResult {
        tower_bbox: Some(*tower_bbox),
        printable,
        tower_height,
        occupancy: occupancy.clone(),
        ..CollisionResult::default()
    };

    let mut processed_count: i64 = 0;
    let mut model_conflict_count: i64 = 0;
    let mut prime_tower_conflict_count: i64 = 0;
    let mut in_prime_tower = false;
    let mut conflict_points: Vec<[f64; 2]> = Vec::new();

    let mut model_bbox_tracking = false;
    let (mut model_min_x, mut model_max_x, mut model_min_y, mut model_max_y) = (0.0, 0.0, 0.0, 0.0);
    let mut prime_tower_bbox_tracking = false;
    let (mut pt_min_x, mut pt_max_x, mut pt_min_y, mut pt_max_y) = (0.0, 0.0, 0.0, 0.0);

    /*
     * ★★★ **"床"有两个，别混**（2026-10-18 作者定的口径）：
     * **运动范围** = 机型 toml 的维度（A1 是 300×255）—— 那是喷头能到哪；
     * **打印范围** = 板子（gcode 的 `; printable_area`，见 [`printable_area_of`]，
     * 没写才退回机型维度）—— 那是模型能待哪。
     * ★ 模型包围盒的统计闸和"挪出去出界"的判据**都按打印范围**：喷头能跑到板外
     * 不代表模型可以摆到板外（作者：「再往左上岂不是都到板子外面了吗？你要判断
     * 移动后的模型，会不会超过板子的范围」）。
     */
    let bed = printable.unwrap_or(Box4 {
        x_min: ir_data.machine.min_x,
        x_max: ir_data.machine.max_x,
        y_min: ir_data.machine.min_y,
        y_max: ir_data.machine.max_y,
    });

    /* 只装**模型**的占用格（不含切片器的 prime tower）—— 扫完按连通块切成一个个框 */
    let mut model_occ = Occupancy::new(&bed, 2.0);

    let total_lines = content.len();
    let (sample_interval, max_conflict_points) = if total_lines > 10000 {
        (500i64, 500usize)
    } else if total_lines > 5000 {
        (150i64, 200usize)
    } else {
        (50i64, 200usize)
    };
    let max_cal_points = if total_lines > 10000 {
        500usize
    } else if total_lines > 5000 {
        150usize
    } else {
        100usize
    };
    let mut cal_points: Vec<[f64; 2]> = Vec::new();
    let _ = &mut cal_points;
    cal_points.reserve(max_cal_points);

    for line in content {
        let trimmed = line.trim();

        if crate::gcode::has_slicer_comment_prefix(trimmed, "FEATURE") {
            in_prime_tower =
                crate::gcode::has_slicer_comment_prefix(trimmed, "FEATURE: Prime tower");
            continue;
        }

        let Some((x_coord, y_coord)) = is_extrusion_move(line) else {
            continue;
        };

        processed_count += 1;

        if processed_count % sample_interval == 0 && cal_points.len() < max_cal_points {
            cal_points.push([x_coord, y_coord]);
        }

        let in_collision = x_coord >= tower_bbox.x_min
            && x_coord <= tower_bbox.x_max
            && y_coord >= tower_bbox.y_min
            && y_coord <= tower_bbox.y_max;

        if in_collision && conflict_points.len() < max_conflict_points {
            conflict_points.push([x_coord, y_coord]);
        }

        /*
         * ★ **板外的挤出不算"模型"**（2026-10-18 真机：A1 的清料 / 擦拭在 X<0 那段
         * 也带挤出 ⇒ 包围盒被拽出板外，俯视图上模型框伸到板子外面，用户看不懂）。
         * 包围盒只统计**打印范围之内**的挤出点（板子，见上面的 `bed` —— 不是运动
         * 范围）；冲突判定（上面那段）不动 —— 塔在板内，板外的点本来也进不了塔框。
         */
        let in_bed = x_coord >= bed.x_min
            && x_coord <= bed.x_max
            && y_coord >= bed.y_min
            && y_coord <= bed.y_max;
        if !in_bed {
            continue;
        }

        if in_prime_tower {
            if !prime_tower_bbox_tracking {
                prime_tower_bbox_tracking = true;
                pt_min_x = x_coord;
                pt_max_x = x_coord;
                pt_min_y = y_coord;
                pt_max_y = y_coord;
            } else {
                pt_min_x = pt_min_x.min(x_coord);
                pt_max_x = pt_max_x.max(x_coord);
                pt_min_y = pt_min_y.min(y_coord);
                pt_max_y = pt_max_y.max(y_coord);
            }
            if in_collision {
                prime_tower_conflict_count += 1;
            }
        } else {
            /* 一个个模型的框靠这片点云切（见 `Occupancy::boxes`） */
            model_occ.mark(x_coord, y_coord);
            if !model_bbox_tracking {
                model_bbox_tracking = true;
                model_min_x = x_coord;
                model_max_x = x_coord;
                model_min_y = y_coord;
                model_max_y = y_coord;
            } else {
                model_min_x = model_min_x.min(x_coord);
                model_max_x = model_max_x.max(x_coord);
                model_min_y = model_min_y.min(y_coord);
                model_max_y = model_max_y.max(y_coord);
            }
            if in_collision {
                model_conflict_count += 1;
            }
        }
    }

    result.conflict_count = model_conflict_count + prime_tower_conflict_count;

    let has_model_collision = model_conflict_count > 0 && model_bbox_tracking;
    let has_prime_tower_collision = prime_tower_conflict_count > 0 && prime_tower_bbox_tracking;

    if has_model_collision || has_prime_tower_collision {
        result.has_collision = true;
        if model_bbox_tracking {
            result.model_bbox = Some(GBBox {
                x_min: model_min_x,
                x_max: model_max_x,
                y_min: model_min_y,
                y_max: model_max_y,
            });
        }

        let mut ref_bbox = GBBox::default();
        if has_model_collision {
            ref_bbox = GBBox {
                x_min: model_min_x,
                x_max: model_max_x,
                y_min: model_min_y,
                y_max: model_max_y,
            };
            result.collision_type = CollisionType::Model;
        }
        if has_prime_tower_collision {
            let pt_bbox = GBBox {
                x_min: pt_min_x,
                x_max: pt_max_x,
                y_min: pt_min_y,
                y_max: pt_max_y,
            };
            if has_model_collision {
                ref_bbox.x_min = ref_bbox.x_min.min(pt_bbox.x_min);
                ref_bbox.x_max = ref_bbox.x_max.max(pt_bbox.x_max);
                ref_bbox.y_min = ref_bbox.y_min.min(pt_bbox.y_min);
                ref_bbox.y_max = ref_bbox.y_max.max(pt_bbox.y_max);
                result.collision_type = CollisionType::Both;
            } else {
                ref_bbox = pt_bbox;
                result.collision_type = CollisionType::PrimeTower;
            }
        }

        /* ★ 出界判据按**打印范围**（板子）判，不是运动范围 —— 见上面的 `bed` */
        let bed_bbox = GBBox {
            x_min: bed.x_min,
            x_max: bed.x_max,
            y_min: bed.y_min,
            y_max: bed.y_max,
        };
        result.conflict_points = conflict_points.clone();
        /* 箭头起点 = **实际撞上的那个模型**的中心（不是所有模型的整体框中心） */
        result.arrow_origin = model_occ.conflict_center(&conflict_points);
        result =
            resolve_model_adjustment(result, &ref_bbox, tower_bbox, &bed_bbox, &conflict_points);
    }

    /* 每个模型各自的框与轮廓（2026-10-18 作者：「做出来，分开的独立的包围盒」／
    「真的做成俯视图，多边形的」）—— 与"有没有撞"无关：只要板上有模型点就切。
    ★ 2026-10-27：**图上那块模型只由 [`model_footprint_in`] 一个出口给**（报告页那张
      "只有塔"的图也走它 ⇒ 两处画的必须是同一块模型、同一种切法）。上面那段逐层扫描
      仍留着自己的 `model_occ` / 整体框 —— 它们喂的是"撞了多少、往哪挪"，不是画图。 */
    model_footprint_in(content, &bed, false).apply_to_result(&mut result);
    result
}

/// `resolveModelAdjustment`：基于实际冲突点算各方向最小退出距离。
fn resolve_model_adjustment(
    mut result: CollisionResult,
    ref_bbox: &GBBox,
    tower_bbox: &GBBox,
    bed_bbox: &GBBox,
    conflict_points: &[[f64; 2]],
) -> CollisionResult {
    let directions = build_adjustment_directions(ref_bbox, tower_bbox);

    let mut scored: Vec<(MoveDirection, f64, f64, f64)> = Vec::new();
    for dir_ in directions {
        let (dx, dy) = dir_.delta();
        let t = min_exit_distance(conflict_points, tower_bbox, dx, dy);
        if t <= 0.0 || t.is_nan() || t.is_infinite() {
            continue;
        }
        let moved = ref_bbox.translated(dx * t, dy * t);
        if !bed_bbox.contains(&moved) {
            continue;
        }
        scored.push((dir_, dx, dy, t));
    }

    scored.sort_by(|a, b| a.3.partial_cmp(&b.3).unwrap_or(std::cmp::Ordering::Equal));

    const EXIT_EPSILON: f64 = 0.05; // mm，确保冲突点严格离开 tower 边界
    let mut attempts: Vec<MoveAttempt> = Vec::with_capacity(3);
    for (i, s) in scored.iter().enumerate() {
        if i >= 3 {
            break;
        }
        let (_, dx, dy, t) = *s;
        let t_with_epsilon = t + EXIT_EPSILON;
        let move_x = geom::ceil_to_01(t_with_epsilon * dx.abs());
        let move_y = geom::ceil_to_01(t_with_epsilon * dy.abs());
        let moved = ref_bbox.translated(dx * t_with_epsilon, dy * t_with_epsilon);
        let out_of_bounds = !bed_bbox.contains(&moved);
        let collision = has_conflicts_after_move(
            conflict_points,
            tower_bbox,
            dx * t_with_epsilon,
            dy * t_with_epsilon,
        );
        attempts.push(MoveAttempt {
            direction: scored[i].0,
            move_x,
            move_y,
            collision,
            out_of_bounds,
        });
        if !out_of_bounds && !collision {
            result.direction = scored[i].0;
            result.direction_cn = scored[i].0.as_str_cn().to_string();
            result.required_move_x = move_x;
            result.required_move_y = move_y;
            result.adjustment_target = AdjustmentTarget::Model;
            result.attempts = attempts;
            return result;
        }
    }

    result.direction = MoveDirection::None;
    result.direction_cn = String::new();
    result.required_move_x = 0.0;
    result.required_move_y = 0.0;
    result.collision_type = CollisionType::WipeTowerNeeded;
    result.adjustment_target = AdjustmentTarget::WipeTower;
    result.attempts = attempts;
    result
}

/// 候选方向 = **背离塔的那几条轴**（2026-10-18 晚重写）。
///
/// 旧实现是"bbox 相交就给四个对角"，真机上出了两张票（作者的原话：
/// 「怎么这个箭头总是右上角呢」「而且这个方向也不对」）：
///
/// · 模型明明在塔的右边，却能建议「往左上挪」—— 那要整个越过塔到另一侧，
///   虽然算出来"不撞"，但没人会这么搬模型；
/// · 对角方向要求两个轴一起动，`X 至少 32.7mm，Y 至少 32.7mm` 每次都一样，
///   读数看着像常数 —— 而实际只需要沿一个轴走。
///
/// 现在的口径：
/// 1. 只在**确实重叠的轴**上给方向（不重叠的轴本来就不用动）；
/// 2. 方向必须**背离塔**：模型框中心在塔中心右边就只给「向右」，左边只给
///    「向左」—— 不允许把模型推到塔的另一侧；中心重合（模型横跨塔）时两侧
///    都给，让退出距离自己挑；
/// 3. **不再给对角**：模型框与塔框都是轴对齐的，单轴总能脱离；对角只会
///    多挪另一个轴的那一段，永远更远。
fn build_adjustment_directions(ref_bbox: &GBBox, tower_bbox: &GBBox) -> Vec<MoveDirection> {
    let x_overlap = ref_bbox.x_min < tower_bbox.x_max && ref_bbox.x_max > tower_bbox.x_min;
    let y_overlap = ref_bbox.y_min < tower_bbox.y_max && ref_bbox.y_max > tower_bbox.y_min;

    let ref_cx = (ref_bbox.x_min + ref_bbox.x_max) / 2.0;
    let ref_cy = (ref_bbox.y_min + ref_bbox.y_max) / 2.0;
    let tower_cx = (tower_bbox.x_min + tower_bbox.x_max) / 2.0;
    let tower_cy = (tower_bbox.y_min + tower_bbox.y_max) / 2.0;

    let mut dirs = Vec::with_capacity(2);
    if x_overlap {
        if (ref_cx - tower_cx).abs() < 1e-9 {
            dirs.push(MoveDirection::Left);
            dirs.push(MoveDirection::Right);
        } else if ref_cx > tower_cx {
            dirs.push(MoveDirection::Right);
        } else {
            dirs.push(MoveDirection::Left);
        }
    }
    if y_overlap {
        if (ref_cy - tower_cy).abs() < 1e-9 {
            dirs.push(MoveDirection::Back);
            dirs.push(MoveDirection::Front);
        } else if ref_cy > tower_cy {
            dirs.push(MoveDirection::Front);
        } else {
            dirs.push(MoveDirection::Back);
        }
    }
    dirs
}

fn has_conflicts_after_move(
    conflict_points: &[[f64; 2]],
    tower_bbox: &GBBox,
    move_x: f64,
    move_y: f64,
) -> bool {
    for p in conflict_points {
        let x = p[0] + move_x;
        let y = p[1] + move_y;
        if x >= tower_bbox.x_min
            && x <= tower_bbox.x_max
            && y >= tower_bbox.y_min
            && y <= tower_bbox.y_max
        {
            return true;
        }
    }
    false
}

fn min_exit_distance(conflict_points: &[[f64; 2]], tower_bbox: &GBBox, dx: f64, dy: f64) -> f64 {
    let mut t = 0.0;
    for p in conflict_points {
        let mut required = 0.0;
        let has_x = dx != 0.0;
        let has_y = dy != 0.0;
        if has_x && has_y {
            let mut tx = (tower_bbox.x_max - p[0]) / dx;
            if dx < 0.0 {
                tx = (tower_bbox.x_min - p[0]) / dx;
            }
            let mut ty = (tower_bbox.y_max - p[1]) / dy;
            if dy < 0.0 {
                ty = (tower_bbox.y_min - p[1]) / dy;
            }
            required = tx.max(ty);
        } else if has_x {
            required = (tower_bbox.x_max - p[0]) / dx;
            if dx < 0.0 {
                required = (tower_bbox.x_min - p[0]) / dx;
            }
        } else if has_y {
            required = (tower_bbox.y_max - p[1]) / dy;
            if dy < 0.0 {
                required = (tower_bbox.y_min - p[1]) / dy;
            }
        }
        if required > t {
            t = required;
        }
    }
    t
}

/// `calculateTowerCollisionBBox`：塔碰撞 BBox（wiperXY 为左下角）。
/// towerHeight=0 跳过 minDepth 限制（碰撞用保守估计）。
fn calculate_tower_collision_bbox(ir_data: &Ir, tower_height: f64) -> GBBox {
    let local = calculate_tower_bbox(
        &ir_data.wiping.outer_structure,
        ir_data.sheath.base_expand,
        ir_data.rib.extra_length,
        ir_data.rib.width,
        tower_height,
        ir_data.machine.nozzle_diameter,
        ir_data.machine.first_layer_height,
    );
    GBBox {
        x_min: ir_data.wiping.wiper_x,
        x_max: ir_data.wiping.wiper_x + local.width(),
        y_min: ir_data.wiping.wiper_y,
        y_max: ir_data.wiping.wiper_y + local.height(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::Ir;

    fn tower_ir() -> Ir {
        crate::postproc::machine_dims::install_repo_tables_for_tests();
        // wiper (20,20) + brim bbox：local [2.96, 37.04]² → machine [22.96, 57.04]²
        let mut ir = Ir::default();
        ir.tower.use_towers = true;
        ir.wiping.outer_structure = "brim".to_string();
        ir.wiping.wiper_x = 20.0;
        ir.wiping.wiper_y = 20.0;
        ir.sheath.base_expand = 5.0;
        ir.machine.nozzle_diameter = 0.4;
        ir.machine.first_layer_height = 0.2;
        ir.machine.min_x = 0.0;
        ir.machine.max_x = 256.0;
        ir.machine.min_y = 0.0;
        ir.machine.max_y = 256.0;
        ir
    }

    fn lines(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// **几何是喷嘴坐标，位移仍要兜住涂胶路径**：模型自己没出板，笔尖出去了一样给箭头。
    #[test]
    fn boundary_pieces_keep_nozzle_geometry_but_shift_for_the_pen() {
        let mut ir = Ir::default();
        ir.machine.min_x = 0.0;
        ir.machine.max_x = 256.0;
        ir.machine.min_y = 0.0;
        ir.machine.max_y = 180.0;
        /* 笔尖比喷嘴偏 +23mm（A1 mini 那台真机就是这组数） */
        ir.toolhead.y_offset = 23.0;

        /* 模型自己的上沿 170（离板边还有 10mm），笔尖推算 193 —— 要给出往回挪的建议 */
        let content = lines(&[
            "; FEATURE: Support interface",
            "G1 X100 Y170 E0.5",
            "G1 X101 Y170 E0.5",
        ]);
        let limit = Box4 {
            x_min: 0.0,
            x_max: 256.0,
            y_min: 0.0,
            y_max: 180.0,
        };
        let with_pen = model_pieces_beyond(&content, &ir, &limit, Some((0.0, 23.0)), None);
        let no_pen = model_pieces_beyond(&content, &ir, &limit, None, None);
        assert_eq!(with_pen.len(), 1, "两块相邻的点是一块模型");
        assert_eq!(no_pen.len(), 1);
        assert_eq!(no_pen[0].shift, [0.0, 0.0], "没涂胶的那一趟不给箭头");

        let p = &with_pen[0];
        assert!(
            p.bbox.y_max <= 180.0,
            "几何必须是喷嘴坐标（模型自己没出板）：{:?}",
            p.bbox
        );
        assert!(
            p.polygon.iter().all(|[_, y]| *y <= 180.0),
            "轮廓也不许带笔偏移：{:?}",
            p.polygon
        );
        assert!(p.shift[1] < 0.0, "笔尖出界要给往回挪的箭头：{:?}", p.shift);
    }

    /// 9.6 命中侧：挤出点落进塔包围盒 → has_collision + Model 类型 + 建议位移。
    #[test]
    fn collision_detected_when_model_extrudes_into_tower() {
        let ir = tower_ir();
        let content = lines(&[
            "G1 X100 Y100 E0.5 ; 远离塔",
            "G1 X30 Y30 E0.6 ; 塔内冲突点",
            "G1 X120 Y120 E0.7",
        ]);
        let r = detect_tower_collision(&content, &ir);
        assert!(r.has_collision);
        assert_eq!(r.collision_type, CollisionType::Model);
        assert!(r.conflict_count >= 1);
        assert!(!r.conflict_points.is_empty());
    }

    /// **越界几何**（2026-11-19）：板外的点也要算（要画的就是那一截）、逐块分开、
    /// 轮廓是**喷嘴坐标**（切片器所见），每块给出"把模型与涂胶路径都挪进去"的位移。
    #[test]
    fn boundary_pieces_keep_the_overflow_and_carry_per_model_shifts() {
        let mut ir = tower_ir();
        ir.machine.max_y = 180.0;
        ir.toolhead.y_offset = 2.0;
        let content = lines(&[
            "G1 X10 Y10 E0.4",
            "G1 X12 Y10 E0.4",
            /* 第二块：整块都在板外 —— 按板裁点那一套会把它整个丢掉 */
            "; FEATURE: Support interface",
            "G1 X150 Y196 E0.4",
            "G1 X152 Y196 E0.4",
        ]);
        let limit = Box4 {
            x_min: -10.0,
            x_max: 180.0,
            y_min: 0.0,
            y_max: 180.0,
        };
        let pieces = model_pieces_beyond(&content, &ir, &limit, Some((0.0, 2.0)), None);

        assert_eq!(pieces.len(), 2, "两块模型要分开，越界那块不许被丢掉");
        let inside = pieces
            .iter()
            .find(|p| p.bbox.y_max < 100.0)
            .expect("板内那块");
        assert_eq!(inside.shift, [0.0, 0.0], "没越界不给位移");

        let outside = pieces
            .iter()
            .find(|p| p.bbox.y_min > 180.0)
            .expect("越界那块");
        assert!(outside.polygon.len() >= 3, "一块模型一条轮廓");
        assert_eq!(outside.bbox.y_min, 196.0, "轮廓是喷嘴坐标（不加笔偏移）");
        assert_eq!(outside.shift[1], -18.0, "出界点笔尖 198 回 180 需挪 18mm");
        assert_eq!(outside.shift[0], 0.0, "X 没越界");
    }

    /// **后端标出哪块真的涂了胶**：只有支撑面 / 熨烫那块有涂胶，底面那块没有。
    #[test]
    fn only_glue_feature_pieces_are_marked_as_glued() {
        let ir = tower_ir();
        let content = lines(&[
            "; FEATURE: Support interface",
            "G1 X10 Y10 E0.4",
            "; FEATURE: Bottom surface",
            "G1 X150 Y150 E0.4",
        ]);
        let limit = Box4 {
            x_min: -10.0,
            x_max: 180.0,
            y_min: 0.0,
            y_max: 180.0,
        };
        let pieces = model_pieces_beyond(&content, &ir, &limit, None, None);
        assert_eq!(pieces.len(), 2);
        assert!(pieces.iter().any(|p| p.has_glue), "支撑面那块有涂胶");
        assert!(pieces.iter().any(|p| !p.has_glue), "底面那块没有涂胶");
    }

    /// **每块涂胶笔画各自出界时都要标**：不是只标内核先撞到的那一笔。
    #[test]
    fn every_glued_piece_beyond_the_limit_carries_a_shift() {
        let mut ir = tower_ir();
        ir.machine.max_y = 180.0;
        ir.toolhead.y_offset = 23.0;
        let content = lines(&[
            "; FEATURE: Support interface",
            "G1 X10 Y170 E0.4",
            "G1 X150 Y170 E0.4",
        ]);
        let limit = Box4 {
            x_min: -10.0,
            x_max: 180.0,
            y_min: 0.0,
            y_max: 180.0,
        };
        let pieces = model_pieces_beyond(&content, &ir, &limit, Some((0.0, 23.0)), None);
        assert_eq!(pieces.len(), 2);
        assert!(
            pieces.iter().all(|p| p.shift[1] < 0.0),
            "两块各有涂胶点出界，都要给箭头：{:?}",
            pieces.iter().map(|p| p.shift).collect::<Vec<_>>()
        );
    }

    /// **只标真正越界那一笔所在的那块**：另一块即使包围盒 + 笔偏移更靠外，也不给箭头。
    #[test]
    fn only_the_offending_piece_carries_a_shift() {
        let mut ir = tower_ir();
        ir.machine.max_y = 180.0;
        ir.toolhead.y_offset = 2.0;
        let content = lines(&[
            "G1 X10 Y10 E0.4",
            "G1 X12 Y10 E0.4",
            "G1 X150 Y196 E0.4",
            "G1 X152 Y196 E0.4",
        ]);
        let limit = Box4 {
            x_min: -10.0,
            x_max: 180.0,
            y_min: 0.0,
            y_max: 180.0,
        };
        /* offender 是笔尖坐标；第二块喷嘴 (150,196) + pen (0,2) */
        let pieces = model_pieces_beyond(
            &content,
            &ir,
            &limit,
            Some((0.0, 2.0)),
            Some((150.0, 198.0)),
        );
        assert_eq!(pieces.len(), 2);
        let shifted: Vec<_> = pieces.iter().filter(|p| p.shift != [0.0, 0.0]).collect();
        assert_eq!(shifted.len(), 1, "只有越界那一块给位移");
        assert_eq!(shifted[0].bbox.y_min, 196.0, "标的是第二块");
        assert_eq!(shifted[0].shift[1], -18.0, "位移按越界点算，不按包围盒算");
    }

    /// 9.6 不命中侧：模型全部远离塔 → 无冲突；且 UseTowers=false 时整体跳过。
    #[test]
    fn no_collision_when_model_away_or_towers_disabled() {
        let ir = tower_ir();
        let content = lines(&["G1 X100 Y100 E0.5", "G1 X150 Y150 E0.6"]);
        let r = detect_tower_collision(&content, &ir);
        assert!(!r.has_collision);
        assert_eq!(r.collision_type, CollisionType::None);

        let mut disabled = tower_ir();
        disabled.tower.use_towers = false;
        let r2 = detect_tower_collision(&content, &disabled);
        assert!(!r2.has_collision, "UseTowers=false 必须整体跳过检测");
    }

    /// **建议是跟着事实一起出门的**（2026-10-18，作者：「碰撞检测…移动的建议，
    /// 我的旧版是有移动的建议的」）：命中那一趟必须带得出"往哪挪、至少几毫米"。
    #[test]
    fn a_collision_carries_the_move_advice() {
        let ir = tower_ir();
        let content = lines(&[
            "G1 X100 Y100 E0.5 ; 远离塔",
            "G1 X30 Y30 E0.6 ; 塔内冲突点",
            "G1 X120 Y120 E0.7",
        ]);
        let r = detect_tower_collision(&content, &ir);
        assert!(r.has_collision);
        assert!(!r.direction_cn.is_empty(), "得给出方向：{:?}", r);
        assert!(
            r.required_move_x > 0.0 || r.required_move_y > 0.0,
            "得给出至少挪多少：{:?}",
            r
        );

        let facts = r.facts(&ir);
        assert_eq!(facts.kind, "model");
        assert_eq!(facts.target, "model");
        assert_eq!(facts.direction, r.direction_cn);
        assert_eq!(facts.advice_code, "E_GCODE_COLLISION_002");
        assert!(
            facts.advice_text.contains(&facts.direction) && !facts.advice_text.contains('{'),
            "建议那句要渲染好（不能有没填的占位符）：{}",
            facts.advice_text
        );
        /* 俯视图要的几何：塔框（含外围扩展）、模型框、可打印区、冲突点 */
        assert!(facts.tower_bbox.x_max > facts.tower_bbox.x_min);
        assert!(facts.model_bbox.x_max > facts.model_bbox.x_min);
        assert_eq!(facts.printable.x_max, 256.0);
        assert!(!facts.conflict_points.is_empty());
        assert!(
            facts.conflict_points.len() <= 200,
            "写进记录的冲突点要封顶：{}",
            facts.conflict_points.len()
        );
        let tower = facts.tower.as_ref().expect("画塔要的参数");
        assert_eq!(tower.outer_structure, "brim");
        assert!(
            (tower.body_mm - 19.58).abs() < 1e-6,
            "塔身边长：{}",
            tower.body_mm
        );

        /* **键名钉死**（2026-10-18 真机踩的）：序列化后是 `towerBbox`（`tower_bbox`
        的 camelCase），前端契约照这个写 —— 写成 `towerBBox` 大小写对不上，
        那边按"没给就不摆"整块退掉，屏上就是空的。 */
        let wire = serde_json::to_value(&facts).expect("事实可序列化");
        assert!(
            wire.get("towerBbox").is_some(),
            "键名必须是 towerBbox：{wire:?}"
        );
        assert!(
            wire.get("modelBbox").is_some(),
            "键名必须是 modelBbox：{wire:?}"
        );
        assert!(wire.get("conflictPoints").is_some());
    }

    /// **建议只往背离塔的那一侧挪，且只动一个轴**（2026-10-18 真机两张票）：
    ///
    /// · 模型主体在塔右边时，建议只能是「向右」—— 旧实现会给「向左上」
    ///   （越过整座塔到另一侧），箭头指回去，作者一眼看出不对；
    /// · 单轴就够脱离，`Y` 不许再跟着一起动（旧实现给出 `X 32.7 / Y 32.7`
    ///   那种看着像常数的读数）。
    #[test]
    fn the_advice_never_moves_the_model_across_the_tower() {
        let ir = tower_ir();

        /* 模型主体在塔右侧（x 40..120），只有左缘压进塔 —— 只许往右 */
        let right = detect_tower_collision(
            &lines(&[
                "G1 X40 Y30 E0.5 ; 塔内（塔 22.96..57.04）",
                "G1 X120 Y30 E0.6",
                "G1 X40 Y120 E0.7",
                "G1 X120 Y120 E0.8",
            ]),
            &ir,
        );
        assert!(right.has_collision);
        assert_eq!(
            right.direction,
            MoveDirection::Right,
            "模型在塔右边，不许建议往左：{right:?}"
        );
        assert_eq!(right.required_move_y, 0.0, "单轴就够，Y 不许跟着动");
        assert!(
            right.required_move_x > 0.0 && right.required_move_x < 34.1,
            "向右只需走到塔右缘（不到一个塔宽），不是对角那种两轴一起动：{}",
            right.required_move_x
        );

        /* 模型主体在塔左侧（x 22..40）—— 只许往左 */
        let left = detect_tower_collision(
            &lines(&[
                "G1 X22 Y30 E0.5",
                "G1 X40 Y30 E0.6 ; 塔内",
                "G1 X22 Y120 E0.7",
                "G1 X40 Y120 E0.8",
            ]),
            &ir,
        );
        assert!(left.has_collision);
        assert_eq!(
            left.direction,
            MoveDirection::Left,
            "模型在塔左边，不许建议往右：{left:?}"
        );
        assert_eq!(left.required_move_y, 0.0);
    }

    /// **热床按 gcode 判**（2026-10-18）：gcode 写了 `; printable_area` 就听 gcode 的，
    /// 没写才退回机型 toml 的维度。
    #[test]
    fn printable_bed_comes_from_the_gcode_when_declared() {
        let ir = tower_ir();
        let mut content = lines(&[
            "; CONFIG_BLOCK_START",
            "; printable_area = 0x0,180x0,180x180,0x180",
            "; printable_height = 180",
            "; printer_model = Bambu Lab A1 mini",
            "; CONFIG_BLOCK_END",
        ]);
        content.extend(lines(&["G1 X30 Y30 E0.6", "G1 X120 Y120 E0.7"]));
        let facts = detect_tower_collision(&content, &ir).facts(&ir);
        assert_eq!(
            facts.printable,
            Box4 {
                x_min: 0.0,
                x_max: 180.0,
                y_min: 0.0,
                y_max: 180.0
            },
            "gcode 写了热床 ⇒ 不是 toml 那个 256"
        );

        /* 没写 ⇒ 退回机型 toml（tower_ir 里是 0..256） */
        let fallback =
            detect_tower_collision(&lines(&["G1 X30 Y30 E0.6", "G1 X120 Y120 E0.7"]), &ir)
                .facts(&ir);
        assert_eq!(fallback.printable.x_max, 256.0);
        assert_eq!(fallback.printable.x_min, 0.0);
    }

    /// **板外的挤出不算"模型"**（2026-10-18 真机：A1 清料在 X<0 也带挤出 ⇒
    /// 模型框被拽出板外，俯视图上模型伸到板子外面）。
    #[test]
    fn the_model_bbox_stays_inside_the_bed() {
        let ir = tower_ir();
        let content = lines(&[
            "G1 X-13.5 Y10 E0.5 ; 板外的清料挤出",
            "G1 X30 Y30 E0.6",
            "G1 X120 Y120 E0.7",
        ]);
        let facts = detect_tower_collision(&content, &ir).facts(&ir);
        assert!(
            facts.model_bbox.x_min >= ir.machine.min_x
                && facts.model_bbox.y_min >= ir.machine.min_y,
            "模型框不许伸出板外：{:?}",
            facts.model_bbox
        );
        assert_eq!(facts.model_bbox.x_min, 30.0, "板外那一段不计入包围盒");
    }

    /// **画图那块模型 = 判据那块模型**（2026-10-27 作者：「把它模型的包围盒也显示出来，
    /// 就是后处理的时候碰撞检测的那个显示的一样的，复用的」）。
    ///
    /// 这里钉的是"复用"这件事本身：`detect_tower_collision` 填进图上的几何，与
    /// 报告页那个独立入口 `model_map_facts` 单独跑一遍得到的，必须逐字相等 ——
    /// 两条路只要有一条自己算，两屏的模型框就会慢慢漂开。
    #[test]
    fn the_drawn_model_is_the_same_one_collision_judges() {
        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "G1 X-13.5 Y10 E0.5 ; 板外清料，不算模型",
            "G1 X30 Y30 E0.6 ; 塔内冲突点",
            "G1 X120 Y120 E0.7",
            "; FEATURE: Prime tower",
            "G1 X150 Y150 E0.8 ; 切片器自己的塔，不算模型",
        ]);
        let detected = detect_tower_collision(&content, &ir);
        assert!(detected.has_collision, "这份输入就是要去撞那座塔");

        let facts = model_map_facts(&content, &ir).expect("板上有模型点就得给出几何");
        assert_eq!(
            facts.model_boxes,
            detected
                .model_boxes
                .iter()
                .map(Box4::of)
                .collect::<Vec<_>>(),
            "分块包围盒必须是同一份"
        );
        assert_eq!(
            facts.model_polygons, detected.model_polygons,
            "凸包轮廓必须是同一份"
        );
        assert_eq!(
            facts.printable,
            detected.facts(&ir).printable,
            "床用同一口径"
        );

        /* 三档都落在板内，且不含板外清料与切片器自己的塔 */
        let all = facts
            .model_boxes
            .iter()
            .flat_map(|b| [b.x_min, b.x_max, b.y_min, b.y_max])
            .collect::<Vec<_>>();
        assert!(all.iter().all(|v| *v >= 0.0 && *v <= 180.0), "{all:?}");
        assert!(
            facts.model_boxes.iter().all(|b| b.x_max < 140.0),
            "切片器那座塔与板外清料都不许进框：{:?}",
            facts.model_boxes
        );
        assert!(!facts.model_polygons.is_empty(), "俯视图要的是多边形");
    }

    /// **没有模型点就不给图**（2026-10-27）：报告页照"没给就不摆"退掉那一块，
    /// 不许画一张空的板子充数。
    #[test]
    fn an_empty_file_yields_no_model_map() {
        let ir = tower_ir();
        assert!(
            model_map_facts(&lines(&["G28", "G1 X200 Y200 F3000"]), &ir).is_none(),
            "只有空走刀 ⇒ 没有模型 ⇒ 不给几何"
        );
        /* `Ir::default()` 的机器维度是 0 ⇒ 床是 0mm，任何点都在板外 ⇒ 不出图 */
        assert!(
            model_map_facts(&lines(&["G1 X10 Y10 E0.5"]), &Ir::default()).is_none(),
            "没有床就画不出板子"
        );
    }

    /// **建议挪动带得出箭头**（2026-10-18 作者：「图片能不能做上引导移动的箭头呢」）：
    /// 起点在模型框中心，位移 = 方向单位分量 × 距离（模长与建议挪的距离一致）。
    #[test]
    fn the_move_advice_carries_an_arrow() {
        let ir = tower_ir();
        let content = lines(&[
            "G1 X100 Y100 E0.5 ; 远离塔",
            "G1 X30 Y30 E0.6 ; 塔内冲突点",
            "G1 X120 Y120 E0.7",
        ]);
        let r = detect_tower_collision(&content, &ir);
        let facts = r.facts(&ir);
        /*
         * 起点 = **撞上的那个模型**的中心（2026-10-18 作者：「这个箭头应该从具体的
         * 哪个模型指出去的才对」）。这份输入里三个点各成一块，冲突点落在 (30,30)
         * 那一格 ⇒ 起点是它的格子中心；**不是**三块的整体框中心 (75,75)。
         */
        assert_eq!(
            facts.arrow_from,
            [31.0, 31.0],
            "起点 = 撞上的那个模型的中心"
        );
        let vec_len = (facts.arrow_vec[0] * facts.arrow_vec[0]
            + facts.arrow_vec[1] * facts.arrow_vec[1])
            .sqrt();
        let move_len =
            (r.required_move_x * r.required_move_x + r.required_move_y * r.required_move_y).sqrt();
        assert!(
            move_len > 0.0 && (vec_len - move_len).abs() < 1e-6,
            "箭头长度 = 建议挪的距离：vec {vec_len} vs move {move_len}"
        );
    }

    /// **挪出去的判据 = 板子（打印范围），不是运动范围**（2026-10-18 作者：
    /// 「再往左上岂不是都到板子外面了吗？你要判断移动后的模型，会不会超过板子的范围」）。
    ///
    /// 场景：运动范围给得很宽（A1 的 300×255 那种，喷头能跑到板外），板子只有 180；
    /// 模型贴着板缘 —— 往左 / 往上挪都在**运动范围**之内，但挪完模型出板 ⇒ 不许选；
    /// 四个对角方向全出板 ⇒ 建议换成"挪不开，调塔"（不是硬指一个出板的方向）。
    #[test]
    fn the_advised_move_judges_the_plate_not_the_motion_range() {
        let mut ir = tower_ir();
        /* 运动范围故意给宽（A1：喷头能出板） */
        ir.machine.min_x = -40.0;
        ir.machine.max_x = 280.0;
        ir.machine.min_y = -40.0;
        ir.machine.max_y = 255.0;

        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180", // 板子只有 180
            "G1 X30 Y30 E0.5 ; 与塔相撞",
            "G1 X50 Y30 E0.6 ; 与塔相撞",
            "G1 X179 Y0.5 E0.7 ; 模型伸到板右下角",
            "G1 X25 Y60 E0.8",
        ]);
        let facts = detect_tower_collision(&content, &ir).facts(&ir);

        /* 四个对角方向挪完模型都会出板（x<0 或 x>180）⇒ 没有一个方向可选 ⇒
        建议换成"调塔"，而不是硬指一个出板的方向 */
        assert_eq!(
            facts.kind, "wipe-tower-needed",
            "挪不出板就该让用户调塔，方向：{}",
            facts.direction
        );
        assert_eq!(facts.arrow_vec, [0.0, 0.0], "调塔没有方向可画");
    }

    /// 同一条口径的另一面：**有能留在板内的方向时，建议挪完的模型必须还在板内**
    /// （贴板左缘的模型，向左出板的候选被否，选仍然在板内的那个）。
    #[test]
    fn the_advised_move_never_pushes_the_model_off_the_plate() {
        let mut ir = tower_ir();
        ir.machine.min_x = -40.0;
        ir.machine.max_x = 280.0;
        ir.machine.min_y = -40.0;
        ir.machine.max_y = 255.0;

        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "G1 X30 Y30 E0.5",
            "G1 X50 Y30 E0.6",
            "G1 X30 Y55 E0.7",
            "G1 X50 Y55 E0.8",
        ]);
        let facts = detect_tower_collision(&content, &ir).facts(&ir);
        assert!(facts.kind == "model" || facts.kind == "both");

        /* 建议挪完的模型框必须还在板内（本场景：向左挪 2.91 就出板，被否） */
        let dx = facts.arrow_vec[0];
        let dy = facts.arrow_vec[1];
        let moved = (
            facts.model_bbox.x_min + dx.min(0.0),
            facts.model_bbox.x_max + dx.max(0.0),
            facts.model_bbox.y_min + dy.min(0.0),
            facts.model_bbox.y_max + dy.max(0.0),
        );
        assert!(
            moved.0 >= facts.printable.x_min
                && moved.1 <= facts.printable.x_max
                && moved.2 >= facts.printable.y_min
                && moved.3 <= facts.printable.y_max,
            "建议挪完的模型必须还在板内：{moved:?}（板 {:?}）",
            facts.printable
        );
    }

    /// 禁区那一档：挪的是**塔**不是模型（建议句也不同 ⇒ 码不同）。
    #[test]
    fn a_forbidden_tower_advises_moving_the_tower() {
        let mut ir = tower_ir();
        ir.machine.forbidden_zones = vec![vec![
            vec![22.0, 22.0],
            vec![60.0, 22.0],
            vec![60.0, 60.0],
            vec![22.0, 60.0],
        ]];
        let r = detect_tower_collision(&lines(&["G1 X200 Y200 E0.5"]), &ir);
        let facts = r.facts(&ir);
        assert_eq!(facts.kind, "forbidden");
        assert_eq!(facts.advice_code, "E_GCODE_COLLISION_004");
        assert!(
            facts.advice_text.contains("禁区"),
            "禁区那句要说清是禁区：{}",
            facts.advice_text
        );
        assert_eq!(facts.forbidden_zones.len(), 1);
    }

    /// 把一块矩形区域按 2mm 格打成"有东西"（模拟模型 / 支撑的挤出点云）
    fn solid(bed: &Box4, x0: f64, x1: f64, y0: f64, y1: f64) -> Occupancy {
        let mut occ = Occupancy::new(bed, 2.0);
        let mut y = y0;
        while y <= y1 {
            let mut x = x0;
            while x <= x1 {
                occ.mark(x, y);
                x += 2.0;
            }
            y += 2.0;
        }
        occ
    }

    /// **自动摆塔**（2026-10-18 作者定的口径）：挑一个不撞的塔位置，离原位最近。
    #[test]
    fn the_tower_is_relocated_to_the_nearest_free_place() {
        let ir = tower_ir();
        let bed = Box4 {
            x_min: 0.0,
            x_max: 256.0,
            y_min: 0.0,
            y_max: 256.0,
        };
        /*
         * 模型堵住左下那一带（塔原位 20..57 完全被压住）—— 现在避让对象是**占用格**
         * （与 detect 同一批挤出点），这里把那一片按 2mm 打成"有东西"。
         */
        let occ = solid(&bed, 0.0, 120.0, 0.0, 120.0);
        let at = auto_tower_position(&ir, &bed, &occ, &[], 0.0).expect("板这么大，摆得下");
        let w = 57.04 - 22.96;
        assert!(
            at[0] >= 0.0 && at[0] + w <= 256.0 && at[1] >= 0.0 && at[1] + w <= 256.0,
            "新位置必须整个在板内：{at:?}"
        );
        assert!(at[0] >= 120.0 || at[1] >= 120.0, "不许压在模型上：{at:?}");
        /*
         * 离原位最近：原位 (20,20) 在模型左下角里 —— 往右挪要动 ~108mm，往上挪只动
         * ~108mm 但**X 几乎不用动**（17.04 ≈ 原位那条网格线）。所以挑出来的是
         * "沿 Y 挪出去"，不是"沿 X 挪出去"（两个的平方距离差就在这条 X 上）。
         */
        assert!(
            at[1] >= 120.0 && at[1] <= 120.0 + w && at[0] < 60.0,
            "挑的是离原位最近的那一个（沿 Y 出去，X 几乎不动）：{at:?}"
        );
    }

    /// **真实样例**（`tests/fixtures/real/rib-tall-min.gcode`，从作者的
    /// `.5926.1.gcode` 裁出来的最小复现）：斜肋外墙 + 245.6mm 塔高 ——
    /// 塔高要从 header 的 `; max_z_height` 认，自动摆位不许压到模型点上。
    #[test]
    fn the_real_rib_sample_moves_the_tower_off_the_points() {
        let raw = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/real/rib-tall-min.gcode"
        ))
        .expect("样例文件应当在库里");
        let content = lines(&raw.lines().collect::<Vec<_>>());
        let mut ir = tower_ir();
        ir.wiping.outer_structure = "rib".to_owned();

        let r = detect_tower_collision(&content, &ir);
        assert!(r.has_collision, "样例应当撞（否则这条判据没有意义）");
        assert!(
            (r.tower_height - 245.6).abs() < 0.01,
            "塔高要认 header 的 ; max_z_height：{}",
            r.tower_height
        );
        assert!(
            !r.model_boxes.is_empty(),
            "真实样例应当按连通块切出模型框（作者要的\"分开的\"那几个框）"
        );
        assert!(
            !r.model_polygons.is_empty(),
            "真实样例也要交出轮廓（俯视图画的是它，不是矩形）"
        );
        assert!(
            r.model_polygons
                .iter()
                .all(|poly| (3..=MODEL_POLY_MAX_POINTS).contains(&poly.len())),
            "轮廓顶点数要落在 3..=24：{:?}",
            r.model_polygons.iter().map(Vec::len).collect::<Vec<_>>()
        );

        let facts = r.facts(&ir);
        let at = auto_tower_position_for_facts(&ir, &facts, &r.occupancy, r.tower_height)
            .expect("板上还有地方");
        let w = {
            let b = calculate_tower_collision_bbox(&ir, r.tower_height);
            b.x_max - b.x_min
        };
        let boxed = GBBox {
            x_min: at[0],
            x_max: at[0] + w,
            y_min: at[1],
            y_max: at[1] + w,
        };
        assert!(
            !r.occupancy.overlaps(&boxed),
            "自动摆出来的位置仍然压着模型点：{at:?}"
        );
    }

    /// **挪完还撞的真凶**：过去避让用的是 `model_bbox`（板内点的 AABB），
    /// 而"撞没撞"是逐点判的 —— 只有原擦料塔撞上时 `model_bbox` 根本没被算出来，
    /// 于是自动摆塔"避开一个空框"，挪完照撞。占用格装的是**全部挤出点**，
    /// 原塔那片点也在里面 ⇒ 它必须被避开。
    #[test]
    fn relocation_avoids_points_even_when_the_model_box_is_empty() {
        let ir = tower_ir();
        let bed = Box4 {
            x_min: 0.0,
            x_max: 256.0,
            y_min: 0.0,
            y_max: 256.0,
        };
        /* 只有"原擦料塔"那一小片（模型框压根没有），正好压在当前的塔位上 */
        let occ = solid(&bed, 30.0, 45.0, 30.0, 45.0);
        let at = auto_tower_position(&ir, &bed, &occ, &[], 0.0).expect("板上还有地方");
        let w = 57.04 - 22.96;
        let (x0, x1, y0, y1) = (at[0], at[0] + w, at[1], at[1] + w);
        assert!(
            !(x0 < 45.0 && x1 > 30.0 && y0 < 45.0 && y1 > 30.0),
            "新塔框不许压到那片挤出点：{at:?}"
        );
    }

    /// 分开的独立包围盒（2026-10-18 作者：「做出来，分开的独立的包围盒」）：
    /// 两坨点中间隔着空 ⇒ 两个框；一个孤点自己一个小框。
    #[test]
    fn models_get_their_own_boxes() {
        let bed = Box4 {
            x_min: 0.0,
            x_max: 64.0,
            y_min: 0.0,
            y_max: 64.0,
        };
        let mut occ = Occupancy::new(&bed, 2.0);
        for x in [10.0, 12.0, 14.0] {
            for y in [10.0, 12.0] {
                occ.mark(x, y);
            }
        }
        for x in [40.0, 42.0] {
            for y in [40.0, 42.0, 44.0] {
                occ.mark(x, y);
            }
        }
        occ.mark(60.0, 4.0);
        let boxes = occ.boxes();
        assert_eq!(boxes.len(), 3, "两坨点 + 一个孤点 ⇒ 三个框：{boxes:?}");
        let has = |x0: f64, x1: f64, y0: f64, y1: f64| {
            boxes.iter().any(|b| {
                (b.x_min - x0).abs() < 1e-9
                    && (b.x_max - x1).abs() < 1e-9
                    && (b.y_min - y0).abs() < 1e-9
                    && (b.y_max - y1).abs() < 1e-9
            })
        };
        assert!(has(10.0, 16.0, 10.0, 14.0), "第一坨：{boxes:?}");
        assert!(has(40.0, 44.0, 40.0, 46.0), "第二坨：{boxes:?}");
        assert!(
            has(60.0, 62.0, 4.0, 6.0),
            "孤点自己一个 2mm 小框：{boxes:?}"
        );
    }

    /// 多边形面积（鞋带公式；测试里量"轮廓比外接矩形瘦多少"）
    fn polygon_area(poly: &[[f64; 2]]) -> f64 {
        let n = poly.len();
        let mut sum = 0.0;
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            sum += a[0] * b[1] - b[0] * a[1];
        }
        sum / 2.0
    }

    /// **俯视图画轮廓，不画矩形**（2026-10-18 作者：「能不能真的做成俯视图，多边形的，
    /// 可以用 12 边形，或者 24 边形」）。
    ///
    /// 一条圆环点云：矩形框会比它大一圈（"看着像撞了"正是这么来的），凸包贴得住；
    /// 顶点要削到 24 以内，而且**不许比真实占地小**。
    #[test]
    fn model_outlines_are_polygons_not_boxes() {
        let bed = Box4 {
            x_min: 0.0,
            x_max: 80.0,
            y_min: 0.0,
            y_max: 80.0,
        };
        let mut occ = Occupancy::new(&bed, 2.0);
        /* 一个实心圆盘（半径 20mm）：4 连通的一块，轮廓该是 24 边形而不是方框 */
        for cy in 0..40 {
            for cx in 0..40 {
                let (x, y) = (cx as f64 * 2.0, cy as f64 * 2.0);
                if (x - 40.0).powi(2) + (y - 40.0).powi(2) <= 400.0 {
                    occ.mark(x, y);
                }
            }
        }
        let polys = occ.polygons();
        assert_eq!(polys.len(), 1, "一个圆盘 = 一块");
        let poly = &polys[0];
        assert!(poly.len() >= 3, "不到三个点画不成多边形：{poly:?}");
        assert!(poly.len() <= 24, "顶点要削到 24 以内，实际 {}", poly.len());

        let mut x0 = f64::MAX;
        let mut x1 = f64::MIN;
        let mut y0 = f64::MAX;
        let mut y1 = f64::MIN;
        for p in poly {
            x0 = x0.min(p[0]);
            x1 = x1.max(p[0]);
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
        }
        for cells in occ.components() {
            for cell in cells {
                let [x, y] = occ.cell_center(cell);
                assert!(
                    x >= x0 - 1e-6 && x <= x1 + 1e-6 && y >= y0 - 1e-6 && y <= y1 + 1e-6,
                    "轮廓不许比真实占地小：点 ({x},{y}) 在框外"
                );
            }
        }
        let rect = (x1 - x0) * (y1 - y0);
        let area = polygon_area(poly).abs();
        assert!(
            area < rect * 0.9,
            "圆形轮廓该明显小于外接矩形（这才叫俯视图）：{area} vs {rect}"
        );
    }

    /// 点是否在多边形里（射线法；测试里判"凹口有没有被填平"）
    fn point_in_polygon(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
        let n = poly.len();
        let mut inside = false;
        let mut j = n - 1;
        for i in 0..n {
            let (xi, yi) = (poly[i][0], poly[i][1]);
            let (xj, yj) = (poly[j][0], poly[j][1]);
            if (yi > p[1]) != (yj > p[1]) && p[0] < (xj - xi) * (p[1] - yi) / (yj - yi) + xi {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// **真实外形要留住内凹**（2026-11-23）：L 形件的凸包会把凹口填平，报告页上就成了
    /// 一块斜切的梯形 —— 塔蹲在凹口里，图上却像压在实体上。
    #[test]
    fn outlines_keep_the_notch_the_hull_fills() {
        let bed = Box4 {
            x_min: 0.0,
            x_max: 60.0,
            y_min: 0.0,
            y_max: 60.0,
        };
        let mut occ = Occupancy::new(&bed, 2.0);
        /* L 形：横臂 40×12mm + 竖臂 12×40mm（格坐标，30mm 一格 15 个） */
        for cy in 0..20 {
            for cx in 0..20 {
                if (cx < 20 && cy < 6) || (cx < 6 && cy < 20) {
                    occ.mark(cx as f64 * 2.0, cy as f64 * 2.0);
                }
            }
        }
        let hull = &occ.polygons()[0];
        let real = &occ.outlines()[0];
        assert!(real.len() >= 6, "L 形至少六个角：{real:?}");
        /* 凹口里的点：落在凸包内、必须落在真实外形外 */
        let notch = [20.0, 20.0];
        assert!(
            point_in_polygon(notch, hull),
            "凸包该把凹口包进去：{hull:?}"
        );
        assert!(
            !point_in_polygon(notch, real),
            "真实轮廓把凹口填平了（又变成梯形）：{real:?}"
        );
        let (h, r) = (polygon_area(hull).abs(), polygon_area(real).abs());
        assert!(h > 0.0 && r > 0.0, "面积算不出来：{h} / {r}");
        assert!(r < h * 0.85, "真实外形该明显瘦于凸包：{r} vs {h}");
    }

    /// **旧记录仍能读**：`modelOutlines` 是后加的键，缺了要当成空数组（界面退回凸包）。
    #[test]
    fn an_old_model_map_without_outlines_reads_as_empty() {
        let json = r#"{"printable":{"xMin":0.0,"xMax":10.0,"yMin":0.0,"yMax":10.0}}"#;
        let facts: ModelMapFacts =
            serde_json::from_str(json).expect("旧记录（没有 modelOutlines）必须能读");
        assert!(facts.model_outlines.is_empty());
    }

    /// **报告页那份模型图真的带着真实外形出门**（不只是 Occupancy 里算得出来）。
    #[test]
    fn the_model_map_carries_outlines_alongside_the_hull() {
        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "G1 X30 Y30 E0.5",
            "G1 X32 Y30 E0.6",
            "G1 X34 Y30 E0.7",
            "G1 X30 Y32 E0.8",
        ]);
        let facts = model_map_facts(&content, &ir).expect("板上有模型点就得给出几何");
        assert_eq!(
            facts.model_outlines.len(),
            facts.model_polygons.len(),
            "两块轮廓要一一对应（一块模型一份）"
        );
        assert!(
            facts.model_outlines.iter().all(|poly| poly.len() >= 3),
            "真实外形至少三个点：{:?}",
            facts.model_outlines
        );
    }

    /// **前导小数点坐标必须按小数解析**：`Y.534` 不是 `Y=534`。
    /// 旧解析把 `.` 丢掉后坐标落到板外，下一段轮廓从板外跨床拉出长白线。
    #[test]
    fn leading_dot_coordinates_stay_on_the_bed_and_do_not_create_an_outline_spike() {
        assert_eq!(
            motion_xy("G3 X23.057 Y.534 I-1.256 J5.96 E.1082"),
            Some((23.057, 0.534)),
            "前导小数点的 Y 必须读成 0.534"
        );
        assert_eq!(
            motion_xy("G1 X-.5 Y-.25 E0.1"),
            Some((-0.5, -0.25)),
            "负号+前导小数点也要读对"
        );
        assert_eq!(num_strip("G1 E-.5 F1.2"), vec![1.0, -0.5, 1.2]);

        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "G1 X20 Y31 E0.5",
            "G1 X25 Y31 E0.6",
            "G3 X26 Y.534 I0.5 J0 E0.7",
            "G1 X30 Y10 E0.8",
            "G1 X20 Y10 E0.9",
        ]);
        let facts = model_map_facts(&content, &ir).expect("板上挤出应得到模型几何");
        assert!(
            facts
                .model_outlines
                .iter()
                .flatten()
                .all(|[_, y]| *y < 100.0),
            "轮廓被异常坐标拉到板顶：{:?}",
            facts.model_outlines
        );
        assert!(
            facts.model_outlines.iter().all(|poly| poly.len() >= 3),
            "正常模型仍是闭合轮廓"
        );
    }

    /// **轮廓来自 G-code 投影，不是 2mm 格网**：斜边走出来的轮廓点不会全落在
    /// 2mm 的格角上（那正是缩略图上的锯齿）。
    #[test]
    fn outlines_follow_the_projection_not_the_2mm_grid() {
        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "G1 X10 Y10 E0.5",
            "G1 X20 Y10 E0.6",
            "G1 X20 Y20 E0.7",
            "G1 X10 Y20 E0.8",
            "G1 X10 Y10 E0.9",
        ]);
        let facts = model_map_facts(&content, &ir).expect("板上有模型就该给几何");
        let outline = &facts.model_outlines[0];
        assert!(
            outline
                .iter()
                .any(|p| (p[0] % 2.0).abs() > 1e-9 || (p[1] % 2.0).abs() > 1e-9),
            "轮廓点全在 2mm 格角上，说明还在用 2mm 格网：{outline:?}"
        );
    }

    /// **虚拟挤出不是模型**：E0.001 那条是给 BBS 撑包围盒的假移动，落在锚点（100,100）
    /// 这类位置上，收进模型会把轮廓撑出一个尖。
    #[test]
    fn a_virtual_extrusion_does_not_enlarge_the_model() {
        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "G1 X30 Y30 E0.5",
            "G1 X35 Y30 E0.6",
            "G1 X100 Y100 Z10 E0.001 ; MKPSE: virtual extrusion for BBS G-code viewer compatibility",
        ]);
        let facts = model_map_facts(&content, &ir).expect("板上有模型就该给几何");
        assert!(
            facts
                .model_boxes
                .iter()
                .all(|b| b.x_max < 50.0 && b.y_max < 50.0),
            "锚点被算进模型了：{:?}",
            facts.model_boxes
        );
        assert!(
            facts
                .model_outlines
                .iter()
                .flatten()
                .all(|p| p[0] < 50.0 && p[1] < 50.0),
            "轮廓里混进了锚点：{:?}",
            facts.model_outlines
        );
    }

    /// **走线投影**：有模型就有一张 PNG，尺寸与事实对得上，能解码。
    #[test]
    fn the_model_map_carries_a_raster_projection() {
        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "G1 Z0.2",
            "G1 X30 Y30 E0.5",
            "G1 X60 Y30 E0.6",
            "G1 X60 Y60 E0.7",
        ]);
        let facts = model_map_facts(&content, &ir).expect("有模型就得给几何");
        let r = facts.model_raster.expect("有模型就该有走线图");
        assert_eq!(r.cell_mm, RASTER_CELL_MM);
        assert!(r.width > 0 && r.height > 0);
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&r.png_base64)
            .expect("base64 能解");
        let img = image::load_from_memory(&bytes).expect("PNG 能解码");
        assert_eq!((img.width(), img.height()), (r.width, r.height));
    }

    /// **塔位那一块不许把模型染成塔色**（2026-11-24 作者：「这个模型不要被染黄色」）：
    /// 塔框按塔位放宽一圈，与塔重叠的模型走线会整块落进框内。走线图上只有墙线灰 /
    /// 填充灰 / 支撑绿，塔由塔图自己画 —— 三种颜色都是冷色（G ≥ R），塔色是暖色。
    #[test]
    fn the_raster_never_paints_the_model_in_the_tower_colour() {
        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "; FEATURE: Outer wall",
            "G1 Z0.2",
            "G1 X25 Y25 E0.5",
            "G1 X50 Y25 E0.6",
            "G1 X50 Y50 E0.7",
        ]);
        let facts = model_map_facts(&content, &ir).expect("有模型就得给几何");
        let r = facts.model_raster.expect("有模型就该有走线图");
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&r.png_base64)
            .expect("base64 能解");
        let img = image::load_from_memory(&bytes)
            .expect("PNG 能解码")
            .to_rgba8();
        let mut painted = 0;
        for p in img.pixels() {
            if p[3] == 0 {
                continue;
            }
            painted += 1;
            let rgb = [p[0], p[1], p[2]];
            assert!(
                rgb[1] >= rgb[0] && rgb[2] >= rgb[0],
                "走线画成了暖色（塔色）：{rgb:?}"
            );
        }
        assert!(painted > 0, "这段走线该画出东西来");
    }

    /// **填充只画抽样层**：墙线与支撑每层都画，填充隔一层画一次（层内全画，
    /// 线距才和真实打印一致）。没被抽中的那层填充不许混进图里。
    #[test]
    fn the_raster_draws_fill_only_on_sampled_layers() {
        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "; FEATURE: Outer wall",
            "G1 Z0.2",
            "G1 X10 Y10 E0.5",
            "G1 X20 Y10 E0.6",
            "; FEATURE: Sparse infill",
            "G1 Z0.4",
            "G1 X100 Y100 E0.7",
            "G1 X110 Y100 E0.8",
        ]);
        let facts = model_map_facts(&content, &ir).unwrap();
        let r = facts.model_raster.expect("有模型就该有走线图");
        let right = r.x_min + r.width as f64 * r.cell_mm;
        let top = r.y_min + r.height as f64 * r.cell_mm;
        assert!(right < 50.0, "第二层的填充混进图里了：右沿 {right}");
        assert!(top < 50.0, "第二层的填充混进图里了：上沿 {top}");
    }

    /// **支撑被模型盖住时要淡下去**：同一位置，支撑在下（模型 Z 更高）的那一份
    /// 平均 alpha 必须比支撑在上（支撑 Z 更高）低一截 —— 这就是“谁在上面”的遮挡。
    #[test]
    fn support_under_the_model_is_fainter() {
        fn mean_alpha(content: &[String]) -> f64 {
            let ir = tower_ir();
            let facts = model_map_facts(content, &ir).expect("有模型就得给几何");
            let r = facts.model_raster.expect("有模型就该有走线图");
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&r.png_base64)
                .expect("base64 能解");
            let img = image::load_from_memory(&bytes)
                .expect("PNG 能解码")
                .to_rgba8();
            let mut sum = 0u64;
            let mut n = 0u64;
            for p in img.pixels() {
                if p[3] > 0 {
                    sum += u64::from(p[3]);
                    n += 1;
                }
            }
            assert!(n > 0, "这段走线该画出东西来");
            sum as f64 / n as f64
        }

        /* 支撑在下：第 0 层支撑，第 1 层墙把同一位置盖住 */
        let under = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "; FEATURE: Support",
            "G1 Z0.2",
            "G1 X40 Y40 E0.5",
            "G1 X60 Y40 E0.6",
            "; FEATURE: Outer wall",
            "G1 Z0.4",
            "G1 X40 Y40 E0.7",
            "G1 X60 Y40 E0.8",
        ]);
        /* 支撑在上：墙在下，支撑画在它上面 */
        let above = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "; FEATURE: Outer wall",
            "G1 Z0.2",
            "G1 X40 Y40 E0.5",
            "G1 X60 Y40 E0.6",
            "; FEATURE: Support",
            "G1 Z0.4",
            "G1 X40 Y40 E0.7",
            "G1 X60 Y40 E0.8",
        ]);
        let a = mean_alpha(&under);
        let b = mean_alpha(&above);
        assert!(a + 5.0 < b, "支撑在下应该更淡：under={a:.1} above={b:.1}");
    }

    /// **虚拟挤出不上图**：E0.001 那条是给 BBS 撑包围盒的假移动，不是走线。
    #[test]
    fn a_virtual_extrusion_does_not_show_up_in_the_raster() {
        let ir = tower_ir();
        let content = lines(&[
            "; printable_area = 0x0,180x0,180x180,0x180",
            "G1 Z0.2",
            "G1 X30 Y30 E0.5",
            "G1 X35 Y30 E0.6",
            "G1 X100 Y100 Z10 E0.001 ; MKPSE: virtual extrusion for BBS G-code viewer compatibility",
        ]);
        let facts = model_map_facts(&content, &ir).unwrap();
        let r = facts.model_raster.expect("有模型就该有走线图");
        let right = r.x_min + r.width as f64 * r.cell_mm;
        assert!(right < 50.0, "锚点被画进图里了：右沿 {right}");
    }

    /// **箭头从撞上的那个模型出发**（2026-10-18 作者：「这个箭头应该从具体的哪个模型
    /// 指出去的才对」）—— 之前取的是所有模型的整体框中心，模型分两三堆时那个点落在
    /// 中间的空白里，箭头看着凭空出现。
    #[test]
    fn the_arrow_starts_at_the_model_that_collides() {
        let bed = Box4 {
            x_min: 0.0,
            x_max: 80.0,
            y_min: 0.0,
            y_max: 80.0,
        };
        let mut occ = Occupancy::new(&bed, 2.0);
        for x in [10.0, 12.0, 14.0, 16.0] {
            for y in [10.0, 12.0, 14.0] {
                occ.mark(x, y);
            }
        }
        for x in [50.0, 52.0, 54.0, 56.0] {
            for y in [50.0, 52.0, 54.0] {
                occ.mark(x, y);
            }
        }
        /* 冲突点只在右上那一块 ⇒ 起点必须落在右上 */
        let center = occ
            .conflict_center(&[[52.0, 52.0], [54.0, 52.0]])
            .expect("冲突点该落在某一块里");
        assert!(
            center[0] > 45.0 && center[1] > 45.0,
            "箭头要从撞上的那块出发：{center:?}"
        );
        assert!(
            occ.conflict_center(&[]).is_none(),
            "没有冲突点就没有起点（调用方退回整体框）"
        );
    }

    /// **塔可以贴边摆**：自动摆塔与碰撞检测共用 `placement_bed`（打印范围本身），
    /// `edgeZone` 不再往里收，原位贴边时保持贴边不动。
    #[test]
    fn a_tower_can_sit_against_the_border() {
        let mut ir = tower_ir();
        ir.machine.machine_type = "A1".to_owned();
        ir.wiping.wiper_x = 0.0;
        ir.wiping.wiper_y = 0.0;
        let bed = Box4 {
            x_min: 0.0,
            x_max: 256.0,
            y_min: 0.0,
            y_max: 256.0,
        };
        let at = auto_tower_position(&ir, &bed, &Occupancy::new(&bed, 2.0), &[], 0.0)
            .expect("空板摆得下");
        assert!(
            (at[0] - 0.0).abs() < 1e-9 && (at[1] - 0.0).abs() < 1e-9,
            "贴边的原位应当保留：{at:?}"
        );
    }

    /// 塔在打印范围内贴边（0,0）不报冲突；塔框超出打印范围仍报 `forbidden` 并给出推回量。
    #[test]
    fn a_tower_on_the_border_is_allowed_but_out_of_bed_is_pushed_inward() {
        let mut ir = tower_ir();
        ir.machine.machine_type = "A1".to_owned();
        ir.wiping.wiper_x = 0.0;
        ir.wiping.wiper_y = 0.0;
        let ok = detect_tower_collision(&lines(&["G1 X200 Y200 E0.5"]), &ir);
        assert!(!ok.has_collision, "贴边但仍整块在打印范围内，不该报冲突");

        ir.wiping.wiper_x = -1.0;
        let bad = detect_tower_collision(&lines(&["G1 X200 Y200 E0.5"]), &ir);
        assert!(bad.has_collision, "塔框出界要报出来");
        assert_eq!(bad.conflict_count, 1);
        let facts = bad.facts(&ir);
        assert_eq!(facts.kind, "forbidden");
        assert!(facts.required_move_x > 0.0, "要往里推：{}", facts.required_move_x);
    }

    /// 板子被模型占满 ⇒ 摆不下 ⇒ 明确说"没有"（由上层改口让用户自己动手）。
    #[test]
    fn relocation_gives_up_when_the_plate_has_no_room() {
        let ir = tower_ir();
        let bed = Box4 {
            x_min: 0.0,
            x_max: 256.0,
            y_min: 0.0,
            y_max: 256.0,
        };
        let occ = solid(&bed, 0.0, 256.0, 0.0, 256.0);
        assert!(auto_tower_position(&ir, &bed, &occ, &[], 0.0).is_none());
    }

    /// 禁区里不许摆 —— 自动摆出来的位置若落在禁区，等于把"塔在禁区"这个错换了个地方犯。
    #[test]
    fn relocation_skips_forbidden_zones() {
        let ir = tower_ir();
        let bed = Box4 {
            x_min: 0.0,
            x_max: 256.0,
            y_min: 0.0,
            y_max: 256.0,
        };
        let occ = solid(&bed, 0.0, 60.0, 0.0, 60.0);
        /* 下半张板全是禁区 */
        let zone = vec![
            vec![0.0, 0.0],
            vec![256.0, 0.0],
            vec![256.0, 60.0],
            vec![0.0, 60.0],
        ];
        let at = auto_tower_position(&ir, &bed, &occ, std::slice::from_ref(&zone), 0.0)
            .expect("上半区还有地方");
        assert!(at[1] >= 60.0, "禁区里不能摆：{at:?}");
    }

    /// **斜肋外墙的底座随高度变大**（2026-10-18 作者真机：「挪动后的还是碰撞了，
    /// 因为斜肋外墙随着高度会变大，下面会比较大」）。
    ///
    /// 碰撞框（也就自动摆塔的候选框）必须按**这一趟的塔高**算：高塔比矮塔宽。
    #[test]
    fn a_tall_rib_tower_gets_a_wider_footprint() {
        let mut ir = tower_ir();
        ir.wiping.outer_structure = "rib".to_owned();
        let low = calculate_tower_collision_bbox(&ir, 0.0);
        let tall = calculate_tower_collision_bbox(&ir, 240.0);
        assert!(
            tall.x_max - tall.x_min > (low.x_max - low.x_min) + 0.5,
            "高塔的框必须更宽：矮 {:?} / 高 {:?}",
            low.x_max - low.x_min,
            tall.x_max - tall.x_min
        );
    }

    /// 塔高从 gcode 里最高的那个 Z 读出来（读不到 ⇒ 0，退回旧行为）。
    #[test]
    fn the_tower_height_is_the_tallest_z() {
        let content = lines(&[
            "G1 X10 Y10 E0.2",
            "G1 Z0.2",
            "G1 Z12.4 ; 半截",
            "G0 Z48.6 ; 跳空",
            "G1 Z3.0",
        ]);
        assert_eq!(max_z_of(&content), 48.6);
        assert_eq!(max_z_of(&lines(&["G1 X1 Y1 E0.1"])), 0.0);
    }

    /// 禁区命中：塔多边形与 ForbiddenZones 相交 → Forbidden 类型 + MTV 位移。
    #[test]
    fn forbidden_zone_collision() {
        let mut ir = tower_ir();
        ir.machine.forbidden_zones = vec![vec![
            vec![22.0, 22.0],
            vec![60.0, 22.0],
            vec![60.0, 60.0],
            vec![22.0, 60.0],
        ]];
        let content = lines(&["G1 X200 Y200 E0.5"]);
        let r = detect_tower_collision(&content, &ir);
        assert!(r.has_collision);
        assert_eq!(r.collision_type, CollisionType::Forbidden);
        assert_eq!(r.direction_cn, "擦料塔位置落在机型额外禁区内");
    }
}
