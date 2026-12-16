# 问题入口：从一张截图到一份有证据的问题理解

> 管怎么**定位与还原**，不管怎么修。取证规则是 `AGENTS.md` §8.6 的展开。
> 当前覆盖范围：**预设主链路**（列表项 / 详情卡 / 更新 / 使用 / 兼容三行 / 数据来源）。
> 界面对象表在 [`DEBUG-IDS.md`](DEBUG-IDS.md)（生成物，不要手改）。

## 1. 硬规则

- **先对象，后代码**：截图 / 圈选 / 一句话现象先定位到 `data-debug-id` 与所属功能，不凭空猜组件。
- **先五段再改码**：动手前先写「对象 / 功能 / 代码入口 / 已证实证据 / 未知」；
  没拿到足够证据只出理解报告，**不猜原因、不改代码**。
- **三层分开**：已证实事实 / 合理推测 / 未知。每条判断附证据条目（`opId`、`traceId`、
  路径 + SHA、日志行、文档章节、源码位置）。
- **缺日志不等于函数没执行**：少一条日志可能是没走到、写失败、被 `ui.dropped` 丢掉或已过保留期。
  必须用盘上状态、文件尾 `[mkp_source]`、账本、事务目录与源码交叉验证。
  只有 `op.stage result=skipped reason=...` 才明确说「这条分支没走、原因是这个」。

## 2. 调查流程

1. **收输入**：截图（或圈选坐标 / 裁剪）+ 一句现象；有 `issue.json` 按 §7 读。
2. **定位对象**：在 `docs/DEBUG-IDS.md` 里按 debug ID 查功能 / 页面 / 组件 / 文件；
   用户圈的是哪一格、对应哪个组件，先落实（列表项、详情卡、更新、使用、兼容、来源）。
3. **找代码与功能入口**：按 §5 的「操作 → 规格 / 代码 / 测试」索引读对应实现；
   分清用户做的是「更新 / 下载 / 使用 / 数据源切换」哪一类。
4. **捞日志**：按 `opId` / `traceId` / 时间窗从 `logs/ui.log.<日期>` 捞出一次操作；
   看 `op.start` → `op.stage`（含 `skipped`）→ `op.end`、`api.ok/fail` 与对应的 `traceId`。
5. **核对盘上事实**：按 §4 查文件 SHA、文件尾 `[mkp_source]`、账本与事务目录；
   与日志里记的 before/after 对照。
6. **写问题理解**：按 §8 三栏输出；把尚未证实的调用关系与设计意图列进「未知事项」。
7. **等确认再修**：作者确认理解后才进入改码；修完用同一份证据链验证。

日志写失败时界面照常工作（`ui.dropped` 只记丢了多少条）；取证先信盘上字节。

## 3. `ui.log` 里能拿到什么

流与保留见 [`LOGS.md`](LOGS.md)。前端 `trackUi()` 与 Rust `obs::op::OpTrace`（`target: "ui"`）
都写同一份 `ui.log`；正式档应用日志（`supportease.log`）只收 `warn` 以上，成功路径看 `ui.log`。

每条 `ui.log` 行都带平铺字段（缺省写 `-` 或空串）：

```text
page  op_id  action  target  debug_id  stage  result  reason  data  detail
```

- **点击**：`event = click`，`debug_id = 最近的 data-debug-id`，`detail` 是元素标签 / 名称 / 所在分组。
- **命令**：`api.ok`（`detail = 方法名`）、`api.fail`（`detail = 方法名 错误码 traceId`）。
  主链路命令的 `api.*` 带 `op_id`；每条 IPC 命令仍各自有独立 `traceId`。
- **操作生命周期**：
  - `op.start`：`op_id`（前端生成的 uuid v7）、`action`、`target`、`debug_id`；
  - `op.stage`：`stage`、`result`（`ok` / `skipped` / `failed`）、`reason`、`data`；
  - `op.end`：`result`（`ok` / `failed` / `skipped` / `cancelled`）、`reason`、`data`。
