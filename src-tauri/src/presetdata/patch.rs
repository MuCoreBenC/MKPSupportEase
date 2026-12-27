/*!
 * 按**参数 key** 改一份 MKP 预设 TOML 里的**一个值** —— 保真写回。
 *
 * # 它是干什么的（参数页底座 ②）
 *
 * 参数页编辑的是一份 TOML 草稿（`run/draft-preset.json` 里的整份正文）。用户动一个
 * 参数控件时，落到磁盘上的动作是"**把那个字段的值换掉**"，而不是"把整份参数对象
 * 重新生成一份 TOML" —— 后者会吃掉注释、打乱键序、丢掉人对文件做过的一切手工调整。
 *
 * 所以这里只做一件事：定位那个字段，换掉它的值，其余**一个字节不动**。
 *
 * # 为什么不复用 `crates/preset` 里那份写回
 *
 * `crates/preset/src/write.rs` 有几乎同样的能力（`apply_edits`），但那个 crate
 * **只在 workbench feature 下编**（`mkpse-preset` 是 optional 依赖，见 src-tauri/Cargo.toml），
 * 而参数页是**客户端默认构建**就要用的。把那个 crate 拉进默认构建会破坏隔离边界
 * （"默认构建里 `use preset` 编不过"是刻意的）。`toml_edit` 本身在这儿可用
 * （`presetdata` 读注册表用的就是它），所以这份小实现住在这里。
 *
 * # 边界（刻意不做的事）
 *
 *   · **默认只改已存在的键**，不新增、不删除 —— 草稿里没有这个字段就是**错**
 *     （说明它不属于这份预设），如实报错，不悄悄造一个出来。显式带
 *     [`FieldEdit::allow_insert`]（仅参数页把云端更新新增字段写入草稿时开启）
 *     才允许在字段定义指定的已有 section 表内补写这一行；
 *   · **不碰任何 decor**（行尾注释、空行、缩进、键序）—— `toml_edit` 只在值上动刀；
 *   · **不收裸 toml 键、不收 section**：定位一律从注册表派生（`param_key` → `(section, toml_key)`），
 *     调用方不该知道 TOML 内部怎么分段的；
 *   · **不管 machineVariants / 层级** —— 那是"值从哪来"的事（`recipe` 那条链），
 *     这里只负责"把这一份文件里的这个字段改成这个值"。
 */

use postprocess::diag::messages;

use toml_edit::{DocumentMut, Item, Value};

use crate::error::AppError;

use super::registry::{ParamDef, ValueType};

/// 一次字段改动：**参数 key**（注册表主键，如 `toolhead.offset.x`）+ 目标值的**字符串形式**。
///
/// 值为什么是字符串：参数页交上来的就是控件上的文本 / 选项字面量，而"该写成数字还是
/// 带引号的串"取决于注册表里的 `valueType`（由 `patch_preset_toml` 负责翻）。
/// 让调用方自己拼 TOML 字面量 = 把格式知识漏到前端。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldEdit {
    pub param_key: String,
    pub value: String,
    /// 字段在目标 section 里缺失时是否允许补写这一行（默认拒绝）。
    ///
    /// 只有参数页把云端更新新增字段落进草稿时，由前端按白名单显式开启；
    /// 其它调用方（校准 / 对比台 / 保存骨架等）一律保持默认 `false`。
    pub allow_insert: bool,
}

impl FieldEdit {
    pub fn new(param_key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            param_key: param_key.into(),
            value: value.into(),
            allow_insert: false,
        }
    }

    /// 允许在字段定义指定的已有 section 表内补写缺失键（不改其它写入语义）。
    pub fn inserting(param_key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            param_key: param_key.into(),
            value: value.into(),
            allow_insert: true,
        }
    }
}

