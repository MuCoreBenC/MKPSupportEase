# 预设稳定身份与属性模型

> 一份本地预设的“我是谁”不再由内容哈希决定。身份账落点：
> `<appDataDir>/run/preset-identities.json`。唯一实现：`src-tauri/src/runtime/identity.rs`。

## 1. 为什么改

旧模型把身份挂在 `contentId = mkp/<asset>/<tag>/<sha256>` 上：

- **更新后哈希变化** → 身份键变化，置顶 / 备注 / 使用统计 / 使用中匹配可能丢；
- **兼容结论只读下载事务流水里冻结的 `compatibility`** → 本地更新不写下载流水，
  旧流水缺快照时永远显示未知。

现在把两件事拆开：

| 概念 | 落在哪 | 说明 |
| --- | --- | --- |
| 预设实例身份 | `PresetIdentity.id`（`pid_<uuid v7>`） | 不透明、只生成一次；与路径 / 内容哈希 / 序号无关 |
| 身份属性 | 身份账 + 文件尾 `[mkp_source].identity_id` | 固定属性、当前版本属性、旧键别名 |
| 下载事务历史 | `run/download-records.json`（append-only） | 只记录下载事实；不再作为当前兼容结论的来源 |
| 兼容声明快照 | 身份 `current_version.compatibility` | 按当前版本的**精确发布声明**生成；判定仍由 `compat::judge_snapshot_now` 实时算 |

## 1.5 更新状态三层分离（2026-12-16）

版本发现、兼容性判断、执行能力是三个独立层次，不再用一个 `action` 字段同时表达：

| 层 | 类型 / 来源 | 回答 |
| --- | --- | --- |
| 版本发现 | `UpdateState`（`none` / `available` / `blocked`） | 云端有没有更新的版本；`basedOn` + 候选发布最新版本 |
| 兼容性判断 | 后端 `asset_resolver`：`latestVersion` / `latestCompat` / `latestReason` / `latestMinClient` / `latestMaxClientExclusive` / `latestTargets` / `lastCompatibleVersion` | 最新版当前客户端能不能用；最后兼容版本是谁 |
| 执行能力 | `UpdateAction`（`none` / `update` / `download-compatible` / `disabled`） | 由状态派生的可执行操作；按钮只是呈现 |

- `none`（已是最新）→ 无更新操作；
- `available`（有更新且兼容）→ 绿色可点「更新」；
- `blocked`（有更新，但最新版不兼容）→ 仍显示「有更新，但最新版本不兼容当前客户端」，直接展示阻塞原因、新版要求范围与当前客户端；保留灰色禁用「暂不可更新」；后端验证过的最后兼容版本存在时提供「下载兼容版本」，不存在时明确显示「没有可下载的兼容版本」。
- 云端行、云端详情、本地详情与右键菜单共用 `presetDerivedState` 的统一派生结果，各自保留布局；本地行右侧仍只有「使用 / 在用」，更新入口在详情。
- **不得为了消除“有更新无按钮”而删除 `fallbackBlockedBy` 保护**：它被映射为 `blocked` 状态，同时保留“有更新”的事实。

## 2. 身份 ID

- 格式：`pid_` + uuid v7（`identity::new_id()`）；**不从内容哈希、路径、文件名、版本号推导**。
- 下载落盘生成新身份；更新 / 改名 / 移动 / 使用保持同一个 ID。
- 复制 / 另存 / 导入生成新身份，母本身份写进 `fixed.motherIdentityId`。
- 删除：身份从注册表移除（可随回收记录恢复原 ID）；恢复保留原 ID。
- 文件尾 `[mkp_source].identity_id` 是自携带锚点；应用之后写该文件时写入。
  旧文件首次只登记、不改字节。

## 3. 属性分层

### 3.1 固定属性（`fixed`，只补空、永不覆盖）

- `createdAt`
- `originKind`（`download` / `copy` / `import` / `duplicate` …）
- `sourceIdentity`（`平台#仓库@ref`）
- `cloudFile`
- `motherIdentityId`
- `firstDownloadedAt`
- 下载事务归属：`downloadRecordId` / `downloadClientVersion` / `downloadClientBuild` / `downloadAt`