- **`data` 白名单**（JSON 串 ≤512 字）：`sha / shaBefore / shaAfter / version / versionBefore /
  versionAfter / recordId / recordIdBefore / recordIdAfter / compat / schema / client /
  source / sourceBefore / sourceAfter / mode / modeBefore / modeAfter / count / pending /
  remaining / cloudReady / indexed / verified / changed / written / release / path /
  fileName / kind / result`。**不记参数值、正文、自定义地址原文**。
- **`action` 口径**：前端 `op.start/end` 写业务动作（`preset.update` / `preset.download` /
  `preset.use` / `preset.source.switch`）；Rust 阶段行写命令族，其中取回 / 下载命令分别记
  `preset.fetch` / `preset.download`。**按 `op_id` 关联，不要求两侧 `action` 字符串相同。**
- **失败**：`traced_op` 包装层在业务出错时补一条 `stage=command, result=failed, reason=<稳定错误码>`；
  应用日志同时有带 `traceId` 与 `op_id` 的 warn 行。

常查法（`logs/` = `<内部根>/logs/`）：

```sh
grep '<opId>'  logs/ui.log.*                 # 一次点击/动作的全部阶段与命令
grep '<traceId>' logs/*                      # 一条 IPC 命令的 span + 失败原因
grep 'debug_id=preset.detail.update' logs/ui.log.*
grep 'stage=download_record_updated' logs/ui.log.*
```

## 4. 证据分层与已知边界

### 4.1 盘上位（先信盘）

| 位置（相对数据根） | 是什么 |
| --- | --- |
| `presets-local/…` | 用户本地预设文件；`sha256sum` 得正文摘要；尾部 `[mkp_source]` 含来源记录与下载戳（`download_record_id`） |
| `mkp/…` 等目录内容 | 交付字节；内容仓库 `<内部根>/content/<sha256>.toml` |
| `run/provenance.json` | 路径索引：`path → 手上这一版的 sha` 与来源身份 |
| `run/preset-identities.json` | 稳定身份账（唯一真源）：`id / fixed / currentVersion / aliases` |
| `run/download-records.json` | 下载流水（只追加）：`id / contentSha256 / ...`；旧 `compatibility` 只保留读取兼容 |
| `run/download-tx/` | 下载事务日志；**`Committed` 且校验通过、或 `Aborting` 回滚完成后即删除** |
| `run/active-preset.json` | 当前使用中指针（唯一底账） |
| `run/app-state.json` | 决定账、草稿、偏好等持久状态 |
| `run/delivery-index.json` | 当前目录索引（`path → sha`） |
| `baseline-local/` | 最近一次与云端某版逐字节一致落盘的原样（出厂默认值来源） |
| `logs/` | `supportease.log.*` / `ui.log.*` / `hook.log.*` |

### 4.2 不能当「没有发生」直接推的地方

- **`run/download-tx/` 存在 ≠ 事务没完成；不存在 ≠ 没建过事务**：成功与回滚完成都会删日志。
  要证明一次下载/取回发生过，看 `ui.log` 的 `download_tx` / `download_record_updated` 阶段、
  文件字节与 SHA、文件尾下载戳、`run/download-records.json` 的新条目、`run/provenance.json`。
- **兼容快照不在下载流水里了（2026-12-15 起）**：当前兼容只看 `run/preset-identities.json`
  的 `current_version.compatibility` 与精确发布声明；旧流水的 `compatibility` 不参与运行期判定。
  新下载的流水 `compatibility` 字段为空是设计，不是漏写。
