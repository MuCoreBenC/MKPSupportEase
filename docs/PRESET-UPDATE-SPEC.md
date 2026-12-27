# 预设更新的状态规格

> 这一页只回答一件事：**同样的动作与决定，状态必然是什么**。
> 状态只有两个出口 —— 后端 `runtime::local::based_on`、前端 `updateStatusOf`；
> 其它地方一律读它们，不许各判一套。
>
> 改行为先改这张表，再把对应的行加进测试（见文末）。表和实现对不上就是红。
> 详情里的「为什么这样判」只翻译本表结论与 `basedOnFacts`，不参与判据。用户口径见 `PRESET-LIST-FRAMEWORK.md`。

## 一、云端行（徽章 + 操作列）

`localState` 回答"本机有没有这一份（的**主份**）"，`basedOn` 回答"跟云端是什么关系"。

| 动作 / 情形 | 输入信号 | 徽章 | 操作列 | 判据出处 |
| --- | --- | --- | --- | --- |
| 本机没有这一份 | `localState = none` | 未下载 | **下载** | `presetTree.ts` `updateStatusOf` 第一支 |
| 本地基于旧版 | `basedOn = outdated` | 有新版本 | **更新** | 同上 |
| 历史预设版本下载（来源字节不在当前目录，但在发布索引里按 Tag + SHA 反查得到） | `basedOn = outdated` | 有新版本 | **更新** | `runtime/local.rs::judge_against` 历史发布解析；`asset_releases` 的 `tag`/`sha256`/`source_path` 自洽才算已知旧版 |
| 历史版本与当前版字节相同 | `basedOn = unchanged` | 可更新 | **更新** | 同上（允许重新下载补齐字段） |
| 开发源同修订换了内容 | `basedOn = outdated`（`sourceChannel = development`） | 有新版本 | **更新** | `runtime/local.rs` `judge_against` ④（开发渠道同号异字节按正常更新，不报异常） |
| 发布前进了，但这一份字节没变 | `basedOn = unchanged` | 可更新 | **更新** | 同上（允许重新下载补齐字段） |
| 下载版本旧于当前发布，但字节相同 | `basedOn = current`、来源 release 版本旧于当前 release 版本 | 内容一致 | — | `presetTree.ts` `updateStatusOf`（按来源资产键查当前发布，只比发布版本，不改内容判据） |
| 已是最新 | `basedOn = current`、没有更靠后的当前发布 | 已是最新 | — | 同上 |
| 别的分支下载的那份 | `basedOn = elsewhere` | 不同分支，不比较 | — | `runtime/local.rs` `judge_against` ①½（ref 不同） |
| 别的分支，打开看参数（只读） | `basedOn = elsewhere`、`fetch = false` | 不同分支，不比较 | — | `ipc/param_sync.rs::sync_at_with_content` 只读调用不过分支闸 |
| 别的分支，取回云端字节或落决定 | `basedOn = elsewhere`、`fetch = true` 或落决定 | 不同分支，不比较 | — | `ipc/param_sync.rs::reject_if_elsewhere` 报 `E_PRESET_BRANCH_001`；判据只问 `based_on == Elsewhere` |
| 云端比本机旧 | `basedOn = newer` | 云端比本机旧 | — | 同上 ③（`cloud_serial < source_serial`） |
| 正式源目录自相矛盾 | `basedOn = inconsistent`（`sourceChannel = official`） | 云端数据异常 | — | 同上（同序号、字节却不同；仅正式源，开发源不算异常） |
| 开发快照前进（同源同 ref 同 catalogId，`dev_rev` 与目录 `developmentRevision` 不等） | `basedOn = outdated` | 有新版本 | **更新** | `runtime/local.rs`（`dev_snapshot_outdated` 分支，不再判 `unverified`） |
| 本地正文被改过（正文 SHA ≠ 流水内容摘要） | `contentModified = true` | 不影响更新状态（按版本关系判） | 不影响操作列（按版本关系判） | `runtime/situation.rs`（`strip_for_compare` 后取摘要，不看尾部记录）；`presetTree.ts` `updateStatusCore` 不读它 |
| 来源记录不全但版本可确认 | `missing[]` 非空 | 记录缺失 | 按版本关系给动作 | `runtime/situation.rs`（缺失只列清单，不把整行判死） |
| 当前客户端不兼容本地这一版 | `localSituation.compat.compatible = false`（后端四段判定） | 更新状态词照旧，详情显示「不兼容」并指出卡在哪段 | — | `runtime/compat.rs::judge_snapshot_now` 用当前客户端能力对**本份冻结快照**重算；前端只翻结论 |
| 已下载但正文被改过 | `basedOn = current` 且 `localSituation.contentModified = true` | 已是最新（按版本关系；「已修改」只作文件事实，不进更新状态） | — | `presetTree.ts` `updateStatusCore` 不读 `contentModified`；`runtime/situation.rs` 剥尾比摘要 |
| 说不清版本关系 | `basedOn = unverified` | 记录缺失 | — | 同上（缺快照身份 / 缺发布线 / 缺发布编号 / 缺摘要 / 发布索引也反查不到） |
| 历史字节在目录与发布索引都查不到 | `basedOn = unverified`、`unverifiedReason = not_in_catalog` | 无法确认：这一版已不在云端目录 | — | `runtime/local.rs::judge_against`（没有可验证的历史发布身份，不许猜成旧版） |
| 在用预设当前读不出来 | 被动巡检发现本地文件解析失败（语法坏 / 缺字段 / 类型不符） | 提示"这份预设读不出来，请从云端重新下载" | — | `usePresetData.ts` 的 `localPresetUnreadable`；只有远端目录代次真的超出客户端能力时才用 `needsNewerClient` 指向软件更新 |
| 用户自己拷出来的独立一份 | `detached` | 本地副本 | — | `presetTree.ts`（开关关着时不跟云端算账） |
| 来源预设已删除，副本永久独立 | `originDetached = true`（来路账 `lineage_detached`） | 独立本地预设（按普通本地件走统一派生，不跟云端更新） | — | `source_ledger::remove` / 列表对账落标记；`preset_state` 强制 `detached`；`presetTree.ts` `isDetachedCopy` |
| 用户改过归属的那份不再认领 | `ownAttribution = true`（原主份已脱离） | 未下载 | **下载** | 主份认领门：`presetTree.ts` `isMainCopy` + `ipc/local.rs` `get_local_preset_index` |
| 切片器档 · 本机没有 | `presetState = missing`（或没登记） | 不画这一档 | **下载** + 右键「下载不放入」 | `presetTree.ts` `slicerCloudActionOf` |
| 切片器档 · 有旧版 / 认不出 | `presetState = old / tampered` | 不画这一档 | **更新** + 右键「更新不放入」 | 同上 |
| 切片器档 · 已是这一版 | `presetState = ok`（或没丢状态时 `downloaded`） | 不画这一档 | —（「已下载」） | 同上 |
| 切片器档 · 云端比本机旧 | `basedOn = newer` | 不画这一档 | — | 同上（与 MKP 档同一条：不把用户往回带） |