更新不会改这些；改名只改定位路径；复制件成为新身份后引用母本 ID。

### 3.2 当前版本属性（`current_version`，版本变化整体替换）

- `versionKey`：`sourceSha256` / `assetKey` / `releaseTag` / `releaseVersion` /
  `devRev` / `snapshotSha` / `catalogId`。区分内容与版本身份：正式发布双方都带
  Release Tag / 版本号时按发布身份判同版（Tag 或版本号不同即不同版，即使内容 SHA
  相同；双方都有 SHA 时再核对内容一致）；开发快照按 `devRev` + `snapshotSha`；
  任一侧缺发布身份（旧记录 / 残缺履历）才回退云端原文 SHA / 资产键 + 精确版本号。
- 版本展示与来源事实：`presetVersion` / `releaseTag` / `releaseVersion` / `catalogId` /
  `revision` / `publishedAt` / `sourceSha256` / `generatedAt` / `assetKey` /
  `identityKind` / `devRev` / `snapshotSha`
- 兼容声明：`compatibility`（`CompatSnapshot`）+ `compatSource`
  （`release_exact` / `legacy_download_record`）+ `acceptedAt`

### 3.3 别名（`aliases`）

- `contentIds`：旧 `contentId`（`mkp/asset/tag/sha256`）—— 旧置顶 / 备注 / 用量的键；
- `paths`：改名前后的旧相对路径。

解析身份按：文件尾 `identity_id` → 私有 `contentId` 别名 → 当前路径 → 旧路径别名。

## 3.5 下载 / 更新事务历史（`PresetIdentity.transactions`）

`PresetIdentity.transactions` 是每份本地预设**下载与更新历史的正式账**（append-only，按 `at + id` 升序保存；读取用 `transactions_desc` 最新在前）。

- 每条 `PresetTransaction` 记录：`id`、`kind`（`download` / `update`）、`at`（UTC 秒定格）、执行客户端（`clientVersion` / `clientBuildKind` / `buildFingerprint`）、定位与来源（`path` / `cloudFile` / `sourceRef` / `catalogId` / `revision` / `publishedAt`）、版本与内容变化（`beforeSha256` / `afterSha256` / `sourceSha256` / `before/afterReleaseVersion` / `before/afterReleaseTag`）、兼容来源（`compatibilitySource` / `compatibilityContractHash`）、旧记录标记（`legacyRecordId` / `legacyKind`）、`partial`。
- **每次成功下载**（取回 / 另存 / 重下载 / 历史版本强制下载）追加一条 `download`；仅幂等刷新账本且未实际写文件的路径不伪造下载。
- **每次成功更新**（含零项应用、部分更新）追加一条 `update`，部分更新标 `partial=true`；失败/回滚不产生成功事务。
- 写入与文件落盘同一原子事务：下载走 `download_tx` 的身份快照，更新走 `utxn::atomically`；回滚/崩溃恢复按事务前/后身份快照还原，不留下孤立事务。
- 最近事务、首次下载、完整历史三者分离：`situation` 的 `lastTransactionKind / lastTransactionAt / lastClientVersion / lastClientBuildKind / lastTransactionId`（兼容旧 `clientVersion / downloadedAt / recordId`）读最新事务；`firstDownloadedAt` 读最早 `download` 事务；`transactions_desc` 提供完整历史。
- 旧数据：`reconcile` 时把 `run/download-records.json` 旧记录一次性迁入 `transactions`（按路径/别名/旧 record id 关联，按 `legacy_record_id` 去重），旧记录缺失字段保持 `null`，不补造；重复迁移幂等。旧文件保留只读、不再写新记录。
- 旧 `fixed` 下载字段只作迁移/兼容回退，不再作为最新事实来源。

### 3.6 记录职责边界（防止双重真相）

