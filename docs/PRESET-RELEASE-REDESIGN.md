# 预设发布体系重构 · 完整实施设计

> 性质：**实施基线（设计冻结，待按里程碑执行）**。本轮只写文档，不改任何代码。
> 日期：2026-12-10。目标：把预设体系从"全局序号 + 目录换代"重构为"三阶段 + 双身份 + Tag 地基 + 真事务"。
> 适用：后续本地 AI 按 M1–M8 逐里程碑实施；每里程碑可独立提交、独立回退。

---

## 0. 取代关系（与既有文档的关系）

| 文档 | 关系 |
|---|---|
| `docs/preset-versioning-spec.md` | 本文件**取代**其中"publishSerial 退为审计量"的表述；改为"彻底移除序号，Tag + 内容 SHA 是唯一身份与完整性依据"。其余资产独立版本、套餐动态组合、统一解析器的结论继续有效。 |
| `docs/audit-preset-versioning.md` | 其只读取证事实继续有效；其中"发布账本写入位置""bump-serial 行为"等结论按本文件的 Tag 口径重写。 |
| 本文件 §7（2026-12-10 修订） | **取代原"只读兼容迁移"口径**：旧来源记录整体退役，一次性整体切换，不逐条迁移、不双读双写、不保留兼容层；清理旧来源记录 ≠ 删除用户预设文件。 |
| `docs/PRESET-UPDATE-SPEC.md` | 状态表仍是状态唯一规格。本设计不擅自改表；M1/M5 实施时先改表再改两个出口（`based_on` / `updateStatusOf`）。 |
| `AGENTS.md` | 发布铁律中"publishSerial 只由 publish 推进""禁止手改 publish-serial.json"等条款，在 M4 实施时改为 Tag 账本口径。 |

**冲突处理原则**：本文件与既有文档冲突处，以本文件为准；实施时同步更新被取代的段落，不留两套真值。

---

## 1. 三阶段模型

> 开发尽可能自由 → 正式进入主分支严格把关 → 客户使用绝对可靠。

```mermaid
flowchart LR
  subgraph DEV[开发阶段 · 自由]
    A1[从 main 建开发分支] --> A2[任意改 MKP / 切片器预设]
    A2 --> A3[任意次数 generate]
    A3 --> A4[下载 / 修改 / 重新下载]
    A4 --> A5[生成开发快照 ID]
    A5 --> A3
  end
  DEV -->|PR 合并| PR
  subgraph PR[PR 阶段 · 严格把关]
    B1[版本号推进检查] --> B2[Tag 重复检查]
    B2 --> B3[SHA 与身份一致]
    B3 --> B4[兼容性声明检查]
    B4 --> B5[套餐引用完整性]
  end
  PR -->|全绿才进入正式发布| REL
  subgraph REL[正式发布 · 不可变]
    C1[创建正式 Tag] --> C2[Tag + 内容 SHA 登记账本]
    C2 --> C3[旧 Tag 不删]
  end
  REL --> USE
  subgraph USE[客户使用 · 可靠]
    D1[只认正式 Tag] --> D2[按客户端选兼容 MKP]
    D2 --> D3[切片器取最新]
    D3 --> D4[统一下载事务]
  end
```

### 1.1 各阶段允许 / 禁止

| 阶段 | 允许 | 禁止 | 身份 |
|---|---|---|---|
| 开发 | 建分支、反复改、反复生成、反复下载、用临时身份 | 推进正式版本、覆盖已发布 Tag | 开发快照 ID |
| PR 合并 | 检查、要求修正、重跑闸门 | 自动发布、自动推进版本 | 待定正式 Tag |
| 正式发布 | 按人指定版本号建 Tag、登记账本 | 覆盖旧 Tag、手改账本、跳过闸 | 正式 Tag + 内容 SHA |
| 客户使用 | 只读正式 Tag、走统一解析与事务 | 消费开发快照、用序号判版本 | 正式 Tag |

### 1.2 普通代码 PR 与预设发布 PR 必须区分