**右键菜单与操作列读同一个出口**：MKP 档 `updateStatusOf`、切片器档 `slicerCloudActionOf`。
菜单不许自己再判一套 —— 从前切片器档问 MKP 那条判据，落进"状态未知"的兜底，
把一行「未下载」念成「云端较旧」并把下载一起禁掉。

### 三个结论各自独立（不许互相顶替）

一份预设同时有三个结论，各由一条真值算出，互不短路；允许「有新版本 + 当前版本兼容 + 未修改」同时成立。

| 结论 | 唯一真值 | 禁止 |
| --- | --- | --- |
| 是否有更新 | 本地预设版本 vs 当前来源最新发布版本（`basedOn`；不按兼容过滤） | 用兼容结论反推 |
| 是否兼容 | 当前客户端能力清单 vs **身份当前版本属性里的兼容约束快照**（按该版本精确发布声明生成） | 用云端最新版的规则替代本版规则；前端自己比版本 |
| 是否修改 | `sha256(strip_for_compare(盘上正文))` vs 流水 `content_sha256` | 拿含尾部记录的整份 SHA 比 |

`basedOn` 只答版本关系，决定操作按钮；兼容与漂移由 `runtime::situation` 另出，前端只摆结论。

**本地更新写身份属性与事务（2026-12-15/16）**：`apply_preset_param_decisions` 成功接受新版时同步更新
`run/preset-identities.json` 的 `current_version`（版本变化整套替换、同版本只补空；兼容快照
按新版本精确发布声明生成）；**内容相同但云端 Release Tag / 版本号前进的新版本也推进本地版本身份**
（来源履历写完整 Tag / 版本号 / SHA，身份按发布身份换版，正文不变；更新事务同时记录新版本来源，
不能只追加事务不更新身份与履历）；用户文件、身份账、来源账、草稿/决定账、原文镜像同一条
`utxn::atomically` 事务。旧版本的兼容快照不会被沿用；精确声明匹配不到时保持 unknown。
稳定身份 ID 不随内容哈希变化。

