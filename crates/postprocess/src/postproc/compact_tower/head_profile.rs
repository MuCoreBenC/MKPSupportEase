//! **A1 mini / A1 工具头分层轮廓表**（模型实测近似，待真机实测校准）。
//!
//! 为什么要有这张表：上游只给四个整机常数（`extruder_clearance_max_radius = 73` 等），
//! 把工具头当成「以喷嘴为圆心、半径 72.8mm 的圆」。实际工具头是一个前后不对称的长方形
//! 总成，低处是风扇导风罩、高处是挤出机本体，再往后是 X 横梁。按真实轮廓判，正面与左右
//! 能明显省空间，价格也更接近物理事实。
//!
//! # 测量来源（2026-12-21）
//!
//! 取自 `/Users/wzy/projects/machine-motion` 的 GLB 皮肤（A1 mini：`carriage.glb` +
//! `hotend.glb`；A1：`carriage.glb`），以喷嘴针尖为原点（`machines.js` 的 `nozzle` 标定，
//! A1 mini 含 `seatDz = -1`），把三角面投影成 0.5mm 网格取每格最低高度得到：
//!
//! | 档位 | 实测最低高度 (mini / A1) | 水平范围 X | 水平范围 Y |
//! | --- | --- | --- | --- |
//! | 热端（喷嘴上方加粗段） | 1.9 / 1.9 mm | −4.5 … +4.5 | −4.5 … +9.5 |
//! | 导风罩 / 风扇底壳 | 4.0 / 5.0 mm | −29.0 … +27.5 | −17.5 … +71.0 |
//! | 工具头本体（挤出机等） | 23.6 / 24.6 mm | −27.9 … +25.7 | −15.6 … +64.7 |
//! | X 轴横梁（底面） | 26.1 / 26.1 mm | 全板宽 | +35.2 … +57.1 |
//!
//! 修正：
//! - 导风罩高度取两台共用 **4.0mm**（A1 的 5.0 与 mini 的 4.0 只差 CAD 落座修正
//!   `MINI_SEAT_DZ = -1`，同一套工具头；取更严的一侧，也与 G-code 头部声明的
//!   `nozzle_height = 4.76` 同一量级）。
//! - X 横梁阈值用头部声明的 `extruder_clearance_height_to_rod`，但有效值封顶 **20mm**
//!   （头部 25mm 再留 5mm 容错；`clearance::ROD_HEIGHT_CAP_MM`）；表里只记水平位置，
//!   与 `dist_to_rod = 56.5` 对得上（57.1）。
//! - **不确定性**：3D 模型尺寸来自 machine-motion 的外观级装配，作者口径是「尽可能
//!   偏向真实、但不完全可信」。表是集中可调的唯一一处：真机量完改这里即可。
//! - 打印笔架（`printrig_*`）的 −Y 前伸不入表，沿用既有 `toolhead.offset_y` →
//!   `front_extra` 叠加在前侧（`front_extra = true` 的档位），后侧/左右不受影响。
//!
//! # 怎么用
//!
//! 各档位的水平矩形与塔足迹做矩形 Minkowski 和（两个轴对齐矩形相加），就是该档的
//! **长方形**扫掠范围；逐格取覆盖它的最低档作为允许上升高度（见 `clearance.rs`）。

use crate::postproc::disk::calibration::parse_machine_type;

/// 相对喷嘴针尖的轴对齐水平矩形（mm，+Y = 喷嘴后方 / 热床后方）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeadRect {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

/// 工具头的一层水平轮廓：从 [`HeadLayer::from_z`] 高度往上，该矩形范围内都有实体。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeadLayer {
    /// 档位 id：`hotend` / `shroud` / `body`（进事实供图示分层用）。
    pub id: &'static str,
    /// 撞到时的部件类别（沿用 `nozzle` / `toolhead` 两类）。
    pub part: &'static str,
    /// 该档最低处离喷嘴针尖的高度（mm）。
    pub from_z: f64,
    /// 相对喷嘴针尖的水平范围（mm）。
    pub rect: HeadRect,
    /// 是否把 `toolhead.offset_y` 前侧偏移叠加在该档 −Y 边（只扩前侧）。
    pub front_extra: bool,
}

/// 一台机型的分层轮廓 + X 横梁位置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeadProfile {
    /// 命中的规范机型名（`A1_MINI` / `A1`）。
    pub machine: &'static str,
    /// 分层表，按 `from_z` 升序（先查低档）。
    pub layers: &'static [HeadLayer],
    /// X 轴横梁相对喷嘴的 Y 范围（mm）：[y_min, y_max]，整条横梁横跨板宽。
    pub beam_y: (f64, f64),
    /// 机型族：`"a"`（A1 / A1 mini 分层轮廓）或 `"p"`（P 系列整个热床 20mm 净空）。
    pub family: &'static str,
}