| 类型 | 触发条件 | 检查项 | 是否推进预设版本 |
|---|---|---|---|
| 普通代码 PR | 改动不含 `presets/**`、发布元数据、预设 DTO | 常规 CI（lint / test / build），**不要求预设版本号推进** | 否 |
| 预设发布 PR | 改动命中 `presets/**` 或显式标注 `preset-release` | 版本号推进、Tag 重复、SHA 一致、兼容声明、套餐完整性 | 是（由人指定版本号，系统检查规则） |

CI 接入点：`.github/workflows/ci.yml` **新增独立 job `preset-release-gate`**（现有 `check-pr.mjs` 只是 `scripts/pr.mjs` 的创建端自检——分支名/标题，不是 CI 闸，不能复用）。

`preset-release-gate` 判定逻辑（M4 实施）：

1. **触发判定**：拉 PR 的 changed files（`gh pr diff --name-only`）。命中 `presets/**`、`src-tauri/src/runtime/asset_*.rs`、`scripts/preset-test-server/**` 之一，或 PR label 含 `preset-release` ⇒ 预设发布 PR；否则普通代码 PR。
2. **普通代码 PR**：只跑既有 `web` / `rust-windows` job；`preset-release-gate` 直接 pass 并输出"非预设发布，跳过版本检查"。**不得要求预设版本推进**。
3. **预设发布 PR**：依次检查：
   - 目标 Tag 已在 `presets/delivery/publish-tag.json` 中？重复 ⇒ 红（若内容 SHA 相同则提示幂等跳过）。
   - 本次内容 SHA 与 Tag 声明一致？不一致 ⇒ 红。
   - `schemaVersion` / `requiredCapabilities` 已在 `presets/structure-signatures.toml` 登记？缺 ⇒ 红。
   - 套餐 `assets[]` 引用的资产在 catalog 里都能解析到？缺 ⇒ 红。
   - 版本号符合 `x.y.z.<n>` 且与客户端基准匹配？不符合 ⇒ 红。
4. **实现载体**：新增纯函数模块（建议 `scripts/check-preset-release.mjs`），输入 changed files + 目录 + 账本，输出逐项 pass/fail；CI job 调它，`scripts/check-pr.mjs` 增一组纯函数自检钉住"两类 PR 判定不互换"。

这样普通代码合并与预设发布彻底解耦，符合"开发自由、发布严格"。

---

## 2. 双身份体系（解决"云端数据异常"的根）

### 2.1 规则表

| 维度 | 开发阶段 | 正式阶段 |
|---|---|---|
| 身份 | 开发快照 ID（如 `DEV-A`、内容摘要前缀） | 正式 Tag（`preset-v0.19.1.8` / `slicer-v3`） |
| 内容变化 | 生成新快照 ID | 必须新建 Tag |
| SHA 校验 | 必须 | 必须 |
| 推进正式版本 | 不需要 | 需要 |
| 反复生成 | 允许 | 不允许覆盖旧 Tag |
| 同身份不同内容 | 视为新快照身份 | **拒绝** |

### 2.2 关键：一套逻辑，两个身份来源

```mermaid
flowchart TD
  A[预设文件字节] --> B[统一内容解析 crates/preset::read]
  B --> C[统一 SHA-256 校验]
  C --> D{身份来源}
  D -->|开发| E[开发快照 ID: 内容摘要前缀]
  D -->|正式| F[正式 Tag: preset-v* / slicer-v*]
  E --> G[统一兼容性判定 asset_resolver]
  F --> G
  G --> H[统一下载事务]
  H --> I[统一来源记录]
```

**禁止**：为开发/正式写两套客户端更新逻辑、两套解析器、两套下载管道。差异只在"身份从哪来"，不在"怎么解析、怎么校验、怎么下载"。

### 2.3 为什么这能根治截图里的"云端数据异常"

旧逻辑：`based_on` 见"同线同序号、字节不同" → `Inconsistent`（数据坏了）。开发源反复生成恰好命中这个条件。

新逻辑（M1/M5 实施）：
- 开发源声明 `sourceChannel=development`，身份用快照 ID → 同身份异字节视为**新快照** → 正常 `Outdated`，不报异常。
- 正式源声明 `official`，身份用 Tag → 同 Tag 异字节 → **拒绝发布**（发布闸），客户端侧若遇到则 `InvalidContent`。
- 两个通道共用 SHA 校验与兼容判定，只是身份语义不同。

