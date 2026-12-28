# M7-A 下载事务完整化 · 验收报告

> 2026-12-11。分支 `feat/preset-versioning-rework`，基线 `63e6c182`。
> 本轮不推送、不建 PR、不真发布。设计：`docs/m7a-transaction-design.md`。
> 只读审计底稿：`.scratch/m7a-audit.md`。

## 唯一验收标准

无论在哪一阶段崩溃，重启恢复后都不出现文件、索引、content、来源账互相矛盾。
逐场景磁盘状态检查见下文 F01–F12。

## 1. 事务状态机与调用链

状态：`Prepared（校验通过+日志落盘）→ Staged（全部 staging 落盘）→ Committing（逐项 content→index→用户文件→来源账，每项前写 committed 明细）→ Committed（校验后删日志）`；失败写 `Aborting` 并按磁盘实况回滚；进程崩溃由启动扫描接力。

调用链（三入口共用 `runtime::download_tx::execute_transaction`）：
- 单交付区 `download_runtime_file`：`ipc/catalog.rs:539`
- 批量/套餐 `download_runtime_files`（整批 bundle）：`catalog.rs:770`
- 取回云端预设三支：`catalog.rs:990`（新文件）/`:1010`（改名）/`:1034`（幂等），经 `commit_fetch_via_tx`→`execute_transaction`(:117)、`commit_ledger_only_via_tx`→`execute_transaction`(:148)
- 启动恢复：`lib.rs:360` 调 `recover_all`→逐笔 `recover`（按磁盘 SHA/来源账/索引事实判断）

旧 `commit_or_rollback_file` 已从源码删除，仅文档提到；`deliver_all` 已退出主下载路径（只剩定义与自身测试）。

## 2. 事务日志格式与恢复规则

落点 `appDataDir()/run/download-tx/<txid>.json`（不在备份受管清单，`backup.rs:782-785` 测试钉死）。字段：`txSchema/txid/phase/createdAt/kind/targets[]{path,oldSha,newSha,wroteTarget,stagedPath,oldLedger,newLedger,committed}/contentShas/indexBefore`。

恢复以磁盘为准，不只看 phase：
- 当前 SHA == oldSha → 未应用：清 staging、账/索引回 old
- 当前 SHA == newSha → 已应用：补齐 newLedger 与索引、清 staging
- 文件缺失且 wroteTarget && old 不存在 → 从 staging（校验 sha）恢复新文件；否则清 staging、账/索引回 old，**绝不凭日志造文件**
- 既非 old 也非 new（另一事务结果）→ 只清 staging，**不碰用户文件/账/索引**
- 每个动作先比对再写 ⇒ 幂等；重复恢复、二次崩溃都安全

## 3. 修改文件清单

新增：`runtime/download_tx.rs`、`runtime/format_check.rs`、`docs/m7a-transaction-design.md`、`docs/m7a-acceptance.md`。
修改：`fsx/paths.rs`（事务目录常量）、`runtime/mod.rs`（注册）、`runtime/delivery.rs`（抽 `validate_bytes`）、`runtime/delivery_index.rs`（`save` 提可见 + `tx_set_entry`）、`runtime/source_ledger.rs`（`save` 原语 + `tx_set_entry`/`tx_entry_json`/`make_download_entry`）、`runtime/local.rs`（`render_cloud_as_new` 不写盘渲染）、`runtime/backup.rs`（隔离测试）、`ipc/catalog.rs`（三入口接引擎、删旧补偿、幂等支修复）、`lib.rs`（启动恢复钩子）。

## 4. 故障演练结果（F01–F12，均检查磁盘实际状态）

