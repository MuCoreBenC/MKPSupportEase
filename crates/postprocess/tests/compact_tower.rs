//! 无稀疏层调度 + 独立紧凑塔净空检测的定向判据。
#![allow(clippy::disallowed_methods)]

use postprocess::ir::Ir;
use postprocess::postproc::compact_tower as ct;

mod common;

type Segment = ((f64, f64), (f64, f64));

fn header(extra: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = vec![
        "; printable_area = 0x0,256x0,256x256,0x256".into(),
        "; extruder_clearance_dist_to_rod = 56.5".into(),
        "; extruder_clearance_height_to_lid = 256".into(),
        "; extruder_clearance_height_to_rod = 25".into(),
        "; extruder_clearance_max_radius = 73".into(),
        "; nozzle_height = 4.76".into(),
        "; z_hop = 0.4".into(),
        "; config_block_end".into(),
    ];
    for s in extra {
        v.push((*s).to_string());
    }
    v
}

fn tower_ir() -> Ir {
    common::install_tables();
    let mut ir = Ir::default();
    ir.machine.machine_type = "A1".to_string();
    ir.machine.nozzle_diameter = 0.4;
    ir.machine.first_layer_height = 0.2;
    ir.machine.typical_layer_height = 0.2;
    ir.machine.min_x = 0.0;
    ir.machine.max_x = 256.0;
    ir.machine.min_y = 0.0;
    ir.machine.max_y = 256.0;
    ir.tower.use_towers = true;
    ir.wiping.outer_structure = "brim".to_string();
    ir.wiping.wiper_x = 20.0;
    ir.wiping.wiper_y = 20.0;
    ir.sheath.base_expand = 5.0;
    ir
}

/// 生成 N 层带模型走线与指定层换笔/涂胶标记的 pass1 行序列。
fn synthetic_lines(layers: &[(f64, f64)], model: &[Segment], glue_layers: &[usize]) -> Vec<String> {
    let mut out = header(&[]);
    for (i, &(z, thickness)) in layers.iter().enumerate() {
        out.push("; CHANGE_LAYER".into());
        out.push(format!("; Z_HEIGHT: {z}"));
        out.push(format!("; LAYER_HEIGHT: {thickness}"));
        if glue_layers.contains(&i) {
            out.push(";Pre-glue preparation".into());
            out.push(";MKP_BEGIN swap ev=1 to=pen z=".to_string() + &format!("{z}"));
            out.push(";Rising Nozzle a little".into());
            out.push(";MKP_END swap".into());
            out.push(format!(";MKP_BEGIN paint ev=1 z={z}"));
            out.push(";MKP_END paint".into());
            out.push(";MKP_BEGIN swap ev=1 to=print z=".to_string() + &format!("{z}"));
            out.push(";MKP_END swap".into());
            out.push(";Prepare for next tower".into());
        }
        out.push(format!(
            "; layer num/total_layer_count: {}/{}",
            i + 1,
            layers.len()
        ));
        out.push("; update layer progress".into());
        out.push("; FEATURE: Outer wall".into());
        for &((x1, y1), (x2, y2)) in model {
            out.push(format!("G1 X{x1} Y{y1}"));
            out.push(format!("G1 X{x2} Y{y2} E0.05"));
        }
    }
    out
}

#[test]
fn schedule_keeps_only_glue_layers_and_compacts_height() {
    let layers: Vec<(f64, f64)> = (1..=6).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let lines = synthetic_lines(&layers, &[((100.0, 100.0), (110.0, 100.0))], &[2, 4]);
    let ir = tower_ir();
    let sched = ct::plan_compact_schedule(&lines, &ir);
    assert!(sched.has_glue_event);
    assert_eq!(sched.first_layer_z, 0.2);
    assert_eq!(sched.layers.len(), 6);
    // 首层底盘保留；第 2、4 层是换笔层，其余跳过。
    assert!(sched.layers[0].retained);
    assert!(!sched.layers[1].retained);
    assert!(sched.layers[2].retained);
    assert!((sched.layers[2].tower_start_z - 0.2).abs() < 1e-9);
    assert!((sched.layers[2].tower_top_z - 0.4).abs() < 1e-9);
    assert!(!sched.layers[3].retained);
    assert!(sched.layers[4].retained);
    assert!((sched.layers[4].tower_start_z - 0.4).abs() < 1e-9);
    assert!((sched.layers[4].tower_top_z - 0.6).abs() < 1e-9);
    assert!(!sched.layers[5].retained);
    assert_eq!(sched.retained_layers, 3);
    assert_eq!(sched.skipped_layers, 2);
    assert!((sched.final_top_z - 0.6).abs() < 1e-9);
}

#[test]
fn gate_skips_smooth_timelapse_and_no_glue() {
    let ir = {
        let mut ir = tower_ir();
        ir.tower.no_sparse_layers = true;
        ir
    };
    let layers: Vec<(f64, f64)> = (1..=3).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let mut lines = synthetic_lines(&layers, &[], &[1]);
    assert_eq!(
        ct::schedule::compact_gate(&lines, &ir),
        ct::schedule::CompactGate::Ok
    );
    lines[0] = "; timelapse_type = 1".into();
    assert_eq!(
        ct::schedule::compact_gate(&lines, &ir),
        ct::schedule::CompactGate::Skip("timelapse-smooth")
    );
    let no_glue = synthetic_lines(&layers, &[], &[]);
    assert_eq!(
        ct::schedule::compact_gate(&no_glue, &ir),
        ct::schedule::CompactGate::Skip("no-glue")
    );
}

fn clearance_state_for(
    layers: &[(f64, f64)],
    glue_layers: &[usize],
    model_segments: &[Segment],
) -> (
    Ir,
    ct::CompactSchedule,
    ct::CompactClearanceParams,
    ct::ClearanceState,
    postprocess::postproc::disk::collision::Box4,
) {
    let ir = tower_ir();
    let lines = synthetic_lines(layers, model_segments, glue_layers);
    let sched = ct::plan_compact_schedule(&lines, &ir);
    let params = ct::parse_header_clearance(&lines, &ir).expect("头部净空字段齐全");
    let printable = ct::clearance::printable_of(&lines, &ir);
    let state = ct::clearance::build_clearance_state(&lines, &sched, printable);
    (ir, sched, params, state, printable)
}