状态出口仍只有 `based_on` 与 `updateStatusOf`；改之前先改 `docs/PRESET-UPDATE-SPEC.md` 状态表。

---

## 3. 数据结构与 Rust ↔ TypeScript 映射

### 3.1 Tag 账本（替代 `publish-serial.json`）

新文件 `presets/delivery/publish-tag.json`（由发布命令生成，不手改）：

```json
{
  "tagSchema": 2,
  "catalogId": "support-ease",
  "latestTag": "preset-v0.19.1.8",
  "entries": [
    { "tag": "preset-v0.19.1.8", "contentDigest": "<sha256>", "publishedAt": "2026-..." }
  ],
  "catalogHash": "<catalog.json 全文 sha256>",
  "commitSha": "<上一代目录落库的提交>"
}
```

判据（保留旧安全能力，换身份依据）：
- 同 Tag + 同 `contentDigest` → 幂等跳过（不重复写、不重复登记）
- 同 Tag + 异 `contentDigest` → **拒绝**（Tag 不可复用）
- `catalogHash` 与盘上 catalog 字节不符 → `Stale`（写到一半断了）
- `commitSha` 仍滞后一代（账本与目录同笔提交的必然代价）

### 3.2 其余数据结构

| 结构 | 字段要点 | 真值 |
|---|---|---|
| `Catalog.assetReleases` | `assetKind / assetKey / tag / commitSha / version / baseClientVersion / compatibility / sha256 / status / publishedAt` | Tag + SHA；**不进 `revision_of`**（元数据） |
| 资产身份 | MKP：`preset-v<基准>.<序号>`；切片器：`slicer-vN` | Tag |
| 兼容性声明 | `schemaVersion` + `requiredCapabilities`；`minClient` 仅快速筛选 | 扩展 `presets/structure-signatures.toml` 单一真值 |
| 套餐清单 | 只有 `assetKind + assetKey` 引用，无版本、无副本、无锁 | 资产声明 |
| 来源记录 `[mkp_source]` | `channel / releaseTag / releaseVersion / contentDigest / assetKind / assetKey` + 原 `sha256/at/catalog` | 实际下载身份 |
| 开发快照 | `sourceChannel=development` + `developmentRevision` + SHA | 快照 ID |

### 3.3 DTO 类型映射表（正面解决上一轮 26 处断链）

**原则：`u64` 序号字段一律改 `String`（Tag），不设兼容 getter、不用 `entries.len()` 冒充序号。**