/// 把 `param_key` 映射到这份文件里的位置：**数据域分区 + 字段名**。
///
/// `param_key` 是注册表主键，形状必然是 `<section>.<名字…>`（如 `toolhead.offset.x`）。
/// section 取字段定义里的 `section`、字段名取 `toml_key` —— 这两个才是权威，
/// 不靠拆 `param_key` 去猜（`offset_x` 与 `offset.x` 对不上，那正是 PR #20 拆内联表
/// 要解决的问题；按 key 后半段猜会又把它猜回去）。
///
/// **收 `&[ParamDef]` 而不是 `&ParamRegistry`**：定义有两个来源 —— 工作台侧的
/// [`ParamRegistry`]（带写回状态）与客户端 catalog 里的 [`CatalogRegistry`]
/// （纯数据）。改值的算法只认"key → (section, toml_key)"这张表，两边都给得出来，
/// 所以这里只要最窄的那一样，不绑定某一个容器。
fn locate<'a>(defs: &'a [ParamDef], param_key: &str) -> Result<&'a ParamDef, AppError> {
    defs.iter().find(|p| p.key == param_key).ok_or_else(|| {
        AppError::invalid_argument(messages::text(
            "ui.presetdata.patch.283",
            &[("param_key", param_key)],
        ))
        .with_detail(::postprocess::diag::messages::text(
            "ui.presetdata.patch.why_unknown_key",
            &[],
        ))
    })
}

/// 按 `value_type` 把一个字符串翻成 `toml_edit` 的值。
///
/// **形态由 `value_type` 决定，不由"有没有 choices"决定** —— 比如 `prime_enabled` 的选项写
/// `off` / `on`，但 TOML 里是**布尔**；照选项直接写会得到 `"on"`，那会让引擎读不到这个字段。
fn to_toml_value(raw: &str, ty: ValueType) -> Result<Value, AppError> {
    let t = raw.trim();
    match ty {
        ValueType::Float => {
            let n: f64 = t.parse().map_err(|_| {
                AppError::invalid_argument(messages::text(
                    "ui.presetdata.patch.284",
                    &[("raw", raw)],
                ))
            })?;
            /*
             * **浮点尾闸**（2026-10-21，作者：「文件里面记录的就是两位小数的才对，
             * 做一道统一的闸门给所有动文件的用」）：任何来路的值进 TOML 前都按
             * 1e6 收一次 IEEE754 的尾巴 —— `3.8000000000000003` 落盘就是 `3.8`，
             * 而真正的人写精度（最小步长 0.01，比 1e-6 大四个数量级）一个不动。
             * 闸设在**这一处唯一出口**：参数页所有写值（步进器 / 下拉 / 云端采用 /
             * 撤销重做 / 历史「还原」）最后都从这条过。
             */
            let trimmed = (n * 1e6).round() / 1e6;
            Ok(Value::from(if n == trimmed { n } else { trimmed }))
        }
        ValueType::Int => {
            let n: i64 = t.parse().map_err(|_| {
                AppError::invalid_argument(messages::text(
                    "ui.presetdata.patch.285",
                    &[("raw", raw)],
                ))
            })?;
            Ok(Value::from(n))
        }
        ValueType::Bool => match t.to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => Ok(Value::from(true)),
            "false" | "0" | "off" | "no" => Ok(Value::from(false)),
            _ => Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.patch.286",
                &[("raw", raw)],
            ))),
        },
        /* 文本与 G-code 都走字符串；**多行由 toml_edit 自己按需渲染**：
        值里带换行时它会写成 `"""…"""`，单行就是普通串（与产出侧同一套规则） */
        ValueType::Text => Ok(Value::from(t)),
    }
}

/// **写盘前的最后一道闸**（2026-10-21）：这份正文能不能当 TOML 读。
///
/// # 为什么要它
///
/// 编辑器那条链（`commit_text_draft`）是"逐字保存"：用户在框里手滑多打一个字符
/// （真机踩过：`custom_unmount_gcode` 里被敲进一串 `1`），原来的行为是**照样写盘** ——
/// 坏文件落到盘上，等切片器拉起钩子才报"预设解析失败（TOML 语法）"，
/// 那一刻离"为什么坏的、哪一行"已经很远了，而且这一盘直接切不成。
///
/// 错要犯在编辑这一步，并且把行号说出来。参数页那条链本来就走 `toml_edit`（不合法就改不动），
/// 这里补的是"整份正文直接落盘"的那条。
pub fn ensure_toml_parses(text: &str) -> Result<(), AppError> {
    toml_problem(text).map_or(Ok(()), |why| {
        Err(
            AppError::invalid_argument(messages::text("ui.presetdata.patch.287", &[]))
                .with_detail(why),
        )
    })
}

