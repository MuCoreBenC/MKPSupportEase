# M7-A 下载事务设计（冻结）

> 2026-12-11。基线 `63e6c182`。本轮不推送、不建 PR、不真发布。
> 审计底稿：`.scratch/m7a-audit.md`。

## 1. 事务目录生命周期（用户约束已确认）

- 位置：`appDataDir()/run/download-tx/`。
- 复核结论：
  - `updater.rs:808-814` 启动清理只清 `stage/`，不碰 `run/`；升级同理（`633-679`）。
  - `backup.rs:79-94` 受管清单是固定 6 目录 + 3 文件，`run/download-tx` 不在其中 → 备份不会包含它、恢复不会覆盖或删除它。
  - `retention.rs` 按条目清理，不清 `run/` 整目录。
- 纪律：`download-tx` **不加入** `fsx::paths::INTERNAL_DIRS`（避免被通用 `ensure_dirs` 被动创建/清理），由事务引擎按需 `create_dir_all`。
- 删除日志的唯一合法时机：事务 `Committed` 且所有目标经 SHA 校验确认后，或 `Aborting` 回滚完成且磁盘一致后。
- 加测试钉死：`backup::tests` 断言受管清单不含 `run/download-tx`。

## 2. 四类状态与事务边界

事务覆盖：`content/<sha>`、`run/delivery-index.json`、用户预设文件（`presets-local/<branch>/<file>` + 尾部 `[mkp_source]`）、`run/provenance.json`（来源账）。

单资产与套餐共用同一个 `download_tx` 引擎；区别只是 targets 数量。套餐整批提交或整批回滚。

## 3. 日志格式

落点：`run/download-tx/<txid>.json`，原子写。

```json
{
  "txSchema": 1,
  "txid": "down-<epoch>-<counter>",
  "phase": "Prepared|Staged|Committing|Committed|Aborting",
  "createdAt": 123,
  "kind": "single|bundle",
  "targets": [
    {
      "path": "presets-local/main/A1.toml",
      "oldSha": null,
      "newSha": "abc...",
      "wroteTarget": false,
      "stagedPath": "run/download-tx/<txid>/0.toml",
      "oldLedger": null,
      "newLedger": { ...LocalProvenance... },
      "committed": false
    }
  ],
  "contentShas": ["abc..."],
  "indexBefore": { "path": {"sha256":"","size":null,"at":0} }
}
```

## 4. 状态机

```
Prepared   ——全部资产下载完成且 SHA/size/格式/兼容校验通过，日志已原子落盘
   ↓ stage（写 staging 文件，逐项更新 wroteTarget）
Staged     ——全部 staging 文件已落盘
   ↓ commit（逐项：content → 索引 → 用户文件 → 来源账，每项前写 committed 明细）
Committing
   ↓ 全部 committed=true
Committed  ——删日志（仅此时允许）
```

失败：任一阶段出错写 `Aborting`，按实际磁盘状态逆序回滚，完成后删日志。
崩溃：不写 Aborting（进程已死），由启动扫描按日志 phase + 磁盘实况判断。

**完成条件（收口）**：写入成功不等于交付成功。每项提交后必须按 `catalog.kind` 决定的存储策略从正式落点读回验证：

- 内容型（MKP / BBS）：content 字节、运行索引、可选用户副本都验证；
- 固定资产（模型 / 图标 / 引导图）：`catalog.files[].path` 上的字节验证，且不得有内容索引条目。

验证失败就是事务失败：普通错误路径先把暂存旧字节写回正式落点，再按磁盘状态兜底回滚。事务成功返回 `TxOutcome`（txid + 逐项 path/payload/sha/indexed/verified），这是内存结果，不落盘、不是第二份真相；下载回执必须由它生成。

## 5. 恢复规则（以磁盘为准，不只看 phase）

对每个 target 读磁盘真实状态：目标文件是否存在、实际 SHA、content 是否存在、索引条目、来源账条目。

- 当前 SHA == oldSha（或都为空） ⇒ 未应用新事务：清理 staging，保持/写回旧状态。
- 当前 SHA == newSha ⇒ 已应用新事务：补齐可能缺失的索引与来源账（按 newLedger），标记 committed。
- 两者都不等 ⇒ 以日志阶段与来源账联合判断：若来源账已是 newLedger 则判已应用，否则写回 oldSha（有 oldSha）或删除该新文件（仅当 wroteTarget 为真且 oldSha 为空）。
- **绝不删除 oldSha 存在但当前 SHA 不等于 newSha 的文件**（防止覆盖另一个事务的新结果）。
- 所有恢复动作先比对再写，已正确则不写 ⇒ 天然幂等；恢复中再次崩溃，下次扫描重来仍安全。
- 日志 `phase=Committed` 时只做校验与删除，不再改文件。

## 6. 幂等支误删 bug 修复

`commit_or_rollback_file` 在幂等支（未写文件）账失败时会删除既有文件。事务引擎用 `wroteTarget` 精确记录本事务是否写过目标；回滚只对 `wroteTarget=true` 的 target 删除/恢复文件。旧补偿函数从下载主路径移除（测试保留改造为新引擎回归）。

## 7. 并发

- key 用规范化目标 path（不再按 runtime/cloud/cloudtext 三键分）。
- 批量事务先按 path 排序占所有锁，避免死锁。
- 进程锁仍用现有 `DOWNLOADS_IN_FLIGHT` HashSet + RAII guard，扩展为按 path。

## 8. 格式校验

- MKP：`preset::read::read_preset_from_bytes(String)`（`E_TOML_PARSE_001` / `E_CFG_PARSE_001`）。
- BBS JSON：把 `ipc/bbs.rs:271` 的 `serde_json::from_slice::<Value>` 抽成 `pub(crate)` 复用，坏 JSON 拒绝。
- 校验在 staging 之前，属于 Prepared 前置条件。

## 9. 不变量（唯一验收标准）

无论在哪一阶段崩溃，重启恢复后：
- 目标文件 SHA 与来源账 `content_digest/release_tag` 一致；
- delivery-index 条目与 content 实际存在一致；
- 不存在指向不存在文件的来源账条目；
- 不存在"有文件无身份"或"有身份无文件"；
- 重复恢复不改变正确状态。