- **下载/更新事务历史（2026-12-16 起）**：正式账是 `run/preset-identities.json` 的 `transactions`（每次下载/更新各一条，最新在 `transactions_desc` 头部）；`download-records.json` 是旧数据迁移来源且新流程停写；文件尾 `[mkp_source.download]` 仅作来源凭据；`preset_events.json` 只记交付区事件；参数修改历史独立。旧记录缺字段保持未知，不补造。
- **有更新没按钮排查**：先看 `preset.compatibility.blocked` / `preset.list.*` / `preset.detail.*` 的 `data-debug-id` 与 `updateModel`（`UpdateState` 三层：版本发现 / 兼容性 / 执行能力）；`blocked` 不是删除保护，而是显示禁用「暂不可更新」、可见阻塞原因与最后兼容版本；有兼容版本时给「下载兼容版本」。不要因为一个按钮缺失就断言后端没给版本；核对 `resolve_asset_versions` 的 `latestVersion` / `lastCompatibleVersion` / 要求范围与当前客户端。
- **`supportease.log` 正式档只收 `warn` 以上**：成功的中间步骤不在应用日志里，去 `ui.log`。
- **`ui.log` 可能丢行**：队列满了会丢并写一条 `ui.dropped detail=n=…`；滚动保留 14 天 + 20 MiB。
- **没有某条 `op.stage` 行**：先看同 `opId` 是否有 `op.end result=failed` 或 `stage=command result=failed`
  （命令中途报错时，后续阶段不会执行也不会补 skip），再看是否同一操作根本没拿到 `opId`。
- **Rust 阶段行的 `target` 只写文件名**；`data` 里的 SHA 是内容摘要或来源记录里的 sha，不等于盘上文件原始字节
  摘要时先确认口径（文件尾记录会改变整份文件字节）。

### 4.3 旧目录问题复现（隔离源）

不要为复现旧 catalog 问题去改主分支的预设或回退 Gitee/GitHub。用本地隔离源：

```bash
npm run repro:legacy:fixture
PRESET_TEST_ROOT=.scratch/legacy-preset-source/presets npm run preset-source:dev
# 另一个终端：
MKPSE_PRESET_SOURCE_URL=http://127.0.0.1:8787 \
MKP_SUPPORT_EASE_DATA=.scratch/legacy-app-data \
npm run tauri
```

第一条只从历史提交导出 `presets/` 到 `.scratch/`，不碰工作区预设；第二条用普通 HTTP
把旧目录端出去；第三条让 debug 客户端读隔离数据根和本地源。复现完删 `.scratch/` 即可，
曾经的远端夹具分支 `chore/legacy-catalog-fixture` 已删除，不再作为复现入口。

## 5. 操作 → 规格 / 代码 / 测试

| 操作 | 规格与口径 | 代码入口 | 测试 |
| --- | --- | --- | --- |
| 本地更新（逐参数合并、来源记录、账本） | `PRESET-UPDATE-SPEC.md`、`PRESET-COMPAT-CONTRACT.md`、`PRESET-PROVENANCE-SPEC.md` | `src/app/presets/PagePresets.tsx`（`applyCloudUpdate` / `runUpdateLocal` / `runUpdate`、`download`）、`src/app/presets/usePresetData.ts`、`src/app/params/useParams.ts`（表态落盘）、`src-tauri/src/ipc/param_sync.rs`（`apply_at_with_content`、`sync_at_with_content`） | `ipc::param_sync::tests`、`src/app/presets/presetTree.test.ts`、`presetDetailModel.test.ts` |
| 兼容结论与兼容快照 | `PRESET-COMPAT-CONTRACT.md` | `src-tauri/src/runtime/download_records.rs`（`CompatSnapshot`、`snapshot_of`）、`runtime/situation.rs`（`local_facts_of`）、`runtime/compat.rs`、`src/app/presets/PresetTable.tsx`（`compatRows` / `preset.compatibility.*`） | `runtime::situation::tests`、`runtime::download_records::tests`、`runtime::compat::tests` |
| 下载 / 取回 / 事务 | `m7a-transaction-design.md`、`RELEASE-TRANSACTIONS.md` | `src-tauri/src/ipc/catalog.rs`（`fetch_cloud_preset` / `download_runtime_file`）、`runtime/download_tx.rs`、`runtime/download.rs` | `runtime::download_tx::tests`、`runtime::download::tests` |
| 使用预设 | `PRESET-UPDATE-SPEC.md`、`APP-STATE.md` | `src/app/presets/PagePresets.tsx`（`runUse`）、`src/app/presets/usePresetData.ts`（`apply`）、`src-tauri/src/ipc/catalog.rs`（`apply_active_preset`）、`runtime/apply.rs` | `runtime::apply::tests` |
| 数据源切换 | `DATA-ARCHITECTURE.md`、`APP-STATE.md` | `src/app/settings/PageSettings.tsx`（`pick` / `apply`）、`src-tauri/src/ipc/catalog.rs`（`set_preset_source`）、`runtime/source.rs` | `runtime::source::tests` |
| 日志 / 对象标识 | `LOGS.md`、`DEBUG-IDS.md` | `src/app/log/track.ts`、`src/app/log/op.ts`、`src-tauri/src/obs/op.rs`、`ipc/diagnostics.rs`、`scripts/gen-debug-ids.mjs`、`scripts/check-debug-ids.mjs` | `src/app/log/op.test.ts`、`obs::op::tests` |

