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

1. **并发锁未按规范化 path 统一**：仍沿用 `action:file_name` 三键 in-flight 锁；批量事务未逐个占 path 锁。同一目标文件若通过不同 action 并发，未被事务层 path 锁拦住（现有 action 锁在各自入口仍生效，但三键互不挡）。
2. **content 入库在事务内重复执行**：`execute_transaction` 会 `content::ensure`（按 sha 去重，幂等），与 fetch 阶段无重复写风险，但批量两次走 content 检查有微小开销。
3. **没有真正的"进程被 SIGKILL"集成测试**：F09/F10 用手工构造 Committing 日志 + 部分磁盘状态模拟崩溃点，并调 `recover_all` 验证；不是真的 fork 子进程 kill。恢复逻辑本身按磁盘事实，等价于崩溃后状态。
4. **镜像（baseline-local）与事件账仍在事务外**：镜像写失败被 `let _ =` 吞（原有语义）；事件账失败被忽略。事务一致性保证的是 content/index/用户文件/来源账四者，不含镜像与事件账。
5. **M6-A 前端 Resolution 驱动下载、M8 整体验收、M9 GitHub 正式 Tag 链路** 未在本轮做（按用户顺序留待后续）。

## 8. 结论

M7-A 达成唯一验收标准：四状态在任一提交阶段崩溃后均可按磁盘事实幂等恢复，12 场景故障演练全部通过且逐项检查磁盘。M5/M6 的后端解析一致性、Tag 身份体系未被本轮破坏（全量测试绿）。