#[test]
fn missing_header_clearance_is_a_named_error() {
    let ir = tower_ir();
    let lines: Vec<String> = vec![
        "; extruder_clearance_dist_to_rod = 56.5".into(),
        "; extruder_clearance_max_radius = 73".into(),
        "; config_block_end".into(),
    ];
    let missing = ct::parse_header_clearance(&lines, &ir).expect_err("缺字段必须报错");
    assert!(missing.contains("extruder_clearance_height_to_rod"));
    assert!(missing.contains("nozzle_height"));
    assert!(missing.contains("z_hop"));
}

#[test]
fn clearance_fields_after_long_config_block_are_found() {
    // 新版 BambuStudio（02.09.02.65）配置块按字母序排到 650 行左右：
    // nozzle_height 在 376 行、z_hop 在 648 行，不能被固定行数上限截断。
    let ir = tower_ir();
    let mut lines = vec![
        "; HEADER_BLOCK_START".to_string(),
        "; BambuStudio 02.09.02.65".to_string(),
        "; HEADER_BLOCK_END".to_string(),
        "; CONFIG_BLOCK_START".to_string(),
    ];
    for i in 0..300 {
        lines.push(format!("; filler_{i} = 0"));
    }
    lines.push("; extruder_clearance_dist_to_rod = 56.5".into());
    lines.push("; extruder_clearance_height_to_lid = 180".into());
    lines.push("; extruder_clearance_height_to_rod = 25".into());
    lines.push("; extruder_clearance_max_radius = 73".into());
    for i in 0..120 {
        lines.push(format!("; filler_b_{i} = 0"));
    }
    lines.push("; nozzle_height = 4.76".into());
    for i in 0..240 {
        lines.push(format!("; filler_c_{i} = 0"));
    }
    lines.push("; z_hop_types = Auto Lift".into());
    lines.push("; z_hop = 0.4".into());
    lines.push("; CONFIG_BLOCK_END".into());
    lines.push("; EXECUTABLE_BLOCK_START".into());
    lines.push("G1 X0 Y0".into());
    lines.push("; nozzle_height = 99".into());

    let p = ct::parse_header_clearance(&lines, &ir).expect("长配置块里的字段必须读到");
    assert!((p.nozzle_height - 4.76).abs() < 1e-9);
    assert!((p.z_hop - 0.4).abs() < 1e-9);
    assert!((p.body_radius - 73.0).abs() < 1e-9);
    assert!((p.rod_height - 20.0).abs() < 1e-9);
    assert!((p.lid_height - 180.0).abs() < 1e-9);
}

#[test]
fn gate_reads_late_header_flags_until_uppercase_config_end() {
    let mut ir = tower_ir();
    ir.tower.no_sparse_layers = true;
    let mut lines = vec!["; CONFIG_BLOCK_START".to_string()];
    for i in 0..600 {
        lines.push(format!("; filler_{i} = 0"));
    }
    lines.push("; timelapse_type = 1".into());
    lines.push("; CONFIG_BLOCK_END".into());
    lines.push("G1 X0 Y0".into());
    lines.push("; timelapse_type = 0".into());
    lines.push(";Rising Nozzle a little".into());
    lines.push(";MKP_BEGIN paint ev=1 z=0.2".into());
    assert_eq!(
        ct::schedule::compact_gate(&lines, &ir),
        ct::schedule::CompactGate::Skip("timelapse-smooth")
    );
}

#[test]
fn model_near_the_tower_is_a_toolhead_collision() {
    // 50 层 0.2 = 10mm 高的模型在塔右侧 11mm 外：热端档（±4.5mm）之外、导风罩档（+27.5mm）之内。
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let segment = [((66.0, 45.0), (68.0, 45.0))];
    let (ir, sched, params, state, printable) = clearance_state_for(&layers, &[5, 40], &segment);
    let geom = ct::tower_geometry(&ir, 10.0, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("应当判定为工具头碰撞");
    assert_eq!(facts.worst.part, "toolhead");
    assert!(facts.worst.layer_index >= 5);
    assert!(facts.offenders.iter().any(|o| o.part == "toolhead"));
    assert!(!facts.conflict_points.is_empty());
    assert!(facts.layers.iter().any(|l| l.collided));
    // 分层事实：按 from_z 升序，X 横梁 20mm 现排在工具头本体 23.6mm 之前。
    let ids: Vec<&str> = facts.head_layers.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, vec!["hotend", "shroud", "beam", "body"]);
    let shroud = facts.head_layers.iter().find(|l| l.id == "shroud").unwrap();
    assert!((shroud.from_z - 4.0).abs() < 1e-9);
    assert!(shroud.sweep.x_min <= 66.0 && shroud.sweep.x_max >= 68.0);
}