## 6. 阶段表（各流程自定）

约定：一次操作内每个声明阶段**恰好一条**记录；没走到的分支用 `result=skipped reason=…` 写明。
`target` 为文件名（或 `custom` / 来源模式），`action` 见 §3。

### 6.1 更新 · 前端（`action=preset.update`）

| 阶段 | 何时 ok | 何时 skipped（reason） |
| --- | --- | --- |
| `sync_read` | 读三方账返回（数据 `cloudReady/pending`） | `sync_read_failed` |
| `empty_apply` | 零待处理项并已落盘（数据 `pending=0`） | `sync_read_failed` / `not_cloud_bound` / `cloud_not_ready` / `apply_failed` / `pending_changes_require_pick` |
| `params_modal` | 有待处理项、已带开参数页（数据 `pending`） | `sync_read_failed` / `not_cloud_bound` / `cloud_not_ready` / `apply_failed` / `no_pending_changes` / `unknown_attribution` |

`op.end`：成功 `ok`（有待处理项时 `reason=awaiting_user_pick`）；失败附 `no_local_match` /
`cloud_not_ready` / `unknown_attribution` / `apply_failed` / `sync_read_failed`。
参数页里落「采用/保持」决定时另起一次 `preset.update` op，阶段在 §6.2。

### 6.2 更新 / 读账 · 后端（`ipc::param_sync`，`action=preset.update`）

- 读：`param_sync_read`（ok，数据 `cloudReady/pending/shaAfter/version`）；拷贝件不跟云端时
  `skipped reason=copy_not_following_cloud`。
- 写（`apply_preset_param_decisions`）按顺序声明：

| 阶段 | 说明 |
| --- | --- |
| `cloud_resolved` | 找到云端当前版（数据 `shaAfter/fileName`） |
| `decisions_validated` | 这批决定校验通过（数据 `count`） |
| `skeleton_merged` | 以云端正文为底合入值（数据 `count` = 实际改动项数） |
| `before_state` | 前后快照的前半：`shaBefore`（盘上字节）、`versionBefore`（来源版本 sha）、`recordIdBefore`、`compat`（是否已有兼容快照） |
| `provenance_prepared` | 来源记录算好（数据 `count=remaining`、`fileName`、`shaAfter`） |
| `draft_checked` | 草稿跟随判定（数据 `changed`） |
| `file_written` | 文件已写（数据 `shaAfter/changed`）；内容没变 `skipped content_identical`；写失败 `failed` |
| `draft_followed` | 草稿跟随成功 / `skipped no_following_draft`；回滚退文件时 `failed` |
| `origin_baseline` | 与云端字节一致刷新镜像 / `skipped content_not_identical_to_cloud` |
| `origins_rolled` | 「上次云端值」滚动 / 失败 `failed`（不中断更新） |
| `source_ledger_updated` | `remaining=0` 时 `run/provenance.json` 推进 / `skipped remaining_pending_items` |
| `param_decisions_recorded` | 决定账落盘（数据 `count`）/ `skipped no_decisions` |
| `identity_resolved` | 稳定身份解析 / 登记（数据 `identityId` / `changed` / `versionBefore` / `versionAfter`） |
| `attrs_merged` | 身份属性合并结果（`filled` 补空数、`replaced` 版本是否整套替换） |
| `compat_snapshot` | 当前版本兼容快照（ok 数据 `source`/`shaAfter`；缺失时 `skipped`，原因通常是 `no_exact_release_declaration`） |
| `identity_written` | 身份账与用户文件、来源账、草稿/决定账、原文镜像同一条 `utxn` 事务提交成功（`identityId` / `filled` / `replaced`） |
| `transaction_recorded` | 成功更新已追加 `update` 事务（`recordId` / `kind` / `version` / `changed` / `remaining`） |
| `result_after` | 前后快照的后半：`identityId`、`shaAfter`（盘上最终字节）、`recordIdAfter`、`compat`、`source`、`pending`、`cloudReady` |

