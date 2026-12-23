//! 读取面 —— 头注释正则、CRLF 两段式、错误码（对照 config/read.go）。

use crate::model::{PresetFile, TomlConfig};
// 搬入 mkp-ssr 的唯一改动：mkp_diag → postprocess::diag（错误码本身一个字没动，
// 它们是对外契约：E_CFG_PARSE_001 / E_TOML_PARSE_001 …）。
use postprocess::diag::PostprocError;
use std::path::Path;

/// 读预设文件。文件缺失 → `E_FS_NOT_FOUND_001`；解析两段式均失败 →
/// `E_TOML_PARSE_001`；头缺 `# machine:` → `MissingMachine`（E_CFG_PARSE_001）。
pub fn read_preset(path: &Path) -> Result<PresetFile, PostprocError> {
    let raw = std::fs::read_to_string(path).map_err(|source| PostprocError::Io {
        op: "read_preset",
        source,
    })?;
    read_preset_from_bytes(raw)
}

/// `ReadTomlFromBytes` 的逐字复刻：先原样 Unmarshal，失败则把 `\r\n`/`\r`
/// 归一为 `\n` 再试一次，仍失败才报 `E_TOML_PARSE_001`。
pub fn read_preset_from_bytes(raw: String) -> Result<PresetFile, PostprocError> {
    /*
     * `[mkp_source]` 是**程序写的溯源记录**，不是用户参数：先剥掉再喂给
     * `TomlConfig`（它是 `deny_unknown_fields`，不剥就会被判「这份预设比本程序新」）。
     * 剥的是逐行整段，正文与头注释一个字节不动。
     */
    let provenance = crate::provenance::parse(&raw);
    let body = crate::provenance::strip(&raw);

    let parsed: Result<TomlConfig, _> = toml::from_str(&body);
    let mut config = match parsed {
        Ok(cfg) => cfg,
        Err(first_err) => {
            let normalized = body.replace("\r\n", "\n").replace('\r', "\n");
            match toml::from_str(&normalized) {
                Ok(cfg) => cfg,
                Err(second_err) => {
                    return Err(PostprocError::TomlParse {
                        path: String::new(),
                        message: describe_parse_failure(&first_err, &second_err),
                    });
                }
            }
        }
    };
    // 旧预设把跳过塔回抽量存成正数；语义统一为负值回抽后按幅值归一到负值。
    if config.wiping.tower_no_sparse_support_skip_retract > 0.0 {
        config.wiping.tower_no_sparse_support_skip_retract =
            -config.wiping.tower_no_sparse_support_skip_retract;
    }

    let machine =
        parse_machine_from_content(&raw).ok_or_else(|| PostprocError::MissingMachine {
            path: String::new(),
        })?;
    let release_time = parse_release_time_from_content(&raw);
    let generated_at = parse_generated_at_from_content(&raw);
    let variant = parse_variant_from_content(&raw);

    Ok(PresetFile {
        config,
        release_time,
        generated_at,
        machine,
        variant,
        provenance,
        raw,
    })
}

/// 解析失败的说法。**未知键要能被人看懂**。
///
/// `deny_unknown_fields` 的原话是 `unknown field \`future_knob\`, expected one of …`，
/// 后面跟着 77 个键名 —— 用户看到的是一屏英文清单，得不出「该怎么办」。
/// 而这条错误在现实里最可能的原因只有一个：**这份预设比本程序新**
/// （云端给参数改了名/加了键，而这个版本的程序还不认识它）。所以在原话前面加一句人话，
/// 并点名那个键。
///
/// **不放宽 `deny_unknown_fields`**：读不回来仍然是读不回来（多一个键的预设写回去会丢键，
/// 那比读不出来更坏）。改的只是「人能不能看懂」。
/// 错误码也**一个字不动**（仍是 `E_TOML_PARSE_001`）—— 钩子那边按码分支。
fn describe_parse_failure(first: &toml::de::Error, second: &toml::de::Error) -> String {
    let raw = format!("first: {first}; after CRLF normalize: {second}");
    match unknown_field_name(&second.to_string()).or_else(|| unknown_field_name(&first.to_string()))
    {
        Some(key) => format!(
            "这份预设比本程序新（多了 `{key}`），请升级程序；\
             或者确认这个键是不是写错了。\n{raw}"
        ),
        None => raw,
    }
}