#[test]
fn profiles_project_model_height_along_x_and_y() {
    // 50 层 0.2 = 10mm 高的模型在 (66..68, 45)：正视剪影在 X≈67 处到 10mm，左视在 Y≈45 处到 10mm。
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let segment = [((66.0, 45.0), (68.0, 45.0))];
    let (ir, sched, params, state, printable) = clearance_state_for(&layers, &[5, 40], &segment);
    let geom = ct::tower_geometry(&ir, 10.0, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("应当判定为工具头碰撞");
    assert!(!facts.front_profile.is_empty() && facts.front_profile.len() <= 120);
    assert!(!facts.side_profile.is_empty() && facts.side_profile.len() <= 120);
    let near_peak = |profile: &[[f64; 2]], at: f64| -> f64 {
        profile
            .iter()
            .filter(|p| (p[0] - at).abs() <= 4.0)
            .map(|p| p[1])
            .fold(0.0, f64::max)
    };
    assert!(
        (near_peak(&facts.front_profile, 67.0) - 10.0).abs() < 0.25,
        "正面剪影 X≈67 处高度应为 10mm：{:?}",
        facts.front_profile
    );
    assert!(
        (near_peak(&facts.side_profile, 45.0) - 10.0).abs() < 0.25,
        "左侧剪影 Y≈45 处高度应为 10mm：{:?}",
        facts.side_profile
    );
    // 远处应为基线 0（同一列/行最大高度只在模型所在处抬高）。
    let far_front = facts
        .front_profile
        .iter()
        .filter(|p| (p[0] - 140.0).abs() <= 2.0)
        .map(|p| p[1])
        .fold(0.0, f64::max);
    assert!(far_front < 1e-9, "远处无模型应为 0：{far_front}");
    let json = serde_json::to_string(&facts).expect("事实可序列化");
    assert!(json.contains("\"frontProfile\""));
    assert!(json.contains("\"sideProfile\""));
}

#[test]
fn hotend_layer_is_tighter_than_shroud_near_the_tower() {
    // 塔后侧 7.8mm（喷嘴圈 3.8mm 之外、热端扫掠 +9.5mm 之内）：只允许上升 1.9mm，部件归「喷嘴」。
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let segment = [((40.0, 62.0), (42.0, 62.0))];
    let (ir, sched, params, state, printable) = clearance_state_for(&layers, &[5, 40], &segment);
    let geom = ct::tower_geometry(&ir, 10.0, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("热端扫掠范围内应当碰撞");
    assert_eq!(facts.worst.part, "nozzle");
    assert!((facts.worst.allowed_rise - 1.9).abs() < 1e-9);
}

#[test]
fn rod_height_caps_at_20mm_and_margin_catches_23mm_rise() {
    // 头部声明 25mm 统一按 20mm 判（留 5mm 容错）；若头部本身更小则取更小值。
    assert!((ct::clearance::effective_rod_height(25.0) - 20.0).abs() < 1e-9);
    assert!((ct::clearance::effective_rod_height(15.0) - 15.0).abs() < 1e-9);
    assert!((ct::clearance::ROD_HEIGHT_CAP_MM - 20.0).abs() < 1e-9);

    // 130 层 0.2 = 26mm：模型在 X 横梁 Y 带内，打塔层时已打印到约 24mm，
    // 比塔高 + 20mm 大、比旧 25mm 小 ⇒ 按 20mm 必须判撞。
    let layers: Vec<(f64, f64)> = (1..=130).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let rod_model = [((150.0, 85.0), (152.0, 85.0))];
    let (ir, sched, params, state, printable) =
        clearance_state_for(&layers, &[10, 120], &rod_model);
    assert!((params.rod_height - 20.0).abs() < 1e-9);
    let geom = ct::tower_geometry(&ir, sched.final_top_z, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("高于 20mm 容错线应判 X 杆碰撞");
    assert_eq!(facts.worst.part, "rod");
    assert!((facts.worst.allowed_rise - 20.0).abs() < 1e-9);
    assert!(
        facts.worst.max_rise > 20.0 && facts.worst.max_rise < 25.0,
        "此例高于 20 但低于旧 25：{}",
        facts.worst.max_rise
    );
    assert!(
        facts
            .head_layers
            .iter()
            .find(|l| l.id == "beam")
            .is_some_and(|l| (l.from_z - 20.0).abs() < 1e-9)
    );
}

#[test]
fn far_model_in_rod_band_is_a_rod_collision_but_lid_band_is_safe() {
    // 150 层 0.2 = 30mm：X 远、Y 落在 X 横梁相对喷嘴的实测区间（+35.2…+57.1）内 ⇒
    // 撞 X 杆（有效杆高 20mm，头部 25mm 留 5mm 容错）。
    let layers: Vec<(f64, f64)> = (1..=150).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let rod_model = [((150.0, 85.0), (152.0, 85.0))];
    let (ir, sched, params, state, printable) =
        clearance_state_for(&layers, &[10, 140], &rod_model);
    let geom = ct::tower_geometry(&ir, 30.0, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("应当判定为 X 杆碰撞");
    assert_eq!(facts.worst.part, "rod");
    assert!((facts.worst.allowed_rise - 20.0).abs() < 1e-9);

    // Y 在横梁区间之外（Y=180、Y=40 在塔的同一 Y 带但不在横梁后方）⇒ 上盖高度 256，安全。
    for y in [180.0, 40.0] {
        let safe_model = [((150.0, y), (152.0, y))];
        let (ir, sched, params, state, printable) =
            clearance_state_for(&layers, &[10, 140], &safe_model);
        let geom = ct::tower_geometry(&ir, 30.0, &params, printable);
        assert!(
            ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable).is_none(),
            "y={y} 不该撞"
        );
    }
}

#[test]
fn same_y_beside_tower_beyond_shroud_is_safe_with_model_profile() {
    // 模型与塔同 Y、右侧 45mm：旧对称圆环（72.8mm）会判工具头撞；
    // A1 分层轮廓的导风罩只到 +27.5mm，且不在横梁 Y 区间 ⇒ 安全。
    let layers: Vec<(f64, f64)> = (1..=150).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let side_model = [((100.0, 45.0), (102.0, 45.0))];
    let (ir, sched, params, state, printable) =
        clearance_state_for(&layers, &[10, 140], &side_model);
    let geom = ct::tower_geometry(&ir, 30.0, &params, printable);
    assert!(ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable).is_none());

    // 没有分层表的机型（X1C）走旧单档逻辑：同一位置仍按工具头 72.8mm 圆环判撞。
    let mut ir_old = tower_ir();
    ir_old.machine.machine_type = "X1C".to_string();
    let lines = synthetic_lines(&layers, &side_model, &[10, 140]);
    let sched_old = ct::plan_compact_schedule(&lines, &ir_old);
    let params_old = ct::parse_header_clearance(&lines, &ir_old).expect("头部净空字段齐全");
    let state_old = ct::clearance::build_clearance_state(&lines, &sched_old, printable);
    let geom_old = ct::tower_geometry(&ir_old, 30.0, &params_old, printable);
    assert!(geom_old.head_layers.is_empty());
    let facts_old = ct::clearance::evaluate_collision(
        &state_old,
        &geom_old,
        &params_old,
        &sched_old,
        printable,
    )
    .expect("旧口径应当判定工具头碰撞");
    assert_eq!(facts_old.worst.part, "toolhead");
    assert!((facts_old.worst.allowed_rise - params_old.nozzle_height).abs() < 1e-9);
}

#[test]
fn model_growing_after_tower_stops_is_not_a_collision() {
    /* 用户口径（2026-12-21）：只在真正打压缩塔的那些层，检查当时模型已打印高度是否比塔高
     * 超过杆净空；塔先停、之后模型继续长高（这里长到 60mm）不应再算碰撞。 */
    let ir = tower_ir();
    let layers: Vec<(f64, f64)> = (1..=300).map(|i| (i as f64 * 0.2, 0.2)).collect();
    /* 涂胶/打塔只在最早两层（z=0.6/1.0），之后不再打塔；模型继续打到 60mm。 */
    let glue = [2usize, 4];
    let model = [((150.0, 85.0), (152.0, 85.0))];
    let lines = synthetic_lines(&layers, &model, &glue);
    let sched = ct::plan_compact_schedule(&lines, &ir);
    let retained: Vec<usize> = sched
        .layers
        .iter()
        .filter(|l| l.retained && !l.slices.is_empty())
        .map(|l| l.index)
        .collect();
    assert!(!retained.is_empty() && retained.iter().all(|&i| i <= 4));
    let printable = ct::clearance::printable_of(&lines, &ir);
    let state = ct::clearance::build_clearance_state(&lines, &sched, printable);
    let params = ct::parse_header_clearance(&lines, &ir).expect("头部净空字段齐全");
    let geom = ct::tower_geometry(&ir, sched.final_top_z, &params, printable);
    let idx = 85usize * state.cols + 150usize;
    assert!(
        state.final_top[idx] > 50.0,
        "最终模型高度应到 60mm：{}",
        state.final_top[idx]
    );
    assert!(
        (state.w[idx] as f64) < params.rod_height,
        "打塔层时模型还不高，W 应远小于杆净空：{}",
        state.w[idx]
    );
    assert!(ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable).is_none());
    assert!(!ct::clearance::state_collides_at(
        &state,
        &ir,
        sched.final_top_z,
        &params,
        printable,
        [20.0, 20.0]
    ));
}

#[test]
fn cell_touching_beam_sweep_by_fraction_is_detected_and_relocation_avoids_it() {
    /* 190 文件同型：模型格中心在 beam sweep 下沿之外不足半格，但格子方块（1mm）压进扫掠带。
     * 旧实现只看格中心会漏；现在整格求交必须判为 X 杆碰撞。 */
    let ir = tower_ir();
    let layers: Vec<(f64, f64)> = (1..=300).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let glue = [10usize, 290];
    let base_lines = synthetic_lines(&layers, &[], &glue);
    let sched0 = ct::plan_compact_schedule(&base_lines, &ir);
    let params = ct::parse_header_clearance(&base_lines, &ir).expect("头部净空字段齐全");
    let printable = ct::clearance::printable_of(&base_lines, &ir);
    let geom0 = ct::tower_geometry(&ir, sched0.final_top_z, &params, printable);
    let beam = geom0
        .head_layers
        .iter()
        .find(|l| l.id == "beam")
        .expect("A1 有 beam 档");
    let cy = (beam.sweep.y_min - 0.5).floor() + 0.5;
    assert!(
        cy < beam.sweep.y_min && cy + 0.5 > beam.sweep.y_min,
        "构造的格子中心应在 sweep 外、格子方块压进 sweep：cy={cy}, y_min={}",
        beam.sweep.y_min
    );

    let model = [((150.0, cy), (152.0, cy))];
    let lines = synthetic_lines(&layers, &model, &glue);
    let sched = ct::plan_compact_schedule(&lines, &ir);
    let state = ct::clearance::build_clearance_state(&lines, &sched, printable);
    let geom = ct::tower_geometry(&ir, sched.final_top_z, &params, printable);
    let c = 150usize;
    let r = cy.floor() as usize;
    let w = state.w[r * state.cols + c] as f64;
    assert!(w > params.rod_height, "该格模型上升 {w} 应超过杆高");

    assert!(
        ct::clearance::state_collides_at(
            &state,
            &ir,
            sched.final_top_z,
            &params,
            printable,
            [20.0, 20.0]
        ),
        "整格方块压进 beam sweep 应判撞"
    );
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("整格方块压进 beam sweep 应生成碰撞事实");
    assert_eq!(facts.worst.part, "rod");

    // 自动找安全位也必须避开这格（且返回位置要过同一个 evaluate_collision 复检）。
    let occ = postprocess::postproc::disk::collision::occupancy_of(&[], &printable);
    let pos = ct::find_safe_position(&ir, &state, &occ, sched.final_top_z, &params, printable)
        .expect("盘上还有安全位");
    assert!(!ct::clearance::state_collides_at(
        &state,
        &ir,
        sched.final_top_z,
        &params,
        printable,
        pos
    ));
    let mut probe = ir.clone();
    probe.wiping.wiper_x = pos[0];
    probe.wiping.wiper_y = pos[1];
    let geom2 = ct::tower_geometry(&probe, sched.final_top_z, &params, printable);
    assert!(
        ct::clearance::evaluate_collision(&state, &geom2, &params, &sched, printable).is_none()
    );
}

#[test]
fn relocation_finds_a_safe_spot_and_avoids_model() {
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let near = [((66.0, 45.0), (68.0, 45.0))];
    let (ir, sched, params, state, printable) = clearance_state_for(&layers, &[5, 40], &near);
    let geom = ct::tower_geometry(&ir, 10.0, &params, printable);
    assert!(ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable).is_some());
    let occ = postprocess::postproc::disk::collision::occupancy_of(&[], &printable);
    let pos = ct::find_safe_position(&ir, &state, &occ, 10.0, &params, printable)
        .expect("板上应当有安全位置");
    assert!(pos[0] >= 0.0 && pos[1] >= 0.0);
    assert!(!ct::clearance::state_collides_at(
        &state, &ir, 10.0, &params, printable, pos
    ));
}

