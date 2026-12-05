//! 组速度与组等待：按一组涂胶的**总长**决定走笔速度和段尾等待。
//!
//! 判据全在这两个纯函数里，`glue_block` 只负责把算出来的数落到 G-code。
//! 所有模式默认 `off` —— 关着时返回值等于现状，调用方一个字节都不多写。
//!
//! 口径：
//!   · 长度是**组内各段单遍涂胶长度之和**（`GlueGroup.length_mm`），不含空走、不乘遍数；
//!   · 速度单位 mm/min（与 `F` 一致），长组速度入参是 mm/s；
//!   · 等待返回毫秒（Bambu 固件的 `G4 P` 认毫秒），`0` 表示不输出。

/// 组速度（mm/min）。
///
/// - `off`：基础速度；
/// - `threshold`：`len <= threshold` 基础，否则长组速度；
/// - `linear`：`len <= threshold` 基础；`threshold..linear_end` 线性升；
///   `>= linear_end` 长组速度。`linear_end <= threshold` 时退化成两档，不会除零。
pub(crate) fn group_feed_mm_min(
    len_mm: f64,
    mode: &str,
    threshold_mm: f64,
    linear_end_mm: f64,
    long_mm_per_s: f64,
    base_mm_min: f64,
) -> f64 {
    let long = long_mm_per_s * 60.0;
    match mode {
        "threshold" => {
            if len_mm <= threshold_mm {
                base_mm_min
            } else {
                long
            }
        }
        "linear" => {
            if len_mm <= threshold_mm {
                base_mm_min
            } else if linear_end_mm <= threshold_mm || len_mm >= linear_end_mm {
                long
            } else {
                let t = (len_mm - threshold_mm) / (linear_end_mm - threshold_mm);
                base_mm_min + (long - base_mm_min) * t
            }
        }
        _ => base_mm_min,
    }
}

/// 组末等待（毫秒）。`0` 表示不写 `G4`。
///
/// - `off`：不等；
/// - `on`：所有组等 `fixed_sec`；
/// - `auto` + `threshold`：`len > threshold` 等 `long_sec`，否则不等；
/// - `auto` + `linear`：`threshold..linear_end` 从 0 线性升到 `long_sec`。
pub(crate) fn group_wait_ms(
    len_mm: f64,
    mode: &str,
    by_len_mode: &str,
    fixed_sec: f64,
    threshold_mm: f64,
    linear_end_mm: f64,
    long_sec: f64,
) -> i64 {
    let sec = match mode {
        "on" => fixed_sec,
        "auto" => match by_len_mode {
            "linear" => {
                if len_mm <= threshold_mm {
                    0.0
                } else if linear_end_mm <= threshold_mm || len_mm >= linear_end_mm {
                    long_sec
                } else {
                    let t = (len_mm - threshold_mm) / (linear_end_mm - threshold_mm);
                    long_sec * t
                }
            }
            _ => {
                if len_mm > threshold_mm {
                    long_sec
                } else {
                    0.0
                }
            }
        },
        _ => 0.0,
    };
    if sec <= 0.0 {
        0
    } else {
        (sec * 1000.0).round() as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_keeps_base_speed() {
        assert_eq!(
            group_feed_mm_min(999.0, "off", 50.0, 200.0, 90.0, 4200.0),
            4200.0
        );
        assert_eq!(
            group_feed_mm_min(10.0, "", 50.0, 200.0, 90.0, 4200.0),
            4200.0
        );
    }

    #[test]
    fn threshold_switches_at_boundary() {
        let base = 4200.0;
        let long = 90.0 * 60.0;
        assert_eq!(
            group_feed_mm_min(50.0, "threshold", 50.0, 200.0, 90.0, base),
            base
        );
        assert_eq!(
            group_feed_mm_min(50.1, "threshold", 50.0, 200.0, 90.0, base),
            long
        );
    }

    #[test]
    fn linear_interpolates_and_clamps() {
        let base = 4200.0;
        let long = 90.0 * 60.0;
        assert_eq!(
            group_feed_mm_min(50.0, "linear", 50.0, 250.0, 90.0, base),
            base
        );
        assert_eq!(
            group_feed_mm_min(150.0, "linear", 50.0, 250.0, 90.0, base),
            (base + long) / 2.0
        );
        assert_eq!(
            group_feed_mm_min(250.0, "linear", 50.0, 250.0, 90.0, base),
            long
        );
        assert_eq!(
            group_feed_mm_min(400.0, "linear", 50.0, 250.0, 90.0, base),
            long
        );
    }

    #[test]
    fn linear_degrades_when_end_not_after_threshold() {
        let base = 4200.0;
        let long = 90.0 * 60.0;
        assert_eq!(
            group_feed_mm_min(80.0, "linear", 50.0, 50.0, 90.0, base),
            long
        );
    }

    #[test]
    fn wait_off_or_zero_is_silent() {
        assert_eq!(
            group_wait_ms(999.0, "off", "threshold", 2.0, 100.0, 250.0, 5.0),
            0
        );
        assert_eq!(
            group_wait_ms(999.0, "on", "threshold", 0.0, 100.0, 250.0, 5.0),
            0
        );
        assert_eq!(
            group_wait_ms(10.0, "auto", "threshold", 2.0, 100.0, 250.0, 5.0),
            0
        );
    }

    #[test]
    fn wait_on_rounds_to_ms() {
        assert_eq!(
            group_wait_ms(10.0, "on", "threshold", 2.0, 100.0, 250.0, 5.0),
            2000
        );
        assert_eq!(
            group_wait_ms(10.0, "on", "threshold", 0.35, 100.0, 250.0, 5.0),
            350
        );
    }

    #[test]
    fn wait_auto_threshold_and_linear() {
        assert_eq!(
            group_wait_ms(100.0, "auto", "threshold", 2.0, 100.0, 250.0, 5.0),
            0
        );
        assert_eq!(
            group_wait_ms(100.1, "auto", "threshold", 2.0, 100.0, 250.0, 5.0),
            5000
        );
        assert_eq!(
            group_wait_ms(150.0, "auto", "linear", 2.0, 100.0, 200.0, 5.0),
            2500
        );
        assert_eq!(
            group_wait_ms(200.0, "auto", "linear", 2.0, 100.0, 200.0, 5.0),
            5000
        );
        assert_eq!(
            group_wait_ms(400.0, "auto", "linear", 2.0, 100.0, 200.0, 5.0),
            5000
        );
    }
}