### 6.3 取回云端预设（`fetch_cloud_preset`，`action=preset.fetch`）

`cloud_resolved` → `cloud_fetched`（写失败 `failed`）→ `local_file_committed` /
`download_tx` / `download_record_updated`：三个写盘分支（新建 / 撞名另存 / 幂等只刷账本）为 `ok`，
幂等分支 `local_file_committed skipped local_already_current`，撞名问用户分支三者均
`skipped taken_by_existing`；收尾 `result_after`（`fileName/indexed/recordIdAfter/shaAfter/changed`）。

### 6.4 交付文件下载（`download_runtime_file`，`action=preset.download`）

`compat_gate` → `cloud_fetched`（数据 `shaAfter`）→ `bytes_validated`（数据 `count`）→
`format_validated` → `download_tx` → `receipt_built`（`indexed/recordIdAfter/shaAfter`）→
`slicer_place`（ok 数据 `count/verified`；`skipped no_slicer_target` 或 `place_disabled`）。
各步失败记 `result=failed reason=<稳定错误码>`；前端对应 `cloud_fetched` / `download_receipt` /
`auto_use` 阶段，失败回调补 `skipped`。

### 6.5 使用预设（`apply_active_preset`，`action=preset.use`）

`before_state`（此前使用中 `fileName`）→ `preset_applied`（`fileName/shaAfter/verified`，失败 `failed`）→
`result_after`（`fileName`）。前端 `runUse` 持有同一 `opId`，只记 `op.start/op.end`。

### 6.6 数据源切换（`set_preset_source`，`action=preset.source.switch`）

`before_state`（`modeBefore`）→ `source_probed`（自定义源探测通过；内置源
`skipped builtin_source_not_probed`）→ `source_saved`（`modeAfter`）→ `result_after`（`mode`）。

## 7. `issue.json` 约定（供后续 `tools/issue-brief/` 产出）

缺的字段写 `null` 并在报告里归入「未知」，不许编。字段名稳定，版本号 `schema=1`。

```json
{
  "schema": 1,
  "capturedAt": "2026-12-15T21:00:00+08:00",
  "appVersion": "0.0.20-preview.6",
  "buildFingerprint": "档位 · 提交 · 编译于 …",
  "screenshot": { "file": "shot.png", "crop": "shot-crop.png" },
  "selection": { "x": 0, "y": 0, "width": 0, "height": 0 },
  "page": "presets",
  "route": null,
  "debugId": "preset.detail.update",
  "object": "更新按钮（本地预设行详情）",
  "symptom": "一句话现象",
  "expectation": null,
  "logWindow": { "from": null, "to": null },
  "attachments": []
}
```

- `selection` 是截图上的像素矩形；`screenshot.crop` 是裁剪件（可缺）。
- `debugId` 优先从圈选对象对照 `DEBUG-IDS.md` 填；不知道写 `null`，不要猜一个相近的。
- 用户口述原话放 `symptom`，不要改写成结论。

## 8. 三栏报告模板

```text
一、问题判断
- 圈选对象（debugId → 组件 / 页面 / 功能）：
- 用户看到的现象 / 期望：
- 代码入口（文件:函数）：

二、已证实证据
1. UI / 操作：ui.log 里 opId=… 的 click / op.start / api 命令（traceId=…）
2. 后端阶段：op.stage 列表（含 skipped 与 reason，data 关键字段）
3. 文件与账：盘上文件 SHA、文件尾 [mkp_source]、provenance / download-records / app-state / 事务目录
4. 规格与源码：文档章节与对应函数分支

三、未知事项
- 未证实的调用关系 / 设计意图：
- 缺失或相互矛盾的证据：
```

每条「已证实」都要带具体条目；推测单列并写「推测」；缺日志不得作为「函数未执行」的唯一依据。
