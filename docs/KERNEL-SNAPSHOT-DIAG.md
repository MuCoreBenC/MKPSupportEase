# 内核处理快照与涂胶高度诊断（2026-12-20）

> 目标：同一份原始 G-code + 同一份参数，过一段时间还能拿出**当时实际参与处理的内核**
> 与**当时的判断过程**，重跑、对比、定位是哪一条规则变了。

## 1. 记录目录（五件套）

`<用户根>/gcode_history/<YYYY-MM-DD>/` 下，每条记录同一个前缀：

```text
<id>_original.gcode      处理前的原文件（已有）
<id>.gcode               处理后的产物（已有）
<id>_meta.json           执行记录（已有；本次只新增可选字段）
<id>_kernel-src.tar.gz   编译期内核源码快照（新）
<id>_diag.json           涂胶高度判定诊断 JSON（新）
```

- 成功、失败、取消都写这五件；`_meta.json` 缺输出件时其余四件照写。
- 单件写失败只降级为警告（`hook.archive_snapshot_failed` / `hook.archive_diag_failed`），
  不改变后处理退出码（与原有归档同一条规矩）。
- 自动清理（`retention.rs`）按 `archive::record_base` 把五个后缀归为同一条记录，整条删除。

## 2. 内核身份与源码快照

### 2.1 `_meta.json` 新增字段（只加不改）

```jsonc
{
  "kernelSnapshot": {
    "available": true,
    "id": "<64 位 sha256>",         // commit + 逐文件 sha + 未提交补丁哈希
    "sha256": "<gzip 包 sha256>",
    "file": "<id>_kernel-src.tar.gz",
    "sizeBytes": 123456,
    "fileCount": 144,
    "commit": "abcdef1",
    "dirty": true,
    "diffSha256": "<未提交补丁 sha256 或省略>",
    "version": "0.0.20-preview.7",
    "buildKind": "dev",
    "unavailableReason": "…"       // 写失败时才有
  },
  "diagnostics": {
    "schemaVersion": 1,
    "status": "ok",                 // ok / failed / unavailable
    "file": "<id>_diag.json",
    "sha256": "<诊断 JSON sha256>",
    "blocks": 52,
    "moves": 1234,
    "detail": "…"                   // 写失败原因
  },
  "detail": {
    "snapshot": { "presetSha256": "<预设原文 sha256>" }
  }
}
```

`detail.snapshot` 原有的 `params`（全量参数表）与 `ir`（IR 终态）继续保留；
`presetSha256` 与产物文件头 `paramSnapshot=` / 诊断 JSON `paramSnapshotId` 同源。

2026-12-20 同日新增的进度/耗时可选字段（旧记录缺键照旧不显示）：

- `pipeline[].phases[]`：步内子阶段耗时，当前 pass1 提供 `contact-index` / `main-scan` /
  `glue-prepare` / `glue-emit`（`{ id, elapsedMs }`）；
- 顶层 `progressTiming`：`{ events, longestGapMs, longestGapStep, longestGapFraction, stalls[] }`，
  记录进度事件最长空窗与 2 分钟早警现场（见 [`PROGRESS-ETA-STALL.md`](PROGRESS-ETA-STALL.md)）。

### 2.2 快照包内容与格式

由 `src-tauri/build.rs` 在编译期收集，`include_bytes!(env!("OUT_DIR")/kernel-src.tar.gz")`
带进二进制（运行时不读仓库，AGENTS §1.7）：

- 源码：`crates/postprocess/src/**/*.rs`、`crates/preset/src/**/*.rs`、
  `src-tauri/src/**/*.rs`（排除 `workbench/` 与 `bin/`）；