/// 这份正文的语法错（`None` = 能解析）。**只说事实、不改任何东西** ——
/// 编辑器打开时拿它把"这份文件现在是坏的"提前摆出来（2026-10-21），
/// 而不是等切片器拉起钩子才报错。
pub fn toml_problem(text: &str) -> Option<String> {
    text.parse::<DocumentMut>().err().map(|e| e.to_string())
}

/// 改一个字段，返回**新的整份正文**。
///
/// `defs` 是字段定义表（工作台的 `ParamRegistry::params()` 或客户端 catalog 的
/// `CatalogRegistry::params` 都行 —— 见 [`locate`]）。
/// 失败一律不动原文（返回 `Err`，调用方手里的旧正文还是好的）。
pub fn patch_preset_toml(
    raw: &str,
    defs: &[ParamDef],
    edit: &FieldEdit,
) -> Result<String, AppError> {
    let def = locate(defs, &edit.param_key)?;
    let section = def.section.clone();
    let toml_key = def.toml_key.clone();

    let mut doc: DocumentMut = raw.parse().map_err(|e| {
        AppError::invalid_argument(messages::text("ui.presetdata.patch.288", &[]))
            .with_detail(format!("{e}"))
    })?;

    let table = doc
        .get_mut(&section)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| {
            AppError::invalid_argument(messages::text(
                "ui.presetdata.patch.289",
                &[("section", &section.to_string())],
            ))
            .with_detail(::postprocess::diag::messages::text(
                "ui.presetdata.patch.why_section",
                &[("key", &edit.param_key)],
            ))
        })?;

    let new_value = to_toml_value(&edit.value, def.value_type)?;

    let item = match table.get_mut(&toml_key) {
        Some(item) => item,
        None if edit.allow_insert => {
            table.insert(toml_key.as_str(), Item::Value(new_value));
            return Ok(doc.to_string());
        }
        None => {
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.patch.290",
                &[
                    ("section", &section.to_string()),
                    ("toml_key", &toml_key.to_string()),
                ],
            ))
            .with_detail(::postprocess::diag::messages::text(
                "ui.presetdata.patch.why_absent",
                &[],
            )));
        }
    };

    /*
     * **只替换值，保留 decor**：整块替换 `*item` 会把行尾注释一起冲掉
     * （`Item::Value` 的 decor 挂在值上）。所以走 `Item::Value` → 换 `Value`，
     * 并把旧值的 `decor` 原样搬到新值上 —— 注释、缩进、前后空白全跟着留。
     *
     * 整数/浮点/串的**字面量形状**（`-1` 还是 `-1.0`、普通串还是 `"""`）由 `Value::from`
     * 的默认渲染 + 这里的 decor 搬迁共同决定；不做"跟随旧形态"的额外逻辑 ——
     * 参数页改值就是要换成新值，旧形态（比如 `4` 与 `4.0`）跟不跟不重要，
     * 而**注释必须保住**。
     */
    match item {
        Item::Value(old) => {
            let decor = old.decor().clone();
            let mut v = new_value;
            *v.decor_mut() = decor;
            *item = Item::Value(v);
        }
        _ => {
            /* 表 / 数组之类：参数页不该改这种结构（一个参数一个标量字段） */
            return Err(AppError::invalid_argument(messages::text(
                "ui.presetdata.patch.291",
                &[
                    ("section", &section.to_string()),
                    ("toml_key", &toml_key.to_string()),
                ],
            ))
            .with_detail(::postprocess::diag::messages::text(
                "ui.presetdata.patch.why_scalar",
                &[],
            )));
        }
    }

    Ok(doc.to_string())
}

