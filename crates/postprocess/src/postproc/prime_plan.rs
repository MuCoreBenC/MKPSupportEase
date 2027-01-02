//! 塔上润笔排程：触发事件表与 4 个象限的均匀随机轮换。
//!
//! 触发事件在 pass1 发射涂胶块时登记（只有真正触发塔上润笔的涂胶块才登记），
//! 随 [`crate::postproc::pass1::Pass1Output`] 交给 pass2；pass2 用事件表决定
//! 提前几层在哪一个象限打印准备垫，以及换笔后在哪个象限按蹭。
//!
//! 象限轮换：每 4 次触发为一个周期，每个周期把 4 个格子洗牌后各用一次；
//! 洗牌种子来自输入 G-code 全文的 FNV-1a 64 位哈希，同一输入结果可复现。

/// 准备垫分布的象限数。
pub const QUADRANTS: usize = 4;

/// 一次塔上润笔触发事件。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TowerPrimeEvent {
    /// 触发涂胶块所在模型层序号（与 pass2 的 `layer_seq` 同口径，0 起）。
    pub trigger_layer: usize,
    /// 触发涂胶块所在层顶 Z。
    pub trigger_z: f64,
    /// 准备垫与按蹭所在的象限：0=左下 1=右下 2=右上 3=左上。
    pub quadrant: u8,
}

/// pass1 侧的事件登记器：保存事件表并按周期洗牌分配象限。
#[derive(Debug, Clone)]
pub struct PrimePlan {
    seed: u64,
    cycle: usize,
    cycle_order: [u8; QUADRANTS],
    events: Vec<TowerPrimeEvent>,
}

impl PrimePlan {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            cycle: usize::MAX,
            cycle_order: [0, 1, 2, 3],
            events: Vec::new(),
        }
    }

    /// 登记一次触发，返回分配到的象限。
    pub fn register(&mut self, trigger_layer: usize, trigger_z: f64) -> u8 {
        let idx = self.events.len();
        let cycle = idx / QUADRANTS;
        if cycle != self.cycle {
            self.cycle_order = shuffled_cycle(self.seed, cycle);
            self.cycle = cycle;
        }
        let quadrant = self.cycle_order[idx % QUADRANTS];
        self.events.push(TowerPrimeEvent {
            trigger_layer,
            trigger_z,
            quadrant,
        });
        quadrant
    }

    pub fn events(&self) -> &[TowerPrimeEvent] {
        &self.events
    }

    pub fn into_events(self) -> Vec<TowerPrimeEvent> {
        self.events
    }
}

/// 输入 G-code 全文的 64 位 FNV-1a 种子（含换行，行序敏感）。
pub fn content_seed(lines: &[String]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x100_0000_01b3;
    let mut h = OFFSET;
    for line in lines {
        for &b in line.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(PRIME);
        }
        h ^= u64::from(b'\n');
        h = h.wrapping_mul(PRIME);
    }
    h
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// 第 `cycle` 个周期的象限顺序：Fisher-Yates 洗牌，每周期四格各出现一次。
fn shuffled_cycle(seed: u64, cycle: usize) -> [u8; QUADRANTS] {
    let mut state = seed ^ (cycle as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut order = [0u8, 1, 2, 3];
    for i in (1..QUADRANTS).rev() {
        let j = (splitmix64(&mut state) % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
    order
}

/// 塔上润笔是否可用：开了擦料塔且是十字模板（切片器式塔没有 4 个格子）。
pub(crate) fn tower_prime_available(ir: &crate::ir::Ir) -> bool {
    ir.tower.use_towers
        && crate::postproc::tower::TowerStyle::from_ir(&ir.tower.tower_style)
            == crate::postproc::tower::TowerStyle::Cross
        && !ir.safety.is_calibration_mode
}

/// 当前层是否落在某个触发事件的提前窗口内。
///
/// 窗口是触发层之前的 `advance` 层（不含触发层本身）；有多个事件重叠时取最近的
/// 下一次触发。返回事件与是否加密（窗口最后两层，即离触发层不超过 2 层）。
pub fn pad_target_for_layer(
    events: &[TowerPrimeEvent],
    layer_seq: usize,
    advance: usize,
) -> Option<(&TowerPrimeEvent, bool)> {
    if advance == 0 {
        return None;
    }
    events
        .iter()
        .filter(|ev| {
            ev.trigger_layer > layer_seq && ev.trigger_layer - layer_seq <= advance
        })
        .min_by_key(|ev| ev.trigger_layer)
        .map(|ev| (ev, ev.trigger_layer - layer_seq <= 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_is_stable_and_content_sensitive() {
        let a = vec!["G1 X0 Y0".to_string(), "G1 X1 Y1".to_string()];
        let b = vec!["G1 X0 Y0".to_string(), "G1 X1 Y2".to_string()];
        assert_eq!(content_seed(&a), content_seed(&a));
        assert_ne!(content_seed(&a), content_seed(&b));
    }

    #[test]
    fn every_cycle_uses_all_quadrants_once_and_reproducible() {
        let a = {
            let mut plan = PrimePlan::new(12345);
            (0..12).map(|i| plan.register(i, i as f64)).collect::<Vec<_>>()
        };
        let b = {
            let mut plan = PrimePlan::new(12345);
            (0..12).map(|i| plan.register(i, i as f64)).collect::<Vec<_>>()
        };
        assert_eq!(a, b, "同种子同输入必须可复现");
        for chunk in a.chunks(QUADRANTS) {
            let mut sorted = chunk.to_vec();
            sorted.sort_unstable();
            assert_eq!(sorted, vec![0, 1, 2, 3], "每个周期四格各用一次");
        }
    }

    #[test]
    fn pad_window_and_dense_marks() {
        let mut plan = PrimePlan::new(7);
        let q = plan.register(30, 6.0);
        let events = plan.events();
        assert!(pad_target_for_layer(events, 24, 5).is_none());
        let (ev, dense) = pad_target_for_layer(events, 25, 5).expect("窗口起点");
        assert_eq!(ev.quadrant, q);
        assert!(!dense, "窗口前两片不加密");
        let (_, dense) = pad_target_for_layer(events, 27, 5).unwrap();
        assert!(!dense, "离触发 3 层仍不加密");
        let (_, dense) = pad_target_for_layer(events, 28, 5).unwrap();
        assert!(dense, "倒数第二层加密");
        let (_, dense) = pad_target_for_layer(events, 29, 5).unwrap();
        assert!(dense, "倒数第一层加密");
        assert!(pad_target_for_layer(events, 30, 5).is_none(), "触发层本身不出准备垫");
    }

    #[test]
    fn overlapping_windows_pick_nearest_trigger() {
        let mut plan = PrimePlan::new(1);
        plan.register(30, 6.0);
        plan.register(33, 6.6);
        let events = plan.events();
        let (ev, _) = pad_target_for_layer(events, 28, 5).unwrap();
        assert_eq!(ev.trigger_layer, 30);
    }
}