**每次成功更新都追加一条 `update` 事务**到 `PresetIdentity.transactions`（含零项应用、部分更新；
部分更新标 `partial=true`；失败/回滚不产生成功事务），记录操作前后文件 SHA/版本、云端原文
SHA、目录信息与执行更新的当前客户端版本/构建。详情「最近事务客户端 / 最近事务时间」读最新事务
（下载或更新）；「最初下载时间」读最早 `download` 事务，更新不改变它。旧 `download-records.json`
不再追加新记录，仅作旧数据迁移与只读兼容；旧缺字段保持未知、不补造。

**更新事务固定保存当次选择结果**：每次成功应用（正常勾选、全部保持 / 一项没选、零项待处理直接
更新本版、部分更新）都在 `update` 事务上写入 `updateDetail` 快照：本次待处理与本次表态的参数项
（key、四语标签、单位、控件/选项等显示元数据、local / cloudOld / cloudNew、conflict、
decision=`adopt`/`hold`/`unsettled`、finalValue）、说明与字段变化（注释 before→after、新增字段及
云端值）与 selected/held/unsettled/totalPending/remaining 计数。打开历史只读快照，不重算 diff；
旧事务没有 `updateDetail` 时如实提示当时未记录逐项明细。

**文件操作事件账**：`PresetIdentity.events` 记录 `copy`（复制来源快照：来源身份/文件/路径、当时
based_on/upstream/track、Git 平台/仓库/分支）、`binding`（暂停 / 恢复 / 设为独立 / 母本删除导致的
自动独立，带 from→to 与 reason、当时上游/更新线/来源）与 `rebind`（关联来源预设：前后绑定、
上下游与更新线）；与对应操作同一次身份保存提交，失败不落账。下载/更新仍住
`transactions`，`events` 不参与「最近事务」与「最初下载时间」判定。文件大小随记录保存：
下载/更新/替换事务写 `afterSize`，复制/绑定/重绑事件写 `fileSize`，旧记录缺省时前端回退摘要里的
当前文件大小。**来源切换不单独记记录**：仅切换镜像不产生 `switch_source` 历史项（旧账残留会被
历史查询与前端过滤）；更新事务的 `originSource` 记上一次实际取数来源（忽略旧切换记录，回退
`sourceRef`），`fetchSource` 记本次实际取数来源，更新详情在两者不同时展示「来源切换」并以实际
取数源显示 Git 平台/仓库/分支。历史查询 `get_preset_file_history` 每次读取时合并 transactions 与
events 按 `(at, id)` 倒序返回，并附当前来源摘要（更新绑定、来源方式 `originKind`、来源预设及在现有
身份账/文件中的可定位结果、上游、更新线、Git 平台/仓库/分支、文件大小）；前端按来源类型智能
展示（云端下载原版不显示来源预设/上游，改用「云端下载原版 / 云端资产」；复制件显示来源预设与上游；
导入件显示导入；无值字段省略而非「未记录」），展开详情固定显示完整日期时间与文件大小。
旧账缺 `events` 按空数组读，不补造历史时间。

**原因码不许共用一句话**：`no_dev_identity`（缺快照身份）/ `no_catalog_in_record`（缺发布线）/ `no_release_tag`（缺发布编号）三种缺失各自对应真实缺口；开发快照前进**不再算缺失**，直接判 `outdated`（有新版本）。

**主份与副本**：同一份云端可能在本机有多份文件（`… copy 2.toml`）。云端行的
`localState` **只由下载建的那一份决定**（`provenanceKind = download`，没账的老文件也算）；
副本不参与聚合、也不被云端行的「更新」波及，各自在本地表里显示自己的状态、点自己的更新。
**永久脱离的那一份也不参与聚合** —— 它虽是 `download` 来的，但已不再认领那一版；这条与
`copiesFollowCloud` 开关无关。

**历史版本与当前兼容性分开**：已知历史旧版照上表给「有新版本」。
`fallbackBlockedBy` 必须来自**当前统一解析结果**的 `fallbackFromVersion`，
只记「按现在这个客户端，更高的哪一版仍不兼容」，不能从下载路径 `history/vN` 永久推导。
它**只停操作（action = none）并在 `why` 说明阻塞**，不改写更新状态本身的说法 ——
有新版仍念「有新版本」，当前客户端装不上更高版是兼容问题，单独由 `compat` 结论表达。
客户端从 P7 升到 P8、V8 已兼容后，同一次解析不再回落 ⇒ 标记消失，操作恢复可执行。
真的反查不到才落 `unverified`，不给假按钮。
详情里的「文件生成」读文件头 / generatedAtByFile，「已下载云端版本」读来源记录的
release version + 该版发布时间；「当前发布」按**来源资产键**查发布索引；交付快照数据变更时间
（`sourceUpdatedAt`）不冒充任何一者。