| 载体 | 职责 |
| --- | --- |
| `PresetIdentity.transactions` | 用户本地预设的**下载/更新历史正式账**（唯一真源） |
| 文件尾 `[mkp_source.download]` | 文件自身的来源凭据/锚点（下载事务 id / 当前客户端），不承担完整历史账 |
| `run/download-records.json` | 旧数据迁移来源；新流程停写，保留只读兼容 |
| `preset_events.json` | 程序管理交付区（`mkp/` 云端副本）的事件账，不是用户预设历史 |
| 参数修改历史（`runtime/history`） | 只负责参数修改，不混入下载/更新事务 |

## 4. 合并规则（`identity::merge_identity_from_tail`）

1. **固定属性**：只补空（`None` → 新值），有值不覆盖。
2. **版本身份相同**：只补空字段；已有兼容快照保留不被新声明覆盖；没有快照时可由
   该版本的精确发布声明补上。
3. **版本身份变化**（本地更新接受新版 / 重新下载）：整套替换 `current_version`；
   新版本没有精确声明的兼容快照就置空，**不沿用旧版本快照**。
4. **兼容快照只做精确匹配**（`identity::exact_release_of_source` / `current_compat`）：
   - 有 Release Tag / 版本号时优先按发布身份 + 资产键 +（带 SHA 时）SHA 匹配，同资产同 SHA
     的多条 Release 按 Tag / 版本消歧义；
   - 缺发布身份时退回云端原文 SHA（同 SHA 且资产键一致；`sourcePath` 严格匹配优先）；
   - 多条同时命中或匹配不到 ⇒ 不猜，保持 `compatibilitySnapshot` 缺失 / 兼容 `unknown`；
   - **绝不按资产键取当前最新规则顶替旧版本**。

## 5. 旧数据对账

- 读本地预设列表 / 详情 / 本地索引时批量对账一次（`reconcile_local_files`）：
  旧文件补发稳定 ID、收集旧 `contentId` / 旧路径别名、按文件尾最新版本补全当前版本属性。
- 旧文件字节不改；只有后续应用写该文件时才写 `identity_id`。
- 旧下载流水不删除、不修改；新下载不再写 `compatibility`（只保留旧字段反序列化兼容）。
- 旧流水与当前版本 SHA 一致的 `compatibility` 只作历史迁移数据，不作为运行期兜底。
- 旧 `contentId` / 旧路径键通过别名回退解析；新写入统一用稳定身份 ID。

## 6. 事务边界

- 下载 / 取回：新建身份写入注册表 + 文件尾；事务失败回滚 / 崩溃恢复按事务日志里的
  身份快照恢复。
- 本地更新：更新成功后以新版本身份合并属性；用户文件、身份账、来源账走同一原子事务；
  失败整体回滚。
- 使用 / 改名 / 复制 / 删除 / 恢复 / 导入：保持或派生身份；身份账走原子写。
- 来源切换不重写当前身份属性；后续下载 / 更新按新目录精确解析。

## 7. 诊断与验收

- 更新阶段事件补充 `identity_resolved` / `attrs_merged` / `compat_snapshot` /
  `identity_written`（见 `docs/BUG-INTAKE.md` §6）。
- 验收样本：`A1-fast261111.toml` 更新后身份 ID 不变；`current_version.sourceSha256`
  指向云端当前版；兼容三行按 `compat::judge_snapshot_now` 给出结论；精确匹配不到时仍
  显示未知并记录原因。

## 8. 四层身份与更新绑定三态（2026-12-16 第二轮）

- 逻辑预设键 `logical_key`：下载原件暂用上游 `asset_key`；复制 / 导入生成自己的
  `local:<pid>`，上游资产键只保留在 `based_on` / `upstream` 来源谱系里，不作为自身逻辑身份。
- `based_on` 只作来源谱系展示与显式重新绑定默认值，不参与 `based_on` 更新判定、
  云端文件定位或当前兼容解析；兼容解析只认身份 `current_version` 或显式重新绑定的上游。
- 修改机型 / 版本只改文件头两行与读取归属，不改变自身 `logical_key`、`based_on`、
  `upstream`、`update_binding`、`track`；旧文件中的 `own_attribution` 只作只读兼容，
  对账时折算为 `Detached`。新写入不再添加永久脱离标记。
