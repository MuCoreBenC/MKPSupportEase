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
fn model_near_the_tower_is_a_toolhead_collision() {
    // 50 层 0.2 = 10mm 高的模型紧贴塔右侧（X=60，距塔壳 2.96 左右）。
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let segment = [((60.0, 45.0), (62.0, 45.0))];
    let (ir, sched, params, state, printable) = clearance_state_for(&layers, &[5, 40], &segment);
    let geom = ct::tower_geometry(&ir, 10.0, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("应当判定为工具头碰撞");
    assert_eq!(facts.worst.part, "toolhead");
    assert!(facts.worst.layer_index >= 5);
    assert!(facts.offenders.iter().any(|o| o.part == "toolhead"));
    assert!(!facts.conflict_points.is_empty());
    assert!(facts.layers.iter().any(|l| l.collided));
}

#[test]
fn far_model_in_rod_band_is_a_rod_collision_but_lid_band_is_safe() {
    // 150 层 0.2 = 30mm：X 远、Y 与塔的杆带重叠 ⇒ X 杆扫掠撞（杆高 25mm）。
    let layers: Vec<(f64, f64)> = (1..=150).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let rod_model = [((150.0, 40.0), (152.0, 40.0))];
    let (ir, sched, params, state, printable) =
        clearance_state_for(&layers, &[10, 140], &rod_model);
    let geom = ct::tower_geometry(&ir, 30.0, &params, printable);
    let facts = ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable)
        .expect("应当判定为 X 杆碰撞");
    assert_eq!(facts.worst.part, "rod");

    // Y 在杆带之外（Y=180）⇒ 远档是上盖高度 256，安全。
    let safe_model = [((150.0, 180.0), (152.0, 180.0))];
    let (ir, sched, params, state, printable) =
        clearance_state_for(&layers, &[10, 140], &safe_model);
    let geom = ct::tower_geometry(&ir, 30.0, &params, printable);
    assert!(ct::clearance::evaluate_collision(&state, &geom, &params, &sched, printable).is_none());
}

#[test]
fn relocation_finds_a_safe_spot_and_avoids_model() {
    let layers: Vec<(f64, f64)> = (1..=50).map(|i| (i as f64 * 0.2, 0.2)).collect();
    let near = [((60.0, 45.0), (62.0, 45.0))];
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
