//! 支撑面面片（face patch）：同一支撑面层里连成一片的支撑材料。
//!
//! 接触区裁剪会把同一条支撑线（或同一张支撑面）切成若干短段 —— 例如多层支撑面
//! 下层被裁掉后，剩下的 12 条支撑界面竖线各自成段。它们在几何上不相连，但底下的
//! 支撑面其实是**同一片**。这里把同一层支撑材料胶囊按「端到端 / 线间重叠」做连通分量，
//! 给出面片归属；发射端用它做面片优先的分组与同面连续（少抬笔），lab 用同一口径标识。
//!
//! 口径：
//! - 输入是 `ContactIndex` 支撑面层的 `support` 胶囊（G1 与 G2/G3 弦胶囊都在里面）；
//! - 两胶囊中心线距离 ≤ `单侧半宽 + 半宽 + LINK_EPS_MM` 判为相连（并排支撑线中心距
//!   0.377mm、半宽各 0.21 ⇒ 0.42 的接触带，自然连成一面）；
//! - 连通结果按最小胶囊下标顺序编号（0 起），确定可复现。

use std::collections::HashMap;

use super::contact_region::{Capsule, ContactIndex};

/// 同面判据的额外容差（mm）：浮点误差与打印网格的细缝。
const LINK_EPS_MM: f64 = 0.08;
/// 空间索引格子边长（mm）。
const GRID_CELL_MM: f64 = 2.0;
/// 点查询容差（mm）：段上的采样点落在支撑线附近即可归面。
const QUERY_PAD_MM: f64 = 0.25;
/// 段归属采样步长（mm）。
const SAMPLE_MM: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FacePatch {
    pub(crate) id: usize,
    pub(crate) bbox: (f64, f64, f64, f64),
}

pub(crate) struct FaceMap {
    #[allow(dead_code)]
    patches: Vec<FacePatch>,
    capsules: Vec<Capsule>,
    capsule_face: Vec<usize>,
    grid: HashMap<(i32, i32), Vec<usize>>,
}

impl FaceMap {
    /// 用支撑面层的支撑胶囊建面片；没有支撑胶囊返回 `None`。
    pub(crate) fn build(index: &ContactIndex, support_z: f64) -> Option<Self> {
        let caps = index.support_capsules(support_z)?;
        Self::from_capsules(caps)
    }