| Rust 侧字段 / 方法 | 旧类型 | 新类型 / 新语义 | 前端消费方（必须同批改） |
|---|---|---|---|
| `publish_book::Book.serial` | `u64` | 删除；`latest_tag: Option<String>` + `entries: Vec<TagEntry>` | — |
| `Book::next_after` / `next_with_main` | `-> u64` | 删除；`record(tag, digest, at) -> Result<bool>` | — |
| `publish_book::main_line_serial` / `serial_of_catalog` | `-> Option<u64>` | `main_line_tag` / `tag_of_catalog` → `Option<String>` | — |
| `PublishIdentity.serial` | `Option<u64>` | `tag: Option<String>` | — |
| `PublishTxReport.publish_serial` | `Option<u64>` | `publish_tag: Option<String>` | `src/workbench/api.ts:1483`、`views/PublishGateModal.tsx:666,702,838,858` |
| `PublishAudit.publish_serial` | `u64` | `publish_tag: Option<String>` | `src/workbench/api.ts:1361`、`views/PublishGateModal.tsx:702,843,865` |
| `PublishAudit.serial_now` | `Option<u64>` | `tag_now: Option<String>` | 同上 |
| `PublishSerialView { serial, next_serial, in_sync }` | `u64` | `PublishTagView { tag, next_tag, in_sync }`（tag 为 `Option<String>`） | `src/workbench/api.ts:1144`、`views/FinalizeModal.tsx:460` |
| `build::FinalizePreview.serial_on_disk / serial_next_publish` | `u64` | `tag_on_disk / tag_next_publish: Option<String>` | `views/FinalizeModal.tsx:460,464`、`api.ts:3218` |
| `receipt::Receipt.publish_serial` | `Option<u64>` | `publish_tag: Option<String>` | `api.ts:1138`、`GenHistoryModal.tsx:136` |
| `history::PublishRecord.publish_serial` | `Option<u64>` | `publish_tag: Option<String>` | `api.ts:1545`、`HistoryModal.tsx:137,153,205,229,233` |
| `mockBackend.ts` 的 `serialOnDisk/serialNextPublish/publishSerial` | `number` | 改 `tagOnDisk/tagNextPublish/publishTag` | `src/workbench/dev/mockBackend.ts:1274,1275,1372`（开发台假后端，必须同步否则 dev 页类型漂移） |
| `serial_strip::CloudSerialView.serial` | `Option<String>`（已是 Tag） | 字段改名 `tag`，DTO 同步 | `App.tsx:268-341,497-533`、`api.ts:1172` |
| `serial_strip::SerialStripView.dev_serial/local_serial` | `Option<String>`（已是 Tag） | 改名 `dev_tag / local_tag` | 同上 |
| `RuntimeCatalog.publishSerial` | `u64` | 已删除；TS 类型同步删 | `contract.ts:2284`、`usePresetData.ts:475,838` |
| `BasedOnFacts.sourceSerial / cloudSerial` | `number` | 已删/仅内部；TS 同步删 | `contract.ts:1382,1387`、`mock.ts:1029,1051` |
| `SourceRef.serial` / `LocalProvenance.serial` / `CatalogStamp.serial` / `CatalogLine.serial` | `Option<u64>` | 全删；用 `release_tag / release_version / content_digest` | `model.rs`、`source_ledger.rs`、`local.rs`、`download.rs`、`ipc/*` |
| `BaselineSnapshot.serial` | `Option<u64>` | 删除 | `contract.ts:1672`、`ipc/local.rs:955` |
| `ReleaseIdentity.serial` | `Option<u64>` | `tag: Option<String>` | `contract.ts:2605`、`ipc/catalog.rs` |

**Rust ↔ TS 同步纪律**：Rust serde 字段改名后，`src/api/contract.ts`、`src/workbench/api.ts`、`src/api/mock.ts` 必须同批改；`src/api/bridge.ts` 无需改（命令名不变的部分）。改完跑 `tsc --noEmit` 与 `npm run check:i18n`。

---

## 4. 发布事务与审计（Tag + SHA 化，不拆安全机制）

### 4.1 必须保留的安全机制及新口径

| 安全机制 | 旧口径 | 新口径（Tag + SHA） |
|---|---|---|
| 写盘顺序 | manifest → catalog → source → 账本，账本在 git stage 前 | 不变；账本改为 Tag 账本 |
| 同代判定 | `catalogHash` == `sha256(catalog.json)` | 不变 |
| `State` 三态 | NoBook / InSync / Stale（按 hash） | 不变，仅账本内容换 Tag |
| 崩溃恢复 | 读账本 + `head_touches` + InSync，不写错不猜 | 不变 |
| 远端基准 | fetch 后读 `origin/main` 的号 | fetch 后读 `origin/main` 的 **Tag**（`tag_of_catalog`） |
| 单调性闸 | `next_serial > book.serial` | 改：`assert_release_identity` 校验"同 Tag 异内容拒绝 + 内容变必须换 Tag" |
| 真发授权 | `--confirm` / `confirmed` | 不变 |
| 幂等 NoChange | 内容相同不推进 | 内容相同 + 同 Tag → 跳过登记；不变的是"不写盘" |

### 4.2 三类判据

1. **同 Tag 同内容**：`entry_of(tag).content_digest == 本次 digest` → 幂等跳过（返回 false，不追加、不推进）。
2. **同 Tag 异内容**：digest 不等 → `AppError::invalid_argument`，带稳定错误码（新增 `E_PUBLISH_TAG_REUSE_001`），不写任何字节。
3. **内容变而 Tag 未变**：发布事务在决定 Tag 时按内容 SHA 派生/由人指定；若人指定的 Tag 已存在且内容不同，命中第 2 条拒绝。

### 4.3 `verify_delivery` 新口径

- 账本 `latest_tag` 与 catalog `assetReleases` 的最新 Tag 一致；
- `catalogHash` 与盘上 catalog 全文 SHA 一致；
- 每个交付文件的实际 SHA 与 catalog 登记一致；
- 不再校验任何 serial 字段。