**「可下载版本」只问统一解析器**（`resolveAssetVersions`，与首页下载同一出口）：当前发布对
这个客户端不兼容时，详情会同时摆出「当前发布」和解析器选出的「可下载版本」（例如
`0.0.20.8` / `0.0.20.7`）。前端不拿 `assetReleases` 自己挑版本，也不拿当前发布冒充可下载版。
历史弹窗的「已下载」按**云端文件名 + 那份本地文件的 provenance 版本**认；同一版本被一份文件
下过，不等于整批同版文件都下过。

**文件管理与来源展示统一口径**：模型等固定交付件只认 `catalog.files[]` 的字节、SHA、size 与
`source.json.filesRoot + path` 的落点，不进预设 `assetReleases`。`devRev` / `sourceChannel` /
`developmentRevision` 只留作后端兼容旧来源记录，前端统一显示「来源版本 + 来源地址 / 分支」，
不得据此切换徽章、图标、颜色或「开发 / 正式」两套长相。预设详情只读同一份派生状态。

## 二、改归属（永久脱离）

用户保存新的机型 / 版本（只改一样或都改）= 这份文件**语义上另存为本地文件**：仍留在原路径、
原地改文件头两行，同时写入 `[mkp_source]` 的永久脱离标记。判据只有两个出口：
后端 `based_on` 出 `OwnAttribution`，前端 `updateStatusOf` 把它压过所有 basedOn 档。

| 动作 / 情形 | 输入信号 | 本地行徽章 / 详情更新状态 | 动作 | 云端行 | 判据出处 |
| --- | --- | --- | --- | --- | --- |
| 改机型 / 版本（含只改一样） | `ownAttribution = true` | 已改归属 / 已改归属，不比较 | — | 未下载 / **下载** | `runtime/local.rs::judge_against` 第 0 步；`presetTree.ts::updateStatusOf` 第一支 |
| 改回原机型 / 原版本 | 标记仍在 | 同上，不复位 | — | 同上 | 标记永久，不按「头 ≠ 来源归属」推断 |
| 改成目录里另一个版本 / 机型 | 标记仍在 | 同上，按新归属显示 | — | 那一版未下载 / **下载** | 不按新归属找云端比较 |
| 再下载那一版 | 目标被脱离文件占用 | — | 另存 `… -2.toml` | 新文件是主份，回到「已是最新」 | `ipc/catalog.rs::untaken_name` |
| 参数页「恢复默认值」 | — | 只还原参数字段 | — | — | `baseline-local/` 不刷新，头与标记不动 |
| 「编辑文件」里「恢复默认值」 | — | 只恢复正文，保留当前头两行与标记 | — | — | `PagePresets.tsx::doRestore` |

**两格追溯**：原始云端归属（首次下载 / 接受时认领的机型 + 版本，取自来源记录；没有来源写
「未知」）与当前归属（文件头 `# machine:` / `# variant:`）。详情只翻译这两格，**不记中间改了
几次**。归档按原始归属筛选，差异由这两格解释。

**写入即广播**：归属写入成功 → 后端 notify + 前端重读；首页、选择设备面板、预设抽屉、
校准读数、参数页按当前归属显示。使用中按路径不变，底栏显示「使用中」；切片器已放入不撤销。

## 三、逐项更新（「去选择」这一屏）

`pending` = 云端改过、我还没对**当前这一版**表态的项。

