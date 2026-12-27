//! 涂胶段的组（内核口径）。
//!
//! 两个档：
//!   · `global`  —— 与试验台 `groupSegmentsGlobal` 同一套：并查集 + **组 bbox 迭代**，
//!     反复扫到不再合并。段的 G-code 顺序不是空间顺序，靠它能跨顺序回头并组。
//!   · `kernel`  —— 现状的顺序合并：每段只跟当前组的累积 bbox 比，开新组后不回头。
//!
//! 粒度是 `split_iface_by_model` 的段。`emit_glue_block` 按组边界插
//! `;MKP_STAGE: GlueGroup` 注释，后处理按这个标记找组、算组总长。

use super::model_iface::{IfaceBbox, bbox_distance, calc_bbox_iou, merge_bbox};
use crate::gcode::coord::extract_coord;

const EPS: f64 = 1e-9;

/// 一组涂胶段：成员按段号升序，bbox 是并集，长度是各段单遍长度之和。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GlueGroup {
    pub(crate) members: Vec<usize>,
    pub(crate) bbox: IfaceBbox,
    pub(crate) length_mm: f64,
    /// 整组都落在同一张支撑面面片上时的面片 id（否则 `None`）
    pub(crate) face: Option<usize>,
}

/// 按 `mode` 分组；未知模式按 `global` 处理，避免空串把行为退回旧口径。
pub(crate) fn group_segments(
    segments: &[Vec<String>],
    lengths: &[f64],
    mode: &str,
    gap_mm: f64,
) -> Vec<GlueGroup> {
    if segments.is_empty() {
        return Vec::new();
    }
    let boxes: Vec<IfaceBbox> = segments.iter().map(|s| bbox_of_glue_lines(s)).collect();
    if mode == "kernel" {
        return group_kernel(&boxes, lengths, gap_mm);
    }
    group_global(&boxes, lengths, gap_mm)
}

/// 面片优先、兼容原分组：先按原 `mode`/`gap` 分组，再把**纯同一面片**的基础组
/// 合并到该面片的组里（只增加合并、不拆分原组；混面/无面片的组原样保留）。
pub(crate) fn group_segments_with_faces(
    segments: &[Vec<String>],
    lengths: &[f64],
    faces: &[Option<usize>],
    mode: &str,
    gap_mm: f64,
) -> Vec<GlueGroup> {
    let base = group_segments(segments, lengths, mode, gap_mm);
    if base.is_empty() {
        return base;
    }
    /* 每个基础组是否「纯同一面片」：所有成员都有面片且一致 */
    let base_face: Vec<Option<usize>> = base
        .iter()
        .map(|g| {
            let mut face: Option<usize> = None;
            for &m in &g.members {
                let f = faces.get(m).copied().flatten()?;
                match face {
                    None => face = Some(f),
                    Some(prev) if prev == f => {}
                    Some(_) => return None,
                }
            }
            face
        })
        .collect();
    let n = base.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut face_first: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for (gi, face) in base_face.iter().enumerate() {
        let Some(f) = *face else { continue };
        match face_first.get(&f) {
            Some(&other) => {
                let ra = find(&mut parent, gi);
                let rb = find(&mut parent, other);
                if ra != rb {
                    parent[rb] = ra;
                }
            }
            None => {
                face_first.insert(f, gi);
            }
        }
    }
    let mut buckets: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for gi in 0..n {
        let root = find(&mut parent, gi);
        buckets.entry(root).or_default().push(gi);
    }
    let mut out: Vec<GlueGroup> = buckets
        .into_values()
        .map(|group_ids| {
            let mut members: Vec<usize> = Vec::new();
            let mut bbox: Option<IfaceBbox> = None;
            let mut length_mm = 0.0;
            for gi in &group_ids {
                let g = &base[*gi];
                for &m in &g.members {
                    members.push(m);
                }
                bbox = Some(match bbox {
                    Some(b) => merge_bbox(b, g.bbox),
                    None => g.bbox,
                });
                length_mm += g.length_mm;
            }
            members.sort_unstable();
            /* 合并后的组面片：所有成员都有且同为一面片才有 */
            let mut face: Option<usize> = None;
            let mut pure = true;
            for &m in &members {
                match faces.get(m).copied().flatten() {
                    Some(f) => match face {
                        None => face = Some(f),
                        Some(prev) if prev == f => {}
                        Some(_) => {
                            pure = false;
                            break;
                        }
                    },
                    None => {
                        pure = false;
                        break;
                    }
                }
            }
            let Some(bbox) = bbox else {
                unreachable!("基础组至少一个成员");
            };
            GlueGroup {
                members,
                bbox,
                length_mm,
                face: if pure { face } else { None },
            }
        })
        .collect();
    out.sort_by_key(|g| g.members.first().copied().unwrap_or(0));
    out
}

