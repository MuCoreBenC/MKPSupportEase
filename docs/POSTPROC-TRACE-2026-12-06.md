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
- `record.id`：见下方「稳定事件 ID」；旧记录里的 `wipe` / `marks` / `merge` / `edge` / `groups` / `emit` 仍可读；
- `record.order`：顺序号；
- `before_lines` / `after_lines`：阶段前后行数；`glue_block/groups` 这两个数是段数/组数，新记录另在 `meta.segmentCount` / `meta.groupCount` 标明；
- `hunks`：有界行级差异，每处带前后 1 基行号与最多 3 行上下文；`truncated=true` 表示中间被截断；
- `layers`：hunk 对应的 `; CHANGE_LAYER` 层号（从 0 数）；
- `meta`：阶段自己的计数，比如 `glueLayers`、`raiseMarks`、`groups`。

### additive 事件字段（保持 `schema_version = 1`）

新字段全部 optional，缺了就当旧记录，不升级 schema、不猜值：

`pass`（1 / 2）、`stage`、`input_range` / `output_range`（`{start,end}`，1 基闭区间）、`layer_indices`、`feature_ids`、`annotation_ids`、`operations`（`type` ∈ `keep` / `delete` / `insert` / `replace`，可带 `source_range` / `output_range`）、`geometry_refs`（`{kind,id}`）、`reason`。

有行号没坐标的事件只显示行区间，不画几何；旧 trace 的 hunk 仍可画 G1 X/Y。

### 稳定事件 ID

`delete_wipe/wipe`、`delete_wipe/marks`、`edge_band/edge`、`glue_block/groups`、`glue_block/emit`、`model_iface/merge`、`pass2/insert_bottom_glue`、`pass2/insert_disk_wipe`。管线步骤 ID 仍来自 `progress::STEPS`（`input` / `config` / … / `printtime`），不与事件 ID 混用。

## 阶段

| id | 含义 |
|---|---|
| `delete_wipe/wipe` | `delete_wipe` / `delete_wipe_continuous` 擦料删除；旧 id 为 `wipe` |
| `delete_wipe/marks` | `MICRO_LIFT` 等跳转标记插入；旧 id 为 `marks` |
| `model_iface/merge` | 熨烫路径与支撑面路径合并；旧 id 为 `merge` |
| `edge_band/edge` | 边缘带判定与 `;EDGE_RAISE/NORMAL` 插入；旧 id 为 `edge` |
| `glue_block/groups` | 涂胶段分组；旧 id 为 `groups` |
| `glue_block/emit` | 一个涂胶块的发射；旧 id 为 `emit` |
| `pass2/insert_bottom_glue` | 消费 pass1 底面涂胶条目并插入最终路径 |
| `pass2/insert_disk_wipe` | Phase 4 圆盘擦拭绘制段插入 |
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

## 内核工作台

lab 顶栏「内核」提供三种观察模式：

- 管线：L1，看输入 / Pass 1 / Pass 2 / 输出以及事件数量；
- 空间：L2，看 Pass 1 发现的特征、候选、排除与特殊标记；
- 追踪：L2，看注释从产生到被 Pass 2 消费，以及 keep / delete / insert / replace 操作。

点事件会按 `output_range` 定位 G-code 并高亮对应几何；点代码行或几何也会反查关联事件。只有行号没有坐标的事件不画几何，只显示行区间。

## 薄桥接与防漂移

Rust 是事件 schema、稳定事件 ID、步骤 ID 与操作类型的唯一真值源。`npm run gen:trace-types` 从 Rust 常量生成 `src/app/glueLab/traceTypes.generated.ts`；`npm run check:trace-contract` 校验生成物，`npm run check:web` 也会跑它。TS 侧只解析、索引、渲染，不重算算法事实。

报告页步骤名与 lab 管线共用 `src/app/postprocess/steps.ts` 派生的 `STEP_NAME_KEYS`；新增管线步骤只需改 Rust `progress::STEPS` 与 i18n 文案，不再让两处各写一张表。