/// 从 serde 的原话里抠出未知键的名字（``unknown field `xxx` ``）。
fn unknown_field_name(message: &str) -> Option<String> {
    let rest = message.split("unknown field `").nth(1)?;
    let name = rest.split('`').next()?;
    if name.is_empty() {
        return None;
    }
    Some(name.to_string())
}

/// `^#\s*release_time\s*:\s*(.+)$`（read.go:205 的正则，trim 后逐行匹配）。
/// 手写匹配器（无 regex 依赖）：'#'、任意空白、字面量、任意空白、':'、
/// 任意空白、至少一个字符的捕获（TrimSpace 后为空视同未命中）。
///
/// ★ 只认 `release_time`（2026-11-04 改）：它回答「这是配方里的哪一版」，由配方自己写。
/// `generated_at` 回答「这份字节什么时候落盘」—— **两件事，不许互相顶替**
/// （`AGENTS.md` §6）。新产物没有这一行 ⇒ `None`，界面照实写「未知」。
pub fn parse_release_time_from_content(content: &str) -> Option<String> {
    parse_header_value(content, "release_time")
}

/// `^#\s*generated_at\s*:\s*(.+)$`：**写盘记录**，不是发布时刻、也不是配方版本时间。
/// 单独成一个字段，避免被拿去顶 `release_time`（2026-11-04）。
pub fn parse_generated_at_from_content(content: &str) -> Option<String> {
    parse_header_value(content, "generated_at")
}

/// `^#\s*machine\s*:\s*(.+)$`（read.go:219；actualMachine 的 SSOT 数据源）。
pub fn parse_machine_from_content(content: &str) -> Option<String> {
    parse_header_value(content, "machine")
}

/// `^#\s*variant\s*:\s*(.+)$` —— 与 `release_time` 同一条路。
///
/// **缺失返回 `None` 且不报错**：老预设可能没有这一行。变体名用来查注册表的
/// 按机型区间覆盖（`机型:变体`，注册表侧是大写），这里**原样返回**，不动用户文件里的字。
pub fn parse_variant_from_content(content: &str) -> Option<String> {
    parse_header_value(content, "variant")
}

/// 读尾部 `[mkp_source]` 溯源记录（实现只有 [`crate::provenance::parse`] 一处）。
///
/// 没有记录 ⇒ `None`。**旧的头注释 `# based_on*` 不再读取**（2026-11-04 破坏性重构：
/// 溯源记录已迁到文件尾部的表里，头注释那几个键彻底弃用）。
pub fn parse_provenance_from_content(content: &str) -> Option<crate::model::SourceProvenance> {
    crate::provenance::parse(content).filter(|p| !p.is_empty())
}