| 动作 | 交回去的决定 | 值 | 这一版 | 行上 |
| --- | --- | --- | --- | --- |
| 勾上 | `adopt` | 改成云端新值 | 这一项结清 | — |
| 不勾 | `hold` | **保持本地值** | 这一项结清 | — |
| 关掉（暂不修改） | 不交 | 一个字节不动 | 不结清 | 仍是「有新版本」 |
| 0 项待处理点「更新本版」（无其他未保存值改动） | 空决定（直接保存时交） | 不改参数值；云端注释 / 新增字段写入文件 | 结清 | — |
| 0 项待处理点「更新本版」，另有未保存参数值改动 | 空决定（保存确认后交） | 先弹既有「确认保存？」，确认后与其他改动一起保存 | 确认并保存成功：结清；确认前仍是未保存 | 取消保存确认：settle 留下，底栏待保存、绿色横幅等保存 |
| 0 项待处理点「取消」/ 右上角 X | 不交 | 一个字节不动 | 不结清 | 琥珀色「待更新」横幅保持，可再打开弹窗 |
| 0 项待处理点「忽略更新」 | 不交；登记本预设身份 + 本云端版的忽略键 | 一个字节不动 | 不结清 | 横幅隐藏；「更多」底行保留入口 |
| 忽略云端更新横幅 | — | — | 不结清 | 「更多」底行给「显示云端更新」（有待选或待取回时） |
| 切换文件 / 云端再发新版 | — | — | 旧未保存表态失效 | — |

一次「应用」交回**全部待处理项**：勾的 `adopt`、没勾的 `hold`。
于是 `remaining == 0`，来源记录追加一条履历（写**云端这一版**的摘要与序号），
`based_on` 回到 `current` —— 行上不再挂「有新版本」。

**0 项待处理**时「更新本版」直接完成更新：交回空决定，同样 `remaining == 0`、水位推到当前版；
参数值一个不动，云端注释 / 新增字段写进文件。没有其他未保存参数值改动时直接保存；有则先走既有
「确认保存？」弹层，确认后一起保存。点「取消」或右上角 X 不交决定、不结清，横幅保持。

- 0 项版本（只改说明 / 新增字段）取回云端正文后没有逐项待选：`pendingCount == 0` 且
  `syncNeedsFetch == false`；只要云端版本仍前进、正文在手且未结清（`versionAdvanced && cloudReady`），
  参数页显示琥珀色「待更新」横幅（按钮「去更新」重新打开「这一版改了什么」）。点「取消」或右上角 X
  只关弹窗，横幅仍在；点「忽略更新」登记忽略键后横幅隐藏，「更多」分类最下面保留入口。
- 有参数待处理时「应用本版」仍只把表态写进草稿，点「保存」才落盘；应用后 settle 表态与逐项决定同样
  计入 `syncDirty`：底栏显示待保存、保存按钮可点。
- 0 项待处理点「更新本版」后直接保存（含确认保存后保存）；异步保存期间用忽略键收住绿色横幅，
  成功后结清、琥珀横幅随版本关系消失。取消保存确认时 settle 留在草稿，界面转为绿色待保存横幅，
  可稍后按「保存」完成。

- 值层面：`hold` 的项把**本地值**灌回骨架（`ipc/param_sync.rs` 的 `edits` 那一段），
  云端值不会顶掉它。
- 原文镜像（「恢复默认值」的目标）**只在整份结果与云端原文逐字节一致时**才刷新；
  保留了自定义值的混合体不是默认。
- 保持原值的项留有决定账（`paramDecisions`），详情「更多」里可查。

## 四、对应的测试