/// 只算**带 E 的 G1 移动**的 bbox（不含段首回位空走）。
///
/// 与 `model_iface::bbox_of_lines` 的差别就在这：那边把空走也算进来，段首回位
/// 飞得远时会把 bbox 撑到隔壁面，分组时把两张面误并成一张。涂胶组的"面"只由
/// 真正落笔的移动决定。
fn bbox_of_glue_lines(lines: &[String]) -> IfaceBbox {
    let mut b = IfaceBbox {
        min_x: f64::MAX,
        min_y: f64::MAX,
        max_x: f64::MIN,
        max_y: f64::MIN,
    };
    let mut found = false;
    for line in lines {
        let t = line.trim();
        if !t.starts_with("G1 ") || !t.contains(" E") {
            continue;
        }
        if let Some(x) = extract_coord(t.as_bytes(), b'X') {
            b.min_x = b.min_x.min(x);
            b.max_x = b.max_x.max(x);
            found = true;
        }
        if let Some(y) = extract_coord(t.as_bytes(), b'Y') {
            b.min_y = b.min_y.min(y);
            b.max_y = b.max_y.max(y);
            found = true;
        }
    }
    if found {
        b
    } else {
        IfaceBbox {
            min_x: 1.0,
            min_y: 1.0,
            max_x: -1.0,
            max_y: -1.0,
        }
    }
}

/// 顺序合并（与 `group_consecutive_segments` 同判据），保留作对照档。
fn group_kernel(boxes: &[IfaceBbox], lengths: &[f64], gap_mm: f64) -> Vec<GlueGroup> {
    let mut groups: Vec<GlueGroup> = Vec::new();
    for (i, b) in boxes.iter().enumerate() {
        if let Some(g) = groups.last_mut() {
            if calc_bbox_iou(*b, g.bbox) > 0.0 || bbox_distance(*b, g.bbox) < gap_mm - EPS {
                g.members.push(i);
                g.bbox = merge_bbox(g.bbox, *b);
                g.length_mm += lengths.get(i).copied().unwrap_or(0.0);
                continue;
            }
        }
        groups.push(GlueGroup {
            members: vec![i],
            bbox: *b,
            length_mm: lengths.get(i).copied().unwrap_or(0.0),
            face: None,
        });
    }
    groups
}