#[test]
fn compact_height_replaces_original_height_in_old_collision_bbox() {
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let mut lines = synthetic_lines(&layers, &[((60.0, 45.0), (62.0, 45.0))], &[5, 40]);
    let at = lines
        .iter()
        .position(|l| l == "; config_block_end")
        .expect("配置块结尾");
    lines.insert(at, "; max_z_height: 141".to_string());
    let mut ir = tower_ir();
    ir.tower.no_sparse_layers = true;
    ir.wiping.outer_structure = "rib".to_string();
    ir.rib.width = 8.0;

    let compact_top = ct::estimate_compact_top_z(&lines, &ir).expect("应估出压缩塔顶");
    assert!(
        (compact_top - 0.6).abs() < 1e-6,
        "compact_top={compact_top}"
    );
    let compact = ct::detect_tower_collision_for_compact(&lines, &ir);
    let original = postprocess::postproc::disk::detect_tower_collision(&lines, &ir);
    let max_z = postprocess::postproc::disk::collision::max_z_of(&lines);
    assert!(
        compact.tower_height < original.tower_height,
        "压缩塔高 {} 应小于原始塔高 {}（max_z_of={max_z}）",
        compact.tower_height,
        original.tower_height
    );
    let compact_bbox = compact.tower_bbox.expect("塔框应在");
    let original_bbox = original.tower_bbox.expect("塔框应在");
    assert!(
        compact_bbox.width() < original_bbox.width(),
        "压缩塔框应更小：{} vs {}",
        compact_bbox.width(),
        original_bbox.width()
    );

    // 关闭开关时完全不估算，检测逐字走原版。
    ir.tower.no_sparse_layers = false;
    assert!(ct::estimate_compact_top_z(&lines, &ir).is_none());
    let off = ct::detect_tower_collision_for_compact(&lines, &ir);
    assert_eq!(off.tower_height, original.tower_height);
    assert_eq!(off.tower_bbox, original.tower_bbox);
}