/// 从草稿正文里撤掉一个字段（只删那一行，其余字节与 decor 保持原样）。
///
/// 与 [`patch_preset_toml`] 同一套定位纪律：字段键必须来自注册表、所在 section 必须存在；
/// 键本来就不在表里视为已经撤掉（幂等，不报错）。调用侧应只在云端更新新增字段的
/// 草稿回退里使用它，避免误删这份预设自己写着的键。
pub fn remove_preset_field(
    raw: &str,
    defs: &[ParamDef],
    param_key: &str,
) -> Result<String, AppError> {
    let def = locate(defs, param_key)?;
    let section = def.section.clone();
    let toml_key = def.toml_key.clone();

    let mut doc: DocumentMut = raw.parse().map_err(|e| {
        AppError::invalid_argument(messages::text("ui.presetdata.patch.288", &[]))
            .with_detail(format!("{e}"))
    })?;

    let table = doc
        .get_mut(&section)
        .and_then(Item::as_table_like_mut)
        .ok_or_else(|| {
            AppError::invalid_argument(messages::text(
                "ui.presetdata.patch.289",
                &[("section", &section.to_string())],
            ))
            .with_detail(::postprocess::diag::messages::text(
                "ui.presetdata.patch.why_section",
                &[("key", param_key)],
            ))
        })?;
    table.remove(toml_key.as_str());
    Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::registry::ParamRegistry;
    use super::*;

    /// **真注册表**（`<repo>/presets/registry/param_registry.toml`）——
    /// 判据要拿真数据跑：`param_key` → `(section, toml_key)` 的映射正是这里最要紧的东西，
    /// 用一份手写夹具去测等于自己给自己出题。
    fn reg() -> ParamRegistry {
        let root = super::super::repo_presets_root().expect("仓库预设根（测试专用）");
        ParamRegistry::load_from(&root).expect("读字段定义")
    }

    const DOC: &str = "\
# MKP 预设
[toolhead]
speed_limit = 70 # 速度上限(mm/s)
offset_x = -1 # 笔尖偏移
offset_y = 18.6 # 笔尖偏移
first_pen_revitalization_flag = false
custom_mount_gcode = \"\"

[wiping]
mode = \"tower\"
";

    /// **打开时的语法自检**（2026-10-21）：坏在哪儿要说得出（带行号），好的不吭声。
    ///
    /// 这条钉的是"用户手滑敲坏之后，打开编辑器当场就知道"那条路 ——
    /// 以前只有切片器拉起钩子时才炸，用户既不知道原因、也不知道错在第几行。
    #[test]
    fn toml_problem_says_where_and_stays_quiet_when_fine() {
        assert!(toml_problem(DOC).is_none(), "合法正文不该报错");

        /* 未闭合的三引号：真机上把 `"""` 敲掉一半就是这个样子 */
        let why = toml_problem("[toolhead]\nbad = \"\"\"\nM106 S[AUTO]\n").expect("该报错");
        assert!(why.contains("line"), "要带行号：{why}");
    }

    /// **保真**：换了值，注释 / 键序 / 其它行一个字节不动。
    #[test]
    fn patches_one_value_and_keeps_everything_else() {
        let out = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::new("toolhead.offset.x", "-1.5"),
        )
        .expect("改 offset_x");

        let line = out
            .lines()
            .find(|l| l.starts_with("offset_x"))
            .expect("offset_x 那一行还在");
        assert_eq!(line, "offset_x = -1.5 # 笔尖偏移", "值换了、注释留着");

        /* 其余每一行逐字节不变 */
        for keep in [
            "# MKP 预设",
            "[toolhead]",
            "speed_limit = 70 # 速度上限(mm/s)",
            "offset_y = 18.6 # 笔尖偏移",
            "first_pen_revitalization_flag = false",
            "custom_mount_gcode = \"\"",
            "[wiping]",
            "mode = \"tower\"",
        ] {
            assert!(out.contains(keep), "不该动的东西被动了：{keep}\n---\n{out}");
        }
        /* 而且只有那一行变了 */
        let changed: Vec<(&str, &str)> = DOC
            .lines()
            .zip(out.lines())
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(changed.len(), 1, "只该有一行变化，实际：{changed:?}");
    }

    /// **形态由 value_type 决定**：bool 写成裸 `true`，不是带引号的 `"on"`。
    #[test]
    fn bool_is_written_as_a_bool_not_a_quoted_string() {
        let out = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::new("toolhead.first_pen_revitalization_flag", "on"),
        )
        .expect("开关值 on → true");
        assert!(
            out.contains("first_pen_revitalization_flag = true"),
            "`on` 该落成裸 true：\n{out}"
        );
        assert!(!out.contains("\"true\""), "不许写成字符串");
    }

    /// 整数按 int 写（`70`），浮点按 float 写（`-1.5`，不丢小数）。
    #[test]
    fn numbers_keep_their_type() {
        let out = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::new("toolhead.speed_limit", "80"),
        )
        .expect("改整数");
        assert!(out.contains("speed_limit = 80"), "\n{out}");

        let out = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::new("toolhead.offset.x", "-1.5"),
        )
        .expect("改浮点");
        assert!(out.contains("offset_x = -1.5"), "\n{out}");
    }

    /// **浮点尾闸**（2026-10-21）：任何来路的浮点值落盘前收掉 IEEE754 的尾巴 ——
    /// `3.8000000000000003` 进文件就是 `3.8`；人写精度一个不动。
    #[test]
    fn float_noise_is_trimmed_before_writing() {
        let out = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::new("toolhead.offset.y", "3.8000000000000003"),
        )
        .expect("改 offset_y");
        assert!(out.contains("offset_y = 3.8 "), "\n{out}");
        assert!(!out.contains("8000000000000003"), "\n{out}");

        /* 正常精度原样保留（不补零、不改字） */
        let out = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::new("toolhead.offset.y", "18.6"),
        )
        .expect("改 offset_y");
        assert!(out.contains("offset_y = 18.6 "), "\n{out}");
    }

    /// 值里有换行 → 渲染成多行字面量 `"""…"""`（与产出侧同一套规则）。
    #[test]
    fn multiline_text_becomes_a_literal_string() {
        let out = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::new("toolhead.custom_mount_gcode", "G1 X0\nG1 Y0\n"),
        )
        .expect("改 G-code");
        assert!(out.contains("custom_mount_gcode = \"\"\""), "\n{out}");
        assert!(out.contains("G1 X0"), "\n{out}");
    }

    /// 类型不对 → 如实拒（不是静默写下坏值）。
    #[test]
    fn wrong_value_type_is_refused() {
        let e = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::new("toolhead.speed_limit", "快"),
        )
        .unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument);
    }

    /// **注册表里没有这个 key** → 如实拒（参数页不该发来一个注册表里没有的 key）。
    #[test]
    fn unknown_key_is_refused() {
        let e = patch_preset_toml(DOC, reg().params(), &FieldEdit::new("toolhead.nope", "1"))
            .unwrap_err();
        assert_eq!(e.code, crate::error::ErrorCode::InvalidArgument);
        assert!(e.message.contains("不认识这个参数"), "{}", e.message);
    }

    /// **草稿里缺这一段 / 缺这个字段** → 各自如实拒。
    ///
    /// 判据的核心是**只改已存在的字段**：草稿里没有它，说明这份预设不含这个参数，
    /// 不该悄悄造一个出来（那会让"改了一份文件"变成"改了另一份文件"）。
    #[test]
    fn missing_section_and_field_are_refused_not_created() {
        /* 整段不在（`toolhead.x_offset` 确实在注册表里，但这份草稿没有 [toolhead]） */
        let no_section = patch_preset_toml(
            "[wiping]\nmode = \"tower\"\n",
            reg().params(),
            &FieldEdit::new("toolhead.offset.x", "-1"),
        )
        .unwrap_err();
        assert_eq!(no_section.code, crate::error::ErrorCode::InvalidArgument);
        assert!(
            no_section.message.contains("没有 `[toolhead]`"),
            "{}",
            no_section.message
        );

        /* 段在、但这个字段不在（草稿的 [toolhead] 只有 speed_limit） */
        let no_field = patch_preset_toml(
            "[toolhead]\nspeed_limit = 70\n",
            reg().params(),
            &FieldEdit::new("toolhead.offset.x", "-1"),
        )
        .unwrap_err();
        assert_eq!(no_field.code, crate::error::ErrorCode::InvalidArgument);
        assert!(
            no_field.message.contains("没有 `offset_x`"),
            "{}",
            no_field.message
        );
    }

    /// **显式白名单允许插入缺失键**：只补到字段定义指定的已有 section 表内，
    /// 其余行（注释 / 键序 / 其它段的字面量）一个字节不动。
    #[test]
    fn allow_insert_adds_the_missing_field_into_its_section() {
        let out = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::inserting("toolhead.MKP_retract", "-7.5"),
        )
        .expect("显式允许插入");

        /* 除新插入的那一行外，其余每一行逐字节不变（含注释 / 空行 / 键序） */
        let out_lines: Vec<&str> = out
            .lines()
            .filter(|line| *line != "MKP_retract = -7.5")
            .collect();
        let doc_lines: Vec<&str> = DOC.lines().collect();
        assert_eq!(out_lines, doc_lines, "只该多出插入的那一行");
        let doc: toml_edit::DocumentMut = out.parse().expect("仍是合法 TOML");
        assert!(
            doc["toolhead"].get("MKP_retract").is_some(),
            "新键该落在 [toolhead]：\n{out}"
        );
        assert!(doc["wiping"].get("MKP_retract").is_none(), "\n{out}");
        for keep in [
            "# MKP 预设",
            "[toolhead]",
            "speed_limit = 70 # 速度上限(mm/s)",
            "offset_x = -1 # 笔尖偏移",
            "offset_y = 18.6 # 笔尖偏移",
            "first_pen_revitalization_flag = false",
            "custom_mount_gcode = \"\"",
            "[wiping]",
            "mode = \"tower\"",
        ] {
            assert!(out.contains(keep), "不该动的东西被动了：{keep}\n---\n{out}");
        }
    }

    /// **插入白名单不放松另外两道闸**：注册表没有的 key、缺失的 section 仍如实拒。
    #[test]
    fn allow_insert_still_refuses_unknown_key_and_missing_section() {
        let unknown = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::inserting("toolhead.nope", "1"),
        )
        .unwrap_err();
        assert_eq!(unknown.code, crate::error::ErrorCode::InvalidArgument);
        assert!(
            unknown.message.contains("不认识这个参数"),
            "{}",
            unknown.message
        );

        let no_section = patch_preset_toml(
            "[wiping]\nmode = \"tower\"\n",
            reg().params(),
            &FieldEdit::inserting("toolhead.offset.x", "-1"),
        )
        .unwrap_err();
        assert_eq!(no_section.code, crate::error::ErrorCode::InvalidArgument);
        assert!(
            no_section.message.contains("没有 `[toolhead]`"),
            "{}",
            no_section.message
        );
    }

    /// **撤掉插入的新键**：只有那一行消失，其余字节逐行不变；再撤一次是幂等 no-op。
    #[test]
    fn remove_field_drops_only_the_inserted_line() {
        let inserted = patch_preset_toml(
            DOC,
            reg().params(),
            &FieldEdit::inserting("toolhead.MKP_retract", "-7.5"),
        )
        .expect("先插入");
        let out =
            remove_preset_field(&inserted, reg().params(), "toolhead.MKP_retract").expect("再撤掉");
        assert_eq!(out, DOC, "插进去再撤掉，正文回到原样");

        let again = remove_preset_field(&out, reg().params(), "toolhead.MKP_retract")
            .expect("缺键时撤掉是幂等的");
        assert_eq!(again, DOC, "缺键再撤一次不改正文");
    }
}