/// 全局聚类：任意两组 bbox 重叠或间隙小于阈值就合并；组 bbox 变大后再扫，直到稳定。
fn group_global(boxes: &[IfaceBbox], lengths: &[f64], gap_mm: f64) -> Vec<GlueGroup> {
    let n = boxes.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let mut merged_box: Vec<IfaceBbox> = boxes.to_vec();

    fn find(parent: &mut [usize], x: usize) -> usize {
        let mut root = x;
        while parent[root] != root {
            root = parent[root];
        }
        let mut cur = x;
        while parent[cur] != root {
            let next = parent[cur];
            parent[cur] = root;
            cur = next;
        }
        root
    }

    let mut merged = true;
    while merged {
        merged = false;
        for i in 0..n {
            for j in (i + 1)..n {
                let ri = find(&mut parent, i);
                let rj = find(&mut parent, j);
                if ri == rj {
                    continue;
                }
                if calc_bbox_iou(merged_box[ri], merged_box[rj]) > 0.0
                    || bbox_distance(merged_box[ri], merged_box[rj]) < gap_mm - EPS
                {
                    parent[rj] = ri;
                    merged_box[ri] = merge_bbox(merged_box[ri], merged_box[rj]);
                    merged = true;
                }
            }
        }
    }

    let mut buckets: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for i in 0..n {
        let root = find(&mut parent, i);
        buckets.entry(root).or_default().push(i);
    }

    let mut groups: Vec<GlueGroup> = buckets
        .into_values()
        .map(|mut members| {
            members.sort_unstable();
            let mut bbox = boxes[members[0]];
            let mut length_mm = 0.0;
            for &m in &members {
                bbox = merge_bbox(bbox, boxes[m]);
                length_mm += lengths.get(m).copied().unwrap_or(0.0);
            }
            GlueGroup {
                members,
                bbox,
                length_mm,
                face: None,
            }
        })
        .collect();
    /* 组号按首段排：颜色与 lab 的「组 N」对得上 */
    groups.sort_by_key(|g| g.members.first().copied().unwrap_or(0));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(x1: f64, y1: f64, x2: f64, y2: f64) -> Vec<String> {
        vec![
            format!("G1 X{x1} Y{y1} E.001"),
            format!("G1 X{x2} Y{y2} E.001"),
        ]
    }

    #[test]
    fn empty_gives_empty() {
        assert!(group_segments(&[], &[], "global", 1.0).is_empty());
    }

    #[test]
    fn global_joins_across_order() {
        /* A 在左、B 在右、C 回到 A 身边：顺序合并 3 组，全局 2 组 */
        let segs = vec![
            seg(0.0, 0.0, 10.0, 10.0),
            seg(30.0, 0.0, 40.0, 10.0),
            seg(5.0, 5.0, 15.0, 15.0),
        ];
        let lens = vec![1.0; 3];
        let global = group_segments(&segs, &lens, "global", 1.0);
        assert_eq!(global.len(), 2);
        assert_eq!(global[0].members, vec![0, 2]);
        assert_eq!(global[1].members, vec![1]);

        let kernel = group_segments(&segs, &lens, "kernel", 1.0);
        assert_eq!(kernel.len(), 3);
    }

    #[test]
    fn gap_is_strictly_less_than_threshold() {
        let half = vec![seg(0.0, 0.0, 10.0, 10.0), seg(11.0, 0.0, 20.0, 10.0)];
        assert_eq!(group_segments(&half, &[1.0, 1.0], "global", 1.0).len(), 2);
        let near = vec![seg(0.0, 0.0, 10.0, 10.0), seg(10.999, 0.0, 20.0, 10.0)];
        assert_eq!(group_segments(&near, &[1.0, 1.0], "global", 1.0).len(), 1);
    }

    #[test]
    fn group_bbox_grows_then_swallows_neighbour() {
        /* 组 bbox 长成 (0,0,22,5) 之后，段 1 落在里面，跟顺序合并的差别就在这 */
        let segs = vec![
            seg(0.0, 0.0, 10.0, 1.0),
            seg(12.0, 0.0, 22.0, 1.0),
            seg(0.0, 2.0, 10.0, 3.0),
            seg(0.0, 4.0, 22.0, 5.0),
        ];
        let lens = vec![1.0; 4];
        let groups = group_segments(&segs, &lens, "global", 2.0);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].members, vec![0, 1, 2, 3]);
        assert_eq!(groups[0].length_mm, 4.0);
    }

    #[test]
    fn unknown_mode_falls_back_to_global() {
        let segs = vec![seg(0.0, 0.0, 10.0, 10.0), seg(5.0, 5.0, 15.0, 15.0)];
        let groups = group_segments(&segs, &[1.0, 1.0], "", 1.0);
        assert_eq!(groups.len(), 1);
    }

    #[test]
    fn face_priority_merges_groups_on_same_support_face() {
        /* A、B、C 相隔很远各自成基础组；A 与 C 同属面片 1 ⇒ 面片优先合并，B 单独 */
        let segs = vec![
            seg(0.0, 0.0, 10.0, 10.0),
            seg(50.0, 0.0, 60.0, 10.0),
            seg(100.0, 0.0, 110.0, 10.0),
        ];
        let lens = vec![1.0, 2.0, 3.0];
        let faces = [Some(1), Some(0), Some(1)];
        let groups = group_segments_with_faces(&segs, &lens, &faces, "global", 1.0);
        assert_eq!(groups.len(), 2, "{groups:?}");
        assert_eq!(groups[0].members, vec![0, 2]);
        assert_eq!(groups[0].face, Some(1));
        assert_eq!(groups[0].length_mm, 4.0);
        assert_eq!(groups[1].members, vec![1]);
        assert_eq!(groups[1].face, Some(0));
        /* 没有面片地图时保持原分组/原 face=None */
        let plain = group_segments(&segs, &lens, "global", 1.0);
        assert_eq!(plain.len(), 3);
        assert!(plain.iter().all(|g| g.face.is_none()));
    }
}
