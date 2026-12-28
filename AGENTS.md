# AGENTS.md · 本仓铁律（AI 与人都要守）

# 高通过率与多 Agent 避坑规则 + 78~80 轮自动交接规则（Codex CLI / AGENTS.md）

用 Codex CLI 在 free.pirten.com 开发时，从分工到测试都遵守以下 6 条规则。长任务接近 78~80 轮时，自动写好 `HANDOFF.md` 并提醒用户开新会话。

## 高通过率与多 Agent 避坑硬规则（6 条）

1. **在同一会话里完成开发和验证**。每个独立会话都要完成真实的端到端编程任务，从改代码到跑测试。至少 2 轮用户对话，助手回复和工具调用合计至少 15 轮。单轮问答、只查一行或不用工具的短活并入主会话，不要单独开会话或刻意凑轮数。
2. **多 Agent 不重复派发**。并行时，每个会话负责独立的模块或子任务，范围互不重叠。不要把同一道题或完全相同的提示词发到多个会话反复跑。重复任务不计入通过奖励。
3. **不压缩上下文，不中途换模型**。关闭客户端的自动压缩，也不要手动压缩（`/compact`）。同一会话不要切到非本站模型继续开发。
4. **用官方编程客户端接入**。选用 Codex CLI、Claude Code、OpenCode 或 Cline。支持 Responses 的客户端请用 `/v1/responses`。新版 Codex 用户请在 `~/.codex/config.toml` 顶层设置 `approvals_reviewer = "user"`，改由用户审批，停用本站未开放的自动审批模型 `codex-auto-review`。
5. **保护密钥、凭据和私有代码**。提示词、命令行输出、日志、单元测试和交接文件中严禁出现真实 API Key、Token、PEM 私钥、个人敏感信息、公司私仓代码或公司和客户的保密资料。建议用 [隔离启动脚本](https://free.pirten.com/isolation)，只开放当前项目目录。
6. **提前交接，别误点撤回**。接近 78~80 轮或上下文接近 180K~200K tokens 时，按下方流程写好 `HANDOFF.md`，提醒用户开新会话，避开 100 次调用上限。在「我的质量」页，撤回标有「不重复计奖」的合格会话不影响通过率。撤回其他已通过或待定的会话会记为未通过，拉低通过率。

## 78~80 轮自动交接硬规则

为避免触发单会话 100 次调用上限或 250K 输入上下文上限（本站不启用上下文压缩），请在长任务中严格执行以下交接流程：

1. **主动计数与预警**：
   - 在连续开发与工具调用过程中，持续关注当前会话累计工具/助手轮次与上下文体积。
   - 正常阶段专注于端到端代码修改、命令验证与排查，无需提前打断任务。

2. **触发交接时机（满足任一条件即执行）**：
   - 当前会话助手/工具轮次达到 **78~80 轮**；
   - 或自估当前上下文输入已接近 **180K~200K tokens**（长日志、大文件较多时提前触发）。

3. **交接动作（写入 `HANDOFF.md` 后停下）**：
   - 立刻将当前进行中的最小改动收尾到可编译/可定位状态，不要在临近上限时开启新的大重构。
   - 在项目根目录创建或覆盖写入 `HANDOFF.md`，必须包含以下 5 节：
     1. **当前总目标与验收标准**（一句话说明最终要做成什么、怎么算通过）
     2. **已完成改动清单**（精确列出改过的文件路径、关键函数/符号与改动要点）
     3. **已运行验证与真实结果**（命令、通过项、当前仍存在的失败点与原样报错摘要）
     4. **未完成事项与下一步第一条指令**（按顺序写明新会话接手后立刻要做的 1~3 步）
     5. **关键约束与已排雷结论**（明确不能碰的边界、已经试过但行不通的方案）
   - 写完 `HANDOFF.md` 后，在回复中明确提醒用户：
     > 「当前会话已接近 80 轮安全交接点，我已把完整进度、文件清单与下一步指令写入 `HANDOFF.md`。请新开一个会话，首句直接发送：`阅读 HANDOFF.md 继续执行`，即可无缝续接。」

4. **新会话接手规则**：
   - 当用户要求阅读 `HANDOFF.md` 继续时，先完整读取 `HANDOFF.md` 与其中提到的关键文件，再从「下一步第一条指令」继续推进，不要重复做已完成的改动。
   - 全部任务验收完成后，可按需更新或清理 `HANDOFF.md`。


> 只写**约束**。每一步怎么做、命令参数、失败怎么恢复看 `docs/PRESET-WORKFLOW.md`；
> 动手顺序看 `docs/WORK-STRATEGY.md`。三份不许各维护一套规则。

## 1. 权威源在 `presets/`

- 参数唯一来源是 `presets/` 下的源 TOML（机型 / 参数 / 套餐 / 资产）。
- **唯一正式交付面是 `preset-data/production/delivery/`**（全部由单一生成器从 `presets/` 一次产出）。
- `crates/preset/assets/presets/` 与 `src-tauri/src/runtime/catalog.generated.json` 是同一次生成产出的随包产物。
- 旧 `presets/delivery/` 交付链已彻底退役（2026-12-18），不保留兼容投影。
- 可以直接改源 TOML，不必先开工作台；改完走 §2。
- 只改产物不改源 ⇒ 下次生成会覆盖。`presets diff` 能看出"产物与源不同源"。

## 1.2 资产库与数据空间联动

- 工作台「资产库」的唯一真源是 `presets/assets.toml` + `presets/assets/**`；它不是另一本账。
- 不许在资产目录自造文件：`presets/assets/**` 里的交付字节必须在 `assets.toml` 有条目，
  SHA / size 只能由字节生成，不许手填。`guides/source/**`、`.anno.json`、`.DS_Store`
  是保留源稿；引导图的压缩 / 渲染派生稿只能从已登记成品名派生。
- `assets.toml`、启用的 `machines/*.toml`、`bundles.toml` 一改，必须通过单一生成器
  重新生成正式的 `preset-data/production/delivery/{catalog,manifest,source}.json`、
  `mkp/presets/*.toml`、随包 `crates/preset/assets/presets/*.toml` 与
  `src-tauri/src/runtime/catalog.generated.json`；不许手工改交付目录和清单。
  交付空间只有 `production`：分支即隔离，不再有 development / testing 空间。
- **两条链路彻底分离**（2026-12-18）：
  - 普通预设同步 `npm run preset:sync`（默认预演零写入；`--confirm` 生成 → 只读数据/SHA 校验
    → 提交「已生成、未发布」快照 → 快进推送当前功能分支）。它**不得**调用 `presets publish`、
    **不得**修改 `preset-data/production/publish-tag.json`、不得建正式 Tag 或做正式发布审计。
  - 正式预设发布唯一入口 `npm run preset:publish`（默认预演零写入；`--confirm` 走正式发布事务：
    审计 → 写账本/Tag → 提交 → 快进推送当前功能分支；只允许功能分支，禁止 main / force）。
    它不是 `preset:sync` 的某个参数，两者脚本与执行链独立；正式 Tag 只由它 / `ship` 推进。
- 闸：`check-file-truth.mjs`、`check-data-spaces.mjs`、`check-artifact-boundary.mjs` 等只读检查；
  `scripts/hooks/pre-commit` 闸⑧只检查、不自动生成/修改产物。生成器失败或检查失败就停，
  不许自动改生成物凑绿。
- AI 改过预设源 TOML / 交付字节后，必须同笔生成、对齐发布凭据（工作台「更新发布凭据」或
  `presets generate`）、跑 `presets verify`；不许手改 `manifest.json`，也不许把
  「凭据失效」当成可发布的正常状态。

## 1.5 客户端存储

- **更新决策机械规则（2026-12-16 第三轮）**：普通更新与「移入回收站并更新」替换的边界只由 `runtime::preset_update_policy` 判定。用户改参数/备注/修改历史不触发替换；内容结构探针不兼容（未知字段/旧段名/类型不匹配/必需字段或 machine 头缺失/语法损坏/不支持的 schema_version）、旧目录布局、关键来源映射不完整才走替换；可修复管理元数据（下载时间、最近事务、客户端版本/构建类型、来源账备注、基线镜像、可恢复别名等）在普通更新时补齐，不因元数据缺失移入回收站；无法可信定位云端对应文件时提示无法定位，不按文件名猜测。旧版是否修改过只作替换框附加提醒；暂停跟随不自动认领/更新/改绑定。规则表见 `docs/PRESET-UPDATE-SPEC.md`。
- **预设生命周期（2026-12-16 定死）**：当前预设 = 唯一工作区；移入回收站 = 唯一保留区；永久删除只留删除记录（墓碑，仅元数据，无 TOML/参数）。**不引入“归档”区域，不做旧目录自动迁移、镜像重复实例自动合并或逻辑键自动修补**。旧版预设保留显示与云端关联；用户点击更新走「移入回收站并更新」替换流程（全新目录 / 全新 PID / 全新基线），或主动移入回收站后重新下载；参数对比统一支持当前预设、回收站（只读来源）与删除记录展示，用于找回旧参数。软件管理当前有效预设，用户决定旧预设去留。
- 云端原文只存一份：`<appDataDir>/content/<sha256>.toml`，同 SHA 多路径共享。
- 当前目录是一张索引：`run/delivery-index.json` 记 `path → 手上这一版的 sha`；换代只换索引。
- **换代顺序是死的**：先入库 → 再换目录 → 最后换索引 + 按引用清理。换目录前先用
  `content::ensure_referenced` 把旧索引仍引用的版本补进 `content/`；补不进就停在旧目录
  （`E_FS_CONTENT_001`）。不许出现"新目录已生效、旧版本已丢"。
- "内容已在"只在同一条线、同一代里算数：换源 / 换代后必须真实下载一次才记进索引。
- 用户文件的初始镜像在 `baseline-local/`，与云端内容仓库是两件事。
- 显式下载永远联网，失败报错、不复用旧内容；校验 SHA 后才允许去重。
- 删除进回收站 `recovery/<id>/`（文件 + 镜像 + 来源账），恢复不自动设为使用中，
  同步移除 `run/provenance.json` 那一条。
- 清理按引用：当前索引、`history[].sha256`、回收记录、待处理更新引用的 SHA 不删；
  30 天或 20 份先到先清。不许为了目录干净整批删基线。
- **稳定身份与属性**：唯一真源是 `run/preset-identities.json`（`runtime::identity`）——
  `pid_<uuid v7>` 不随内容哈希 / 更新变化；文件尾 `[mkp_source].identity_id` 是锚点。
  更新 / 改名 / 使用保持同一 ID；复制 / 导入生成新 ID；删除恢复原 ID。
- **兼容声明不再读下载流水的快照**：只认身份 `current_version.compatibility` 与当前版本
  的精确发布声明（`runtime::identity::current_compat`）；版本变化整套替换、同版本只补空，
  精确匹配不到保持 unknown。下载流水只作事务历史；旧 `compatibility` 字段不参与运行期判定。
- **`contentId`（含哈希）不再是稳定键**：行键 / 置顶 / 备注 / 用量 / 使用中 / 决定账认
  `identityId`，旧键经身份别名回退。
- **身份账不变量（2026-12-18）**：live 身份账里同一 `path` 只能有一条身份；任何 live 身份的
  `id` 不得出现在另一条身份的 `aliases.content_ids` 里。判据统一走 `resolve_path`（文件尾
  `identity_id` 锚点优先）；删除 / 重建按「路径 + 锚点」清掉绑定的全部身份（替换时保留新 ID），
  读本地列表时由 `reconcile_local_files → converge_identities` 收敛（影子并入锚点、清 pid 别名与死条目）。
- **更新状态三层独立**：版本发现（`UpdateState.none/available/blocked`）、兼容性判断（后端 `latestVersion/latestCompat/要求范围/lastCompatibleVersion`）、执行能力（`UpdateAction` 派生）互不替代；不得删除 `fallbackBlockedBy` 保护，不得用“不兼容”隐藏“有更新”。
- **下载/更新历史单一真源 = `PresetIdentity.transactions`**：每次成功下载/更新（含零项、部分更新）同原子事务追加；`download-records.json` 仅旧数据迁移且新流程停写；文件尾 download 戳仅来源凭据；`preset_events.json` 只记交付区事件；参数修改历史独立。详情“最近事务”读最新事务，“最初下载时间”只认最早 download 事务。

## 1.6 出厂值只属于工作台

- 注册表 / 目录里的 `default`、`baseValue`（版本覆盖时的基底值）是工作台的共用口径，
  里面可能是**占位零**。客户端不得接收、不得展示、不得拿它当「恢复默认值」的目标，
  也不得用它算「改了几项」。
- 「恢复默认值」只认 `baseline-local/`：**最近一次与云端某一版逐字节一致落盘的原样**。
  参数页底栏与「编辑文件」那颗读同一份字节，不是两套；部分采用、未保存的更新、
  手动编辑都不刷新它。
- 闸：`node scripts/check-no-factory-defaults.mjs`（已挂在 `npm run lint`）扫 `src/`，
  命中 `factoryByKey` / `factoryValue` / `baseValue` / `params.row.dt.package` 即红。

## 1.7 运行环境等价（Runtime Environment Equivalence）

**开发态不许替发布物兜底。** 能在开发环境跑通的业务流程，不得依赖发布环境不存在的
文件、目录、环境变量，或「有人记得调用」的初始化。

- **数据来源唯一，缺了就报错。** 机型 / 别名 / 禁区 / 校准档表只来自 `machine_dims::install`
  注入的那一份（发布物从随包 catalog 构，诊断 CLI 从 `--presets` 读，判据自己装）；
  用户数据在用户数据根；云端内容只在下载落盘之后。找不到就失败，**不许**换下一个来源。
- **库内不许有逃生链。** `machine_dims::tables()` 没装就 panic：不读 `MKPSE_PRESETS_DIR`，
  不按编译期路径回仓库找 `presets/`。`CARGO_MANIFEST_DIR` 只准出现在
  `include_str!/include_bytes!/build.rs` 与测试里，二进制运行时不得回头读仓库。
- **初始化是入口的必经步骤。** 进程入口先拿 `boot::Runtime`（`Runtime::initialize()`）再进业务；
  界面 / 钩子 / 以后的新角色共用这一套。凭据作为参数传进入口函数 —— 漏接线要是编译错误，
  不是运行到一半才发现表是空的。
- **开发态只多调试工具，不多业务能力。** 日志可以更详细、可以有热更新；数据来源与业务初始化
  必须与发布物相同。绿色版与安装版的数据根可以不同，但同一份数据不许两个入口读两个根。
- 验证分三层，别混：单元测试（业务逻辑）、发布形态探针（`npm run probe:release-hook`，
  真 exe + 无仓库 + 隔离数据根）、上面这些架构约束。**不靠"以后多测几遍"**。

## 2. 验证

- 本机目录代次用 `npm run check:local-catalog` 只读诊断；不要靠删用户数据证明下发成功。
- 正式目录生成后必须自检 revision、补齐发布版本并推到两端 main 分支（见 `docs/PRESET-WORKFLOW.md` §2a）。
- 双远端提交用 `npm run check:remotes` 只读核对；分歧就先对齐，不许 force push。

**检查触发规则唯一来源是 `scripts/lib/check-policy.mjs`**（Hook / `preset:sync` / `run.mjs` /
`ci-plan.mjs` 都消费它，别处不得再写第二套路径分类）：

- 按**本次实际变更**判定（暂存区 / pre-push 本次推送范围 `remote_sha..local_sha` / PR diff）；
  不许用 `origin/main...HEAD` 的分支累计历史决定检查范围。
- 日常流程（pre-commit / pre-push / `preset:sync`）只允许快速白名单：
  **不跑 `cargo test`、不调 `check:rust` / `check:web` / `check:full`、不碰 `presets publish`**。
- 全量测试只在显式 `npm run check:full`（唯一全量入口；`check:all` 已退役）与 CI 运行。
- 永久行为验收表（由 `scripts/check/check-policy.test.mjs` 与 `scripts/check-hook-policy.mjs`
  持续验证，改动必须让它们仍绿）：

| 修改内容 | 必须执行 | 不应该执行 |
| --- | --- | --- |
| 只改参数 / TOML | 生成、SHA、数据检查 | Rust 全量测试、正式发布 |
| 改预设生成逻辑 | 生成器测试、数据检查 | 软件完整发版 |
| 改 Rust 代码 | 相关 Rust 检查（fmt + 按 package 限定的 clippy） | 无条件重复全量测试 |
| 改前端代码 | 相关前端检查 | 无关 Rust 检查 / 测试 |
| PR 合并到 main | 完整集成检查 | — |
| 正式交付 | 版本、Tag、发布审计（仅显式入口） | — |

```text
presets check      # 结构 / 引用 / 交付约束
presets diff       # 盘上与"真生成会写成什么"的差异
presets generate   # 刷新交付产物（不推进发布序号 / Tag）
presets verify     # catalog / manifest / 账本 / SHA 一致性
npm run preset:sync            # 日常同步：生成 + 数据校验 + 普通提交推送（不写账本）
npm run preset:publish         # 正式发布：预演；--confirm 走正式发布事务
npm run check:full             # 显式全量（web + rust 含 cargo test）；日常流程不得调用
```

`diff` 有差异不算失败（退出码 0），但必须看过。

## 3. 发布元数据只能由命令产生

不许手改 `preset-data/production/delivery/catalog.json`、`manifest.json`、
`preset-data/production/publish-tag.json`，也不许伪造 `revision` / `catalogId`。
`catalog` / `manifest` 由单一生成器产生（普通同步 `preset:sync` 可提交生成未发布快照）；
`publish-tag.json` 只由正式发布事务 `preset:publish` 产生。

## 3.5 三层生成物不许顺手带上

```text
presets/…（唯一权威源）→ 单一生成器一次产出：
  preset-data/production/delivery/**（唯一正式交付面，客户端 bootstrap 读它）
  crates/preset/assets/presets/*（include_str! 随包）
  src-tauri/src/runtime/catalog.generated.json（随包 catalog）
```

- 测试时生成过、不想发 ⇒ `git restore`，别提交。
- 普通同步 `npm run preset:sync -- --confirm`（生成 → 数据校验 → 提交「生成未发布」快照 → 快进推送功能分支；交付与 `presets/` 源同批，`publish-tag.json` 不动）。
- 真要正式发布 ⇒ `npm run preset:publish -- --confirm`（生成 → 检查 → 目录与账本同一笔提交 → 快进推送功能分支）。
- 闸：`npm run check:artifacts`（pre-commit / pre-push 本次推送范围 + CI）。普通同步只有 `preset:sync` 一条路；正式预设发布只有 `preset:publish` 一条路；软件发版只有 `ship`。

## 4. 序号只由发布推进（参数类才占号）

| 动作 | 推进预设批次号 `preset-v…` |
|---|---|
| 改源 TOML / `presets generate` / `preset:sync` / `publish --dry-run` | 否 |
| `presets publish`（仅经 `npm run preset:publish -- --confirm`），本轮 **MKP 预设内容有变化**（参数类） | 是（+1，唯一一处） |
| `presets publish`，本轮只动 **资源类**（引导图 / 教程 / 资产 / 切片器配置等，MKP 预设字节没变） | 否（放行：刷新目录内容与发布戳，账本记一条资源修订摘要） |

机械分类只在 `workbench::app::release_state::derive` 派生（判据
`runtime::asset_release::mkp_content_changed`），发布事务 / 预演 / 审计 / 校验都读这一份；
资源类发布不分配新 `preset-v…`，客户端靠目录 `revision` 变化拿到新图/教程，预设行不出现更新。

"生成成功"≠"发布了"。`preset:sync` 只提交「已生成、未发布」快照，不推进发布身份；
不得因为检查通过、测试通过就升级为发布。

## 4.5 软件版本（客户端 `.app`）

**三阶段顺序是死的**（详见 [`docs/RELEASE-RUNBOOK.md`](docs/RELEASE-RUNBOOK.md)）：

| 阶段 | 做什么 | 改程序版本 | 写 `release.json` | 打 tag |
|---|---|---|---|---|
| A 开发与 PR | 改码 / 验证 / 同一 PR 反复修 / CI 全绿 / 合并 main | 否 | 否 | 否 |
| B 发布准备 | 所有代码 PR 合并后改号、构建两档产物、验版本与 SHA | 是 | 否 | **否** |
| C 正式发布 | 产物全部通过后，最后才打 tag → Release → 上传 → 写清单 | 否 | 是 | 是 |

- 程序版本文件在阶段 B 改；`release.json` 在阶段 C 根据**已上传的产物**写。两件事不许提前串台。
- 构建失败 → 停在阶段 B 回阶段 A 修码；不许因为“快编完了”先打 tag。

- 唯一真值是 `src-tauri/Cargo.toml` 的 `version`；`package.json` / `tauri.conf.json` /
  `Cargo.lock` 派生。`npm run version:check` 是闸。
- 版本号只有 `x.y.z` 与 `x.y.z-preview.N`（大小写归一成小写）。**没有 `-dev`。**
- 预览号只在**交付成功**后 +1；改代码、编译、打包都不动。`npm run version:ensure` 幂等，
  收敛到"下一个待交付的预览号"，发布后自动进下一版。
- **包里自报的号必须等于要发的号**。`APP_VERSION` 是编译期常量，改了号不重编包里还是旧号；
  发版内核构建后核对 `Info.plist`（`assert_artifact_speaks_version`），不等就停在"已构建"之前。
- 发版：`npm run ship -- --what preview|stable --confirm`。**只有一个入口**，
  它自己读远端状态（冻结源码 / 各平台暂存 / main 清单 / 正式 tag）决定下一步做什么，
  不需要人指定「首发还是补平台、从哪个 tag、读哪份清单」。

## 4.6 客户端与工作台不同名、不同兜

- 工作台那份配置的产物叫 `mkp-workbench`（`mainBinaryName`），客户端叫 `mkp-support-ease`。
  两档 cargo 产物目录分开：客户端 `target/`，工作台 `target-workbench/`。
- **目录由 feature 决定，不由心情决定**：任何 `--features workbench` 的 cargo 命令——
  包括手敲的 `cargo test … --features workbench`、IDE 里点单条测试——产物一律进
  `target-workbench/`（走 `npm run presets` / `preview:*` / `ship`，或设 `CARGO_TARGET_DIR`）。
  唯一出处是 `scripts/target-dirs.mjs`；`cargo-workbench.mjs` 是它的 cargo 入口。
- 判据：跑完工作台档命令，`target/debug/deps/libmkp_support_ease_lib-*.rlib` 的 mtime 不变。
  变了说明有人绕过了上面那条，理由与现场见 `docs/ARCHITECTURE.md` §11。
- **`[profile.dev] incremental = false` 不许开回来**：开着会让某个刚改过的 crate 留下自相矛盾的
  目标文件，报 `ld: symbol(s) not found` + 缺 `_anon.*.llvm.<id>`，只有 `cargo clean -p` 能解。
  机理与判据见 `docs/ARCHITECTURE.md` §11.2。
- 不许绕过 `npm run tauri:workbench:build` 手敲
  `tauri build --config src-tauri/tauri.workbench.conf.json`：工作台配置的 `app.windows`
  是空数组，那颗二进制装上去进程起得来、没有窗。
- `npm run tauri -- build` 开跑前两道闸：盘上 `target/release/mkp-support-ease` 带工作台标记
  ⇒ 拒；工作区脏（`version.toml` 与四个派生文件除外）⇒ 拒。要发出去的包必须对应一个提交；
  版本号源与派生同进同出，其余源码一律要干净。

## 5. 发布前与发布时

- 发布只 stage 白名单路径；无关改动不许混进来。
- 先 `npm run preset:publish`（默认预演：检查 + 差异 + 远端状态，零写入），把结果给人看，
  **等明确授权**再 `--confirm`。
- 失败保留现场，按 `docs/PRESET-WORKFLOW.md` 处理；不许为"让它过去"而放宽闸门、改测试、
  手工补元数据。

## 5.5 真发布必须先问人

**未获当次明确许可，不得执行任何真发布。** 早先的授权、"检查全绿"都不算，每趟都要新问。

| | 做什么 | tag | 安装包 | 写 `release.json` |
|---|---|---|---|---|
| **数据发布** `npm run preset:publish` | 预设目录换代、发布身份/账本 | 否 | 否 | 否 |
| **软件发版** `npm run ship` | 冻结源码 → 多平台构建 → 暂存 → 清单 PR → **最后封版打 tag** | 是（封版时） | 是 | 是 |

- 代码里的确认位：`TxOptions.confirmed` / `ReleaseOptions.confirmed` 默认 `false`，
  缺它内核零副作用拒绝；CLI 必须 `--confirm`；工作台**不再有发布入口**（只读状态）。
- **正式 tag 是最后一步**：清单 PR 合并、六条判据全过之后才创建。它指向**冻结源码**
  （main 的祖先），不是 main 的 tip。
- 想看会做什么用 `--dry-run`（零写入，不用问）；看状态用 `--check`。
- **发哪一档由人指定**：只跑 `npm run ship -- --what local|preview|stable|presets`，
  `--what` 取自人当次那句话，AI 不许自己判断。
- **发版前先跑一次只读探针**：`npm run ship -- --probe` 核对「Gitee 缺 Release 回 200+null /
  GitHub 草稿按 tag 找得到 / 两边资产身份字段齐全」；它零写入，不对就停。
- **判据分三层**：纯函数（状态派生 / 清单 / 封版六条）、演练矩阵（`release::rehearsal`，内存假远端
  + 假 CI，覆盖冻结 / 补平台 / 中断续跑 / 换机 / 幂等 / 失败）、只读探针。**不给第三方 API 写全量
  契约测试** —— 通用行为由真实发布那一次覆盖；事实清单见 `docs/RELEASE-CONTRACT.md`。
- **状态从远端现读**：Gitee 暂存/正式资产、GitHub 草稿/正式资产、main 上的清单、正式 tag。
  本地 journal 只记过程，不是判据。换一台机器、上一趟被打断，都是「再跑一次同一条命令」。
- **同一版本多平台不再是特殊流程**：平台表里谁没齐就补谁；不再有 Append / InfoOnly /
  Taken 三个分支，也没有「打过的 tag 只能只读诊断」那条规矩（正式 tag 只有封版一次）。

### 5.6 建 PR 只走 `npm run pr`

不许直接 `gh pr create`。**目标协议**（见 `docs/RELEASE-RUNBOOK.md` §1）：

- 一个任务一个分支一个 PR；后续修复推原分支，重复执行只更新同一个 PR（幂等）。
- **PR 标题是 PR 自己的属性**：`--title` 显式给 > 分支最早提交 > 分支名；
  要改就 `gh pr edit`，不许因为最新提交标题变了关旧开新。
- 合并前必须 CI 全绿；squash 合并后核对 main 的提交与 PR 记录。
- 进号分支（`chore/next-preview-*`、`chore/version-*`、`chore/next-dev-version`）不建 PR。

`scripts/pr.mjs` 已按本节实现；判据自检在 `node scripts/check-pr.mjs`。

## 5.7 发布索引与多设备合并（铁律）

- 发布索引的**唯一真源**是 `preset-data/production/release-index.jsonl`（管理台账，与 `publish-tag.json` 同层，不进 `delivery/`、客户端不直接读取）；`preset-data/production/delivery/catalog.json` 里的 `assetReleases` 是由单一派生函数从 jsonl 生成的**交付投影**（客户端协议不变）。
- **jsonl 只追加**：每批发布一行（`schema/kind/tag?/publishedAt/commitSha/releases`）；已有行不删不改；git 冲突时两侧新增行**全部保留**（不得取边、不得删行）。同一组行无论物理行顺序如何，派生出的 `assetReleases` 必须逐字节相同；同身份不同 SHA 直接报 `E_RELEASE_INDEX_CONFLICT_001`。
- **写权限只归正式发布事务与恢复工具**：追加 jsonl 行 + 写 `catalog.json` + 写账本必须同笔提交（`presets publish` / `npm run preset:publish -- --confirm`）；`generate` / `preset:sync` 只读 jsonl 并派生 catalog，绝不写 jsonl；恢复只允许 `presets rebuild-index --confirm` 写 jsonl，随后必须 `presets generate`。
- **只增不减**：已有 `(tag, assetKey)` 身份不得消失、其 `sha256` 不得改、状态只允许 `Active → Withdrawn`；账本 `entries` 不减、`latestTag` 与 `publishSerial` 不回退；jsonl 中带批次 Tag 的参数行必须已记入账本 `entries`。
- **坏状态必须当场红**：账本记过历史而 jsonl 缺失/为空/解析失败/冲突 ⇒ 生成 `E_RELEASE_INDEX_LOST_001`、发布 `E_PUBLISH_INDEX_LOST_002`；发布定稿后比发布前少/改 SHA ⇒ `E_PUBLISH_INDEX_LOST_003`；`catalog.assetReleases` 与 jsonl 派生不一致 ⇒ `E_RELEASE_INDEX_LOST_001`。`presets verify` / `presets check`、pre-commit / pre-push / `preset:sync` / CI 发布闸跑同一张判据表（Rust `release_index*.rs` 与 `scripts/check-preset-release.mjs` 镜像）：索引文件可解析 / 索引文件无冲突 / 索引派生一致 / 索引批次 Tag 已入账 / 索引文件相对基线不收缩 / 索引覆盖已发布快照 / 索引与历史无 SHA 冲突 / 账本不自减 / 改动须经发布或合法恢复。
- **只走工具恢复**：`presets rebuild-index --check` → `--confirm`（写 jsonl，不改 catalog/账本/时间戳）→ `presets generate`（派生 catalog 并重算 revision）。首选账本摘要定位的最新已发布目录快照，找不到再回退 jsonl/catalog 历史并集；`historyOnly` 只报告不自动并入。禁止手贴/手改 catalog 的 `assetReleases` 或 jsonl。
- **生成物冲突**按 `docs/GIT-WORKFLOW.md` §4d 处理：保留两侧 jsonl 行 → `rebuild-index --check` → `generate` → 三条自检。
- **同一分支不并行发布**：固定一台发布机跑 `preset:publish` 或一台设备独占工作区；另一台设备接手前先 `git fetch` + `rebase`；有未提交改动不许 `pull`/`rebase`。
- 诊断口径：`presets rebuild-index --check` 报来源摘要/提交、`jsonl` 行数与派生条数、缺失摘要、`historyOnly`；`node scripts/check-preset-release.mjs` 报具体判据与差异，全绿才算可提交。

## 6. 判定口径

```text
catalogId      → 是不是同一条发布线（本程序的 support-ease，不是任何厂商官方目录；
                 跨镜像共享：GitHub ↔ Gitee 换 host 不算换线）
ref（分支）     → 能不能比较：换分支各数各的号（判 elsewhere）
publishSerial  → 发布有没有往前走（单调，回滚也 +1）
文件 SHA-256   → 这一份内容一不一样
```

- 唯一实现 `runtime::local::based_on`；前端只摊开结论，不重算。
- `publishedAt` 与 `history[].at` 只做展示，不决定方向。
- 缺 `catalogId` / `publishSerial` / **来源身份** ⇒ 判 `unverified`：不声称有新版、不给更新按钮。
  来源记录为空时不许退回"只按 publishSerial 判"。
- **下载 ≠ 接受版本**，不许因为"点过下载"就建立基线。
- 来源身份在**下载落盘那一刻**写进文件尾部 `[mkp_source]`；复用缓存时不写。
  运行索引另记在 `run/provenance.json`（`catalogId/serial/revision/publishedAt`）。
- 界面上两个时间并排、各说一件事：「云端发布时刻」= 这一代目录实际发布的时刻（不代表内容变过）；
  「来源版本时间」= `history[].at`。缺记录各写「未知」，不许互相顶替，也不许拿 mtime 顶。

## 6.5 跑的是哪一版

- 判据只有一个：**读二进制里的构建指纹**。禁止说"你是不是没重新编译"。
- 工作台：`./target-workbench/debug/presets build`；客户端：启动日志第一行。
  输出 `档位 · 提交 · 编译于 …` —— `编译于` 是主程序 exe 的 mtime。
- **算不算重编只看 exe 的 mtime 变没变**；`Compiling …` / `Building [====]` 都不算。
- 两个 dev 入口（`tauri-dev.mjs` / `tauri-workbench.mjs`）开跑前打同样三行：
  `本次启动` / `这次要跑` / `✔ 编译完`，实现共用 `scripts/build-stamp.mjs`。
- 客户端产物在仓库根 `target/`，不是 `src-tauri/target/`（后者是死目录，别拿错）。
- 工作台 dev 带 `--no-watch`：改 Rust 必须手动重启。

## 6.6 状态行为先改表

```text
docs/PRESET-UPDATE-SPEC.md   「动作 × 决定 → 状态」的唯一规格
```

- 改徽章、按钮、判定档之前**先改表**；表里每一行都要能在
  `src/app/presets/presetTree.test.ts` 或 `src-tauri/src/ipc/param_sync.rs` 的测试里找到。
- 状态只有两个出口：后端 `runtime::local::based_on`、前端 `updateStatusOf`。
  别处再判一套就算违约。
- 「不勾 = 没表态」不成立：一次「应用」交回**全部**待处理项，没勾的是 `hold`（保持原值），
  这一版就此结清，行上不许再挂「有新版本」。

## 7. 收工口径

达成 / 未达成 · 台账几条 · 下一步。

## 8. AI 怎么干活

### 8.1 缺字段就报错，不许兜底

少一个必填字段就报错，并附上读到的原件。不许拿默认值圆过去 —— 缺字段本身就是信息。
反例：`version` 读不到退回 `package.json`、`size` 读不到写 0、`channel` 认不出当正式版。

### 8.2 测试只跑改动相关的；全量要先问

- 日常提交 / 推送 / 预设同步只跑快速白名单（由 `scripts/lib/check-policy.mjs` 决定）：
  改 TOML 跑数据检查、改 Rust 只跑 fmt + 按 package 限定的 clippy、改前端跑相关前端检查。
  不许把 `cargo test` / `check:rust` / `check:web` / `check:full` 加回 Hook 或普通脚本。
- 全量测试只在显式 `npm run check:full` 或 CI 运行；AI 不得在普通流程自调 `check:full`。
  跑全量**先问**，并说清为什么非全量不可；跑完贴数字（`753 + 1271`），不要只说"绿了"。
- 定向验证仍可直接跑对应模块的 `cargo test <模块>`、改到的文件的 eslint / tsc、相关 vitest；
  不得为了通过检查临时修改 Hook、跳过检查或删除失败记录。
- 版本 / 发布 / 更新链的改动、交付前最后一次，按 §2 走全量。

### 8.3 临时文件放 `.scratch/`

探针、日志、截图一律放仓库根 `.scratch/`（git 忽略）。做完主动问要不要删；
不往 `src/`、`scripts/`、`docs/` 里放。

### 8.5 说「测试三个编译」就走 SOP

用户说「测试三个编译」「编三个让我试试」，按 [`docs/SOP-BUILD-THREE.md`](docs/SOP-BUILD-THREE.md) 执行：
**起点往后三个**、只出 `.app`、编完版本号停在起点。起点优先用用户说的号，没说才读 `version.toml`。
不要反问「是不是 dev/安装/绿色三种」，也不要从当前版本往前推。

### 8.4 注释只写现状，不写历史

注释答"现在为什么是这样"，不写"以前怎样、哪天谁改的、作者当时说了什么"。
历史在 `git log -p`。判据名与错误文案同理。

### 8.6 问题定位纪律（截图 / 圈选 / 文字）

用户用截图、圈选或一句现象指出问题时，**先定位对象、再动手**。按
[`docs/BUG-INTAKE.md`](docs/BUG-INTAKE.md) 走，不靠猜：

1. **先对象**：`data-debug-id` → `docs/DEBUG-IDS.md` → 组件 / 页面 / 功能；找不到标识就不猜组件。
   新的主链路控件补 `data-debug-id` 后重跑 `npm run debug-ids`（闸在 `npm run lint`）。
2. **先出五段再改码**：`对象 / 功能 / 代码入口 / 已证实证据 / 未知`。
   证据不足时**不得自行认定原因，也不得直接开始修改**；只出理解报告，等作者确认范围。
3. **三层分开**：已证实事实 / 合理推测 / 未知。每条判断要能追到具体证据（`opId` / `traceId` /
   文件路径 + SHA / 文档章节 / 日志行）；推测不许写成事实。
4. **缺日志 ≠ 函数没执行**：`ui.log` 没那一行，可能没走到、也可能写失败或滚掉了。
   必须用其他证据交叉验证：文件 SHA、文件尾 `[mkp_source]`、`run/provenance.json`、
   `run/download-records.json`、`run/download-tx/`、`run/app-state.json` 与源码分支。
   `op.stage` 里明写 `result=skipped` + `reason` 的才是「明确没走那条分支」。
5. **不为单个 Bug 造专用日志**：阶段记录写进现有 `ui.log` 流（`op.start` / `op.stage` /
   `op.end`），不改业务行为、不新建持久账本。

## 9. 界面文字

**文字是布局的补丁。** 判据只有一句：删掉它，用户会不会做错？不会就删。
写法细则与四语术语表见 `docs/COPY-STYLE.md`。

### 9.1 三条铁律

1. **一处只说一次**：行状态、详情、提示条说同一件事 ⇒ 只留用户做决定时看的那一处。
2. **说明只讲后果，不讲机制**：「删了会回到未下载、可以重新下载」是后果；
   「云端那份一直留着」「BBS 已同步到账号云端」是机制，只允许进折叠区或 tooltip。
3. **布局优先**：能用位置、分组、对齐说清的关系，不写句子。
   页脚枚举右键菜单、控件旁边堆小字，都是布局欠账 —— 记去布局轮，别拿文案补。

### 9.2 硬指标

| 位置 | 上限 |
| --- | --- |
| 主按钮 / 动作 | 4 字 |
| 列表状态词 | 8 字 |
| 行内副标题 | 12 字 |
| 成组的说明句 | 30 字（1 句） |
| 提示条 | 40 字（1 行） |
| 确认框正文 | 2 句 / 60 字 |
| tooltip | 50 字，只答「点了会怎样」 |

### 9.3 禁写

- **同义小字**：标签已经写「更新渠道」，旁边不再写「选择更新的发布渠道」。
  小字只留**后果**（切换后要点一次「检查更新」）或**单位/范围**。
- **破折号补解释**：`刷新云端目录 —— 只换目录，不下载任何预设`
- **括号补丁**：`（云端那份一直留着，不会丢什么）`
- **字段名当句子**：判定 / 基线 / 发布序号 / 补齐字段 / 来源发布线
- **元话术与安抚**：如实、不冒充、不会丢什么、一个字都没动、请耐心等待
- **同一句在行、详情、提示条各来一遍**

### 9.4 拦截

`npm run check:copy` 只查**描述位**（键以 `.note/.hint/.tip/.title/.desc/.subtitle` 结尾），
五条机械规则：破折号、括号补丁、超 40 字、安抚话术、内部说法。
已挂进 `npm run lint`，CI 的 lint 那一步就是它。

- 自己新写 / 改写的文案触发它 ⇒ 按 `docs/COPY-STYLE.md` 改。
- `scripts/copy-baseline.json` 是**欠账清单**，现在是空的。往里加一条等于给自己发白名单；
  只有存量确实这次不改时才 `node scripts/check-copy.mjs --update`，修好后重跑让它消失。

### 9.5 悬停提示

**要不要有**看 `docs/TOOLTIP-RULES.md`：只允许五类（图标名 / 截断值 / 点不了的原因 /
危险动作的后果 / 快捷键），外加设置页的 `?` 圆圈。屏幕上已经写着的同义复述一律不写。

`TipLayer` 已经在运行时挡住"说了的不弹"（同一句、且那行没被截断 ⇒ 不弹），
所以别拿"怕重复"当理由删掉图标按钮的 `data-tip` —— 那也是它的读屏名。