| 场景 | 结果 | 磁盘断言 |
|---|---|---|
| F01 临时下载中断 | 通过 | 只 Prepared 无 staging，恢复后无半状态、无残留日志 |
| F02 SHA 不匹配 | 通过 | `validate_bytes` 拒绝，事务目录未创建 |
| F03 格式不合法 | 通过 | `format_check` 拒绝，事务目录未创建 |
| F04 多资产任一失败 | 通过 | 整批不提交，其他份不落盘 |
| F05 第1份提交成功第2份失败 | 通过 | 第1份 New 保留、第2份 Absent 不造文件，重复恢复不变 |
| F06 用户文件成功账失败 | 通过 | 文件保留且来源账补齐（无"有文件无身份"） |
| F07 账成功但后续失败 | 通过 | 文件停在 old → 账回退，不指向不存在的新文件 |
| F08 事务日志写中断 | 通过 | 损坏日志被跳过，原文件字节不变 |
| F09 提交中崩溃重启 | 通过 | `recover_all` 恢复 1 笔，文件为最终值，日志清理 |
| F10 恢复中再崩溃重启 | 通过 | 二次恢复文件仍正确，日志清理 |
| F11 同一事务重复恢复 | 通过 | 两次恢复字节一致（幂等） |
| F12 两任务竞争同一目标 | 通过 | 磁盘是另一事务结果时不被回滚覆盖 |

测试位置：`runtime/download_tx.rs` tests（f01–f12）、`ipc/catalog.rs::m7_fault_tests::idempotent_branch_never_deletes_existing_file`。

## 5. 幂等支误删 bug 修复

旧 `commit_or_rollback_file` 在幂等支（未写文件）账失败时会删既有文件。新实现 `commit_ledger_only_via_tx` 设 `wrote_target=false`、`old_sha==new_sha`（当前文件真实 sha），恢复绝不删该文件。回归测试断言既有文件仍在且字节不变。

## 6. 全量测试数字

- cargo client：**954 通过**
- cargo workbench：**1612 通过 / 2 ignored**
- cargo --all-targets（客户端+工作台）：编译通过
- 前端闸口与全量：见收尾命令输出（tsc / vitest / lint / artifacts / 发布闸）

## 7. 未完成边界与限制（如实标注）

1. **content 入库在事务内重复执行**：`execute_transaction` 会 `content::ensure`（按 sha 去重，幂等），与 fetch 阶段无重复写风险，但批量两次走 content 检查有微小开销。
2. **镜像（baseline-local）与事件账仍在事务外**：镜像写失败被 `let _ =` 吞（原有语义）；事件账失败被忽略。事务一致性保证的是 content/index/用户文件/来源账四者，**不含镜像与事件账**。即使全部验收通过，也不能宣称所有下载副作用完全事务化。
3. **M6-A 前端 Resolution 驱动下载、M8 整体验收、M9 GitHub 正式 Tag 链路** 未在本轮做（按用户顺序留待后续）。

> 原第 1 项（并发锁）与第 3 项（无真实 SIGKILL）已在 M7-A 收尾中关闭，见第 9 节。

## 8. 结论

M7-A 达成唯一验收标准：四状态在任一提交阶段崩溃后均可按磁盘事实幂等恢复，12 场景故障演练全部通过且逐项检查磁盘。M5/M6 的后端解析一致性、Tag 身份体系未被本轮破坏（全量测试绿）。

---

## 9. M7-A 收尾（五项缺口关闭）

> 基线 `3e3397d1`。只读审计：`.scratch/m7a-final-audit.md`。

### M7-A-1 统一实际物理落点锁 — 关闭

- 新增 `fsx::paths::physical_lock_key`：resolve_in 三道安全闸后，对最近存在祖先 canonicalize + 剩余分量 → 物理路径 key；分隔符统一 `/`；**仅 Windows 折叠大小写**（Unix 大小写敏感）。不加 root 标识 ⇒ 两 root 经符号链接指向同一物理目录时同键。
- `ipc/catalog.rs::enter_path_guards(targets)`：先算全部 key → 排序去重 → 同一把锁内检查+占用；任一失败 None，已占 key 由 RAII 释放（全有全无，排序防死锁）。
- 四入口全改：单文件 `download_runtime_file`、批量 `download_runtime_files`、云端取回三支 `fetch_cloud_preset`（一次性占 internal `file.path` + 用户 rel + rename 候选 rel）、`param_sync.rs` 的 cloudtext。旧 `action:file_name` 键与 `enter_download` 已删除。
- **作用域边界**：这把锁是**同一应用进程内**的互斥（`DOWNLOADS_IN_FLIGHT` 是进程内 `OnceLock<Mutex<HashSet>>`），防止同进程内不同入口并发写同一物理落点；**不是跨进程互斥**。两个进程同时写同一落点不在本锁范围内，由文件自身原子写与事务日志恢复兜底。
- 测试：`physical_lock_key_is_exclusive_by_actual_destination`、`multi_target_lock_is_all_or_nothing`、`symlinked_roots_same_physical_dir_share_the_lock`（符号链接同落点互斥）、`multi_target_order_does_not_deadlock`。

