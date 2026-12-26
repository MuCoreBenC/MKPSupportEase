# 旧版 / 不兼容预设测试样本

> 用途：写入显式指定的隔离数据根，验证「普通更新 / 移入回收站并更新 / 无法定位」的机械规则。
> 样本配方在 `presets/development-fixtures/history-samples.json`（"development"只是通道名，不是数据空间），
> 结构判据用的真实 TOML 在 `crates/preset/tests/fixtures/legacy-history/`。
> 不改 `presets/delivery`、不碰真实用户数据；development 数据空间已删除。

## 1. 历史样本配方

`presets/development-fixtures/history-samples.json` 定义三个历史批次的样本配方：

| 历史批次 | 说明 |
| --- | --- |
| `0.0.20.5` | 每个样本的 `.5` 变体 |
| `0.0.20.3` | 每个样本的 `.3` 变体 |
| `0.0.20.2` | 每个样本的 `.2` 变体 |

另外 `0.0.20.6` 是当前目录的兼容版本（每个样本顶层文件），用于下载旧版后执行更新。

| 样本文件 | 覆盖内容 | 预期 |
| --- | --- | --- |
| `A1_MINI-legacy-modified.toml` | 只改用法值 / 少量缺可选字段 | 内容兼容 → 普通更新，不弹替换框 |
| `A1_MINI-legacy-sparse.toml` | 旧稀疏：删可选字段、删整段 `[wiping]` | 内容兼容 → 普通更新 |
| `A1_MINI-legacy-old-section.toml` | `[compat_probe]` / `[legacy]` / `[toolhead.offset]` 旧段（未知键） | 未知字段原样保留 → 普通更新，不弹替换框 |
| `A1_MINI-legacy-unknown-key.toml` | `toolhead` / `wiping` 未知字段 | 未知字段原样保留 → 普通更新，不弹替换框 |
| `A1_MINI-legacy-type-mismatch.toml` | `speed_limit` / `fan_speed` / `offset_x` 类型不对 | 字段类型不兼容 → 替换框 |
| `A1_MINI-legacy-missing-machine.toml` | 缺 `# machine:` 头 | 缺 machine 头 → 替换框 |
| `A1_MINI-legacy-broken-syntax.toml` | 语法坏 / 空值 / 段头损坏 | 语法损坏 → 替换框（独立安全处理文案） |
| `A1_MINI-legacy-schema-version.toml` | `schema_version` 为 9 / 4 / x | 不支持的 schema / 语法 → 替换框 |
| `A1_MINI-legacy-user-damaged.toml` | 手工破坏混搭：缺头+未知键、未知键+改值、错类型+删字段 | `.5` 缺头→替换；`.3` 纯未知键+改值→普通更新；`.2` 错类型→替换 |
| `A1_MINI-legacy-old-values.toml` | 仅旧参数值不同 | 内容兼容 → 普通更新 |

操作：打开预设页右键菜单最末的「历史预设版本」→ 选 `0.0.20.5/.3/.2` → 对样本点下载（强制下载会绕过兼容闸）
→ 回到本地预设列表点更新/修改参数，观察是否弹替换框、是否走普通更新、是否提示无法定位。

## 2. 隔离数据根本地种子（管理元数据缺失）

历史下载会自动写齐新布局与完整来源记录，因此“无来源 / 无身份 / 旧平铺路径 / 缺基线”只能靠本地种子复现：

```bash
node scripts/seed-legacy-samples.mjs --data-root <隔离数据根>
MKP_SUPPORT_EASE_DATA=<隔离数据根> npm run tauri:dev   # 用同一隔离根启动
```

- 脚本拒绝系统默认 appDataDir（`~/Library/Application Support/SupportEase` 等）与已有预设的目录（除非显式 `--force`）。
- 不创建身份账，客户端列表读盘时自行对账。

| 种子 | 路径 / 事实 | 预期决策 | 原因 |
| --- | --- | --- | --- |
| `A1_MINI-seed-no-source.toml` | 新布局、无 `[mkp_source]`、无下载记录 | `CannotLocate` | 无法可信定位云端对应，提示无法定位，不按文件名猜 |
| `A1_MINI-seed-ledger-only.toml` | 新布局、无来源记录，但下载记录里有 `cloud_file` | `ReplaceLegacy` | 可信记录恢复云端对应；来源不完整仍走替换 |
| `A1_MINI-seed-old-flat.toml` | 旧平铺路径 + 完整来源记录 | `ReplaceLegacy` | 旧目录布局 → 换新目录/新身份 |
| `A1_MINI-seed-repairable.toml` | 新布局 + 完整来源记录，缺下载时间/记录/基线 | `NormalUpdate` + repairs | 可修复管理元数据在普通更新时补齐，不触发替换 |