### 4.4 发布事务流程（M3/M4 实施）

```mermaid
flowchart TD
  A[发布事务 --confirm] --> B[fetch origin/main 读最新 Tag]
  B --> C[确定本次正式 Tag: preset-v* / slicer-v*]
  C --> D{Tag 已在账本?}
  D -->|同内容| Z[幂等跳过: 不写盘不推进]
  D -->|异内容| X[拒绝: E_PUBLISH_TAG_REUSE_001]
  D -->|新 Tag| E[生成不可变快照 + 写 catalog/manifest/source]
  E --> F[账本 record Tag+SHA 并 atomic 写, 在 git stage 前]
  F --> G[commit / push, Tag 指向该提交]
  G --> H[校验 Tag 内容与索引一致]
```

---

## 5. 下载事务六阶段（单独下载与套餐共用）

```mermaid
stateDiagram-v2
  [*] --> 解析资源
  解析资源 --> 下载到临时区: 统一解析器给出 Tag+文件
  下载到临时区 --> 完整性检查: 不覆盖在用文件
  完整性检查 --> 准备提交: SHA/大小/格式/兼容全过
  完整性检查 --> 失败清理: 任一不满足
  准备提交 --> 原子提交: 文件+来源记录同批就绪
  原子提交 --> 确认成功: 全部落盘
  原子提交 --> 失败恢复: 提交中断
  失败清理 --> [*]: 不留半更新
  失败恢复 --> [*]: 启动时恢复到旧状态
  确认成功 --> [*]
```

| 阶段 | 动作 | 失败处理 |
|---|---|---|
| 1 解析资源 | 统一解析器按通道/资产/兼容选 Tag 与文件 | 无兼容候选 → `NOT_SUPPORTED`，不下载 |
| 2 下载临时区 | 写到临时位置，不覆盖在用文件 | 网络中断 → 清临时，旧文件不动 |
| 3 完整性检查 | SHA / size / 格式 / 兼容判定 | 任一失败 → 不提交 |
| 4 准备提交 | 确认所有文件校验通过、目标复核 | 目标变化 → 重新解析 |
| 5 原子提交 | 文件 + 来源记录一起落盘 | 崩溃 → 按恢复日志回到旧状态 |
| 6 确认成功 | 回执、状态出口更新 | 失败不显示新版本 |

套餐 = 对 `assets[]` 每项走同一状态机，全部通过才一次性提交；任一项失败整批不提交。

---

## 6. M1–M8 逐里程碑实施规格

> 每项六要素：涉及文件（绝对路径）/ 数据结构与传递 / 迁移方案 / 自动化测试 / 故障演练 / 验收证据。
> 所有路径以 `/Users/wzy/projects/MKPSupportEase/` 为根。

### M1 身份体系重构（彻底移除旧序号身份）

- **文件**：`src-tauri/src/workbench/app/publish_book.rs`、`delivery.rs`、`publish_tx.rs`、`audit.rs`、`build.rs`、`mod.rs`、`receipt.rs`、`history.rs`、`bin/presets.rs`、`src-api/{contract.ts,bridge.ts,mock.ts}`、`src/workbench/{api.ts,App.tsx,views/*.tsx}`、`scripts/check-artifact-boundary.mjs`、`presets/delivery/publish-serial.json`（删除）+ `publish-tag.json`（新增）。
- **数据**：按 §3.3 映射表逐字段 u64 → Tag String；账本换 §3.1 结构；无兼容 getter。
- **迁移**：按 §7 一次性整体切换 —— 全仓盘点 → 旧记录完整备份（仅恢复用、不进运行时）→ 停旧读写 → 一次性初始化新格式（`publish-tag.json` + 新 `[mkp_source]`）；**不转换旧 serial、不推导 Tag、不删用户预设文件**；无法确认来源的旧文件标「来源待确认」，由新系统重新解析验证后建记录。
- **测试**：`publish_book.rs` 同 Tag 同内容幂等 / 同 Tag 异内容拒绝 / Tag 不复用；`tsc --noEmit`；前端 Modal 显示 Tag。
- **故障演练**：旧格式文件仍在但新系统不读它 → 不污染新状态；备份损坏不影响新系统；预设文件在切换前后数量不变；字段名残留 grep 为 0。
- **验收**：`grep -R "publishSerial\|publish-serial" src/ scripts/ presets/ AGENTS.md` 运行时 0 命中；预设文件数量对照一致；附实际新记录样例；全量绿。

