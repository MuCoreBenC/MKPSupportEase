# 涂胶组事务协议 v1

2026-12-06 定稿。目的：让后处理工具能从产物 G-code 直接读出涂胶分组，不依赖再次聚类，也不依赖人读注释。

## 1. 与现有标记的关系

产物里同时保留两类组标记：

```gcode
;MKP_STAGE: GlueGroup ; 涂胶组开始 1/1 段1-1 长度20.59
;MKP_GROUP_BEGIN v=1 id=1 occ=1 of=1 run=1-1 len=20.593 feed=4200.000 wait_ms=0
...（这一组的涂胶）
;MKP_STAGE: GlueGroupEnd ; 涂胶组结束 1
;MKP_GROUP_END v=1 id=1 occ=1
```

- `;MKP_STAGE: GlueGroup ...`：人读，保留旧格式兼容。
- `;MKP_GROUP_BEGIN/END`：机器读，事务协议 v1。
- 读取端只要看到 `;MKP_GROUP_BEGIN`，本块内忽略 `;MKP_STAGE` 的人读组标记，避免重复计数。

## 2. 语法

```gcode
;MKP_GROUP_BEGIN v=1 id=<id> occ=<n> of=<total> run=<start>-<end> len=<mm> feed=<mm/min> wait_ms=<n>
;MKP_GROUP_END v=1 id=<id> occ=<n>
```

字段：

| 字段 | 含义 |
|---|---|
| `v` | 协议版本。当前为 1；未知版本不参与解析。 |
| `id` | 逻辑组号，1 基。后处理按它归组。 |
| `occ` | 这一组在发射顺序中的第几次出现，1 基。 |
| `of` | 本层逻辑组总数。 |
| `run` | 本次事务覆盖的内核段范围，1 基，只用于排查。 |
| `len` | 逻辑组总长，mm。 |
| `feed` | 该组涂胶速度，mm/min。 |
| `wait_ms` | 组末等待，毫秒；0 表示不等待。 |

## 3. 为什么要 `occ`

内核不重排涂胶段的发射顺序。空间上属于同一组的段，可能被别的组插开：

```text
组1 → 组2 → 组3 → 组1 → 组4
```

此时协议会写：

```text
id=1 occ=1
id=2 occ=1
id=3 occ=1
id=1 occ=2
id=4 occ=1
```

读取端必须：

1. 按 G-code **行号顺序**读 BEGIN / END；
2. 每个 BEGIN/END 是一个物理事务区间；
3. 相同 `id` 的多个 `occ` 区间归并成一个逻辑组；
4. 不能按 `id` 排序后再分配段，否则会把中间段吞进错误的组。

## 4. 兼容性

- 旧产物只有 `;MKP_STAGE: GlueGroup`，没有 `;MKP_GROUP_BEGIN`：lab 继续按旧方式读，但没有 `occ` 保护。
- 新产物优先读 `;MKP_GROUP_BEGIN/END`，人读行只给眼睛看。
- 未知字段可直接忽略；改变字段含义必须递增 `v`。
- 该协议不进入 `mkp-marks.v1` 的 `;MKP_BEGIN/END` 配对体系，不参与 ev 重编号。

## 5. lab 诊断

lab 的「注释」档用状态机解析事务，并在层汇总里显示 `注释异常 N`，悬停 `title` 可看具体原因。当前诊断码：

- `begin-without-end`：BEGIN 没有闭合；
- `end-without-begin`：END 没有对应 BEGIN；
- `mismatched-end`：BEGIN/END 的 id 或 occ 不匹配；
- `duplicate-occ`：同一 `id:occ` 重复；
- `id-gap`：组号不连续；
- `of-mismatch`：`of` 与实到组数不一致；
- `length-mismatch`：注释长度与 lab 实算长度相差超过 0.5mm；
- `segment-outside-marks`：段不落在任何事务区间里。

诊断不往产物里写日志。产物里的注释本身就是审计记录；运行期的异常只在 lab 界面与开发单测里暴露。
