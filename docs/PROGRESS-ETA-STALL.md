# 后处理进度、剩余时间与卡顿观测（2026-12-20）

> 解决：进度停在 16% 而弹窗显示 22%（虚高外推）、剩余时间越等越长（旧 ETA 公式）、
> 以及「长时间没有新进度」时用户/日志/记录都看不出停在哪一步的问题。同时把 51968.7
> 大样本的 pass1 从约 266 秒降到约 3 秒（见 §4）。

## 1. 进度显示口径（真实进度优先）

- **百分比数字**：弹窗（`PostProcessModal` 的 `ProgressHero`）与标题栏胶囊
  （`PostProcessChip`）都显示真实事件百分比 `percentOf(step, fractionInStep)`；
  `useSmoothPercent` 不再按速率外推、不再超前 `target`，数字就是真实值。
- **进度条**：只朝真实 target 平滑追赶（`APPROACH = 2.4`，收尾 `SETTLE_APPROACH = 8`），
  目标不变时自然停住；不写 `localStorage` 跨运行节奏缓存、不再使用 `LOOKAHEAD_*` 外推。
- **pass1 进度分段**（`pass1/mod.rs` / `contact_region::build_index_with_progress`）：
  - 接触区全文预扫描：`fraction 0..50%`，每 1% 发一次进度并要求响应取消；
  - 主扫描：`fraction 50..100%`（原每 500 行/整数百分比节流）。
  - 之前 16% 正好是 pass1 入口，预扫描没有事件，所以一直卡在 16%。

## 2. 剩余时间与停滞文案（`src/app/postprocess/progressEstimate.ts`）

旧公式 `left = elapsed * (100 - percent) / percent` 在真实百分比不变时随时间线性变大。
现在改为：

- 只记录**真实百分比变化**的样本（相同百分比不重复记点），保留最近 30 秒窗口；
- 用最近样本的**真实速率** `(Δpercent / Δtime)` 估算 `(100 - percent) / rate`；
  进度不变时不估、不增长；
- 连续 `PROGRESS_IDLE_MS = 15s` 没有新进度 → 右侧改为显示「当前步骤已用时 X 分 Y 秒」
  （`postproc.progress.stepElapsed*`）；
- 连续 `PROGRESS_STALL_MS = 120s` 没有新进度 → 显示「仍在处理当前步骤，已等待 X 分 Y 秒」
  （`postproc.progress.stalled*`）；
- 5% 以下或没有两个样本时不显示 ETA（沿用「不编数」口径）。

## 3. 卡顿提示与记录

### 3.1 看门狗（`src-tauri/src/hook.rs`）

- 新增早警阈值 `WATCHDOG_WARN = 2 分钟`：同一段无进度只写一次 `tracing::warn!`
  （字段：`step`、`fraction`、`idle_secs`），**只记录不取消**；
- 原有 `WATCHDOG_IDLE = 10 分钟` 无进度取消（`E_SYS_STALLED_001`）与
  `WATCHDOG_TOTAL = 30 分钟` 整趟上限（`E_SYS_TIMEOUT_001`）保持不变。

### 3.2 执行记录的新增可选字段（只加不改）

- `pipeline[].phases[]`（`{ id, elapsedMs }`）：当前 pass1 提供
  `contact-index` / `main-scan` / `glue-prepare` / `glue-emit`；
- 顶层 `progressTiming`：
  ```jsonc
  {
    "events": 1234,
    "longestGapMs": 150000,
    "longestGapStep": "pass1",
    "longestGapFraction": 0.16,
    "stalls": [{ "step": "pass1", "waitedMs": 150000, "fraction": 0.16 }]
  }
  ```
  `longestGapMs` 是相邻两条真实进度事件之间最长的空窗（收尾时把最后一段尾巴也计入），
  `stalls` 是达到 2 分钟阈值的空窗现场；成功 / 失败 / 取消都写。
- 报告页「管线计时」：pass1 行下显示各子阶段耗时；整组末尾显示
  「最长无新进度：X（步骤）」与超过 2 分钟次数。旧记录没有这些键时照旧不显示。

## 4. pass1 性能：接触区空间索引

`ContactIndex` 的每层 `ExtrusionLayer` 建两个按 2mm 网格的空间索引（`CapsuleGrid`）：
胶囊按实际占用 bbox（中心线范围 + `half_width`）入格；查询 `nearest_hit` / `touches_capsules`
时只取查询点 ± `extra_half` 所覆盖的格子里的候选胶囊，再做精确 `point_seg_dist`/bbox 过滤。
`layer_at` 先做 O(1) `HashMap` 精确查找。语义与原线性扫描一致（有随机/边界等价单测），
仅把逐点 × 整层胶囊的扫描降为局部候选。

实测 51968.7_20261220_191308 样本（38MB / 147 万行 / 32 万圆弧，
预设 `A1_MINI-fast261111.toml`，`contact_region_only=true`）：

| 项目 | 优化前（归档 meta） | 优化后（本机 debug 测试） |
|---|---|---|
| pass1 总耗时 | 265,997 ms | ~3.1 s |
| contact-index | 无拆分 | ~0.7 s |
| main-scan | 无拆分 | ~0.8 s |
| glue-prepare（裁剪/面片） | 无拆分 | ~1.5 s |
| glue-emit | 无拆分 | ~0.06 s |
| 整链 | 276,846 ms | ~8.5 s |

几何输出与样本归档（剔除 `;SupportEase` 诊断注释与宿主偏好速度行 `M204` / `G1 F`）逐行一致；
回归测试：`crates/postprocess/tests/glue_big_sample.rs`（样本缺失时跳过）。
