//! 机型表：尺寸 + 别名 + 禁区。**进程级，只能由调用方显式注入**（[`install`]）。
//!
//! # 数据从哪来
//!
//! `presets/machines/*.toml` 是**可编辑的唯一真源**，但它是开发仓库里的文件，
//! 不是运行时可读的数据源 —— 发布物根本不含 `presets/`。所以这个模块自己不读盘：
//! 表由进程入口在启动时装进来，来源由入口决定（发布物从随包 catalog 构；
//! 诊断 CLI 从 `--presets` 指的树读，[`load_presets_dir`]；判据自己装）。
//!
//! # 没有备用数据源
//!
//! 这里**不读环境变量**，也**不按编译期路径回仓库找 `presets/`**。备用源意味着
//! 开发态能替发布态掩盖数据缺失：同一份代码在仓库里跑得好好的，装到用户机器上
//! 才在第一次查机型时炸掉（`Error code: 101`，切片器还不显示原因）。
//! 没装就 panic 并说明谁来装 —— 静默用空表会让产物在几何上悄悄错掉，
//! 那是这个文件最不能接受的失败方式。

#![allow(clippy::collapsible_if)] // 机型检测四优先级循环保持同形，不改写

use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use crate::postproc::calib_models::{self, ModelProfile};

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BedSize {
    #[serde(default)]
    pub width: f64,
    #[serde(default)]
    pub depth: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MovementRange {
    #[serde(default)]
    pub min_x: f64,
    #[serde(default)]
    pub max_x: f64,
    #[serde(default)]
    pub min_y: f64,
    #[serde(default)]
    pub max_y: f64,
    #[serde(default)]
    pub max_z: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlueArea {
    #[serde(default)]
    pub glue_max_y: f64,
    #[serde(default)]
    pub glue_min_y: f64,
    #[serde(default)]
    pub glue_max_x: f64,
    #[serde(default)]
    pub glue_min_x: f64,
    #[serde(default)]
    pub wipe_x: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Calibration {
    #[serde(default)]
    pub y_line_x: f64,
    #[serde(default)]
    pub y_line_x_end: f64,
    #[serde(default)]
    pub y_line_y: f64,
    #[serde(default)]
    pub x_line_y: f64,
    #[serde(default)]
    pub x_line_y_end: f64,
    #[serde(default)]
    pub x_line_x: f64,
    #[serde(default)]
    pub z_start_x: f64,
    #[serde(default)]
    pub z_start_y: f64,
    #[serde(default)]
    pub l_shape_base_x: f64,
    #[serde(default)]
    pub l_shape_base_y: f64,
}

/// 机型能力标志（pass1 的风扇格式判定消费 `has_second_fan`）。
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Flags {
    #[serde(default)]
    pub has_second_fan: bool,
    #[serde(default)]
    pub gcode_marker: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineDimensions {
    #[serde(default)]
    pub bed_size: BedSize,
    #[serde(default)]
    pub movement_range: MovementRange,
    #[serde(default)]
    pub edge_zone: f64,
    #[serde(default)]
    pub glue_area: GlueArea,
    #[serde(default)]
    pub calibration: Calibration,
    #[serde(default)]
    pub flags: Flags,
}

/// 一份完整的机型表：尺寸 + 别名 + 禁区 + 校准模型档。
///
/// 它**只是数据的容器**，不含任何规则 —— 规则在下面的查询函数里。
#[derive(Debug, Default)]
pub struct MachineTables {
    /// 规范机型 id → 尺寸。**没有 `[dimensions]` 的机型不在这里**（不是填 zero-value），
    /// 而"没有尺寸的机型要硬错"那条判据正靠这个差集算出来 —— 它的两份输入现在是
    /// `crates/postprocess/tests/fixtures/presets_dims/machines/` 造出来的，
    /// 不再借生产清单（那里已经没有这种机型了）
    dimensions: HashMap<String, MachineDimensions>,
    /// **大写** alias → 规范机型 id。查询侧只做大写化，与旧快照同语义
    alias_map: HashMap<String, String>,
    /// 规范机型 id → 禁区多边形（键是**原样的 id**，不做大小写归一）
    forbidden_zones: HashMap<String, Vec<ZonePolygon>>,
    /// 校准模型档（`calibration_models.toml`）。`None` = 这份文件不存在 ——
    /// fixture 目录里没有它是正常的；真要用校准档的人（`disk/calibration.rs`）
    /// 自己把 `None` 报成"配置坏了"，不在这里退化成空表。
    calibration_models: Option<Vec<ModelProfile>>,
}

impl MachineTables {
    /// 用调用方已有的数据装一份表（发布物没有 presets/ 目录时走这条）。
    ///
    /// 只装数据，不解释规则；校准模型档没有就留空，由消费方自己决定怎么报。
    #[allow(clippy::too_many_arguments)]
    pub fn from_catalog_parts(
        dimensions: HashMap<String, MachineDimensions>,
        alias_map: HashMap<String, String>,
        forbidden_zones: HashMap<String, Vec<ZonePolygon>>,
        calibration_models: Option<Vec<ModelProfile>>,
    ) -> Self {
        Self {
            dimensions,
            alias_map,
            forbidden_zones,
            calibration_models,
        }
    }

    pub fn dimensions(&self) -> &HashMap<String, MachineDimensions> {
        &self.dimensions
    }
    pub fn alias_map(&self) -> &HashMap<String, String> {
        &self.alias_map
    }
    pub fn forbidden_zones(&self) -> &HashMap<String, Vec<ZonePolygon>> {
        &self.forbidden_zones
    }
    pub fn calibration_models(&self) -> Option<&[ModelProfile]> {
        self.calibration_models.as_deref()
    }

    /// 整份替换校准档表（OTA 裁决后一次性装入，绝不逐档合并两份表）。
    pub fn set_calibration_models(&mut self, profiles: Vec<ModelProfile>) {
        self.calibration_models = Some(profiles);
    }
}

/// 那份进程级的表。**只装一次**（见 [`install`]）。
static TABLES: OnceLock<MachineTables> = OnceLock::new();

/// 装一次（进程级）。**第二次会返回 Err 而不是覆盖** ——
/// 静默替换会把"两处数据"变成"看谁先跑"，那正是这个文件要消灭的东西。
pub fn install(tables: MachineTables) -> Result<(), String> {
    TABLES
        .set(tables)
        .map_err(|_| "机型表已经装过了（OnceLock 只能装一次）".to_string())
}

/// 把一棵 presets 树读成机型表：
/// `machines/*.toml` 的 `[dimensions]` 与 `externalAliases`，
/// `forbidden_zones/*.toml` 的 `[[zones]]`，以及 `calibration_models.toml`
/// 的 `[[models]]`（最后这份**可选** —— 判据 fixtures 里没有它是正常的）。
///
/// 这是**给注入方用的加载器**，库内没有任何路径会自动调它：装不装、从哪读，
/// 由入口（发布物 / 诊断 CLI / 判据）自己决定并显式 [`install`]。
pub fn load_presets_dir(dir: &Path) -> Result<MachineTables, String> {
    let mut tables = MachineTables::default();

    let machines_dir = dir.join("machines");
    let entries = std::fs::read_dir(&machines_dir)
        .map_err(|e| format!("读不出 {}（{e}）", machines_dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("toml") {
            continue;
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("读不到 {}（{e}）", path.display()))?;
        let file: MachineFile =
            toml::from_str(&raw).map_err(|e| format!("{} 解析失败：{e}", path.display()))?;

        // 别名：**键一律大写** —— 查询侧 `lookup_alias` 只做大写化（与旧快照同语义）
        tables
            .alias_map
            .insert(file.id.to_uppercase(), file.id.clone());
        for alias in &file.external_aliases {
            tables
                .alias_map
                .insert(alias.to_uppercase(), file.id.clone());
        }

        // 没有 `[dimensions]` 的机型**不入表**（不是填 zero-value）：
        // 「别名认识但尺寸表里没有」这个差集本身是一条判据的输入
        if let Some(dims) = file.dimensions {
            tables.dimensions.insert(file.id.clone(), dims);
        }
    }

    let zones_dir = dir.join("forbidden_zones");
    if let Ok(entries) = std::fs::read_dir(&zones_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("toml") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let raw = std::fs::read_to_string(&path)
                .map_err(|e| format!("读不到 {}（{e}）", path.display()))?;
            let file: ZoneFile =
                toml::from_str(&raw).map_err(|e| format!("{} 解析失败：{e}", path.display()))?;
            if !file.zones.is_empty() {
                tables.forbidden_zones.insert(id.to_string(), file.zones);
            }
        }
    }

    /* 校准模型档：文件在就必须自证站得住（解析 / 逐档校验 / id 唯一都由
    `calib_models::load` 硬把关）；不在就留 `None`，由消费方（校准图案那一趟）
    自己把它报成"配置坏了" —— 这里不悄悄给空表。 */
    let models_path = dir.join("calibration_models.toml");
    if models_path.is_file() {
        tables.calibration_models = Some(calib_models::load(&models_path)?);
    }

    Ok(tables)
}

/// 进程级的机型表。**必须先 [`install`]** —— 这里没有备用数据源。
///
/// 没装就 panic 而不是退回空表：空表会让后处理在几何上悄悄算错，而「没人装表」
/// 是入口接线的错误，必须在第一次用的时候就被看见，不能拖到用户机器上。
pub fn tables() -> &'static MachineTables {
    TABLES.get().unwrap_or_else(|| {
        panic!(
            "机型表未初始化：本进程必须先调 `machine_dims::install(..)`。\
             这里不读环境变量、也不会去仓库目录找 `presets/`（发布物没有那个目录）。"
        )
    })
}

/// 判据的装表入口：从这个仓库的 `presets/` 读一份装进来（进程内一次）。
///
/// `#[cfg(test)]` 让它**只存在于单元测试二进制里** —— 编不进客户端、钩子、诊断 CLI，
/// 因此它不是库的兜底，而是"判据自己决定用哪棵树"。生产入口必须自己装表
/// （发布物从随包 catalog 构，CLI 从 `--presets` 读）。
#[cfg(test)]
pub(crate) fn install_repo_tables_for_tests() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../presets");
        let tables = load_presets_dir(&dir)
            .unwrap_or_else(|e| panic!("判据读不出来 {} 的机型表：{e}", dir.display()));
        install(tables).expect("单元测试进程里机型表只该装一次");
    });
}