#[test]
fn rebase_tower_anchors_translates_only_anchor_lines_and_keeps_format() {
    let mut lines: Vec<String> = vec![
        "G1 X10 Y10 E1.0".into(),
        ";Prepare for next tower".into(),
        "G1 X31.49 Y21.68 ; old anchor".into(),
        ";Prepare for next tower".into(),
        "G1 X20.0 Y10.19".into(),
        ";Prepare for next tower".into(),
        "G1 X5.5".into(),
        ";Prepare for next tower".into(),
        "G1 Y7.25 ; only y".into(),
        ";Prepare for next tower".into(),
        "G1 X1 Y2 E0.5".into(),
        ";Prepare for next tower".into(),
        ";Prepare for next tower".into(),
    ];
    let changed = ct::rebase_tower_anchors(&mut lines, 10.0, -5.5);
    assert_eq!(changed, 4);
    assert_eq!(lines[0], "G1 X10 Y10 E1.0", "带 E 的移动不是锚点");
    assert_eq!(
        lines[2], "G1 X41.49 Y16.18 ; old anchor",
        "双轴 + 注释 + 小数位保留"
    );
    assert_eq!(lines[4], "G1 X30.0 Y4.69", "一位/两位小数各自保留");
    assert_eq!(lines[6], "G1 X15.5", "只平移存在的轴");
    assert_eq!(lines[8], "G1 Y1.75 ; only y");
    assert_eq!(lines[10], "G1 X1 Y2 E0.5", "带 E 的行不动");
    // 没有 marker、没有锚点、或位移为零时一条不改。
    let mut missing = vec![
        "G1 X31.49 Y21.68".to_string(),
        "; something else".to_string(),
    ];
    assert_eq!(ct::rebase_tower_anchors(&mut missing, 10.0, 10.0), 0);
    assert_eq!(missing[0], "G1 X31.49 Y21.68");
    let mut zero = vec![
        "G1 X31.49 Y21.68".to_string(),
        ";Prepare for next tower".to_string(),
    ];
    assert_eq!(ct::rebase_tower_anchors(&mut zero, 0.0, 0.0), 0);
    assert_eq!(zero[0], "G1 X31.49 Y21.68");
}

fn clearance_with_y_offset(
    y_offset: f64,
) -> (
    ct::CompactClearanceParams,
    ct::CompactTowerGeometry,
    postprocess::postproc::disk::collision::Box4,
) {
    let mut ir = tower_ir();
    ir.toolhead.y_offset = y_offset;
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let lines = synthetic_lines(&layers, &[], &[5, 40]);
    let params = ct::parse_header_clearance(&lines, &ir).expect("头部净空字段齐全");
    let printable = ct::clearance::printable_of(&lines, &ir);
    let geom = ct::tower_geometry(&ir, 10.0, &params, printable);
    (params, geom, printable)
}

fn poly_bounds(poly: &[[f64; 2]]) -> (f64, f64, f64, f64) {
    poly.iter().fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |(x0, x1, y0, y1), p| (x0.min(p[0]), x1.max(p[0]), y0.min(p[1]), y1.max(p[1])),
    )
}

