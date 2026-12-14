# 预设兼容契约：谁说什么算数

> 一句话：**发布方声明需求，客户端声明能力，后端把两者比一次。**
> 谁也不能替对方说话。

## 1. 责任边界

| 内容 | 负责方 | 可信来源 |
| --- | --- | --- |
| 客户端版本 | 构建系统 | `Cargo.toml` ← `version.toml` |
| 构建类型（DEV / 安装版 / 绿色版） | 构建入口 | `MKPSE_BUILD_KIND` 编译期注入 |
| 能解析哪些字段 | 客户端代码 | `TomlConfig` 序列化反射（`parsed_fields`） |
| 参数页能编辑哪些 | 客户端代码 | 随包 `catalog.generated.json` 的注册表 |
| 后处理实际消费哪些 | 客户端代码 | `CONSUMED_VERIFIED` + 改值→IR 用例 |
| 预设要求什么 | 发布方 | `AssetRelease` 的兼容声明（M2） |
| 下载时声明是什么 | 下载流水 | 不可变快照，客户端升级不改写 |
| 现在兼不兼容 | 后端判定器 | 当前客户端能力 + 冻结声明，实时重算 |

**禁止**：发布方在 `presets/` 里登记“某个客户端版本认识哪些字段”。旧的
`structure-signatures.toml` 的 `clientFields` 就是这件事，已退役。

## 2. 能力的四个集合

| 集合 | 含义 | 来源 | 不包含什么 |
| --- | --- | --- | --- |
| `parsed` | 能解析（不报未知键） | `preset::model::parsed_fields()` | 不代表能编辑、能消费 |
| `editable` | 参数页能改 | 注册表 `key` 的 `section.tomlKey` | 不代表后处理会读 |
| `consumed` | 后处理读它 | 见下节三级 | 不代表能编辑 |
| `projected` | 能识别、不可完整处理 | 旧端投影（当前为空） | 不是“兼容” |

`editable` 与 `parsed` 的键口径必须一致：注册表的 `key` 是参数路径
（`toolhead.offset.x`），TOML 键是 `tomlKey`（`offset_x`），能力清单统一用
`section.tomlKey`（`toolhead.offset_x`）。

## 3. 消费的三级证据

| 级别 | 含义 | 允许怎么展示 |
| --- | --- | --- |
| `unconsumed` | 解析得到，但后处理没有消费声明 | 「未消费」 |
| `declared` | 注册表里有，按约定会被读，**没有改值验证** | 「已登记（未验证）」 |
| `verified` | 有「改值 → IR 变化」的测试证据 | 「已验证」 |

规则：**没进 `CONSUMED_VERIFIED` 的一律不许标 `verified`**，`capability` 模块的
测试会拦。M1 覆盖 20 条核心参数；其余如实标 `declared`，以后逐步加用例。

## 4. 契约哈希

六个集合 + 版本 + 构建类型规范化后取 SHA-256（`CapabilityManifest.contract_hash`）。

- 回答“两份能力清单是不是同一份”；
- **不回答**“谁更新”（先后只看版本号）；
- 下载流水冻结它，用来判断“这份文件是哪个能力面下的客户端下的”。

## 5. 数据不迁移

旧流水 / 旧下载记录**不迁移**，用户重新下载预设即可。

- 旧记录不得被静默覆盖或伪装成新事务：新流水只追加，旧文件留在盘上不动；
- 用户已有的预设文件**不删除**；
- 旧记录缺能力清单时，兼容判定必须是 `unknown`（不给“兼容”），不是默认通过。

## 6. 当前实现状态（M1）

- `crates/preset/src/model.rs`：`TomlConfig` / `ToolheadConfig` / `WipingConfig` 加
  `Serialize`，`parsed_fields()` 从结构体反射键名；测试覆盖顶层与 section、serde
  rename（`MKP_retract`）、默认值、未知键拒绝。
- `src-tauri/src/runtime/capability.rs`：四集 + 消费三级 + `contract_hash`，进程内算一次。
- `src-tauri/src/runtime/client_identity.rs`：`ClientIdentity` 带 `capabilities`，
  `get_client_identity` 一并返回。
- `asset_resolver::CAPABILITIES`：已实现能力清单的唯一来源（当前为空）。

M2 起把发布声明搬进 `AssetRelease` 并新增四段判定；M5 删掉前端 `compatOf` 与旧文案。