/// 逐行找 `# <key>: <值>`，返回第一个非空值。四个头注释字段共用这一条路
/// （之前是四份一样的循环）。
fn parse_header_value(content: &str, key: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = match_header_key(trimmed, key) {
            let value = rest.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// 行头 `#` + 可选空白 + 字面键 + 可选空白 + `:` + 可选空白，返回冒号后的
/// 原样剩余（捕获组 (.+) 要求非空）。
fn match_header_key<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let after_hash = line.strip_prefix('#')?;
    let after_ws1 = after_hash.trim_start();
    // trim_start 会剥所有 Unicode 空白；Go 的 \s 是 [\t\n\f\r ]——头部注释
    // 实际只有空格/制表，两者在此值域等价。
    let after_key = after_ws1.strip_prefix(key)?;
    // 键后必须是可选空白 + 冒号（防 "machine_x:" 误命中）
    let after_ws2 = after_key.trim_start();
    let after_colon = after_ws2.strip_prefix(':')?;
    let rest = after_colon.trim_start();
    if rest.is_empty() {
        return None; // (.+) 至少一个字符
    }
    Some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::IntOrFloat;

    const MINIMAL: &str = "\
# uuid: 11111111-2222-3333-4444-555555555555
# release_time: 2026-08-19 01:38:13
# machine: A1
[toolhead]
offset_x = -1
offset_y = 18.6
offset_z = 4
speed_limit = 70
MKP_retract = 0
first_pen_revitalization_flag = false
l803_leak_prevent_flag = false

[wiping]
have_wiping_components = 'tower'
wiper_x = 20.0
wiper_y = 20.0
wipetower_speed = 20.0
nozzle_cooling_flag = false
user_dry_time = 5
support_extrusion_multiplier = 1.0
interface_ironing_flag = false
use_ironing_path = false
prime_enabled = false
prime_per_model = false
prime_every_layer = false
rib_fillet_wall = true
disable_front_cover_alarm = false
disable_3rd_layer_clog_detect = false
disable_timelapse = false
min_support_interface_enabled = false
glue_z_compensation_enabled = false
";

    #[test]
    fn minimal_preset_parses_with_header_fields() {
        let f = read_preset_from_bytes(MINIMAL.to_string()).unwrap();
        assert_eq!(f.machine, "A1");
        assert_eq!(f.release_time.as_deref(), Some("2026-08-19 01:38:13"));
        assert_eq!(f.config.toolhead.speed_limit, 70.0);
        assert_eq!(f.config.toolhead.offset_y, 18.6);
        assert_eq!(f.config.wiping.wiper_x, 20.0);
        assert!(f.config.wiping.rib_fillet_wall);
    }

    /// 两个时间各归各（2026-11-04）：写盘记录不许顶替配方版本标记。
    #[test]
    fn generated_at_is_not_a_release_time() {
        let only_generated = MINIMAL.replace(
            "# release_time: 2026-08-19 01:38:13\n",
            "# generated_at: 2026-11-01T12:30:00+08:00\n",
        );
        let f = read_preset_from_bytes(only_generated).unwrap();
        assert_eq!(
            f.release_time, None,
            "只有写盘记录时，配方版本时间必须未知（不许拿 generated_at 顶）"
        );
        assert_eq!(
            f.generated_at.as_deref(),
            Some("2026-11-01T12:30:00+08:00"),
            "写盘记录要单独读出来，不能丢"
        );

        // 两行都在：各读各的，互不覆盖
        let both = MINIMAL.replacen(
            "# machine: A1\n",
            "# machine: A1\n# generated_at: 2026-11-01T12:30:00+08:00\n",
            1,
        );
        let f = read_preset_from_bytes(both).unwrap();
        assert_eq!(f.release_time.as_deref(), Some("2026-08-19 01:38:13"));
        assert_eq!(f.generated_at.as_deref(), Some("2026-11-01T12:30:00+08:00"));
    }

    #[test]
    fn legacy_positive_skip_retract_normalizes_to_negative() {
        let raw = MINIMAL.replacen(
            "glue_z_compensation_enabled = false\n",
            "glue_z_compensation_enabled = false\ntower_no_sparse_support_skip_retract = 0.5\n",
            1,
        );
        let f = read_preset_from_bytes(raw).unwrap();
        assert_eq!(
            f.config.wiping.tower_no_sparse_support_skip_retract, -0.5,
            "旧预设里的正数回抽量读入时应按幅值归一成负值"
        );
    }

    #[test]
    fn missing_machine_is_hard_error() {
        let raw = MINIMAL.replacen("# machine: A1\n", "", 1);
        let err = read_preset_from_bytes(raw).unwrap_err();
        assert!(matches!(err, PostprocError::MissingMachine { .. }));
        assert_eq!(err.code(), "E_CFG_PARSE_001");
    }

    #[test]
    fn broken_toml_is_toml_parse_error() {
        let err = read_preset_from_bytes("not [valid toml".to_string()).unwrap_err();
        assert!(matches!(err, PostprocError::TomlParse { .. }));
        assert_eq!(err.code(), "E_TOML_PARSE_001");
    }

    /// CRLF 兜底两形态，与 既有语义逐字对齐：
    /// - `\r\n` 文件：首轮可解析（或归一后可解析），头注释照常命中；
    /// - 裸 `\r` 文件：TOML 归一后**能**解析，但 Go 的 bufio.Scanner 同样
    ///   不按裸 \r 分行 ⇒ machine 头提取不到 ⇒ 引擎层硬错误。Rust 在读取点
    ///   报 MissingMachine，失败层级不同、终态一致，如实登记。
    #[test]
    fn crlf_and_bare_cr_behave_like_go() {
        let crlf = MINIMAL.replace('\n', "\r\n");
        let f = read_preset_from_bytes(crlf).unwrap();
        assert_eq!(f.machine, "A1");

        let bare_cr = MINIMAL.replace('\n', "\r");
        let err = read_preset_from_bytes(bare_cr).unwrap_err();
        assert!(matches!(err, PostprocError::MissingMachine { .. }));
    }

    /// 未知键 = 解析失败（deny_unknown_fields 的机械判据，见 lib.rs 文档）。
    #[test]
    fn unknown_key_fails_loudly() {
        let raw = MINIMAL.replace("[wiping]", "[wiping]\ntypo_key = 1\n");
        assert!(read_preset_from_bytes(raw).is_err());
    }

    /// K-O4：未知键的错误要说人话，并点名那个键。
    ///
    /// **这条错误在现实里最可能的原因只有一个**：预设比程序新（云端加了键/改了名）。
    /// serde 的原话是 `unknown field ... expected one of` 加 77 个键名 ——
    /// 一屏英文清单，得不出「该怎么办」。
    #[test]
    fn ko4_a_newer_preset_says_so_by_name() {
        let raw = MINIMAL.replace("[wiping]", "[wiping]\nfuture_knob = 1\n");
        let err = read_preset_from_bytes(raw).expect_err("多一个键必须读不回来");
        let msg = err.to_string();
        assert!(
            msg.contains("比本程序新"),
            "K-O4 红：错误里要说清「这份预设比本程序新」，实测：{msg}"
        );
        assert!(
            msg.contains("future_knob"),
            "K-O4 红：错误里要点名那个键，实测：{msg}"
        );
        // **不放宽 deny_unknown_fields、也不改错误码**（钩子那边按码分支）
        assert_eq!(err.code(), "E_TOML_PARSE_001");

        // 普通的语法错误不许被说成「比本程序新」
        let plain = read_preset_from_bytes("not [valid toml".to_string()).expect_err("语法错");
        assert!(
            !plain.to_string().contains("比本程序新"),
            "K-O4 红：语法错被误报成版本问题：{plain}"
        );
        println!("K-O4 绿：多一个键 ⇒ 「比本程序新（多了 future_knob）」，码仍是 E_TOML_PARSE_001");
    }

    /// tower_wipe_speed 的 int / float 双形态。
    #[test]
    fn tower_wipe_speed_accepts_int_and_float() {
        let base = MINIMAL.to_string();
        let with_int = base.replace("[wiping]", "[wiping]\ntower_wipe_speed = 40\n");
        let with_float = base.replace("[wiping]", "[wiping]\ntower_wipe_speed = 40.5\n");
        match read_preset_from_bytes(with_int)
            .unwrap()
            .config
            .wiping
            .tower_wipe_speed
        {
            Some(IntOrFloat::I64(40)) => {}
            other => panic!("int 形态解析错: {other:?}"),
        }
        match read_preset_from_bytes(with_float)
            .unwrap()
            .config
            .wiping
            .tower_wipe_speed
        {
            Some(IntOrFloat::F64(40.5)) => {}
            other => panic!("float 形态解析错: {other:?}"),
        }
    }

    /// 溯源记录：没有记录 ⇒ `None`；带 `[mkp_source]` ⇒ 读得出来，
    /// 且**带上它仍能读预设**（`TomlConfig` 是 `deny_unknown_fields`，靠先剥再解析）。
    #[test]
    fn provenance_tail_block_is_readable_and_does_not_break_the_config() {
        let plain = read_preset_from_bytes(MINIMAL.to_string()).unwrap();
        assert_eq!(plain.provenance, None, "没有记录就是 None，不是空壳");

        let with_block = format!(
            "{MINIMAL}\n[mkp_source]\nschema = 1\n\
             [mkp_source.origin]\nkind = \"download\"\n\
             file = \"mkp/presets/A1-fast.toml\"\nplatform = \"github\"\n\
             repo = \"owner/repo\"\nbranch = \"main\"\n\
             at = \"2026-10-31T00:00:00Z\"\nsha256 = \"{}\"\n\
             catalog = \"support-ease\"\nrelease_tag = \"preset-v0.0.1.5\"\nrevision = \"f09e\"\n",
            "a".repeat(64)
        );
        let f = read_preset_from_bytes(with_block)
            .expect("带溯源记录必须仍读得出来（不能被 deny_unknown_fields 拒掉）");
        let prov = f.provenance.clone().expect("有 [mkp_source] 就得有记录");
        let origin = prov.origin.expect("有 origin");
        assert_eq!(origin.platform.as_deref(), Some("github"));
        assert_eq!(origin.branch.as_deref(), Some("main"));
        assert_eq!(origin.release_tag.as_deref(), Some("preset-v0.0.1.5"));
        assert!(origin.has_release_baseline(), "三样齐了才能判谁新");
        // 正文与头字段照旧
        assert_eq!(f.machine, "A1");
        assert_eq!(f.release_time.as_deref(), Some("2026-08-19 01:38:13"));
        assert_eq!(f.config.toolhead.speed_limit, 70.0);
    }

    /// 旧的头注释 `# based_on*` 已彻底弃读（破坏性重构）：
    /// 有它们也不产生溯源记录，正文照常读。
    #[test]
    fn legacy_based_on_headers_are_no_longer_read() {
        let legacy = MINIMAL.replacen(
            "# machine: A1\n",
            "# machine: A1\n\
             # based_on: mkp/A1MF_260628.toml\n\
             # based_on_release_time: 2026-08-19 01:38:13\n\
             # based_on_sha256: 115e061f00\n",
            1,
        );
        let f = read_preset_from_bytes(legacy).unwrap();
        assert_eq!(
            f.provenance, None,
            "旧 based_on 头注释不再产生来源记录 —— 旧副本来源退回未知"
        );
        assert_eq!(f.machine, "A1", "正文与头字段照旧");
        assert_eq!(f.config.toolhead.speed_limit, 70.0);
    }

    #[test]
    fn header_key_matching_is_strict() {
        // 冒号后空 = 未命中；键后必须紧跟冒号（可隔空白）；大小写敏感
        assert_eq!(parse_machine_from_content("# machine:"), None);
        assert_eq!(
            parse_machine_from_content("# machine: A1"),
            Some("A1".into())
        );
        assert_eq!(parse_machine_from_content("#machine:A1"), Some("A1".into()));
        assert_eq!(
            parse_machine_from_content("#   machine :  A1 "),
            Some("A1".into())
        );
        assert_eq!(parse_machine_from_content("# machine_x: A1"), None);
        assert_eq!(
            parse_machine_from_content("gcode ; machine: A1"),
            None,
            "必须行首 #"
        );
        assert_eq!(
            parse_release_time_from_content("# release_time: t1"),
            Some("t1".into())
        );
    }
}
