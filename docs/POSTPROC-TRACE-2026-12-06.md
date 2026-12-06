# 后处理过程 trace v1（2026-12-06）

## 用途

`mkpse-pp run` 在产物旁边写一份 `<产物名>_trace.jsonl`，lab 的「流程」视图读它回放后处理过程。产物是结果，trace 是过程。

trace 只用于诊断：写盘失败只 `warn`，不影响产物；不读 trace 的老 lab 照常工作。

## 文件格式

JSONL，一行一条记录：

```json
{"kind":"header","schema_version":1,"input_name":"...","input_sha256":"...","input_lines":123}
{"kind":"record","id":"wipe","name":"擦料段删除","order":0,"before_lines":100,"after_lines":90,"added":0,"removed":0,"hunks":[],"layers":[],"meta":{}}
{"kind":"summary","schema_version":1,"output_name":"...","output_sha256":"...","output_lines":456,"records":31}
```

字段：

- `kind`：`header` / `record` / `summary`；未知 kind 忽略；
- `schema_version`：当前 1，不兼容变化必须 +1；
- `record.id`：`wipe` / `marks` / `merge` / `edge` / `groups` / `emit` / `scan` / `pass2` / `insert` / `final`；
- `record.order`：顺序号；
- `before_lines` / `after_lines`：阶段前后行数；
- `hunks`：有界行级差异，每处带前后 1 基行号与最多 3 行上下文；`truncated=true` 表示中间被截断；
- `layers`：hunk 对应的 `; CHANGE_LAYER` 层号（从 0 数）；
- `meta`：阶段自己的计数，比如 `glueLayers`、`raiseMarks`、`groups`。

## 阶段

| id | 含义 |
|---|---|
| `wipe` | `delete_wipe` / `delete_wipe_continuous` 擦料删除 |
| `marks` | `MICRO_LIFT` 等跳转标记插入 |
| `merge` | 熨烫路径与支撑面路径合并 |
| `edge` | 边缘带判定与 `;EDGE_RAISE/NORMAL` 插入 |
| `groups` | 涂胶段分组 |
| `emit` | 一个涂胶块的发射 |
| `scan` | 第一遍扫描整体快照 |
| `pass2` | 第二遍扫描整体快照 |
| `insert` | 第二遍插入与标记收尾 |
| `final` | 落盘前的最终快照 |

## lab 操作

1. 拖入产物、原件、meta 与 `*_trace.jsonl`，或只拖产物（trace 在同目录且用 URL 打开时会自动取）；
2. 顶栏切到「流程」；
3. 左侧点任一阶段，右侧看 hunk 前后对照；画布画 hunk 里的 `G1 X/Y` 路径；
4. `上一步 / 播放 / 下一步` 回放；层滑杆按阶段 hunk 过滤；
5. 没有 trace 或版本不符时，面板明确提示，不静默回退到旧视图。

## 归档

钩子成功后把 trace 复制进 `gcode_history/<YYYY-MM-DD>/<base>_trace.jsonl`，与 `<base>_original.gcode`、`<base>.gcode`、`<base>_meta.json` 并列。自动清理按同一个 `record_base` 归组。