#[test]
fn toolhead_front_extra_adds_y_offset_only_on_front_side() {
    let (p0, g0, _) = clearance_with_y_offset(0.0);
    let (p23, g23, _) = clearance_with_y_offset(23.0);
    let (p27, g27, _) = clearance_with_y_offset(27.0);
    let (p_neg, g_neg, _) = clearance_with_y_offset(-5.0);
    let margin = ct::clearance::TOOLHEAD_FRONT_EXTRA_MARGIN_MM;
    assert!(margin.abs() < 1e-9, "占位余量常量当前先固定 0");
    assert!((p0.front_extra).abs() < 1e-9);
    assert!((p23.front_extra - (23.0 + margin)).abs() < 1e-9);
    assert!((p27.front_extra - (27.0 + margin)).abs() < 1e-9);
    assert!((p_neg.front_extra).abs() < 1e-9, "负偏移不额外扩展");

    // 0 / 负偏移与旧对称几何完全一致。
    assert_eq!(g0.body_base, g0.hull);
    assert_eq!(g_neg.body_base, g_neg.hull);

    // 只动 −Y 下沿，其余三边不动。
    assert!((g23.body_base.y_min - (g23.hull.y_min - p23.front_extra)).abs() < 1e-9);
    assert_eq!(g23.body_base.y_max, g23.hull.y_max);
    assert_eq!(g23.body_base.x_min, g23.hull.x_min);
    assert_eq!(g23.body_base.x_max, g23.hull.x_max);
    assert_eq!(g27.body_base.y_max, g27.hull.y_max);
    assert!(
        (g27.body_base.y_min - (g23.body_base.y_min - 4.0)).abs() < 1e-9,
        "offset 27 比 23 再多伸 4mm"
    );

    // 杆带与喷嘴圈完全不受 Y 偏移影响。
    let rod_expected_min = g23.hull.y_min - p23.rod_distance * 0.5;
    let rod_expected_max = g23.hull.y_max + p23.rod_distance * 0.5;
    assert!((g23.rod_band.y_min - rod_expected_min).abs() < 1e-9);
    assert!((g23.rod_band.y_max - rod_expected_max).abs() < 1e-9);
    assert_eq!(g23.rod_band, g0.rod_band);
    assert_eq!(g23.nozzle_ring, g0.nozzle_ring);

    // 工具头净空圈：比对称圈只向下多伸 front_extra。
    let (x0, x1, y0, _) = poly_bounds(&g0.body_ring);
    let (bx0, bx1, by0, by1) = poly_bounds(&g23.body_ring);
    assert!((x0 - bx0).abs() < 1e-6 && (x1 - bx1).abs() < 1e-6);
    assert!(
        (by1 - poly_bounds(&g0.body_ring).3).abs() < 1e-6,
        "后侧不变"
    );
    assert!(
        (y0 - by0 - p23.front_extra).abs() < 1e-6,
        "前侧多伸出 front_extra"
    );
}

