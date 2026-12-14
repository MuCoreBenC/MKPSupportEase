//! 客户端运行身份：版本号 + 构建类型 + 构建指纹。
//!
//! 三格回答三件不同的事：**哪一版**（`APP_VERSION`）、**怎么装的**
//! （`BUILD_KIND`：开发运行 / 安装版 / 绿色版）、**哪次编译**（指纹）。
//!
//! 构建类型只认 `build.rs` 刻进来的 [`crate::BUILD_KIND`]，本模块不按版本号形状、
//! 安装路径或调试文件再推断一次。缺值 / 非法值的拦截在构建期完成（release 直接
//! 编译失败），所以运行期读到的一定是三个合法值之一。

use serde::Serialize;

/// 客户端构建类型。取值与 `docs/PRESET-PROVENANCE-SPEC.md` §2 一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BuildKind {
    /// `npm run tauri dev` 起的开发运行（含 IDE 直跑的 debug 构建）
    Dev,
    /// 正式打包并安装运行
    Installed,
    /// 解压即用，数据跟着 exe 走
    Portable,
}

impl BuildKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "dev" => Some(Self::Dev),
            "installed" => Some(Self::Installed),
            "portable" => Some(Self::Portable),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dev => "dev",
            Self::Installed => "installed",
            Self::Portable => "portable",
        }
    }

    /// 界面标签键（四语同键，见 `src/i18n/*`）。
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Dev => "settings.update.buildDev",
            Self::Installed => "settings.update.buildInstalled",
            Self::Portable => "settings.update.buildPortable",
        }
    }
}

/// 这一次编译的构建类型。构建期已校验，读到非法值说明 `build.rs` 被绕过。
pub fn current() -> BuildKind {
    BuildKind::parse(crate::BUILD_KIND).unwrap_or_else(|| {
        panic!(
            "构建类型 '{}' 不认识：只允许 dev / installed / portable（build.rs 应已拦住）",
            crate::BUILD_KIND
        )
    })
}

/// 给 IPC / 下载流水用的完整身份。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientIdentity {
    pub version: String,
    pub build_kind: String,
    pub fingerprint: String,
    /// 客户端自己的能力清单（parsed / editable / consumed / projected + 契约哈希）
    pub capabilities: crate::runtime::capability::CapabilityManifest,
}

pub fn describe() -> ClientIdentity {
    ClientIdentity {
        version: crate::runtime::structure::APP_VERSION.to_owned(),
        build_kind: current().as_str().to_owned(),
        fingerprint: crate::build_fingerprint(),
        capabilities: crate::runtime::capability::manifest().clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_kinds_are_the_only_accepted_values() {
        assert_eq!(BuildKind::parse("dev"), Some(BuildKind::Dev));
        assert_eq!(BuildKind::parse("installed"), Some(BuildKind::Installed));
        assert_eq!(BuildKind::parse("portable"), Some(BuildKind::Portable));
        /* `local` 是打包方式，不是客户端类型 */
        assert_eq!(BuildKind::parse("local"), None);
        assert_eq!(BuildKind::parse(""), None);
    }

    #[test]
    fn each_kind_has_its_own_label_key() {
        assert_eq!(BuildKind::Dev.label_key(), "settings.update.buildDev");
        assert_eq!(
            BuildKind::Installed.label_key(),
            "settings.update.buildInstalled"
        );
        assert_eq!(
            BuildKind::Portable.label_key(),
            "settings.update.buildPortable"
        );
    }

    #[test]
    fn compiled_kind_is_one_of_the_three() {
        /* 编译期声明 → 运行期解析必须自洽；debug 下没声明时 build.rs 回落 dev */
        let kind = current();
        assert!(matches!(
            kind,
            BuildKind::Dev | BuildKind::Installed | BuildKind::Portable
        ));
        assert_eq!(BuildKind::parse(kind.as_str()), Some(kind));
    }
}