### M2 开发快照体系（分支/本地服务反复生成下载）

- **文件**：`scripts/preset-test-server/server.mjs`（`--channel development` + `developmentRevision`，`--bump-serial` 改 bump Tag）、`dev.mjs`、`README.md`；`runtime/{catalog.rs,local.rs}`（渠道分叉已做，补齐快照 ID 判定）；`runtime/asset_resolver.rs`。
- **数据**：开发快照 ID = 内容摘要前缀；`sourceChannel=development`；不写正式 Tag。
- **迁移**：旧 `bump-serial` 改为改写响应中的 `assetReleases` Tag（开发快照 ID），不推进正式账本。
- **测试**：同一开发源连续生成 A/B 两版，客户端从"云端数据异常"变为正常 `Outdated`。
- **故障演练**：开发源反复生成 + 本地服务重启 + 同摘要重复生成（幂等）。
- **验收**：M2 场景在真实本地服务上可复现；正式账本未被开发流程改动。

### M3 GitHub 正式 Tag 体系

- **文件**：`workbench/app/git.rs`、`platform/{github,gitee}.rs`、`release/{staging,seal,state}.rs`、`asset_release.rs`、CI workflow。
- **数据**：`preset-v*` / `slicer-v*` Tag 指向完整快照提交；`assetReleases` 由发布事务填充。
- **迁移**：从"软件 tag 闸"拆出预设 tag 闸（`pre-push` 闸⑤ + ruleset 已部分做，补齐 CI）。
- **测试**：建本地 annotated Tag → 校验同名异指拒绝 → 删除本地演练 Tag（不推送）。
- **故障演练**：Tag 已存在指向不同提交；远端 ruleset 阻断删 Tag；同 Tag 不同内容。
- **验收**：旧 Tag 不删；历史可追溯；正式 Tag 与软件 `v*` 不混。

### M4 PR 发布闸门（区分普通 PR 与预设发布 PR）

- **文件**：`.github/workflows/ci.yml`（新增 `preset-release-gate` job）、`scripts/check-preset-release.mjs`（新增纯函数判定）、`scripts/check-pr.mjs`（只加两类 PR 判定的自检，不复用为 CI 闸）、`scripts/check-artifact-boundary.mjs`（产物边界改为 Tag 口径）、`workbench/app/audit.rs`、`docs/RELEASE-CONTRACT.md`。
- **数据**：触发条件 = 变更路径命中 `presets/**` 或 PR label `preset-release`；检查项见 §1.2。
- **迁移**：旧"每次 PR 都要对序号"改为仅预设发布 PR 检查 Tag 推进。
- **测试**：普通代码 PR 不要求 Tag 推进；预设发布 PR 缺兼容声明 → 红。
- **故障演练**：普通 PR 误判为发布 PR；发布 PR 漏标 label；Tag 重复。
- **验收**：CI 日志能看出走的是哪条闸；普通代码合并不再被预设版本阻塞。

### M5 兼容性解析器（新旧客户端自动找合适预设）

- **文件**：`runtime/asset_resolver.rs`、`runtime/structure.rs`、`presets/structure-signatures.toml`、`local.rs`、`ipc/{catalog,local}.rs`、`src/app/presets/{presetTree,usePresetData}.ts`、`docs/PRESET-UPDATE-SPEC.md`。
- **数据**：`schemaVersion + requiredCapabilities` 单一真值；`minClient` 仅快速筛选；六档兼容结果。
- **迁移**：把现有解析器（已实现）接上正式索引；先改状态表再改两个出口。
- **测试**：S1 场景（旧客户端 `0.19.1.8`+S3，新客户端 `0.21.1.0`+S3）、缺能力拒绝、撤回不推荐。
- **故障演练**：索引为空、坏兼容声明、旧客户端遇全不兼容系列。
- **验收**：`based_on` / `updateStatusOf` 之外无第三处兼容判定。