/// P 系列（P1P/P1S/P1SC/P1C/P2S）整个热床（可打印区）统一按 20mm 净空判。
/// 不读头部 `height_to_rod` 推算：没有真机实测，取保守固定值。
pub const P_SERIES_CLEARANCE_MM: f64 = 20.0;

/// A1 mini 与 A1 共用同一套工具头几何（实测仅差 CAD 落座修正 1mm，取更严一侧）。
const SHARED_HEAD_LAYERS: &[HeadLayer] = &[
    HeadLayer {
        id: "hotend",
        part: "nozzle",
        from_z: 1.9,
        rect: HeadRect {
            x_min: -4.5,
            x_max: 4.5,
            y_min: -4.5,
            y_max: 9.5,
        },
        front_extra: false,
    },
    HeadLayer {
        id: "shroud",
        part: "toolhead",
        from_z: 4.0,
        rect: HeadRect {
            x_min: -29.0,
            x_max: 27.5,
            y_min: -17.5,
            y_max: 71.0,
        },
        front_extra: true,
    },
    HeadLayer {
        id: "body",
        part: "toolhead",
        from_z: 23.6,
        rect: HeadRect {
            x_min: -27.9,
            x_max: 25.7,
            y_min: -15.6,
            y_max: 64.7,
        },
        front_extra: true,
    },
];

/// X 轴横梁相对喷嘴的 Y 范围（实测 35.2 … 57.1，与头部 `dist_to_rod = 56.5` 一致）。
const SHARED_BEAM_Y: (f64, f64) = (35.2, 57.1);

const A1_MINI_PROFILE: HeadProfile = HeadProfile {
    machine: "A1_MINI",
    layers: SHARED_HEAD_LAYERS,
    beam_y: SHARED_BEAM_Y,
    family: "a",
};

const A1_PROFILE: HeadProfile = HeadProfile {
    machine: "A1",
    layers: SHARED_HEAD_LAYERS,
    beam_y: SHARED_BEAM_Y,
    family: "a",
};

/// P 系列：没有分层表；`build_head_layers` 按 `max_radius` 派生一整块 XY 范围。
const P_SERIES_PROFILE: HeadProfile = HeadProfile {
    machine: "P_SERIES",
    layers: &[],
    beam_y: (0.0, 0.0),
    family: "p",
};

/// 按规范机型取净空档；表里没有的机型返回 `None`（不猜）。
pub fn head_profile_for(machine_type: &str) -> Option<HeadProfile> {
    let raw = machine_type.trim();
    if raw.is_empty() {
        return None;
    }
    match parse_machine_type(raw) {
        "A1_MINI" => return Some(A1_MINI_PROFILE),
        "A1" => return Some(A1_PROFILE),
        _ => {}
    }
    let compact: String = raw
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '-')
        .collect();
    if matches!(
        compact.as_str(),
        "p1" | "p1p" | "p1s" | "p1sc" | "p1c" | "p2" | "p2s"
    ) || compact.starts_with("p1")
        || compact.starts_with("p2")
    {
        return Some(P_SERIES_PROFILE);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a1_profiles_hit_and_unknown_machine_falls_back() {
        assert_eq!(head_profile_for("A1 mini").unwrap().machine, "A1_MINI");
        assert_eq!(head_profile_for("A1_MINI").unwrap().machine, "A1_MINI");
        assert_eq!(head_profile_for("A1").unwrap().machine, "A1");
        for name in ["P1S", "P1P", "P2S"] {
            assert_eq!(
                head_profile_for(name).unwrap().family,
                "p",
                "{name} 属 P 系列"
            );
        }
        assert!(head_profile_for("X1C").is_none(), "X1C 暂沿用原单档规则");
        assert!(head_profile_for("").is_none());
        assert!(head_profile_for("NOPE").is_none());
    }

    #[test]
    fn layers_are_sorted_and_positive() {
        for machine in ["A1_MINI", "A1"] {
            let p = head_profile_for(machine).unwrap();
            let mut prev = f64::NEG_INFINITY;
            for l in p.layers {
                assert!(l.from_z > prev, "{machine} 分档须按高度升序");
                prev = l.from_z;
                assert!(l.rect.x_max > l.rect.x_min);
                assert!(l.rect.y_max > l.rect.y_min);
            }
            assert!(p.beam_y.1 > p.beam_y.0);
        }
    }
}