- 更新绑定三态（每本地实例，后端身份账为真源）：
  - `Following`：参与更新匹配、提示、云端认领与写入。
  - `Paused`：暂停跟随；保留身份、来源、更新线与全部历史；不检查不提示不认领不写入；
    可直接恢复为 `Following`。
  - `Detached`：完全分离；不参与更新；普通开关不能恢复到 `Following`，只能经显式
    `rebind_preset_upstream` 校验（逻辑键、机型/版本、目录唯一性）后进入 `Following`。
- 复制 / 导入默认 `Detached`；下载原件默认 `Following`；旧复制件的全局
  `copiesFollowCloud` 仅作未迁移绑定的只读兼容，新模型以每实例绑定为准。
## 9. 生命周期与旧版替换（2026-12-16 基准）

- 当前预设是唯一工作区；回收站是唯一保留区；永久删除写入删除记录（墓碑，仅元数据）。无归档区。
- 不做旧目录自动迁移、镜像重复实例自动合并或逻辑键自动修补；旧版实例仍显示在本地列表并保留云端认领关联，由用户决定替换或保留。
- 旧版更新走「移入回收站并更新」：暂存下载新版并校验 → 完整旧版回收快照 → 安装新版到新目录并生成新 PID / 新身份 / 新基线 → 成功后清理旧工作区账目；任何失败回滚，旧版与新版不得同时丢失。旧版原 PID 保留在回收站快照中，恢复时还原；新版是全新实例。
- 移入回收站时正在使用的预设清除 active 指针；参数草稿与文本编辑草稿随回收快照保存，恢复时还原；不限制正在使用或有草稿的删除。
- 永久删除（单条 purge / 清空回收站）写入 `run/deleted-presets.json`：`id`、`pid`、`logicalKey`、`name`、`machine`、`version`、`originalPath`、`sha256`、`deletedAt`、`reason`，不存正文与参数快照；删除记录不参与参数对比，只做历史展示，并支持用户清除。

- 操作与层矩阵（测试固化）：切换镜像 → 只改实际取数来源（不改 pid）；切换分支 →
  只改当前更新线与显示范围（不改 pid）；更新 → 改当前实例内容（不改 pid）；复制 →
  新建实例与逻辑身份（新 pid）；暂停 / 恢复跟随 → 只改绑定状态（不改 pid）；重新绑定 →
  只改上游关联（不改 pid）；本地改名 → 只改实例路径（不改 pid）。

## 10. 管理元数据修复与暂停发现（2026-12-16 第三轮）

- **管理结构不等于内容结构**：身份 ID、云端映射、下载时间、最近事务、客户端版本/构建类型、来源账备注、基线镜像、别名、逻辑键、上游引用属于管理元数据，缺失不构成 TOML 内容结构不兼容。
- 普通更新（`NormalUpdate`）可附带 `MetadataRepair` 清单并在更新事务内补全：`downloadRecord`、`downloadTime`、`clientVersion`、`clientBuildKind`、`presetVersion`、`compatibilitySnapshot`、`sourceLedgerNote`、`baselineMirror`、`identityAlias`、`logicalKey`、`upstream`。补全只使用可信记录，不改用户正文，不改变 PID/路径，不做目录自动迁移。
- **仍会触发替换的管理结构**：旧目录布局 `OldLayout`、关键来源映射缺失 `IncompleteSource`（按用户确认的上一轮规则换新目录/新身份）；前者即使内容兼容也替换。
- **可信云端映射解析**：优先读下载记录 `cloud_file`，其次来源账、身份 `fixed.cloud_file`、来源尾记录的文件路径/资产键；多条相互矛盾或都缺失时视为无法定位，不按文件名猜测、不提供盲目替换。`replace_legacy_preset` 与列表认领共用同一解析口径。
- **暂停跟随**：`Paused` 语义不变（不认领、不更新、拒绝写入）；后端额外提供可发现的新版本信息，界面仅在详情/菜单给出「恢复跟随」入口，不经自动操作改变绑定状态。