| 表 | 测试 |
| --- | --- |
| 一、云端行的状态 | `src/app/presets/presetTree.test.ts` → `describe('云端行的状态')`（表驱动） |
| 一、开发快照前进 | `src-tauri/src/runtime/local.rs` → `dev_snapshot_advance_is_outdated`；`presetTree.test.ts` → `describe('开发快照前进')` |
| 一、三结论独立 | `src-tauri/src/runtime/situation.rs` → `three_conclusions_are_independent`；`src/app/presets/presetDetailModel.test.ts` |
| 一、文件漂移 | `src-tauri/src/runtime/situation.rs` → `body_change_marks_modified_tail_change_does_not` |
| 一、原因码拆分 | `src-tauri/src/runtime/local.rs` → `each_missing_field_has_its_own_reason` |
| 一、版本比较矩阵 | `src-tauri/src/runtime/asset_release.rs` → `version_matrix` |
| 一、迁移幂等 | `src-tauri/src/runtime/migrate_records.rs` → `migration_is_idempotent`、`migration_resumes_after_failure` |
| 一、历史版本 / 最后兼容版 | 同上 → `describe('历史版本与最后兼容版')`（含 `fallbackBlockedBy` 与实际下载版本分离）；`src-tauri/src/runtime/local.rs` → `historical_release_is_known_old_version`、`unknown_when_the_source_cannot_be_resolved` |
| 一、同字节但发布版本不同 | 同上 → `describe('内容一致')`（stable v6 / 当前 v8） |
| 一、主份与副本 | 同上 → `describe('主份与副本')` |
| 一、来源预设删除后副本独立 / 唯一在用 | `src/app/presets/presetTree.test.ts` → `describe('副本独立')`、`describe('本地行的在用判定')`；`src-tauri/src/runtime/source_ledger.rs` → `remove_marks_direct_copies_detached`、`repath_keeps_detached_history_frozen`；`src-tauri/src/runtime/preset_state.rs` → `detached_lineage_forces_detached_state` |
| 列表徽章与参数弹窗横幅一致 | `src/app/params/syncNotice.test.ts`（按身份隔离的忽略键、暂停/独立不出横幅、版本缺失兜底）；`src/app/presets/presetTree.test.ts` → `describe('来源隔离')` |
| 二、改归属（永久脱离） | 同上 → `describe('永久脱离')`；`src-tauri/src/runtime/provenance.rs` → `detached_marker_survives_all_rewrites`；`src-tauri/src/ipc/param_sync.rs` → `adopting_keeps_the_origin_and_the_old_history`（加标记断言） |
| 三、逐项更新 | `src-tauri/src/ipc/param_sync.rs` → `holding_everything_settles_the_update`、`scenario_c_holding_keeps_my_value`、`scenario_d_adopting_writes_the_new_value_and_retires_the_flag`、`applying_zero_items_digests_a_comment_only_release` |
| 三、0 项零待更新横幅与底行入口 | `src/app/params/syncNotice.test.ts` → `describe('syncZeroPendingWaiting')`、`describe('syncDirtyCount')`、`describe('syncMoreRow')`（表驱动） |
| 三、同 SHA 新 Release 推进版本身份 | `src-tauri/src/ipc/param_sync.rs` → `same_sha_new_release_advances_identity_history_and_settles_update`、`same_version_uses_release_identity_when_both_sides_have_tag`、`version_identity_advanced_sees_new_tag_with_same_sha`；`src-tauri/src/runtime/identity.rs` → `same_sha_new_release_tag_replaces_current_version`、`exact_release_prefers_release_identity_over_identical_sha` |
| 三、分支隔离 | `src-tauri/src/runtime/e2e_identity_tests.rs` → `branch_isolation_blocks_cross_branch_update_and_keeps_instances_separate`；`src/app/presets/presetTree.test.ts` → `describe('来源隔离')`（`elsewhere → none`） |

## 五、改行为怎么做

1. 先改这张表（哪一行变了、为什么）。
2. 改判据 —— 只能在 `based_on` 或 `updateStatusOf` 里改，不许在第三个地方再写一套。
3. 把表里的行加进上面对应的测试；表与实现不一致，测试必须红。
4. 跑相关模块：`cargo test ... ipc::param_sync`、`npx vitest run src/app/presets`。


## 更新状态三层分离（2026-12-16）

版本发现（`UpdateState`：`none` / `available` / `blocked`）、兼容性判断（后端解析的
`latestVersion` / `latestCompat` / 要求范围 / `lastCompatibleVersion`）、执行能力
（`UpdateAction`：`none` / `update` / `download-compatible` / `disabled`）是三层独立事实。
存在更新但最新版不兼容时，仍显示「有更新，但最新版本不兼容当前客户端」与可见阻塞原因。
列表操作列只显示一颗灰色禁用的「更新」，不出现兼容版本入口；详情只在本地版本严格低于最后兼容版本、
且后端验证到最后兼容版本时提供「更新到兼容版本」入口，本地版本等于或高于最后兼容版本、本地版本未知
或没有可用兼容版本时不显示（没有则明确显示「没有可下载的兼容版本」）。
详情更新信息只保留更新状态、云端最新版本、兼容版本、兼容性要求（完整 SemVer，含 prerelease）、
发布范围与阻塞原因；当前客户端、总判定、数据结构诊断、当前可下载不展示，文件生成时间移入历史记录。
本地文件是否修改是独立事实，不改变更新状态与动作。列表/云端详情/本地详情共用同一派生结果。

## 更新绑定三态与改归属（2026-12-16 第二轮）

- 生命周期基准：旧目录/旧来源不自动迁移、不合并镜像、不修补逻辑键；旧版仍保留本地显示与云端关联。旧版更新使用「移入回收站并更新」两阶段模态框：暂存下载并校验新版 → 旧版完整快照进回收站 → 安装新版到新目录（新 PID / 新身份 / 新基线）→ 清理旧工作区账目；失败回滚，不丢旧版或新版。旧版无修改时弱化警告，有修改时结果页提供与旧版回收快照的参数对比入口。永久删除只留墓碑元数据（不可参与参数对比）。无归档区。
- 自动布局迁移与镜像实例自动合并器已下线，不再作为升级/运行路径。

