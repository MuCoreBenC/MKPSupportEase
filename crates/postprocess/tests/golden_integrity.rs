//! vendored golden 的完整性判据（Task 3.2 的测试化形态）。
//!
//! 每份摘要用 `shasum -a 256` 实测登记（每次再生的依据写在各条注释里）。
//! 有意再生 golden 时必须同步改这里并人工审查 diff —— 之后任何**未登记**的
//! 改动都会红。

mod golden_common;

use golden_common as gc;
use sha2::{Digest, Sha256};

/// (文件名, vendor 当刻实测 sha256, 字节数)
const VENDORED: &[(&str, &str, u64)] = &[
    (
        "42274.2.gcode",
        "c55fd74f4bb9e44a48710349c5b51b0bd7ead3ffa2646c9eb003d5e17c93c956",
        561_363,
    ),
    (
        // 2026-09-12 再生：MKP 标记协议 v1 发射（`;MKP_BEGIN`/`;MKP_END` 的 swap/paint 区间）。
        // 原实现已废弃，这份不再是「与既有口径 逐字节一致」的对等性 oracle，改为我们自己的回归基线。
        // 人工核过 diff：新增行全是 MKP 标记，无任何原有行位移或改写（另有末尾一个空行被
        // 归一化掉 —— write_golden 只写一个结尾换行，此前那个空行本来就读不进判据）。
        // 2026-10-21 再生（第四次）：换笔段最终形态「小螺旋脱层 → 原位抬到净空 → 平飞」——
        // `M204` + `G17` + `G3 Z{层顶+1.0} I.706 J.991 P1 [E..]`，再
        // `G1 Z{层顶+offset_z+lift}`（`glue_z_lift_height` 说了算）抬到位，最后 `G1 X{wipe_x}`；
        // `L801` 与 `;Toolhead Mounted` 之后同高。平飞 / 装笔 / 飞回一个高度，全程无升降往返。
        // 人工核过 diff：10 个 swap#1 块，行数不变（当时 532_561 / 572_233），只换了位置与 Z 值。
        // 2026-11-03 再生（第五次）：6a3f7aa「涂胶抬升改为记账真实 Z」—— 每份 34 删/34 加，
        // 同一对 Z/F 从回位后挪到首条涂胶行前；1038c7b 再删掉段首与回位同点的 0mm 定位行
        // （各 -17 行）。两次都有人工 diff 审查（docs/GLUE-PATH-CONTINUITY-2026-11-03.md §14），
        // 复验：golden_g1 / golden_g2 / end_to_end 与当前管线逐行一致。
        // 2026-11-12 再生（第六次）：落笔补回抽 —— `glue_block::mount_toolhead` 在
        // `;Mounting Toolhead` 与 `;Toolhead Mounted` 之间补 `G1 E{mkp_retract} F1500`。
        // 此前只有收笔侧补 E，落笔不补，撞笔时笔尖带着料。10 次挂载 ↔ 新增 10 行，
        // 字节 +150 = 10 × 15，无其他改动。
        // 2026-11-13 再生（第七次）：撤掉第六次那一笔 —— 模板没有 E 时小螺旋已经抽过
        // （`G3 … E-0.4`），两笔并存 ⇒ 每次换笔抽 −10、收笔只补 +5.5，净账每层 −4.5mm。
        // 现在回抽只由发起 swap 的地方发一次，`mount_toolhead` 不发 E。10 处挂载各少 1 行，
        // 字节 −150，无其他改动（`G3` 那笔原样保留）。
        // 2026-11-13 再生（第八次）：回抽拆成独立一行、速度可设 —— 10 个换笔块各差一处：
        // `G3 … P1 E-0.4 F42000.0` 变成「`G1 E-0.4 F1500.0` + `G3 … P1 F42000.0`」。
        // 行数 +10、字节 +110 = 10 × 11，无其他改动（回抽不再按空走速度抽）。
        "42274.2.expected.gcode",
        "43f119cd843efb156c31c01cdd1a2b1a37e5b5b859d304435a0ea4a36df742a9",
        532_343,
    ),
    (
        // 2026-09-12 再生：同上。
        // 2026-10-21 再生：与 G1 同一次改动（pass1 产物进 pass2，只有换笔块不同）。
        // 2026-11-03 再生：与 G1 同两笔改动，diff 逐行同源。
        // 2026-11-12 再生：与 G1 同一次改动（落笔补回抽 10 行，字节 +150）。
        // 2026-11-13 再生：与 G1 同一次改动（撤掉重复的那一笔，10 行，字节 −150）。
        // 2026-11-13 再生：与 G1 同一次改动（回抽拆成独立一行，10 行，字节 +110）。
        "42274.2.pass2.expected.gcode",
        "5e49f2397f3a7dfa35a01314e206420e9cd3aad0f6b1e3882971059c93b7dba6",
        572_015,
    ),
    (
        // 2026-09-11 再生：`find_closest_point_index` 的起点选择改成确定性的
        // 「平局带内取最小下标」（此前严格 < 会因浮点 FMA 差异在 macOS/Windows 上
        // 选中互为镜像的起点，材料塔 G-code 两台机器对不上）。几何不变，只是接缝换位。
        // 人工逐块审查过：23 条用例仅起点旋转，坐标逐行一致。
        "tower_matrix.golden",
        "b728eb05722761fd896df31d567b11d48a7615b77de358ee428670dfadf0eca6",
        129_693,
    ),
    (
        // 2026-11-12：整链自有基线 —— `tests/golden/42274.2.gcode` +
        // `tests/fixtures/config/A1.toml` 原样进管线，出来的字节。判据纯逐字节，
        // 不做任何剔除。再生入口在 `tests/end_to_end.rs` 头部。
        // 2026-11-18 再生：纯 `PrefsIr` 默认值收敛到 `presets/client-defaults.toml` 后，
        // 那份里 `SkipVibrationCalibration` / `UnderSupportEnabled` 是开的 ——
        // 产物少掉 M970/M974 那四行震动校准指令（672282 → 672201 字节）。
        // 差异逐行审过：只删那四行，其余字节不动。
        // 2026-11-19 再生：塔片改「每层必出片、片高 = 本层 Z 增量」（此前按名义层高
        // 记账，约每 1.4 层才出一片，两片之间留 0.1~0.26mm 空气）。这份 43 层的样本
        // 塔片从 11 片变成 42 片，`;MKP_STATS towers=` 同步 11 → 42。
        // 人工核过 diff：新增/改写全在塔块内（`;Tower_Layer_Gcode` ~ `Finished` 与
        // 斜肋段），模型段一行未动；`; LAYER_HEIGHT:` 由名义 0.28/0.2 变成实际片高。
        // 客户端偏好 `SuppressAmsUnload` 出厂开 —— 收尾那一段「把料退回 AMS」
        // （`; pull back filament to AMS` ~ `M621 S255`）整段不写，少 9 行。
        // 另有 `EndStageRetractEnabled` 出厂开：切片器那句 `G1 Z8.9 F900` 之后补一行
        // `G1 Z14.2 F1200`（横移前先抬起来），末尾 `M18 X Y Z` 之前多出收笔块 9 行
        // （复用开头那张机型表，只动 X）。相抵 851111 → 851180 字节。
        // 人工核过 diff：三处之外字节一处未动。
        // 2026-11-28 再生（第九次）：塔停在最后一次涂胶层（本样本 z=2.5）—— 之后不再出片，
        // 删掉 30 个塔块（7260 行，`;MKP_STATS towers=` 42 → 12，`塔高` 8.5 → 2.5）。
        // 塔块不再替模型丢弃「紧随的螺旋抬升」：保留 30 条 `G3 Z… P1`（原模型行，
        // 无 E），其余模型段逐字节相同。851180 → 678053 字节。
        // 2026-11-28 再生（第十次）：快速档改成「收敛式合片」后本样本**看不出合片**
        // （43 层里每层都有涂胶，塔只能逐层跟随），差异只有三处：
        //   · `;Prepare for next tower` 的 `G1 Z` 改跟塔顶（0.5 → 0.45）——
        //     6.5mm 补料现在落在塔上，不再悬在层顶 0.05；
        //   · 斜肋的 `M204` 由 6000 变 10000：塔片少了，`layer_count` 过 3 的门槛提前；
        //   · 少 3 行塔块头（`; FEATURE: Support` 之类的归还行随塔块数走）。
        // 模型段逐行核过：剥掉塔块后与上一版一字不差。678053 → 672284 字节。
        // 2026-11-29 再生（第十一次）：斜肋底部倒角改按「爬升高度」记步（`tower_chamfer_steps`），
        // 不再按片序号。本样本 `TypicalLayerHeight` 是 0.15 而层上是 0.2，两者不同步，
        // 于是前几片的 brim 圈数比旧口径多一圈（12 个斜肋块不变，只多出一圈轮廓）。
        // 剥掉斜肋块核过：其余 18 行差异全是斜肋末端那几段 wipe 与外撤（起点跟着最后一圈走）。
        // 672284 → 684502 字节。
        "42274.2.e2e-A1.config.gcode",
        "a36640a28c272ca5461e2b58600a733304c59d6151fbcee4dd60dae50d7be889",
        684_502,
    ),
];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn vendored_goldens_are_byte_identical_to_vendor_moment() {
    for (name, want_sha, want_len) in VENDORED {
        let bytes = std::fs::read(gc::golden_path(name))
            .unwrap_or_else(|e| panic!("读不到 vendored golden {name}: {e}"));
        assert_eq!(
            bytes.len() as u64,
            *want_len,
            "{name} 字节数变了 —— vendored 副本被改动？"
        );
        let got = hex(&Sha256::digest(&bytes));
        assert_eq!(
            &got, want_sha,
            "{name} 的 sha256 与 vendor 当刻不一致 —— 要么被改动，要么需要走 UPDATE_GOLDEN 并人工审查"
        );
    }
}