### M6 套餐统一解析（单独下载与套餐同结果）

- **文件**：`src-tauri/src/ipc/presets.rs`（`resolve_asset_versions` 唯一出口）、`src/app/home/{PageHome,useBundleFiles}.ts`、`src/app/presets/usePresetData.ts`、`src/api/contract.ts`。
- **数据**：套餐清单只有 `assetKind+assetKey`；解析结果逐字段可比对；下载记录实际资产版本。
- **迁移**：现有两入口已调用统一命令；补齐"套餐结果 == 单独下载结果"的契约测试。
- **测试**：同输入下两路 `Resolution[]` 逐字段相等。
- **故障演练**：套餐含不兼容 MKP（整批拒绝）、切片器取不到最新版本。
- **验收**：新增套餐不改解析器。

### M7 下载事务（原子提交 + 失败恢复）

- **文件**：`runtime/{download,delivery,content,delivery_index,source_ledger,backup,recovery}.rs`、`ipc/catalog.rs`、`fsx/atomic.rs`。
- **数据**：六阶段状态机（§5）；临时区 + 恢复日志；文件与来源记录同批提交。
- **迁移**：现有 `deliver` 复用，外包状态机；补齐目标复核与跨文件一致性。
- **测试**：SHA 不符不提交、提交崩溃恢复、套餐全或无、来源记录与实际字节一致。
- **故障演练**：断电模拟（临时文件残留）、来源写失败、目标在下载中变化。
- **验收**：任何失败路径不留半更新状态。

### M8 全链路验收

- **文件**：测试与验收证据文档、`docs/PRESET-RELEASE-REDESIGN.md`（本文件，实施后回填结论）。
- **数据**：覆盖开发、正式发布、旧客户端、套餐、故障演练。
- **迁移**：无。
- **测试**：全量 vitest / cargo 两档 / lint / check:artifacts / version:check，记录数字。
- **故障演练**：M1–M7 故障演练汇总回归。
- **验收**：达成/未达成逐条列，未达成不宣称完成。

---

## 7. 一次性整体切换（旧来源记录体系整体退役）

> **本修订取代原"只读兼容迁移"口径。** 作者定案：不做逐条迁移、不保留旧来源记录体系、不设双读双写或长期兼容层。
> 当前实际用户只有一两个，正是清理旧数据结构的合适时机。
> **关键区别：清理旧来源记录 ≠ 删除用户预设文件。** 备份只作为切换前的保护措施，不参与新系统运行。

### 7.1 目标

彻底停止使用旧来源记录体系：

- 删除旧来源记录的运行时读写逻辑。
- 删除旧 serial / publishSerial 身份及其相关比较、推导、更新判断。
- 删除旧发布账本格式及其读写逻辑。
- 删除围绕旧序号建立的兼容接口、DTO 字段、前端状态和 mock。
- **不保留**隐藏 getter、派生序号、双读、双写或长期兼容层。

新系统只使用：**正式来源=Git Tag**、**开发来源=独立开发快照 ID**、**内容完整性=SHA**。

### 7.2 数据处理（一次性切换，不逐条迁移）

| 步 | 动作 | 边界 |
|---|---|---|
| 1 | 全仓盘点旧来源记录、旧账本及其所有读写位置（沿用 §6 M1 的引用清单） | 只读盘点，不改盘 |
| 2 | 对旧记录做**一次完整备份** | 仅用于数据恢复，**不参与新系统运行**；不放在运行时读取路径 |
| 3 | **停止旧记录的所有读写** | 运行时不再有任何入口读旧格式 |
| 4 | 新系统数据结构与存储格式**一次性初始化** | `publish-tag.json` + 新 `[mkp_source]`（Tag/SHA/快照 ID） |
| 5 | **不把旧 serial 转换成 Tag，也不从旧 serial 推导版本** | 旧值只进备份，不进新系统 |
| 6 | **不删除用户已有的预设文件** | 清理对象是来源记录，不是预设字节 |
| 7 | 无法确认来源的旧文件标记为**「来源待确认」** | 不伪造 Tag；由新系统重新解析、按 SHA 验证后建立新来源记录 |

### 7.3 新系统的唯一规则