每个本地实例在后端身份账保存 `update_binding`：`following` / `paused` / `detached`。

| 绑定 | 更新匹配 / 提示 | 云端认领 | 更新写入 | 恢复方式 |
| --- | --- | --- | --- | --- |
| `following` | 参与 | 认领 | 允许 | 可暂停或完全分离 |
| `paused` | 不参与 | 不认领 | 拒绝（提示先恢复跟随） | 可直接恢复 `following` |
| `detached` | 不参与 | 不认领 | 拒绝（提示需重新绑定） | 只能经显式重新绑定上游 |

- 复制 / 导入默认 `detached`；下载原件默认 `following`；旧 `own_attribution` 只读兼容并折算为 `detached`。
- 修改机型 / 版本不写新的永久脱离标记，不改变自身逻辑键、`based_on`、更新线或绑定状态。
- 旧 `copiesFollowCloud` 全局偏好仅作为旧数据未迁移绑定时的兼容默认，新模型以每实例绑定为唯一真源。
- 切换镜像不改绑定状态与 PID；同一更新线镜像复用同一实例；不同分支独立实例，跨分支只在取回云端字节 / 落决定时被后端拒绝（`based_on = Elsewhere`），只读三方账照常放行。

## 更新决策机械规则（2026-12-16 第三轮）

更新决策唯一出口是 `runtime::preset_update_policy::decide`，按以下优先级从高到低判定；任何列表/菜单/点击更新只消费这一结果，不再自行比较参数值、SHA、mtime 或来源记录。

| 优先级 | 规则 | 输入判据 | 结论 | 原因 / 解释 |
| --- | --- | --- | --- | --- |
| 1 | 内容结构不兼容 | `preset::probe_preset_compat` 给出：字段类型不匹配、`# machine:` 头缺失、TOML 语法损坏、`schema_version` 不受支持 | `ReplaceLegacy`（能可信定位云端文件时）否则 `CannotLocate` | 当前客户端无法再按结构契约使用这份 TOML；普通更新走 `toml_edit` 逐键读写，不改变既有字段的解释 |
| 2 | 旧目录布局 | `preset_legacy::detect = OldLayout`（路径不是新分层布局） | `ReplaceLegacy`（能定位时）否则 `CannotLocate` | 即使内容结构兼容也走「移入回收站并更新」，换新目录 / 新身份 / 新基线 |
| 3 | 关键来源映射不完整 | `preset_legacy::detect = IncompleteSource`（缺资产键 / 更新线等关键关联） | 有可信云端目标时 `ReplaceLegacy`，否则 `CannotLocate` | 能从下载记录、来源账、身份固定字段、来源尾等可信记录定位才替换；不按文件名猜测 |
| 4 | 可修复管理元数据缺失 | 缺下载时间、最近事务、客户端版本/构建类型、来源账备注、基线镜像、可恢复别名等 | `NormalUpdate`（附带 `repairs` 清单） | 普通更新事务内补齐；不构成内容结构不兼容，不触发替换 |
| 5 | 普通更新（含未知字段） | 未知字段 / 旧段名（`UnknownKey`）、缺可选字段、内容结构兼容，且无旧布局 / 关键来源缺失 | `NormalUpdate` | 复用 `applyCloudUpdate` / `param_sync` 逐项更新；`toml_edit` 原样保留未知字段与注释；保留原 PID 与路径，不弹替换框 |

- **未知字段不是替换原因**：用户自己加的扩展字段、新版新增的可选字段、旧段名都由普通更新原样保留，不进回收站。判的是"字段语义/结构契约是否仍成立"，不是"两边字段数量是否相同"。
- 参数值、备注、修改历史以及 `contentModified` / `legacyModified` 只作为展示与替换框附加提醒，**不是触发替换的原因**。
- `paused` 绑定：不自动认领、不自动更新、不改变暂停状态；可被发现新版并提供「恢复跟随」入口，由用户主动恢复。
- 无法可信定位云端对应文件时：结论 `CannotLocate`，明确提示无法定位对应新版，不提供盲目替换。
- `legacyModified` 在 `ReplaceLegacy` 框内用于提醒「旧版包含用户修改的参数，替换后可在回收站通过参数对比找回」，不影响决策类型。
- 下载/更新失败的错误码按**真实原因**分流，不许一句「客户端不支持」盖住三类问题：
  - `E_CATALOG_INCOMPATIBLE_001`：仅用于目录级结构签名 / 版本代次真的超出本客户端能力。
  - `E_CATALOG_RELEASE_MISMATCH_001`：云端发布声明的 SHA 与目录登记的文件不一致，属云端数据问题。
  - `E_CATALOG_RELEASE_UNAVAILABLE_001`：云端声明无效、内容坏或没有可用候选，属云端数据问题。
  旧码保留给真实的目录不兼容场景；新增分支各有 Rust 单测钉住错误码。
