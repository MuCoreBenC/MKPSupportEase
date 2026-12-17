# 日志

三件事：**记什么**、**留多久**、**怎么交出去**。

## 三条流

落点都在 `<内部根>/logs/`（macOS：`~/Library/Application Support/<标识符>/logs/`）。

| 文件 | 谁写 | 级别 | 记什么 |
|---|---|---|---|
| `supportease.log.<日期>` | 界面进程 | release `warn`，debug `info`（`SUPPORTEASE_LOG` 可覆盖） | 启动、数据根、命令失败、发布链 |
| `ui.log.<日期>` | 界面进程（前端 `track()`） | 恒 `info` | 点击、切页、开关、弹框开关、每次命令结果 |
| `hook.log.<日期>` | 钩子进程 | 恒 `info` | 后处理那一趟：输入、预设、走到哪一步、什么码、退出码 |

`ui` 是**单独的 target**：应用日志压到 `warn` 是为了不让它一天涨几十 MB，而点击恰好是高频低价值 ——
把整体提到 `info` 两头都输。两条流各配一层过滤器（应用日志 `ui=off`，交互日志只收 `ui`）。

### `ui.log` 记什么、不记什么

- 记：按钮点击（`data-track` → `aria-label` → 可见文案）、页签切换、开关翻转、弹框开关、
  主题 / 语言 / 更新渠道的切换、更新区那枚插画翻转、每次后端命令的成功与失败（失败带错误码与 `traceId`）。
- 不记：hover、滚动、鼠标移动、输入框里的字。这些量级会把真因埋掉。

一次点击打出来的七八条命令是同一个批次（400 ms / 64 条一批），日志里靠时间相邻读得出来。

### 结构化字段与操作生命周期（2026-12-15）

主链路（预设列表 / 详情卡 / 更新 / 使用 / 兼容三行 / 数据来源）的点击与动作带稳定对象标识和
操作号；每条 `ui.log` 行平铺这些字段（缺省写 `-` 或空串）：

```text
page  op_id  action  target  debug_id  stage  result  reason  data  detail
```

- **`data-debug-id`** → 点击事件里的 `debug_id`。对象表由 `npm run debug-ids` 生成到
  [`DEBUG-IDS.md`](DEBUG-IDS.md)，闸脚本 `scripts/check-debug-ids.mjs` 在 `npm run lint` 里。
- **`op_id`**（uuid v7，前端生成、显式传给命中的多条命令）：一次用户操作一个号；
  `traceId` 仍按每条 IPC 命令各自生成，两套号不能互替。后端 `traced_op` 把 `op_id` 放进 span
  并写阶段行；前后端各自的行按 `op_id` 关联。
- **事件**：`op.start`（`opId/action/target/debugId`）、`op.stage`（`stage/result/reason/data`，
  `result` ∈ `ok` / `skipped` / `failed`）、`op.end`（`result/reason/data`）。
  业务出错时 `traced_op` 补一条 `stage=command, result=failed, reason=<稳定错误码>`。
- **`data`**：白名单键的 JSON 串 ≤512 字（SHA / 版本 / 记录号 / 结论 / 来源 / 计数 / 身份等），
  **不记参数值、正文、自定义地址原文**；白名单两处同表：`src/app/log/op.ts` 与
  `src-tauri/src/obs/op.rs`（含 `identityId` / `filled` / `replaced` / `compatSnapshot`）。
- 本地更新阶段中的稳定身份：`identity_resolved` / `attrs_merged` / `compat_snapshot` /
  `identity_written` / `transaction_recorded` / `result_after`；兼容快照来自身份属性与精确发布声明，不再来自旧下载流水；`transaction_recorded` 标明成功更新追加的 update 事务（`recordId` / `kind`）。