    pub(crate) fn from_capsules(caps: &[Capsule]) -> Option<Self> {
        if caps.is_empty() {
            return None;
        }
        let n = caps.len();
        let max_half = caps.iter().map(|c| c.half_width).fold(0.0f64, f64::max);
        let mut parent: Vec<usize> = (0..n).collect();
        fn find(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        fn union(parent: &mut [usize], a: usize, b: usize) {
            let ra = find(parent, a);
            let rb = find(parent, b);
            if ra != rb {
                parent[rb] = ra;
            }
        }
        /* 按 bbox 扩一圈塞进格子：每条胶囊的候选邻居 = 自己 bbox 覆盖的格子里的其它胶囊 */
        let mut buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        let mut boxes: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(n);
        for (i, c) in caps.iter().enumerate() {
            let pad = c.half_width + max_half + LINK_EPS_MM;
            let b = (c.min_x - pad, c.max_x + pad, c.min_y - pad, c.max_y + pad);
            boxes.push(b);
            let (cx0, cx1) = cell_range(b.0, b.1);
            let (cy0, cy1) = cell_range(b.2, b.3);
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    buckets.entry((cx, cy)).or_default().push(i);
                }
            }
        }
        let mut checked: Vec<usize> = Vec::new();
        let mut seen: Vec<usize> = vec![usize::MAX; n];
        for (i, c) in caps.iter().enumerate() {
            let pad = c.half_width + max_half + LINK_EPS_MM;
            let b = boxes[i];
            let (cx0, cx1) = cell_range(b.0, b.1);
            let (cy0, cy1) = cell_range(b.2, b.3);
            checked.clear();
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    if let Some(list) = buckets.get(&(cx, cy)) {
                        for &j in list {
                            if j <= i || seen[j] == i {
                                continue;
                            }
                            seen[j] = i;
                            checked.push(j);
                        }
                    }
                }
            }
            let _ = pad;
            for &j in &checked {
                let d = seg_seg_distance(c.from, c.to, caps[j].from, caps[j].to);
                if d <= c.half_width + caps[j].half_width + LINK_EPS_MM {
                    union(&mut parent, i, j);
                }
            }
        }
        /* 按根分组、按最小胶囊下标编号（确定序） */
        let mut root_to_face: HashMap<usize, usize> = HashMap::new();
        let mut capsule_face: Vec<usize> = vec![0; n];
        let mut faces: Vec<Vec<usize>> = Vec::new();
        for i in 0..n {
            let root = find(&mut parent, i);
            let fid = *root_to_face.entry(root).or_insert_with(|| {
                faces.push(Vec::new());
                faces.len() - 1
            });
            capsule_face[i] = fid;
            faces[fid].push(i);
        }
        let mut patches: Vec<FacePatch> = Vec::with_capacity(faces.len());
        for (fid, members) in faces.iter().enumerate() {
            let (mut min_x, mut max_x, mut min_y, mut max_y) =
                (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for &ci in members {
                let c = &caps[ci];
                min_x = min_x.min(c.min_x);
                max_x = max_x.max(c.max_x);
                min_y = min_y.min(c.min_y);
                max_y = max_y.max(c.max_y);
            }
            patches.push(FacePatch {
                id: fid,
                bbox: (min_x, max_x, min_y, max_y),
            });
        }
        /* 点查询索引：按 bbox + 查询容差塞格子 */
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, c) in caps.iter().enumerate() {
            let pad = c.half_width + QUERY_PAD_MM;
            let (cx0, cx1) = cell_range(c.min_x - pad, c.max_x + pad);
            let (cy0, cy1) = cell_range(c.min_y - pad, c.max_y + pad);
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    grid.entry((cx, cy)).or_default().push(i);
                }
            }
        }
        Some(Self {
            patches,
            capsules: caps.to_vec(),
            capsule_face,
            grid,
        })
    }

    #[allow(dead_code)]
    pub(crate) fn patches(&self) -> &[FacePatch] {
        &self.patches
    }

    /// 点 `(x, y)` 落在哪张支撑面面片上（中心线 ± 半宽 + 查询容差内）。
    pub(crate) fn patch_at(&self, x: f64, y: f64) -> Option<usize> {
        let (cx, cy) = cell_of(x, y);
        let mut seen: Vec<usize> = Vec::new();
        for dy in -1..=1 {
            for dx in -1..=1 {
                if let Some(list) = self.grid.get(&(cx + dx, cy + dy)) {
                    for &i in list {
                        if seen.contains(&i) {
                            continue;
                        }
                        seen.push(i);
                        let c = &self.capsules[i];
                        if point_seg_dist((x, y), c.from, c.to) <= c.half_width + QUERY_PAD_MM {
                            return Some(self.capsule_face[i]);
                        }
                    }
                }
            }
        }
        None
    }

    /// 一段涂胶（emit 段内的 G-code 行）归属的面片：沿线采样取众数；落空返回 `None`。
    pub(crate) fn face_of_segment(&self, lines: &[String]) -> Option<usize> {
        let mut counts: HashMap<usize, usize> = HashMap::new();
        let mut pen: Option<(f64, f64)> = None;
        for line in lines {
            let t = line.trim();
            if !(t.starts_with("G1 ") || t.starts_with("G2 ") || t.starts_with("G3 "))
                || t.starts_with("G1 F")
            {
                continue;
            }
            let bytes = t.as_bytes();
            let x = crate::gcode::extract_coord(bytes, b'X');
            let y = crate::gcode::extract_coord(bytes, b'Y');
            if x.is_none() && y.is_none() {
                continue;
            }
            let to = (
                x.unwrap_or_else(|| pen.map(|p| p.0).unwrap_or(0.0)),
                y.unwrap_or_else(|| pen.map(|p| p.1).unwrap_or(0.0)),
            );
            let from = pen.unwrap_or(to);
            pen = Some(to);
            let len = ((to.0 - from.0).powi(2) + (to.1 - from.1).powi(2)).sqrt();
            let steps = ((len / SAMPLE_MM).ceil() as usize).clamp(1, 512);
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                let px = from.0 + (to.0 - from.0) * t;
                let py = from.1 + (to.1 - from.1) * t;
                if let Some(fid) = self.patch_at(px, py) {
                    *counts.entry(fid).or_insert(0) += 1;
                }
            }
        }
        counts
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            .map(|(fid, _)| fid)
    }
}