/// `presets/machines/*.toml` 里我们用到的那几个字段。
///
/// **必须有 `rename_all = "camelCase"`**：清单里的键是 `externalAliases`，
/// 少了这一行它会静默变成空数组 —— 于是所有别名解析成空串、机型识别全挂，
/// 而不会有任何报错。（M3 落地时 `presets_reproduce_the_legacy_alias_map`
/// 就是这么抓到的：23 条变 6 条。那条判据的存在理由就是这种"读出来了但读空了"。）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MachineFile {
    id: String,
    #[serde(default)]
    external_aliases: Vec<String>,
    /// 没有这一段的机型不入尺寸表（不是填 zero-value）。生产清单里现在一台都没有 ——
    /// 判据那台是 fixture 造出来的（`tests/fixtures/presets_dims/machines/NODIM.toml`）
    #[serde(default)]
    dimensions: Option<MachineDimensions>,
}

#[derive(Debug, Deserialize)]
struct ZoneFile {
    #[serde(default)]
    zones: Vec<ZonePolygon>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ZonePolygon {
    #[serde(default)]
    pub points: Vec<ZonePoint>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ZonePoint {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
}

/// `lookupAlias`（machine/normalize.go）：大写 alias → Canonical Machine ID。
fn lookup_alias(raw: &str) -> Option<String> {
    let upper = raw.trim().to_uppercase();
    tables().alias_map.get(&upper).cloned()
}

/// `NormalizeToCanonical`（machine/normalize.go:308）：alias 归一；未命中返回空串
/// （Go ResolveModelID 语义；preset 按约定填 Canonical ID）。
pub fn normalize_to_canonical(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    lookup_alias(raw).unwrap_or_default()
}

/// `PopulateForbiddenZones`（ir/forbidden_zones.go:12）：从机型表的禁区段填充 IR；
/// 未命中/空 → 保留空（警告记日志，不阻塞）。数据来自 `presets/forbidden_zones/*.toml`。
pub fn populate_forbidden_zones(ir: &mut crate::ir::Ir, machine_type: &str) {
    if machine_type.is_empty() {
        return;
    }
    let Some(zone_list) = tables().forbidden_zones.get(machine_type) else {
        tracing::warn!(
            machine_type,
            "禁区数据为空，跳过禁区填充（碰撞检测将不包含禁区）"
        );
        return;
    };
    if zone_list.is_empty() {
        tracing::warn!(
            machine_type,
            "禁区数据为空，跳过禁区填充（碰撞检测将不包含禁区）"
        );
        return;
    }
    let mut result: Vec<crate::ir::Polygon> = Vec::new();
    for z in zone_list {
        if z.points.len() < 3 {
            tracing::warn!(
                count = z.points.len(),
                "禁区多边形顶点不足 3 个，跳过该多边形"
            );
            continue;
        }
        result.push(z.points.iter().map(|p| vec![p.x, p.y]).collect());
    }
    ir.machine.forbidden_zones = result;
}

/// `DetectFromGcode`（machine/normalize.go:134）四优先级：
/// 长标记(带 label) → 长标记(无 label) → printer_model 后缀匹配 → 短注释
/// （最长到最短）。全不命中返回空串（调用方按 UNKNOWN 展示）。
pub fn detect_machine_from_gcode(content: &str) -> String {
    // 优先级 1+2：`;===== machine: <model> =====` / `;===== A1mini 20251031 =====`
    for line in content.lines() {
        let line = line.trim();
        if !line.starts_with(";=") {
            continue;
        }
        // 去掉首尾 ';='* 前缀与 '=' 尾部后取中段，识别两种形态
        if let Some(model) = parse_long_machine_marker_label(line) {
            if let Some(c) = lookup_alias(&model) {
                return c;
            }
        }
        if let Some(first_token) = parse_long_machine_marker_no_label(line) {
            if let Some(c) = lookup_alias(&first_token) {
                return c;
            }
        }
    }
    // 优先级 3：`; printer_model = Bambu Lab A1 mini`（去品牌前缀逐步缩短匹配）
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with(';') && line.to_lowercase().contains("printer_model") {
            if let Some(eq_idx) = line.find('=') {
                if eq_idx < line.len() - 1 {
                    let value = line[eq_idx + 1..].trim();
                    if let Some(c) = lookup_printer_model_value(value) {
                        return c;
                    }
                }
            }
        }
    }
    // 优先级 4：短注释 `;A1M`（最长到最短）
    for line in content.lines() {
        let line = line.trim();
        if let Some(c) = parse_short_machine_comment(line) {
            return c;
        }
    }
    String::new()
}

/// `^;=+\s*machine\s*:\s*(.+?)\s*=*$`（label 形态）。
fn parse_long_machine_marker_label(line: &str) -> Option<String> {
    let rest = line.trim_start_matches(';').trim_start_matches('=');
    let rest = rest.trim();
    let model = rest
        .strip_prefix("machine")?
        .trim()
        .strip_prefix(':')?
        .trim();
    let model = model.trim_end_matches('=').trim();
    if model.is_empty() {
        return None;
    }
    Some(model.to_string())
}

/// `^;=+\s*([A-Za-z0-9_]+)\s+\S.*=*$`（无 label：第一段为机型标识）。
fn parse_long_machine_marker_no_label(line: &str) -> Option<String> {
    let rest = line.trim_start_matches(';').trim_start_matches('=').trim();
    let mut chars = rest.chars();
    let mut token = String::new();
    for c in chars.by_ref() {
        if c.is_ascii_alphanumeric() || c == '_' {
            token.push(c);
        } else {
            break;
        }
    }
    if token.is_empty() {
        return None;
    }
    // 后面必须跟空白 + 至少一个非空白字符（日期/版本），避免误吃标准标记
    let after = rest[token.len()..].trim_start();
    if after.is_empty() || after.trim_end_matches('=').trim().is_empty() {
        return None;
    }
    Some(token)
}

/// `lookupPrinterModelValue`：从最长后缀开始去词匹配（"Bambu Lab A1 mini" → A1MINI）。
fn lookup_printer_model_value(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    let words: Vec<&str> = value.split_whitespace().collect();
    for i in 0..words.len() {
        let candidate: String = words[i..].concat().to_uppercase();
        if let Some(c) = lookup_alias(&candidate) {
            return Some(c);
        }
    }
    None
}

/// `parseShortMachineComment`：`;` 后标识符从最长到最短匹配。
fn parse_short_machine_comment(line: &str) -> Option<String> {
    if line.len() < 2 || !line.starts_with(';') {
        return None;
    }
    let rest = line[1..].trim();
    if rest.is_empty() {
        return None;
    }
    let upper = rest.to_uppercase();
    for end in (2..=upper.len()).rev() {
        if !upper.is_char_boundary(end) {
            continue;
        }
        if let Some(c) = lookup_alias(&upper[..end]) {
            return Some(c);
        }
    }
    None
}

/// `FillMachineDimsFromToml`（engine/helpers.go:103）：维度填充（含涂胶区）。
pub fn fill_machine_dims_from_toml(toml_machine: &str, ir: &mut crate::ir::Ir) {
    if toml_machine.is_empty() {
        tracing::error!("fill_machine_dims_from_toml 收到空 tomlMachine（防御性处理）");
        return;
    }
    let dims = get_machine_dimensions(toml_machine);
    ir.machine.max_x = dims.movement_range.max_x;
    ir.machine.min_x = dims.movement_range.min_x;
    ir.machine.max_y = dims.movement_range.max_y;
    ir.machine.min_y = dims.movement_range.min_y;
    ir.machine.glue_max_y = dims.glue_area.glue_max_y;
    ir.machine.glue_min_y = dims.glue_area.glue_min_y;
    ir.machine.glue_max_x = dims.glue_area.glue_max_x;
    ir.machine.glue_min_x = dims.glue_area.glue_min_x;
}

/// 按 Canonical Machine ID 查维度；未命中 zero-value（M017：禁止机型回退）。
/// 大小写不敏感兜底与原口径 lookupCaseInsensitive 一致。
pub fn get_machine_dimensions(machine_type: &str) -> MachineDimensions {
    let map = &tables().dimensions;
    if let Some(d) = map.get(machine_type) {
        return d.clone();
    }
    let lower = machine_type.to_lowercase();
    for (k, d) in map {
        if k.to_lowercase() == lower {
            return d.clone();
        }
    }
    MachineDimensions::default()
}

/// 尺寸表里**有没有**这个 Canonical Machine ID。
///
/// 为什么需要这张单独的脸：[`get_machine_dimensions`] 未命中时返回 zero-value
/// （M017 禁止机型回退，那个语义要保留），于是「A2L 这台机器的运动范围是 0×0」
/// 与「尺寸表里没有 A2L」在返回值上**长得一模一样**。实测后果：
/// 别名表认 6 个规范名（含 `A2L`），而尺寸表只有 5 个 ⇒
/// `check --set Machine.MachineType=A2L` 曾经退 0 报「配置可用」，
/// 打印出 `X 0.0..0.0 / Y 0.0..0.0`。
/// 判断「命中没命中」必须问这个函数，不能靠看返回值是不是零。
///
/// 查法与 [`get_machine_dimensions`] **逐字一致**（先精确、再大小写不敏感），
/// 否则两者会对同一个名字给出不同答案。
pub fn has_machine_dimensions(machine_type: &str) -> bool {
    let map = &tables().dimensions;
    if map.contains_key(machine_type) {
        return true;
    }
    let lower = machine_type.to_lowercase();
    map.keys().any(|k| k.to_lowercase() == lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 反空转 + A1_MINI 校准坐标锚定（Task 4 参考导出实测值）。
    #[test]
    fn snapshot_has_all_machines() {
        install_repo_tables_for_tests();
        let d = get_machine_dimensions("A1_MINI");
        assert!((d.calibration.y_line_x - 66.523).abs() < 1e-9);
        assert!((d.calibration.y_line_x_end - 76.523).abs() < 1e-9);
        assert!((d.calibration.x_line_x - 76.523).abs() < 1e-9);
        assert!((d.calibration.z_start_x - 30.21).abs() < 1e-9);
        for m in ["A1", "A1_MINI", "P1S", "P2S", "X1C"] {
            assert!(
                get_machine_dimensions(m).calibration.z_start_x != 0.0,
                "{m} 维度缺失"
            );
        }
        assert_eq!(get_machine_dimensions("NOPE"), MachineDimensions::default());
    }
}