- 清单与构建：`Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、
  `src-tauri/Cargo.toml`、`src-tauri/build.rs`、两个内核 crate 的 `Cargo.toml`；
- `include_str!` 的小文本：`crates/postprocess/messages.toml`、
  `crates/postprocess/templates/tower_layer.gcode`、`presets/client-defaults.toml`、
  `presets/registry/param_registry.toml`；
- 未提交修改：`git diff HEAD -- <上述源码路径>` 的补丁正文与 SHA-256；
  未跟踪的源码文件本身就在上面的文件集合里（包内就是当时的真实字节）；
- **不收**：`target/`、`node_modules/`、模型 / 图片 / 前端资源 / `preset-data/` 交付物与
  EMB 等无关内容。

包格式（gzip 内的原始字节）：

```text
"MKPSEKSRC1\n" | u64 LE header 长度 | header JSON | payload（文件按清单顺序直连）
```

`header.files[]` 记 `path / size / sha256 / offset`；`header.uncommittedPatch` 记补丁的
`offset / size / sha256`。源文件按路径排序、gzip 头写死 `mtime=0`，同一份源码产出同一个包
与同一个 `snapshotId`（内容不变时 `rustc-env` 不变，不会额外触发重编）。

### 2.3 复现与校验

- 校验一条记录：`node scripts/kernel-snapshot-verify.mjs <记录目录 | _meta.json | 记录id>`
  或 `npm run kernel:verify -- <同上>`。只读核对原件/产物/快照/诊断的 SHA-256、
  快照内逐文件哈希与 `snapshotId`。
- 重跑：
  1. 解包 `<id>_kernel-src.tar.gz` 到临时目录（`gunzip` 后按 header JSON 中间 8 字节长度切
     header 与 payload，按 `files[].offset/size` 还原目录结构）；
  2. 在还原出的源码树按记录里的 `invocation` 构建/运行同一入口（`--Toml <meta.presetPath 的
     那一份文本> --Gcode <original>`；参数以 `detail.snapshot.params/ir` 为准）；
  3. 对比产物 SHA-256；不一致时对比 `<id>_diag.json` 定位哪条移动/哪个局部判定变了。
- 开发期默认保留完整源码快照；正式版后续可按需要改为只在诊断构建中携带（`unavailableReason`
  说明原因，不影响其余四件）。

## 3. 产物 G-code 内嵌注释

独立命名空间 `;SupportEase ...`（全行都是 `;` 注释，不参与 `MKP` 标记配对，不改变任何
G/O/F/Z/E 数值行）。由请求选项 `TraceOptions.embed_diag` 控制：钩子记录模式打开，
库调用 / 单元测试默认关闭（关闭时输出逐字节不变）。

```gcode
;SupportEase kernel=0.0.20-preview.7 commit=1d69bb8c snapshot=<id>
;SupportEase record=<记录id> input_sha256=<原始文件 sha256> param_snapshot=<预设原文 sha256> schema=1
...
;SupportEase block=1 ev=34 z=53.4 land=57.3 middle=59.3
;SupportEase move=1.1 target=Land reason=on_support
G1 X... Y...
```

- `block=` 写在 `;MKP_BEGIN paint` 之后；`move=` 写在对应涂胶移动的前一行；
- 剔除所有 `;SupportEase ` 开头的行后与关闭态输出逐字节一致（判据见
  `crates/postprocess/tests/glue_diag_trace.rs`）。

## 4. 诊断 JSON（`<id>_diag.json`）

schema v1（`crates/postprocess/src/postproc/pass1/glue_trace.rs`）：

```jsonc
{
  "schemaVersion": 1,
  "status": "ok",                 // ok / failed / cancelled
  "recordId": "51968.5_20261220_154505",
  "kernel": { "version": "…", "commit": "…", "snapshotId": "…" },
  "inputSha256": "…",
  "paramSnapshotId": "…",
  "error": null,
  "totals": { "blocks": 1, "moves": 30, "splitMoves": 0, "middleMoves": 10 },
  "blocks": [{
    "blockId": 1, "ev": 34,
    "layerZ": 53.4, "supportZ": 53.2,
    "landZ": 57.3, "middleZ": 59.3, "travelZ": 62.5,
    "moves": [{
      "moveId": "1.5",
      "origLine": 328706,          // 原始 G-code 行号（按支撑/熨烫原始曲线几何匹配；匹配不到为 null）
      "source": "SupportInterface", // SupportInterface / SupportIroning / Fallback / Other
      "curve": "line",              // line / arc
      "from": [75.079, 81.139], "to": [74.239, 81.139],
      "lengthMm": 0.84,
      "target": "Middle",           // 最终生效高度档
      "reason": "model_same_height_overlap",
      "split": false,
      "localRuns": [{
        "t0": 0.0, "t1": 1.0, "target": "Middle",
        "reason": "model_same_height_overlap", "sampleCount": 9,
        "supportSame": true, "modelSame": true,
        "modelBelow": false, "supportBelow": false,
        "modelAbove": true, "nearModelInflated": false,
        "nearestModel": { "layerZ": 53.2, "feature": "Outer wall", "sourceLine": 329058,
                          "distanceMm": 0.03, "halfWidthMm": 0.21 },
        "nearestSupport": { "layerZ": 53.2, "feature": "Support interface",
                            "sourceLine": 328706, "distanceMm": 0.0, "halfWidthMm": 0.21 }
      }],
      "outputLines": [375549]      // 成品 G-code 行号（1 基；按 move 注释回填）
    }]
  }]
}
```

- 只对涂胶块逐移动记录（不做全文件采样），单条移动按 0.1mm 采样并二分求冲突边界；
  区间合并成 `localRuns`。
- 失败/取消没有跑出涂胶块时仍写最小文档（`blocks: []`、`status`、`error`）。
- G-code Lab：把 `<产物>.gcode` 与同名 `<id>_diag.json` 一起拖入（或只拖 `_diag.json`），
  选中一条移动即可在右栏「诊断目标 / 诊断来源 / 局部判定」看到当时命中的材料与理由；
  `?gcode=…` 会自动尝试同目录下的 `_diag.json`。

## 5. 验证命令

- `cargo test -p mkpse-postprocess --test glue_diag_trace`（注释增量 + 行号映射）
- `cargo test -p mkpse-postprocess --test glue_face_continuity`
- `cargo test -p mkp-support-ease --lib` 中的 `kernel_snapshot` / `archive` / `retention` 相关判据
- `npx vitest run src/app/glueLab/diag.test.ts`
