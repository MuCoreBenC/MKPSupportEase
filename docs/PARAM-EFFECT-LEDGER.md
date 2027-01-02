# 参数「填了不生效」台账

> 只记一件事：**参数表里对用户可见、但内核根本不读的那几个键**。
> 判据是 `crates/postprocess` 里有没有消费点（`ir/types.rs` 的声明不算）。
> 新接上一个就把它从这里划掉；新发现一个就补一行。

## 1. 已接上（本轮）

| 键 | 之前 | 现在 |
|---|---|---|
| `wiping.tower_extrude_ratio`（擦料塔挤出倍率） | 声明了没人读，每片被 `slice_h / 0.2` 顶掉 | `extrude_ratio = (片高 / 0.2) × 用户倍率`；模板走线、斜肋、外鞘三条出料路径一起乘（`pass2::tower_extrude_ratio`、`tower/rib.rs`、`tower/sheath.rs`） |
| `wiping.tower_custom_layer_height`（塔层高策略） | 声明了没人读，`fast` 档也按逐层跟随 | `min` = 逐层跟随；`max` / `auto` = 与 `fast` 同（0.7×喷嘴 粗打 + 临近涂胶层收口，见 `tower::plan::plan_converge`） |
| `wiping.tower_smooth_transition`（塔片平滑过渡，默认开） | —— | 打开且是合片档时走 `tower::plan::plan_smooth`：片高每片最多变 `0.15×喷嘴`（0.4 → 0.06），薄片前后都铺斜坡；关闭 = `plan_converge` 的老输出。**缺这一行（老预设）= 开**，与参数页显示的注册表默认同源 |
| `wiping.tower_no_sparse_layers`（擦料塔无稀疏层，默认关） | —— | 打开后 `pipeline` 在 pass1 后建 `compact_tower` 调度：只在换笔/涂胶层出塔片、塔顶按保留层层厚压缩，并跑独立紧凑塔净空（喷嘴/工具头/X 杆/上盖 + 按层模型）后按三档挪塔/停下；关闭走原 pass2 输出。**缺这一行（老预设）= 关** |
| `wiping.prime_mode` / `wiping.prime_trigger_height` / `wiping.prime_advance_layers`（润笔方式 / 触发高度 / 提前层数） | —— | 三选一「关闭 / 重复一段 / 塔上」；距上次涂胶累计高度达到阈值后在下一次涂胶润笔；塔上模式提前 N 层在十字塔 4 象限之一打准备垫（横竖交替、末两层加密），换笔后在垫上按蹭再空驶涂胶（`prime_plan`、`tower/pad`、`pass1/glue_block`、`pass2`） |

## 2. 明确不接（文案已自己说清）

| 键 | 为什么不动 |
|---|---|
| `wiping.sheath_wall_width`（护套壁宽） | `deprecated = true`，参数页按弃用规则只读；生成函数里是 `let _ =` |

> 原预留的 `wiping.tower_pen_wipe_mode` / `wiping.tower_pen_wipe_interval` 已删除，并入上面的润笔方式与触发高度。

## 3. 用户碰不到（注册表没登记，只在 TOML 里）

`gcode.wait_for_drying_command`、`safety.l803_leak_prevent`、`safety.unsafe_close`、
`safety.allow_proceed` —— 没有 registry 条目，界面不显示，只在手写配置里出现。

## 4. 曾经误判的一条（别再当死参数报）

`toolhead.prime_length`（「润笔路径长度」）**是活的**：
`crates/preset/src/build.rs` 把它拷进 `prime.length`，`postproc/pass1/glue_block.rs`
在读那个字段。它只是在 `postproc` 里不直接出现，别按字段名 grep 下结论。

## 5. 怎么重扫

按 IR 结构逐字段数消费点，排除 `ir/types.rs`（声明）与 `ir/defaults.rs`（兜底）：

```text
grep -o 'pub [a-z_]*:' crates/postprocess/src/ir/types.rs   # 字段清单
grep -rn '\.<字段>' crates/postprocess/src | grep -v ir/types.rs
```

零命中的进本台账；同时要确认 `crates/preset/src/build.rs` 没有把它拷进另一个
**有人读** 的字段（第 4 条就是这么误判的）。
