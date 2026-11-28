//! 塔片 Z 规划：塔**自己**的连续构建计划。
//!
//! 输入只有三样：上一片打到的 Z、这一层的层顶、片高的上下限。输出是一串塔片。
//! 模型只负责"报高度"（`; Z_HEIGHT:` 那一条全局层序列，多对象时已经是并集），
//! 塔自己决定怎么长上去 —— 不跟随某一个模型，也不让某个模型的层高直接当片高。
//!
//! 两条边界来自真机反馈：
//! - 一片最多 [`Bounds::max`]（`0.7 × 喷嘴`，0.4 → 0.28）：差值超过它就拆成几片，
//!   绝不把 0.4 当一片打出来（那样会把塔片拉虚、层间留缝）。拆出来的中间片
//!   **不必对应任何模型层**，它只是塔自己往上长的台阶。
//! - 一片最少 [`Bounds::min`]（`0.2 × 喷嘴`，0.4 → 0.08）：差值不到它就并到下一层。
//!   可变层高里 0.067 那种细层如果各打一片，全是起停开销，塔也不会更结实。
//!
//! 规划是**贪心**的，不需要预读下一层：并掉的细层留下的差值可能超过上限，
//! 那时候再拆 —— 一样不留缝。

/// 塔片之间最小的 Z 增量：小于它就算同一片（浮点伪影）。
pub const SLICE_EPS: f64 = 1e-6;
/// 最后一次涂胶的层顶与模型层顶的比较容差。
///
/// `;MKP_BEGIN paint` 的 z 按 3 位小数印，与 `; Z_HEIGHT:` 原文最多差 5e-4；
/// 取 1e-3 只吃掉这点印刷误差，远小于任何真实层高。
pub const GLUE_STOP_EPS: f64 = 1e-3;
/// 一层最多拆几片：再厚也不会把塔打成一摞几十片。
pub const MAX_SLICES_PER_LAYER: i64 = 32;

/// 片高的上下限（mm），由喷嘴直径决定。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: f64,
    pub max: f64,
}

impl Bounds {
    /// 上下限夹一遍：配置坏了也不除零、不产生负片高。
    fn sanitized(self) -> Self {
        let max = if self.max > SLICE_EPS {
            self.max
        } else {
            SLICE_EPS
        };
        let min = if self.min > SLICE_EPS {
            self.min.min(max)
        } else {
            SLICE_EPS
        };
        Self { min, max }
    }
}

/// 一片塔：落在哪个 Z、这一片打多厚。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TowerSlice {
    pub z: f64,
    pub height: f64,
}

/// 从 `from_z` 长到 `to_z` 要打哪几片。
///
/// `must_reach` 为真时（最后一层）即使差值不到下限也照打 —— 塔必须跟到件顶。
pub fn plan_layer(from_z: f64, to_z: f64, bounds: Bounds, must_reach: bool) -> Vec<TowerSlice> {
    let bounds = bounds.sanitized();
    let grow = to_z - from_z;
    if grow <= SLICE_EPS {
        return Vec::new();
    }
    // 细层：并到下一层（下一片会把这一段一起打满，所以不会留缝）。
    if grow + SLICE_EPS < bounds.min && !must_reach {
        return Vec::new();
    }
    let n = ((grow / bounds.max).ceil() as i64).clamp(1, MAX_SLICES_PER_LAYER);
    let height = grow / n as f64;
    (1..=n)
        .map(|k| TowerSlice {
            // 末片落在层顶（用原值，不用累加值）：塔片的 Z 要跟切片器自己那个数对上。
            z: if k == n {
                to_z
            } else {
                from_z + height * k as f64
            },
            height,
        })
        .collect()
}

/// 整条层序列折出来的塔片（判据用）：把 [`plan_layer`] 一层层接下去。
pub fn plan_sequence(layer_zs: &[f64], start_z: f64, bounds: Bounds) -> Vec<TowerSlice> {
    let mut out = Vec::new();
    let mut z = start_z;
    for (i, &layer_z) in layer_zs.iter().enumerate() {
        let must_reach = i + 1 == layer_zs.len();
        let slices = plan_layer(z, layer_z, bounds, must_reach);
        if let Some(last) = slices.last() {
            z = last.z;
        }
        out.extend(slices);
    }
    out
}