#[test]
fn front_extension_catches_model_below_tower_and_relocation_avoids_it() {
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    /* 塔在 (100,100)：塔壳（含螺旋包络）y_min≈105.3；导风罩前侧后移 17.5，
     * front_extra=23 时前侧扫掠下沿≈64.8。模型放在 Y=70：
     * 无偏移时在前侧扫掠外（>87.8），加偏移后落在里面。 */
    let segment = [((115.0, 70.0), (117.0, 70.0))];
    let mut ir = tower_ir();
    ir.wiping.wiper_x = 100.0;
    ir.wiping.wiper_y = 100.0;
    ir.toolhead.y_offset = 23.0;
    let lines = synthetic_lines(&layers, &segment, &[5, 40]);
    let sched = ct::plan_compact_schedule(&lines, &ir);
    let params = ct::parse_header_clearance(&lines, &ir).expect("头部净空字段齐全");
    let printable = ct::clearance::printable_of(&lines, &ir);
    let state = ct::clearance::build_clearance_state(&lines, &sched, printable);
    let geom = ct::tower_geometry(&ir, 10.0, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("前侧扩展带里的模型应判工具头碰撞");
    assert_eq!(facts.worst.part, "toolhead");
    assert!(facts.offenders.iter().any(|o| o.part == "toolhead"));
    assert!(ct::clearance::state_collides_at(
        &state,
        &ir,
        10.0,
        &params,
        printable,
        [100.0, 100.0]
    ));

    // 同一模型、同一塔位，没有 Y 偏移时落在旧对称净空圈外 ⇒ 不撞。
    let mut ir0 = ir.clone();
    ir0.toolhead.y_offset = 0.0;
    let params0 = ct::parse_header_clearance(&lines, &ir0).expect("头部净空字段齐全");
    let geom0 = ct::tower_geometry(&ir0, 10.0, &params0, printable);
    assert!(
        ct::clearance::evaluate_collision(&state, &geom0, &params0, &sched, printable).is_none()
    );

    // 挪塔搜索同样按新形状复检，必须避开前侧扩展区。
    let occ = postprocess::postproc::disk::collision::occupancy_of(&[], &printable);
    let pos = ct::find_safe_position(&ir, &state, &occ, 10.0, &params, printable)
        .expect("板上应当还有安全位置");
    assert!(pos != [100.0, 100.0]);
    assert!(!ct::clearance::state_collides_at(
        &state, &ir, 10.0, &params, printable, pos
    ));
}

#[test]
fn rebase_tower_anchors_also_covers_bottom_glue_entries() {
    let ir = tower_ir();
    let mut entries = vec![
        postprocess::ir::BottomGlueEntry {
            target_z: 0.4,
            lines: vec![
                "G1 X12 Y8".into(),
                "G1 X31.49 Y21.68".into(),
                ";Prepare for next tower".into(),
                "M109 S200".into(),
            ],
        },
        postprocess::ir::BottomGlueEntry {
            target_z: 0.8,
            lines: vec!["G1 X31.49 Y21.68".into(), ";Prepare for next tower".into()],
        },
    ];
    let _ = ir;
    let (dx, dy) = (120.5, 80.25);
    for e in &mut entries {
        ct::rebase_tower_anchors(&mut e.lines, dx, dy);
    }
    assert_eq!(entries[0].lines[0], "G1 X12 Y8", "底涂块里的非锚点行不动");
    assert_eq!(entries[0].lines[1], "G1 X151.99 Y101.93");
    assert_eq!(entries[1].lines[0], "G1 X151.99 Y101.93");
}

#[test]
fn p_series_uses_whole_xy_range_with_fixed_20mm_clearance() {
    // P 系列（P1S）：模型在工具头整块 XY 范围内（远离 X 轴横杆 Y 带）且高出压缩塔顶 >20mm
    // ⇒ 仍按整范围判 toolhead 碰撞，允许上升固定 20mm（不看头部 height_to_rod=25）。
    let layers: Vec<(f64, f64)> = (1..=150).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let model = [((100.0, 100.0), (102.0, 100.0))];
    let mut ir = tower_ir();
    ir.machine.machine_type = "P1S".to_string();
    let lines = synthetic_lines(&layers, &model, &[5, 120]);
    let sched = ct::plan_compact_schedule(&lines, &ir);
    let params = ct::parse_header_clearance(&lines, &ir).expect("头部净空字段齐全");
    let printable = ct::clearance::printable_of(&lines, &ir);
    let state = ct::clearance::build_clearance_state(&lines, &sched, printable);
    let geom = ct::tower_geometry(&ir, sched.final_top_z, &params, printable);
    assert_eq!(geom.profile_family, "p");
    assert_eq!(
        geom.head_layers.len(),
        1,
        "P 系列只有整块范围一档，不单独建杆带"
    );
    assert!((geom.head_layers[0].from_z - 20.0).abs() < 1e-9);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("高出 20mm 应判撞");
    assert_eq!(facts.worst.part, "toolhead");
    assert!(
        (facts.worst.allowed_rise - 20.0).abs() < 1e-9,
        "固定 20mm 口径"
    );
    assert_eq!(facts.profile_family, "p");

    // 整个热床远处角落同样按 20mm 判（不只是 X 轴横杆带 / 塔近旁工具头范围）。
    let far_layers: Vec<(f64, f64)> = (1..=150).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let far_model = [((240.0, 240.0), (242.0, 240.0))];
    let far_lines = synthetic_lines(&far_layers, &far_model, &[5, 120]);
    let far_sched = ct::plan_compact_schedule(&far_lines, &ir);
    let far_params = ct::parse_header_clearance(&far_lines, &ir).expect("头部净空字段齐全");
    let far_state = ct::clearance::build_clearance_state(&far_lines, &far_sched, printable);
    let far_geom = ct::tower_geometry(&ir, far_sched.final_top_z, &far_params, printable);
    let far_facts = ct::clearance::evaluate_collision(
        &far_state,
        &far_geom,
        &far_params,
        &far_sched,
        printable,
    )
    .expect("整个热床远角高出 20mm 也应判撞");
    assert!((far_facts.worst.allowed_rise - 20.0).abs() < 1e-9);

    // 模型高出不超过 20mm ⇒ 整范围安全。
    let low_layers: Vec<(f64, f64)> = (1..=100).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let lines_low = synthetic_lines(&low_layers, &model, &[5, 95]);
    let sched_low = ct::plan_compact_schedule(&lines_low, &ir);
    let params_low = ct::parse_header_clearance(&lines_low, &ir).expect("头部净空字段齐全");
    let state_low = ct::clearance::build_clearance_state(&lines_low, &sched_low, printable);
    let geom_low = ct::tower_geometry(&ir, sched_low.final_top_z, &params_low, printable);
    assert!(
        ct::clearance::evaluate_collision(
            &state_low,
            &geom_low,
            &params_low,
            &sched_low,
            printable
        )
        .is_none()
    );
}

#[test]
fn skipped_short_glue_layers_do_not_cause_tower_collision() {
    let layers: Vec<(f64, f64)> = (1..=120).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let model = [((60.0, 50.0), (62.0, 50.0))];
    let mut lines = synthetic_lines(&layers, &model, &[5, 110]);
    // 给两个涂胶层加上可估算时长的短涂胶运动 + Support 特征（1s < 120s ⇒ 跳过塔片）。
    let mut i = 0;
    while i < lines.len() {
        if lines[i].starts_with(";MKP_BEGIN paint") {
            lines.insert(i, "; FEATURE: Support body".into());
            i += 1;
            lines[i + 1] = "G1 F600".into();
            lines.insert(i + 2, "G1 X10 Y0 E0.5".into());
            lines.insert(i + 3, ";MKP_END paint".into());
            i += 5;
        } else {
            i += 1;
        }
    }
    let mut ir = tower_ir();
    ir.tower.no_sparse_support_purge = true;
    ir.tower.no_sparse_support_skip_tower = true;
    ir.tower.no_sparse_support_skip_tower_seconds = 120.0;
    let sched = ct::plan_compact_schedule(&lines, &ir);
    assert!(
        sched.layers.iter().any(|l| l.short_glue_skip),
        "短涂胶层应被派生为跳过塔片"
    );
    assert!(
        sched
            .layers
            .iter()
            .filter(|l| l.retained)
            .all(|l| l.index == 0 || l.slices.is_empty()),
        "跳过塔片层不得生成塔片"
    );
    let params = ct::parse_header_clearance(&lines, &ir).expect("头部净空字段齐全");
    let printable = ct::clearance::printable_of(&lines, &ir);
    let state = ct::clearance::build_clearance_state(&lines, &sched, printable);
    let geom = ct::tower_geometry(&ir, sched.final_top_z, &params, printable);
    assert!(
        ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable).is_none(),
        "所有涂胶层都跳过塔片时没有回塔运动，不应判碰撞"
    );
    assert!(
        state.layer_meta.is_empty(),
        "跳过塔片层不得进入逐层碰撞采样"
    );
}