- 历史记录查询动作 `preset.history`（`getPresetTransactions`）：阶段 `transactions_read`（后端）与 `transactions_loaded`（前端），含 `identityId` / `count`；不记正文。
- 新增界面对象标识：`preset.compatibility.blocked`、`preset.detail.history.open`、`preset.history.list`、`preset.list.update.blocked`、`preset.list.download.compatible`、`preset.detail.update.blocked`、`preset.detail.download.compatible`（见 `DEBUG-IDS.md`）。
- **Rust 阶段行**用 `tracing::info!(target: "ui", …)` 写同一份 `ui.log`（不走应用日志）。
- 一次操作各阶段的表与跳过原因见 [`BUG-INTAKE.md`](BUG-INTAKE.md) §6；调查流程见其 §2。

## 留多久

按天滚动，**14 天 + 三流合计 20 MiB 双限**，谁先超就从最旧的删（`obs::rotation`）。

三条不删：今天那一份（正在写）、每条流最新的一份（停用半个月回来，最后一次还在）、不认的文件。

触发点：启动后一次（后台线程）+ 进程内 24 小时节流（`log_ui_events` 顺手判一次，长会话不靠重启收敛）。

设置页那个「自动清理」**只管执行记录**（`gcode_history` 三件套），与日志无关。

## 交给开发者

设置页 →「数据与维护」→「导出日志」：一个 zip，默认落桌面。
日志之外还带最近 3 条后处理记录的三件套 —— 光有"发生了什么"不够，开发者要复现
还得看那一次吃了什么。不带 3MF：`_meta.json` 只存模型名不存路径，用户自己切片的
那份根本拿不到。

```
summary.txt                 版本 / 构建指纹 / 系统 / 数据根 / 语言与主题 / 日志日期范围 / 附带统计与注记
logs/supportease.log.<日期>
logs/ui.log.<日期>
logs/hook.log.<日期>
reports/<记录 id>/<原文件名>   最近 3 条的三件套：两份 G-code + _meta.json，原样复制
presets/<相对路径>              当前全部预设工作副本（user/presets-local/ 下）
settings/app-state.json        设置真源（主题 / 语言 / 渠道 / 使用中预设等）
```

每条 zip 条目的修改时间取**源文件自己的 mtime**（量不到就落回 zip 默认的 1980 哨兵），
时间按本地墙钟写入 —— 与备份包同一个口径。

脱敏（日志 / 预设 / 设置逐行、打包那一刻真做过）：

- 家目录与用户名 → `~`（Windows 的反斜杠与正斜杠两种写法都认）
- IPv4 / IPv6 → `x.x.x.x` / `[x:x::x]`（端口留着 —— 排查要认哪个口没通）
- 三件套原样复制，不改内容
- 回收站与 baseline 是历史区，不算"预设文件"，不进包

保留：预设名、机型名、错误码、命令名 —— 抹掉它们等于把要查的东西抹掉。

压缩：日志、三件套、预设与设置用 Deflate 最高级别（level 9）。不引新依赖。

没有日志可导时如实报 `E_LOG_EXPORT_002`，不产空包。

## 按 `traceId` 捞一次调用

界面上每条错误都带 `traceId`（uuid v7，前 48 位是毫秒时间戳，按字典序排 = 按时间排）。
`grep <traceId> logs/*` 能把那一次调用的 span 与失败原因整段捞出来。

按一次用户操作捞（跨多条命令与前后端阶段）：`grep '<opId>' logs/ui.log.*`。
缺日志不等于函数没执行（可能没走到 / 写失败 / 滚动清理）；取证口径见 [`BUG-INTAKE.md`](BUG-INTAKE.md)。

## 命令

| 命令 | 用途 |
|---|---|
| `log_ui_events` | 前端批量写交互记录（前端不直接摸 tracing） |
| `log_export_plan` | 读清单：哪几份、多大、覆盖哪几天（不打包） |
| `default_log_dir` | 导出默认落点（桌面；问不到退数据根 `exports/`） |
| `export_logs` | 打包 |
| `reveal_log_export` | 在文件管理器里选中那份 zip |

错误码：`E_LOG_EXPORT_001` 打包失败 / `E_LOG_EXPORT_002` 没有日志 / `E_LOG_EXPORT_003` 目标位置写不进。