/// 收敛式合片：远处按 `bounds.max`（0.7 × 喷嘴）粗打，临近涂胶层逐级收口。
///
/// 塔只在换笔那一串里出场，所以两件事是同一件：**没有涂胶的区间可以把塔打粗**，
/// 但**每个涂胶层的塔顶必须正好落在该层层顶** —— 喷嘴要在同一个高度上落笔、
/// 涂胶、收笔、打塔。于是片高按「离下一次涂胶还有多远」现算：
///
/// - 还差三片以上：按 `bounds.max` 打，攒够一片才出（余量顺延到下一层）。
/// - 三片以内：把余量**均分**成 n 片，`n = ceil(余量 / 上限)`。
///   均分保证单调下降（`0.28 → 0.24 → 0.24 → …`），不会出现 `0.28` 直接跳
///   `0.08` 的断层，也不会在收口时挤出一片 0.02 的薄纸。
/// - 本层就是涂胶层：补满到层顶，一次落齐（差值超上限时才按上限拆）。
///
/// 出片前要求「本层推进量 ≥ 片高」，所以 `slice.z <= to_z` 恒成立：
/// **塔顶永远不会高于当前模型层顶**，喷嘴不会在高于模型的 Z 上打塔。
///
/// 片高与实际 Z 差同源（见 [`plan_layer`] 那段红线），这里给出 `height`
/// 就是 `z - 上一片 z`，调用方不许再按名义层高另算一遍。
///
/// `glue_z` 是塔顶之后最近的一个涂胶层顶（`None` = 后面没有涂胶）。
pub fn plan_converge(
    from_z: f64,
    to_z: f64,
    glue_z: Option<f64>,
    is_glue_layer: bool,
    bounds: Bounds,
) -> Vec<TowerSlice> {
    let bounds = bounds.sanitized();
    let grow = to_z - from_z;
    if grow <= SLICE_EPS {
        return Vec::new();
    }
    // 涂胶层：必须落在层顶。差值超过一片的上限时按上限均分（物理上打不了更厚的一片）。
    if is_glue_layer {
        return plan_layer(from_z, to_z, bounds, true);
    }
    let step = converge_step(from_z, glue_z, bounds);
    if grow + SLICE_EPS < step {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut z = from_z;
    while to_z - z + SLICE_EPS >= step && out.len() < MAX_SLICES_PER_LAYER as usize {
        z += step;
        out.push(TowerSlice { z, height: step });
    }
    out
}

/// 下一片该多厚：离涂胶层远就吃满上限，近了就均分余量。
fn converge_step(from_z: f64, glue_z: Option<f64>, bounds: Bounds) -> f64 {
    let sum = bounds.max;
    let Some(glue) = glue_z else {
        return sum;
    };
    let rem = glue - from_z;
    if rem <= SLICE_EPS {
        // 塔顶已经贴到（或越过）这个涂胶顶：按最小片高跟住，别倒着走。
        return bounds.min;
    }
    if rem > CONVERGE_SLICES * sum {
        return sum;
    }
    let n = (rem / sum).ceil().clamp(1.0, CONVERGE_SLICES);
    rem / n
}

/// 提前几片开始收口：三片够把 `0.28` 压到 `0.2` 附近而不出现断层。
///
/// 再往前收，塔会长期比模型矮一大截；再往后收，最后一片会过薄。
pub const CONVERGE_SLICES: f64 = 3.0;

/// 这一层还出不出塔片。
///
/// 塔只服务涂胶与换笔：最后一次涂胶的「落笔 → 涂胶 → 收笔 → 打塔」走完，
/// 后面没有换笔，塔就停在那一片。`last_glue_z = None`（整份没有涂胶）⇒ 照旧出片。
///
/// 所以塔比模型矮是**常态而不是缺陷**：塔的高度只由 MKP 自己的换笔序列决定，
/// 与模型打到哪里无关（模型 22.44mm、塔只到 6.44mm 也可能是对的）。
///
/// 「塔内那些空驶」就是擦嘴动作本身（`; WIPE_START` / `; WIPE_END` 段与塔内跨段），
/// 每出一片都有；外鞘只是额外那一圈，不能拿它有没有生成来判断擦没擦。
pub fn prints_at_layer(last_glue_z: Option<f64>, layer_top_z: f64) -> bool {
    match last_glue_z {
        None => true,
        Some(z) => layer_top_z <= z + GLUE_STOP_EPS,
    }
}

/// 这一层是不是最后涂胶层：差得再少也要出片，把塔补满到层顶。
pub fn must_reach_at(last_glue_z: Option<f64>, layer_top_z: f64) -> bool {
    last_glue_z.is_some_and(|z| (layer_top_z - z).abs() <= GLUE_STOP_EPS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0.4 喷嘴：上限 0.28、下限 0.08。
    const B: Bounds = Bounds {
        min: 0.08,
        max: 0.28,
    };

    fn heights(slices: &[TowerSlice]) -> Vec<f64> {
        slices
            .iter()
            .map(|s| (s.height * 1000.0).round() / 1000.0)
            .collect()
    }

    /// 判据的公共部分：片高都在 [min, max]、Z 严格递增、末片落顶、薄片不出现。
    fn assert_invariants(slices: &[TowerSlice], start_z: f64, top_z: f64) {
        assert!(!slices.is_empty(), "塔从起点到件顶必须至少有一片");
        let mut prev = start_z;
        for (i, s) in slices.iter().enumerate() {
            assert!(
                s.height <= B.max + 1e-9,
                "第 {i} 片高 {} 超过上限 {}",
                s.height,
                B.max
            );
            // 末片的余量可以低于下限（塔必须跟到件顶），其余各片不许。
            if i + 1 < slices.len() {
                assert!(
                    s.height >= B.min - 1e-9,
                    "第 {i} 片高 {} 低于下限 {}",
                    s.height,
                    B.min
                );
            }
            assert!(
                s.z > prev + 1e-9,
                "第 {i} 片 Z {} 没有高于上一片 {prev}",
                s.z
            );
            // 每一片都必须与上一片相接：Z 差就是它自己声明的高度。
            assert!(
                (s.z - prev - s.height).abs() <= 1e-6,
                "第 {i} 片声明 {} 但 Z 差是 {}",
                s.height,
                s.z - prev
            );
            prev = s.z;
        }
        assert!(
            (prev - top_z).abs() <= 1e-6,
            "塔顶 {prev} 没有到件顶 {top_z}"
        );
    }

    /// ① 固定 0.2 层：一层一片，片高 0.2，塔跟到顶。
    #[test]
    fn fixed_layers_give_one_slice_each() {
        let zs: Vec<f64> = (1..=10).map(|i| 0.2 * i as f64).collect();
        let slices = plan_sequence(&zs, 0.0, B);
        assert_eq!(slices.len(), zs.len());
        assert!(heights(&slices).iter().all(|h| (h - 0.2).abs() < 1e-9));
        assert_invariants(&slices, 0.0, 2.0);
    }

    /// ② 有一层 0.4（比上限厚）：拆成两片 0.2，中间那片不在层顶。
    #[test]
    fn a_layer_thicker_than_the_cap_is_split() {
        let slices = plan_layer(0.2, 0.6, B, false);
        assert_eq!(slices.len(), 2);
        assert!((slices[0].z - 0.4).abs() < 1e-9, "中间补片落在 0.4");
        assert!((slices[1].z - 0.6).abs() < 1e-9, "末片必须落在层顶");
        assert!(heights(&slices).iter().all(|h| (h - 0.2).abs() < 1e-9));
    }

    /// ③ 0.45 的台阶：拆两片 0.225（两片一样厚，不留 0.28+0.17 那种尾巴）。
    #[test]
    fn an_odd_step_splits_evenly() {
        let slices = plan_layer(0.0, 0.45, B, false);
        assert_eq!(slices.len(), 2);
        assert!(heights(&slices).iter().all(|h| (h - 0.225).abs() < 1e-9));
        assert!((slices[1].z - 0.45).abs() < 1e-9);
    }

    /// ④ 细层区（0.05 一层）：并到下一层，不出薄片，也不留缝。
    #[test]
    fn thin_layers_are_merged_into_the_next_one() {
        // 0.05 太薄（< 0.08）⇒ 并掉；0.10 够一片就出；0.15 再薄掉；
        // 最后 0.30 从 0.10 一次补 0.20 —— 四层出两片。
        let zs = vec![0.05, 0.10, 0.15, 0.30];
        let slices = plan_sequence(&zs, 0.0, B);
        assert_eq!(slices.len(), 2, "四层细层应当并成两片：{slices:?}");
        assert!((slices[0].height - 0.10).abs() < 1e-9);
        assert!((slices[1].height - 0.20).abs() < 1e-9);
        assert!((slices[1].z - 0.30).abs() < 1e-9, "末片落在件顶");
    }

    /// ⑤ 细层并完超上限：照样拆开，不留缝。
    #[test]
    fn merging_thin_layers_never_exceeds_the_cap() {
        // 0.04 × 7 = 0.28，再来一层 0.04 ⇒ 攒到 0.32 必须拆
        let zs: Vec<f64> = (1..=8).map(|i| 0.04 * i as f64).collect();
        let slices = plan_sequence(&zs, 0.0, B);
        assert_invariants(&slices, 0.0, 0.32);
    }

    /// ⑥ 多个模型各用不同可变层高：内核读到的是并集，序列不规则（0.16/0.08/0.20 混着）。
    #[test]
    fn a_merged_multi_model_sequence_stays_continuous() {
        let zs = vec![
            0.16, 0.24, 0.40, 0.56, 0.72, 0.80, 0.96, 1.12, 1.20, 1.36, 1.52, 1.60, 1.76,
        ];
        let slices = plan_sequence(&zs, 0.0, B);
        assert_invariants(&slices, 0.0, 1.76);
        assert!(
            slices.iter().all(|s| s.height >= B.min - 1e-9),
            "并集里 0.08 的细层不该单独成片：{:?}",
            heights(&slices)
        );
    }

    /// ⑦ 最后一层差一点点：薄也要打，塔必须跟到件顶。
    #[test]
    fn the_last_layer_is_always_reached() {
        let slices = plan_layer(0.20, 0.24, B, true);
        assert_eq!(slices.len(), 1);
        assert!((slices[0].z - 0.24).abs() < 1e-9);
        // 不是最后一层时同样的差值会被并掉。
        assert!(plan_layer(0.20, 0.24, B, false).is_empty());
    }

    /// ⑧ 回退/同高的层（浮点伪影、并集里的重复 Z）不出片，也不产生负片高。
    #[test]
    fn repeated_or_backwards_z_is_ignored() {
        assert!(plan_layer(0.4, 0.4, B, true).is_empty());
        assert!(plan_layer(0.4, 0.3, B, true).is_empty());
    }

    /// ⑨ 上下限写反或为 0：不除零、不 panic，仍按能打的范围切。
    #[test]
    fn broken_bounds_do_not_panic() {
        let odd = Bounds { min: 0.5, max: 0.1 };
        let slices = plan_layer(0.0, 0.3, odd, false);
        assert!(!slices.is_empty());
        assert!(
            slices
                .iter()
                .all(|s| s.height.is_finite() && s.height > 0.0)
        );
    }

    /// ⑩ 塔停在最后一次涂胶层：那一层照出片并补满，往上不再出片；没涂胶就照旧。
    #[test]
    fn the_tower_stops_after_the_last_glue_layer() {
        // 最后一次涂胶在第 6.52 层顶。
        assert!(prints_at_layer(Some(6.52), 6.52));
        assert!(prints_at_layer(Some(6.52), 6.5204));
        assert!(!prints_at_layer(Some(6.52), 6.6));

        // 没有涂胶：每一层都出片。
        assert!(prints_at_layer(None, 22.44));

        // 最后涂胶层要补满（哪怕本层差值小于片高下限）。
        assert!(must_reach_at(Some(6.52), 6.52));
        assert!(must_reach_at(Some(6.52), 6.5204));
        assert!(!must_reach_at(Some(6.52), 6.44));
        let slices = plan_layer(6.44, 6.52, B, must_reach_at(Some(6.52), 6.52));
        assert_eq!(slices.len(), 1);
        assert!((slices[0].z - 6.52).abs() < 1e-9);
        // 不是最后涂胶层时，0.05 这种细层会被并掉（等下一层一起打）。
        assert!(plan_layer(6.47, 6.52, B, must_reach_at(Some(6.52), 6.47)).is_empty());
    }

    // —— plan_converge：远处粗打、临近涂胶层均分收口 ——

    /// 跑一整条层序列，返回每次出片的 (z, height)。
    fn converge_run(layer_zs: &[f64], start_z: f64, glue_zs: &[f64]) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let mut z = start_z;
        for &top in layer_zs {
            let next_glue = glue_zs.iter().copied().find(|&g| g > z + SLICE_EPS);
            let is_glue = glue_zs.iter().any(|&g| (g - top).abs() <= 1e-3);
            for s in plan_converge(z, top, next_glue, is_glue, B) {
                out.push((s.z, s.height));
                z = s.z;
            }
        }
        out
    }

    /// ⑪ 远处吃满上限：离涂胶还早时按 0.28 一片。
    #[test]
    fn converge_uses_the_cap_when_far_from_glue() {
        // 0.2 层高，涂胶在 2.0 —— 前几层都该按 0.28 打。
        let zs: Vec<f64> = (1..=10).map(|i| 0.2 * i as f64).collect();
        let got = converge_run(&zs, 0.2, &[2.0]);
        assert!(!got.is_empty());
        let first = got[0].1;
        assert!(
            (first - 0.28).abs() < 1e-9,
            "远处应当满片 0.28，实际 {first}"
        );
    }

    /// ⑫ 收口：临近涂胶层时片高单调下降，末片正好落在涂胶层顶。
    #[test]
    fn converge_lands_on_the_glue_layer() {
        // 0.2 层高，涂胶在第 5 层 1.0。
        let zs: Vec<f64> = (1..=6).map(|i| 0.2 * i as f64).collect();
        let got = converge_run(&zs, 0.2, &[1.0]);
        let heights: Vec<f64> = got
            .iter()
            .map(|(_, h)| (h * 1000.0).round() / 1000.0)
            .collect();
        // 单调不增（0.28 → 0.267 → 0.267 → 0.267 → 0.2）
        for w in heights.windows(2) {
            assert!(w[1] <= w[0] + 1e-9, "片高不该回升：{heights:?}");
        }
        let landed = got.iter().any(|(z, _)| (z - 1.0).abs() < 1e-6);
        assert!(landed, "必须正好落在涂胶层顶 1.0，实际 {got:?}");
        // 收口片不比上限薄太多，也不出现薄纸
        assert!(
            heights.iter().all(|h| *h >= B.min - 1e-9),
            "不该出现低于下限的薄片：{heights:?}"
        );
    }

    /// ⑬ 连续涂胶层：每层跟随层高，不再粗打。
    #[test]
    fn converge_follows_layer_height_between_adjacent_glue_layers() {
        let zs: Vec<f64> = (1..=6).map(|i| 0.2 * i as f64).collect();
        let glue = [0.8, 1.0, 1.2];
        let got = converge_run(&zs, 0.2, &glue);
        let tail: Vec<f64> = got
            .iter()
            .filter(|(z, _)| *z > 0.79)
            .map(|(_, h)| (h * 1000.0).round() / 1000.0)
            .collect();
        assert!(
            tail.iter().all(|h| (*h - 0.2).abs() < 1e-6),
            "连续涂胶应当每层 0.2 跟随：{tail:?}"
        );
    }

    /// ⑭ 0.08 层高：稀疏涂胶时先攒后收，不会出现 0.28 → 0.08 的断层。
    #[test]
    fn converge_no_cliff_on_thin_layers() {
        let zs: Vec<f64> = (1..=40).map(|i| 0.2 + 0.08 * i as f64).collect();
        let got = converge_run(&zs, 0.2, &[1.0, 2.0, 3.0]);
        let heights: Vec<f64> = got
            .iter()
            .map(|(_, h)| (h * 1000.0).round() / 1000.0)
            .collect();
        for w in heights.windows(2) {
            assert!(
                (w[0] - w[1]).abs() <= 0.06,
                "相邻两片落差过大（{} → {}）：{heights:?}",
                w[0],
                w[1]
            );
        }
        for g in [1.0, 2.0, 3.0] {
            assert!(
                got.iter().any(|(z, _)| (z - g).abs() < 1e-6),
                "涂胶层顶 {g} 必须齐平"
            );
        }
    }

    /// ⑮ 不变量：塔顶永远不高于当层层顶、片高不超过上限、片片首尾相接。
    #[test]
    fn converge_never_overshoots_the_layer_top() {
        let zs: Vec<f64> = (1..=30).map(|i| 0.2 + 0.08 * i as f64).collect();
        let glue = [0.52, 0.76, 1.4, 2.2];
        let mut z = 0.2;
        for &top in &zs {
            let next_glue = glue.iter().copied().find(|&g| g > z + SLICE_EPS);
            let is_glue = glue.iter().any(|&g| (g - top).abs() <= 1e-3);
            for s in plan_converge(z, top, next_glue, is_glue, B) {
                assert!(
                    (s.z - z - s.height).abs() <= 1e-6,
                    "片高与真实 Z 差不一致：z={} prev={} h={}",
                    s.z,
                    z,
                    s.height
                );
                assert!(s.height <= B.max + 1e-9, "片高超过上限：{}", s.height);
                assert!(s.z <= top + 1e-6, "塔顶 {} 高过层顶 {}", s.z, top);
                z = s.z;
            }
        }
    }

    /// ⑯ 没有涂胶（`glue_z = None`）：整条序列都按上限粗打。
    #[test]
    fn converge_without_glue_always_uses_the_cap() {
        let zs: Vec<f64> = (1..=10).map(|i| 0.2 * i as f64).collect();
        let got = converge_run(&zs, 0.2, &[]);
        assert!(
            got.iter().all(|(_, h)| (h - 0.28).abs() < 1e-9),
            "没有涂胶时应当恒为上限：{got:?}"
        );
    }

    /// ⑰ 涂胶层上出现大台阶：按上限拆几片，末片仍落在层顶。
    #[test]
    fn converge_splits_a_tall_glue_step() {
        let slices = plan_converge(0.0, 0.8, Some(0.8), true, B);
        assert_eq!(slices.len(), 3);
        assert!((slices[2].z - 0.8).abs() < 1e-9);
        assert!(slices.iter().all(|s| s.height <= B.max + 1e-9));
    }

    /// ⑱ 真机回归：0.08 层高、78 层、涂胶点就是那份 deepfish 的分布。
    ///
    /// 改之前：78 层 = 78 片（每片 0.08）。改之后：涂胶密集段逐层跟随、空档合片，
    /// 片数应当明显下降，但每一个涂胶层顶都仍然精确落在那里。
    #[test]
    #[allow(clippy::approx_constant)] // 6.28 是个真实层顶，不是 TAU
    fn converge_on_a_real_008_layer_sequence() {
        // 层顶：0.2 起，每层 0.08。
        let zs: Vec<f64> = (0..78).map(|i| 0.2 + 0.08 * (i + 1) as f64).collect();
        // `;MKP_BEGIN paint … z=` 的实际取值（同一层重复的出现过，去重后升序）。
        let glue = [
            0.52, 0.6, 0.68, 0.84, 1.0, 2.2, 2.81333, 3.0, 3.08, 3.16, 3.24, 3.76, 4.24, 4.44,
            4.76, 5.0, 5.24, 5.4, 5.48, 5.56, 5.8, 5.96, 6.28, 6.36, 6.44,
        ];
        let got = converge_run(&zs, 0.2, &glue);

        // 合片生效：不再是 78 片。
        assert!(
            got.len() < 78 * 4 / 5,
            "合片应当明显减少片数，实际 {} 片",
            got.len()
        );
        // 每个涂胶层顶都齐平。
        for g in glue {
            assert!(
                got.iter().any(|(z, _)| (z - g).abs() < 1e-6),
                "涂胶层顶 {g} 没有齐平"
            );
        }
        // 片高不超过上限、相邻落差不超过上限的一半（不给收口留断层）。
        let heights: Vec<f64> = got.iter().map(|(_, h)| *h).collect();
        assert!(heights.iter().all(|h| *h <= B.max + 1e-9));
        // 只钉「往下收」的方向：涂胶层之后重新吃满上限是设计（不是断层）。
        for w in heights.windows(2) {
            if w[1] < w[0] {
                assert!(
                    w[0] - w[1] <= B.max / 2.0 + 1e-9,
                    "收口出现断层：{} → {}",
                    w[0],
                    w[1]
                );
            }
        }
        eprintln!(
            "0.08 序列：78 层 → {} 片，最高 {} 片高",
            got.len(),
            heights.iter().cloned().fold(0.0_f64, f64::max)
        );
    }
}