- 规则逐行测试：`src-tauri/src/runtime/preset_update_policy.rs` 的 `decide` 单元测试。
- **同一份事实、同一个结论**：列表 DTO（`ipc/local.rs`）与「移入回收站并更新」命令（`ipc/catalog.rs`）都必须走 `runtime::preset_update_policy::assess_local_update`，不再各自拼身份解析、旧布局识别与可信云端映射的输入；身份一律按文件尾 `[mkp_source].identity_id` 锚点解析，不受同路径重复身份的顺序影响。
- **单按钮回退**：界面只有一颗「更新」。替换命令执行时后端重新判定为 `NormalUpdate`，前端在同一趟操作里自动转普通更新，不提示用户去找另一颗不存在的按钮；只有确实无法继续时才显示真实错误。
- 版本一致但后端判定来源需重建时，状态文案写「需要重建来源」并保留那颗「更新」；不再同时出现「已是最新」与有效更新按钮。
- 按钮文案与动作只由 `updateDecision` 派生：`replaceLegacy` 在预设详情卡与「修改参数」页都写「重建来源」、都走同一条替换流程；参数页不给这一档另设「去选择 / 更新本版」。

## 列表徽章与参数弹窗横幅的判据对齐（2026-12-21）

列表的「有更新」与「修改参数」里的云端更新横幅是**同一份预设的两种呈现**，不是两套独立状态。列表由 `updateStatusOf`（`basedOn` + 每实例绑定）判定；弹窗横幅由同一 target 的绑定 / `updateDecision` 与 `useParams.sync` 的逐项账共同呈现。任一事实变化（暂停、独立、关联、忽略、云端换版）必须让两处在同一代次里看到。

| 动作 / 情形 | 输入信号 | 列表徽章 | 参数弹窗横幅 | 判据出处 |
| --- | --- | --- | --- | --- |
| 绑定跟随且有新版 | `updateStatusOf` 给出更新、`updateBinding = following` | 有新版本 | 显示（待选或待取） | `presetTree.ts::updateStatusCore` + `PageParams.tsx::syncNotice` |
| 暂停跟随 | `updateBinding = paused` | 已暂停更新 | 不显示 | `presetTree.ts::updateStatusCore`；`PageParams` 读 target facts |
| 设为独立 / 副本永久独立 | `updateBinding = detached` 或 `originDetached = true` | 本地副本 | 不显示 | 同上；`presetTree.ts::isDetachedCopy` |
| 关联来源预设成功 | `rebindPresetUpstream` 成功并广播 | 按新绑定重算 | 按新绑定重读 sync | `PagePresets.tsx::confirmRebind`、`usePresetData.ts::deliveryMutated` |
| 忽略某一份的更新 | 该预设身份 + 云端发布标识的签名 | 徽章不变（忽略只藏横幅） | 仅这一份这一版横幅消失 | `PageParams.tsx::syncNotice` 的按身份忽略键 |
| 云端换版 | 发布时刻 / 发布号变化 | 按新版本重判 | 忽略键变化，横幅回来 | 同上 |
| 云端正文已取回、0 项待选、版本前进且未结清 | `versionAdvanced && cloudReady && pendingCount == 0 && !settle` | 有新版本 | 显示（琥珀「待更新」；取消 / X 后仍在，忽略后藏） | `syncNotice.ts::syncZeroPendingWaiting`（`PageParams.tsx` 消费） |

- **忽略只作用于当前预设的当前云端版**：localStorage 键由身份 ID（缺则 `contentId` / `path` 兜底）+ 云端发布标识组成；不同预设、不同云端版互不串。列表徽章不读这个偏好。
- **关联 / 独立 / 暂停 / 恢复成功后必须广播**：`deliveryMutated()` + `refreshLocal()`，使列表、详情、参数弹窗的同步账在同一代次重读。弹窗开着时也要按 revision 重读，不靠关窗重开。
- **不新增第二套判据**：参数弹窗只读列表已派生的 target facts（绑定、`updateDecision`、版本）与后端 `param_sync` 账，不在 `PageParams` 里重算 `basedOn`。