#[test]
fn candidate_search_matches_full_judge_and_rejects_back_model_grazing() {
    // 两个高模型：前面一个挡住原塔位，后面一个挡住“往后退一截”的贴边候选。
    // 候选搜索与完整评估必须给出同一结论，且返回的每个候选都经完整复检干净。
    let layers: Vec<(f64, f64)> = (1..=300).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let model = [
        ((110.0, 50.0), (160.0, 50.0)),
        ((110.0, 148.0), (160.0, 148.0)),
    ];
    let lines = synthetic_lines(&layers, &model, &[5, 250]);
    let ir = tower_ir();
    let sched = ct::plan_compact_schedule(&lines, &ir);
    let params = ct::parse_header_clearance(&lines, &ir).expect("头部净空字段齐全");
    let printable = ct::clearance::printable_of(&lines, &ir);
    let state = ct::clearance::build_clearance_state(&lines, &sched, printable);
    let occ = postprocess::postproc::disk::collision::occupancy_of(&lines, &printable);

    // 原塔位（15,15）撞前面模型。
    let geom0 = ct::tower_geometry_at(&ir, [15.0, 15.0], sched.final_top_z, &params, printable);
    assert!(
        ct::clearance::evaluate_collision(&state, &geom0, &params, &sched, printable).is_some()
    );
    // 贴边候选（15,115）在完整判据下撞后面模型，快速判据必须同样为真。
    let geom1 = ct::tower_geometry_at(&ir, [15.0, 115.0], sched.final_top_z, &params, printable);
    assert!(
        ct::clearance::evaluate_collision(&state, &geom1, &params, &sched, printable).is_some()
    );
    assert!(ct::clearance::state_collides_at(
        &state,
        &ir,
        sched.final_top_z,
        &params,
        printable,
        [15.0, 115.0]
    ));

    // 多个候选位置逐一核对两条判据一致。
    for &pos in &[[15.0, 15.0], [15.0, 115.0], [120.0, 140.0], [180.0, 200.0]] {
        let g = ct::tower_geometry_at(&ir, pos, sched.final_top_z, &params, printable);
        let full =
            ct::clearance::evaluate_collision(&state, &g, &params, &sched, printable).is_some();
        let fast = ct::clearance::state_collides_at(
            &state,
            &ir,
            sched.final_top_z,
            &params,
            printable,
            pos,
        );
        assert_eq!(full, fast, "候选 {pos:?} 两条判据不一致");
    }

    let safe =
        ct::search_safe_positions(&ir, &state, &occ, sched.final_top_z, &params, printable, 64);
    assert!(!safe.is_empty(), "板上应有其它安全位");
    for (i, c) in safe.iter().enumerate() {
        let g = ct::tower_geometry_at(&ir, c.pos, sched.final_top_z, &params, printable);
        assert!(
            ct::clearance::evaluate_collision(&state, &g, &params, &sched, printable).is_none(),
            "候选 #{i} {:?} 必须通过完整复检",
            c.pos
        );
        assert!(!ct::clearance::state_collides_at(
            &state,
            &ir,
            sched.final_top_z,
            &params,
            printable,
            c.pos
        ));
        if i > 0 {
            assert!(
                safe[i - 1].distance_mm <= c.distance_mm + 1e-9,
                "候选应按距离排序"
            );
        }
    }
    assert!(
        safe.iter()
            .all(|c| !(c.pos[0] == 15.0 && c.pos[1] == 115.0)),
        "贴边撞后方模型的 (15,115) 不能出现在安全候选里"
    );
}

#[test]
fn clearance_margin_catches_near_model_and_candidates_stay_clean() {
    // 模型离导风罩扫掠右缘 x_max=84.01 约 4mm：无余量时安全，默认 5mm 余量下判工具头撞。
    let layers: Vec<(f64, f64)> = (1..=150).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let model = [((88.0, 30.0), (88.5, 30.0))];
    let (ir, sched, mut params, state, printable) = clearance_state_for(&layers, &[5, 120], &model);
    assert_eq!(params.collision_margin, 0.0);
    let geom = ct::tower_geometry(&ir, sched.final_top_z, &params, printable);
    assert!(
        ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable).is_none(),
        "余量 0 时同一位置应安全"
    );
    assert!(!ct::clearance::state_collides_at(
        &state,
        &ir,
        sched.final_top_z,
        &params,
        printable,
        [20.0, 20.0]
    ));

    params.collision_margin = 5.0;
    let geom5 = ct::tower_geometry(&ir, sched.final_top_z, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom5, &params, &sched, printable)
        .expect("5mm 余量应把 4mm 模型判进碰撞区");
    assert_eq!(facts.worst.part, "toolhead");
    assert!((facts.worst.allowed_rise - 4.0).abs() < 1e-9);
    assert!((facts.collision_margin - 5.0).abs() < 1e-9);
    assert!((facts.clearance.collision_margin - 5.0).abs() < 1e-9);
    assert!(ct::clearance::state_collides_at(
        &state,
        &ir,
        sched.final_top_z,
        &params,
        printable,
        [20.0, 20.0]
    ));

    // 候选搜索与完整复检共用同一带余量判据；返回的每个候选都通过两者。
    let occ = postprocess::postproc::disk::collision::occupancy_of(&[], &printable);
    let safe =
        ct::search_safe_positions(&ir, &state, &occ, sched.final_top_z, &params, printable, 8);
    assert!(!safe.is_empty(), "板上应有带余量的安全位");
    for c in &safe {
        assert!(!ct::clearance::state_collides_at(
            &state,
            &ir,
            sched.final_top_z,
            &params,
            printable,
            c.pos
        ));
        let g = ct::tower_geometry_at(&ir, c.pos, sched.final_top_z, &params, printable);
        assert!(
            ct::clearance::evaluate_collision(&state, &g, &params, &sched, printable).is_none(),
            "候选 {:?} 应通过带余量完整复检",
            c.pos
        );
    }

    // P 系列整床 20mm 口径不因余量被削弱。
    let mut p_ir = tower_ir();
    p_ir.machine.machine_type = "P1S".to_string();
    p_ir.tower.no_sparse_clearance_margin = 10.0;
    let p_model = [((100.0, 100.0), (102.0, 100.0))];
    let p_lines = synthetic_lines(&layers, &p_model, &[5, 120]);
    let p_sched = ct::plan_compact_schedule(&p_lines, &p_ir);
    let p_params = ct::parse_header_clearance(&p_lines, &p_ir).expect("头部净空字段齐全");
    assert_eq!(p_params.collision_margin, 10.0);
    let p_state = ct::clearance::build_clearance_state(&p_lines, &p_sched, printable);
    let p_geom = ct::tower_geometry(&p_ir, p_sched.final_top_z, &p_params, printable);
    let p_facts =
        ct::clearance::evaluate_collision(&p_state, &p_geom, &p_params, &p_sched, printable)
            .expect("P 系列仍应判撞");
    assert!((p_facts.worst.allowed_rise - 20.0).abs() < 1e-9);
}