1. 开发快照每次生成都获得**新的身份**（快照 ID）；同一开发分支允许反复修改、生成、发布开发快照。
2. **不因同一开发分支内容 SHA 变化而报正式云端数据异常**（渠道分叉 + 快照身份）。
3. 正式 Tag 必须**唯一、不可变**；重复或内容变化一律拒绝。
4. 正式发布必须通过**版本顺序 + 内容完整性**双重检查。
5. 客户端只消费**主分支正式内容**。
6. 正式版本解析、兼容性判断、下载事务**统一使用新身份体系**（一个解析器、一个事务）。

### 7.4 实施要求

- 先完成全仓引用盘点，再按**完整依赖关系**实施，不能只改 `publish_book.rs`（上一轮的教训：26 处级联断链）。
- 必须覆盖：Rust、TypeScript DTO、前端、mock、发布事务、账本、审计、CI、脚本和测试。
- **不得为了减少编译错误而重新引入旧序号字段**（无 `serial()` getter、无 `entries.len()` 派生、无双读双写）。

### 7.5 验收条件

- [ ] 全仓搜索确认旧 serial / publishSerial 不再参与任何运行逻辑。
- [ ] 新系统不存在旧来源记录的读取入口。
- [ ] 新系统不存在旧账本的写入入口。
- [ ] 新旧格式不双读、不双写。
- [ ] 已有预设文件没有被误删（切换前后数量对照）。
- [ ] 新来源记录能正确建立并完成 SHA 校验（附实际新记录样例）。
- [ ] 开发快照反复变化不会触发正式来源冲突。
- [ ] 正式 Tag 重复或内容变化会被拒绝。
- [ ] Rust、前端、测试和 CI 全部通过。

**完成后必须提供五项交付物**：①旧字段全仓搜索结果；②数据切换前后清单；③预设文件数量对照；④测试结果；⑤实际新记录样例。

---

## 8. 验收矩阵与回滚

| 里程碑 | 验收方式 | 故障演练 | 回退边界 |
|---|---|---|---|
| M1 | 五项交付物齐全（搜索结果/切换清单/文件数量对照/测试结果/新记录样例）+ 全量绿 | 旧格式残留不被读/备份损坏不影响/预设文件数不变 | 单 commit 回退 |
| M2 | 本地服务复现开发更新 | 反复生成/重启 | server 改动单独回退 |
| M3 | 本地 Tag 演练 | 同名异指/远端保护 | 删本地 Tag，不动代码 |
| M4 | CI 日志区分两类 PR | 误判/漏标 | workflow 单独回退 |
| M5 | S1 对照 + 六档结果 | 索引空/坏声明 | 状态表 + 两出口一起回退 |
| M6 | 两入口 Resolution 相等 | 不兼容整批拒 | ipc 命令单独回退 |
| M7 | 失败路径无半更新 | 崩溃/断电模拟 | 事务状态机单独回退 |
| M8 | 全量数字 + 场景清单 | 汇总回归 | 按里程碑 commit 逐步回退 |

### 验收证据的口径（每个里程碑都要留下）

"验收证据"不是一句"测试绿了"，而是可复核的四件套：

1. **命令 + 数字**：如 `cargo test ... → N passed / 0 failed`、`npm test → X files / Y tests`、`grep -R publishSerial ... → 0 命中`，把命令和输出数字记进里程碑 PR 描述或 `docs/acceptance/M<N>.md`。
2. **场景录像/日志**：故障演练的真实输出（如"同 Tag 异内容 → E_PUBLISH_TAG_REUSE_001，账本未变"）。
3. **对照数据**：S1/S2 类对照表（旧客户端拿到什么版本、套餐与单独下载的 `Resolution[]` 逐字段比对结果）。
4. **回执/清单**：发布事务回执（含实际 Tag + 内容 SHA）、Tag 列表（`git tag -l 'preset-v*'`）、账本快照。

没有这四件的里程碑不算完成，即使测试全绿也要标注"缺验收证据"。

**总验收口径**：开发能折腾、发布只查规则、客户只见验证过的数据；旧来源记录整体退役且不误删预设文件；任何阶段失败都保留现场、不放宽闸门、不改测试凑绿。切换完成后按 §7.5 提供五项交付物，缺一项不算完成。