### M7-A-2 真实子进程 SIGKILL — 关闭

- `#[cfg(test)]` 阶段钩子 `crash_hook`：命中 env `MKPSE_TX_CRASH_AT` 时写 marker 文件后 `park()`；生产构建不生效。插入点：`after_user_file`/`after_ledger`/`after_commit`（commit_all）与 `recover_new`（recover）。
- worker `sigkill_worker` 用 `current_exe()` + `--exact` 单独运行，靠 `MKPSE_CRASH_ROLE` / `MKP_SUPPORT_EASE_DATA` 分流，零新依赖、零公开 API 改动。
- 4 个父测试全过且检查磁盘实际状态（marker 到达 → `kill()`+`wait()` → `recover_all` → 文件/content/index/来源账/日志）：
  - `real_sigkill_single_after_user_file_then_recover`（用户文件后、来源账前）
  - `real_sigkill_after_actual_ledger_write_then_recover`（**真正写入来源账后**：worker 用 `with_ledger` role 构造非 None 的 new_ledger；崩溃瞬间先断言盘上来源账已落盘且 `releaseTag/sourceChannel/contentDigest` 正确，再恢复并断言账未被改写）
  - `real_sigkill_bundle_after_first_commit_then_recover`（套餐第一项已提交、第二项未提交）
  - `real_sigkill_during_recovery_then_recover_again`（恢复中二次崩溃后再恢复）
- 未到 marker 超时 15s 即 panic，绝不把"子进程未到阶段"误判为恢复成功。
- 注：原先名为 `after_ledger` 的场景用的是 `single` role（`new_ledger=None`，钩子在 if 外仍命中），没有真正写账，已由上面 `with_ledger` 场景替换，不再作为证据。

### M7-A-3 启动顺序 sync → recover — 关闭

- 审计确认 `sync` 不动事务日志与 `index_before`，recover 按磁盘事实补齐索引；反序会在日志删除后丢掉非 catalog 索引条目。**保持 `sync → recover`，不调换。**
- 回归 `sync_then_recover_preserves_new_state`：先 `sync_for_source` 再 `recover_all`，断言日志仍在、用户文件不变、recover 后索引补回且幂等。

### M7-A-4 恢复索引 SHA 一致性 — 关闭（真 bug 修复）

- `Target` 加 `content_sha` 字段（云端原文摘要，与含 `[mkp_source]` 尾的 `new_sha` 区分）；`TX_SCHEMA` 升 2；`prepare` 填 content_sha。
- `restore_index_if_needed` 改用 `t.content_sha` 写索引，与正常提交 `commit_all` 完全一致。
- 回归 `recovered_index_sha_matches_normal_commit`：同一事务分别正常提交与崩溃恢复，断言最终 index.sha256 都是 content_sha（逐字段一致）。

### TX_SCHEMA 1 → 2 升级处理 — 补验

- v1 日志缺 `content_sha` 字段：给 `Target.content_sha` 加 `#[serde(default)]`，v1 日志能反序列化，不会被 `pending` 当"损坏"静默跳过、不会导致启动失败、不会永久残留。
- 恢复时 v1 用 `new_sha` 回退写索引（v1 时期的语义），v2 用 `content_sha`（与正常提交一致）；两条路径都指向真实文件，不会互相破坏。
- 回归 `v1_log_is_recoverable_not_silently_skipped`：手工写 v1 格式日志（snake_case 字段、小写 phase、无 content_sha），断言 `pending` 读到 1 笔、`recover_all` 成功恢复、用户文件不变、索引指向实际 SHA、日志清理。

### M7-A-5 报告边界 — 本文件更新

关闭项 1/3/4 与上；仍在事务外的边界见第 7 节第 2 项（镜像与事件账）。