fn cell_of(x: f64, y: f64) -> (i32, i32) {
    (
        (x / GRID_CELL_MM).floor() as i32,
        (y / GRID_CELL_MM).floor() as i32,
    )
}

fn cell_range(min_v: f64, max_v: f64) -> (i32, i32) {
    (
        (min_v / GRID_CELL_MM).floor() as i32,
        (max_v / GRID_CELL_MM).floor() as i32,
    )
}

fn point_seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let vx = b.0 - a.0;
    let vy = b.1 - a.1;
    let len2 = vx * vx + vy * vy;
    if len2 < 1e-12 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0);
    let q = (a.0 + t * vx, a.1 + t * vy);
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt()
}

/// 两线段间最短距离：足够短的胶囊（圆弧弦）用端点互查即可。
fn seg_seg_distance(a0: (f64, f64), a1: (f64, f64), b0: (f64, f64), b1: (f64, f64)) -> f64 {
    point_seg_dist(a0, b0, b1)
        .min(point_seg_dist(a1, b0, b1))
        .min(point_seg_dist(b0, a0, a1))
        .min(point_seg_dist(b1, a0, a1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(a: (f64, f64), b: (f64, f64)) -> Capsule {
        Capsule::new(a, b, 0.21)
    }

    #[test]
    fn adjacent_parallel_lines_form_one_patch() {
        /* 并排 12 条竖线间距 0.377mm（支撑界面竖线）⇒ 同一面片 */
        let mut caps: Vec<Capsule> = Vec::new();
        for i in 0..12 {
            let x = 99.64 + i as f64 * 0.377;
            caps.push(cap((x, 83.0), (x, 84.0)));
        }
        let map = FaceMap::from_capsules(&caps).expect("有面片");
        assert_eq!(map.patches().len(), 1);
        assert_eq!(map.patch_at(100.0, 83.5), Some(0));
        assert_eq!(map.patch_at(200.0, 83.5), None);
        let seg: Vec<String> = vec![
            "G1 X99.639 Y83.033 E.001".to_string(),
            "G1 X99.639 Y83.857 E.001".to_string(),
        ];
        assert_eq!(map.face_of_segment(&seg), Some(0));
    }

    #[test]
    fn far_groups_are_separate_patches() {
        let caps = vec![
            cap((0.0, 0.0), (10.0, 0.0)),
            cap((10.0, 0.377), (10.0, 10.0)),
            cap((50.0, 0.0), (60.0, 0.0)),
        ];
        let map = FaceMap::from_capsules(&caps).expect("有面片");
        assert_eq!(map.patches().len(), 2);
        let a = map.patch_at(5.0, 0.1).expect("面片 A");
        let b = map.patch_at(55.0, 0.0).expect("面片 B");
        assert_ne!(a, b);
        assert_eq!(map.patch_at(30.0, 0.0), None);
    }

    #[test]
    fn segment_maps_to_majority_face() {
        let caps = vec![cap((0.0, 0.0), (10.0, 0.0)), cap((30.0, 0.0), (40.0, 0.0))];
        let map = FaceMap::from_capsules(&caps).expect("有面片");
        let seg: Vec<String> = vec!["G1 X0 Y0 E.01".to_string(), "G1 X8 Y0 E.01".to_string()];
        assert_eq!(map.face_of_segment(&seg), Some(0));
        let far: Vec<String> = vec!["G1 X100 Y100 E.01".to_string()];
        assert_eq!(map.face_of_segment(&far), None);
    }
}
