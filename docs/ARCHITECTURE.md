# SupportEase 工程约束

> **这份文档管工程：**Tauri 结构、两层数据根、IPC 契约、trace、原子写、权限边界。
> **数据与文件的四层归属是根规则：**`docs/DATA-ARCHITECTURE.md`——本文 §4 的两根是第③层的内部结构。
> **产品行为查另一份：**`docs/PRESET-PRODUCT-RULES.md`（本地 / 云端 / 下载 / 更新 / 修改 / SHA / 归档 / 状态流转）。
> git 纪律与发版流程见 `docs/GIT-WORKFLOW.md`。间距与动画原则见 `docs/DESIGN-SPACING.md`，上游 3D 资产契约见 `docs/3D-ASSET-CONTRACT.md`。
> **版本身份与文件命名规范见本文 §10** —— 工作台、构建器、发布器、消费端共用那一套。
>
> **现状段 2026-10-02 刷新**（§1 / §3 / §4 / §6 / §9 / §10.5）：第一圈写的"五个 command /
> 四页占位 / 云端未开始"已经全部过期 —— 工程纪律一条没变，变的是跑到了哪一步。
> **§3 的目录树 2026-10-30 再核一遍**（六页、后处理钩子、runtime / ipc 的新模块）；
> 其余各节的"现状"若与代码对不上，以 `HANDOFF.md` §2.4 与 `docs/DOC-INDEX.md` 为准 ——
> `docs/PROJECT-AUDIT.md` 是 2026-10-02 的快照，只当历史看。

---

## 1. 这是什么

MKP 支撑辅助的桌面端：选机型 → 确认偏移 → 校准 Z / XY → 打测试件，外加预设管理与后处理报告。
离线工具，不联机控制打印机（**唯一的出站网络是"检查更新 / 下载"**，见 `docs/DATA-ARCHITECTURE.md` §2 问题 7）。

技术栈：Tauri 2 + React 18 + TypeScript + Vite，Rust 侧负责文件系统与云端交付管道
（Catalog / Source / Delivery 一个世界）。

**两个入口同一套源码**：客户端（`index.html`）与工作台（`workbench.html`，开发工具，
`--mode workbench` 或 `BUILD_WORKBENCH=1` 才进构建，`check:bundle` 盯着它不进客户端安装包）。

## 2. 命名分层

四个名字刻意解耦，改其中一个不动其他三个：

| 层 | 值 | 谁看得见 |
| --- | --- | --- |
| 产品名 / 窗口标题 | `SupportEase` | 用户 |
| bundle identifier | `SupportEase`（工作台 `SupportEase-Workbench`） | 系统（决定数据目录位置，**改它等于换一个新应用**） |
| 仓库名 | `MKPSupportEase` | 开发 |
| npm 包名 / crate 名 | `mkp-support-ease` | 工具链（必须小写） |

## 3. 目录结构

```text
src/                      前端
├── api/                  与后端之间唯一的约定
│   ├── contract.ts       契约：MkpApi + 全部 DTO 类型 + AppError
│   ├── mock.ts           ／ mockServer/：浏览器里跑的假后端（真机上整个不再被引用）
│   ├── bridge.ts         Tauri 实现：把契约映射到 invoke（命名两套只在这一处翻译）
│   └── index.ts          运行时探测走哪一份（`__TAURI_INTERNALS__`，不是构建期 DEV）
├── app/                  客户端界面（六页：首页 / 预设 / 校准 / 工艺 / 报告 / 设置）
│   ├── App.tsx           根组件：页签 + 页面槽（切页只切 data-hidden，不卸载）
│   ├── home/ presets/ calib/ bbs/ report/ settings/  真页面（数据一律经 src/api）
│   ├── params/ presets 行右键进去的那一屏（不再是独立页签）
│   ├── import/ notify/ state/ store/ dev/           跨页的东西：导入 / 通知 / 底账 / 预览
│   ├── components/ ui/ shared/ constants/           共用件 / 通用控件 / 界面结构数据
│   └── assets/           界面展示素材（品牌 logo / 机型整机图 / 测试模型合影）
├── workbench/            工作台（开发工具；只进 workbench 构建，判据 1 盯着）
├── hooks/                useDensity（密度档）/ usePlatform / useWindowSize
├── i18n/                 前端文案字典（zh-CN / en；闸门 `check:i18n`）
├── calib/                标定板的生成产物（.generated.ts，别手改）
├── styles/               tokens.css + global.css
└── main.tsx              入口（`index.html` 客户端 / `workbench.html` 工作台）

src-tauri/                Rust 侧
├── src/error.rs          AppError / ErrorCode
├── src/obs/tracing.rs    trace id + 按天滚动日志（钩子单开 `hook.log.*`）
├── src/fsx/paths.rs      两层数据根 + 防穿越
├── src/fsx/atomic.rs     唯一的写盘出口
├── src/runtime/          数据世界：catalog / delivery / content / delivery_index / net / source /
│                         state / release / local / lineage / recovery / usage / postproc_prefs
├── src/ipc/              命令面：mod（校准三件）/ presets / local / catalog / import / report / recovery …
├── src/hook*.rs          后处理钩子（`--Toml/--Gcode` 那一趟）+ 钩子与界面的通道
├── src/archive.rs        执行归档五件套（原件/产物/meta/内核源码快照/涂胶诊断；报告页读 meta）
├── src/kernel_snapshot.rs 编译期内核源码快照（build.rs 嵌入；运行时只写出与校验，不读仓库）
├── src/workbench/        工作台后端（生成 / 发布闸 / 沙箱）；`bin/presets.rs` 与它同一段代码
├── clippy.toml           禁用直接写盘的方法
└── capabilities/         权限（core:default + dialog:allow-open 一条）
```

**六页都已接真数据**（报告页读 `gcode_history/…/_meta.json`，设置页读写 AppState）——
落地现状的全景以 `HANDOFF.md` §2.4 与 `docs/DOC-INDEX.md` 为准，`PROJECT-AUDIT.md` 是
2026-10-02 的快照。

## 4. 两层数据根

| 根 | 位置 | 放什么 | 子目录 |
| --- | --- | --- | --- |
| Internal | `appDataDir()` | 程序管理的：说明书（catalog）、下载原件、归档、索引、日志、运行状态 | `catalog.json · mkp/ archive/ index/ logs/ run/` |
| User | `<appDataDir>/user`（2026-10-05 由 `documentDir()/SupportEase` 搬来，见 `fsx::paths` 模块头） | 用户自己要看要拷的：预设副本、导出、报告 | `presets-mine/ exports/ reports/` |

**两棵树的每一格归属与流动是总纲的事**（`docs/DATA-ARCHITECTURE.md` §1③ 是白名单）——
给第③层新增任何子目录，**先改那份文档**，再写代码。

（`exports/` 里的形状：**导出一次 = 一个 `<基名>/`**，里面是三件套
`<基名>_original.gcode` / `<基名>.gcode` / `<基名>_meta.json`（`<基名>` =
`<模型名 或 归档名>_<切片时刻>`）。2026-11-03 起导出框信息页多一颗「导出时启用压缩」：
开着（默认）就只落**一个** `<基名>.zip`，里面还是那三份、原字节不重新编码。
2026-10-11 报告页「导出执行报告」落地，口径与三道闸写在 `src-tauri/src/ipc/report.rs`
模块头 —— 那一处也是**全仓唯一往数据根以外写盘**的地方（"交到用户手里"这件事只能写
用户当场点名的绝对路径）。

**为什么不都放 Documents**：macOS 开了「桌面与文档」iCloud 同步后，Documents 里的文件会被驱逐成
占位 stub —— 读出来内容不对，会把 Preset 的 SHA 失效判定变成误报。程序管理的数据不能放在
一个会被系统悄悄搬走的地方。

两个根在启动时 `create_dir_all` 建齐；建不出来**不阻断启动**，只打 warn 并把路径写进日志。

### 防穿越

所有相对路径都必须经过 `fsx::paths::resolve`，三道判据缺一不可：

1. 拒绝绝对路径；
2. 拒绝 `..` 等非普通分量；
3. 拼完之后用**规范化后的真实路径**再确认仍在根内 —— 符号链接指向根外时前两条都看不出来。

越界一律 `PERMISSION_DENIED`。目标文件还不存在是正常情况（第一次写），不判越界。

## 5. 唯一的写盘出口

`fsx::atomic::atomic_write`：同目录临时文件 → 写 → `sync_all` → `persist`（同分区 rename，
POSIX 原子）→ fsync 父目录。任何一步失败，目标文件都还是旧的那一份。

直接 `std::fs::write` 的问题不是不优雅，而是**它先把目标文件截断成 0 字节再写** ——
中途崩溃，用户的预设不是回到旧版本，是变成空文件。

这条纪律由 `clippy.toml` 的 `disallowed-methods` 强制：`std::fs::write` /
`std::fs::File::create` / `tokio::fs::write` 全仓禁用，唯一的洞是 `fsx/atomic.rs` 顶上的
`#[allow(clippy::disallowed_methods)]`。CI 的 `rust` job 跑 `cargo clippy -- -D warnings`，
所以这道拦截在每个 PR 上都生效（已实测：在 `ipc/` 里写一行 `std::fs::write` 会让 clippy 报错）。

## 6. IPC 契约

**契约是 `src/api/contract.ts` 的 `MkpApi`（约 40 个方法），Rust 侧按域分在 `src-tauri/src/ipc/`：**

| 域 | Rust 文件 | 覆盖 |
| --- | --- | --- |
| 校准两件 | `ipc/mod.rs` | `get_calib_models`（静态清单）/ `open_model`（只记日志，未实现下载与打开）。（`save_offsets` 2026-10-08 退役 —— 校准值随用户工作副本走，见下面「用户线」那一格） |
| 预设读 | `ipc/presets.rs` | 机型 / 版本 / 文件 / 菜单 / 参数元信息与取值（DTO 构建只吃 catalog） |
| 用户线 | `ipc/mine.rs` | 列 / 读正文 / 编辑四条（草稿）/ 写回 / 改名 / 删除 / 导入 / **在文件管理器里显示**；**另存为我的预设**（`copy_official_as_mine` → `mine::save_official_as_new`）与**校准写回**（`save_preset_calibration`）也在这条线上 |
| 目录与下载 | `ipc/catalog.rs` | 运行时 catalog / 下载区与归档读 / 使用中指针 / 应用 / 数据源地址 / 检查与更新远端 |

命名两套、映射只在 `bridge.ts` 一处：TS 侧 camelCase，Rust 侧 snake_case。
**注册必须两份清单同步**（`lib.rs` 两个 `generate_handler!`，客户端 / 工作台各一份，
两份里客户端那条一字不差）。

**前端永不碰文件系统。** `capabilities/default.json` 里只有 `core:default` + `dialog:allow-open`
一条（通用导入入口的"选择文件"）。**在文件管理器里显示**（第十三层）走 `tauri-plugin-opener`，
但**只在 Rust 侧自己的命令体里调** —— 前端够不着插件命令面，所以不需要给它开 capability。
将来若真要用 `plugin-fs`，按命令加，并把 scope 限到两个数据根。

**插件两端版本必须对齐（major/minor）**：Rust crate（`tauri-plugin-dialog = "2.8"`）与
npm 包（`@tauri-apps/plugin-dialog@2.8.1`）错档时，`tauri dev` 会直接报
"version mismatched Tauri packages"（2026-10-02 踩过：crate 停在 2.7.3 / npm 在 2.8.1）——
**升级时两端成对升**，crate 侧用 `cargo update -p <plugin> --precise <ver>` 落进锁文件。
只在 Rust 侧调的插件（如 opener）没有 npm 对包，不受这条约束。

### 走 mock 还是走 Rust

`src/api/index.ts` 的判据是**运行时探测** `'__TAURI_INTERNALS__' in window`，
不是构建期的 `import.meta.env.DEV`。区别很实际：`npm run tauri dev` 是 dev 构建且跑在原生窗口里 ——
按 DEV 判会走 mock，于是整个开发期都碰不到真实链路，等打包那一刻才第一次接通，那时候的问题最难查。

浏览器直接开 5321 时探测不到 → 走 mock，调试路径不丢。

## 7. 错误与 trace

`AppError { code, message, traceId, detail? }`，八个 code：`NOT_FOUND` /
`PERMISSION_DENIED` / `INVALID_ARGUMENT` / `CORRUPTED` / `SHA_MISMATCH` / `IO` /
`NOT_IMPLEMENTED` / `INTERNAL`。

- `message` 是能直接显示的中文；技术细节（io error 原文、路径）进 `detail`；
- `traceId` 由 command 包装层生成（uuid v7），同时进 `info_span!` 与错误对象 —— 界面上显示的那个
  id 与日志里的是同一个值，按 id 能把一次调用的全过程捞出来；
- 前端 `bridge.ts` 的 `normalizeError` 兜住三类"不长这样"的 reject（command 没注册、
  参数反序列化失败、panic）：一律 `INTERNAL` / `NOT_IMPLEMENTED` + `traceId: '-'`，原值进 `detail`。
  `-` 的含义是"这条错误没经过 Rust 的包装层，日志里查不到"。

Rust 侧的字段名与 TS 那份靠 `error.rs` 里的单元测试钉住 —— 两份声明之间没有编译器。

日志：`tracing` + `tracing-appender` 按天滚动，写进 `internal_root/logs/`；dev 下同时输出 stderr。
日志目录不可用时退到只写 stderr，**不阻断启动**。用 `SUPPORTEASE_LOG` 环境变量调级别。

**两条流**（2026-10-11 起）：界面那个常驻进程写 `supportease.log.<日期>`；**后处理**（切片器
拉起的那一次进程）写 `hook.log.<日期>` —— 读者与量级都不同（而且钩子的 stderr 是对外契约，
不许叠日志层）。为什么分家、各记什么见 `docs/HOOK-ERRORS-AND-MESSAGES.md` §4。

## 7.5 窗口外观（macOS）：四个坑（+ 工作台那扇窗的一条）

原生圆角与原生红绿灯都不是 CSS 能做的，`src-tauri/src/chrome.rs` 里那几件事各对应一个坑。
做法参考 `neteasemusicc`（同机另一个项目，这几条上是对的）。

★ ①②③④ 都是**客户端主窗口**（无边框、自己画圆角）那一条路；**工作台那扇窗走的是另一条**
—— 它用系统原生装饰，那件事是 ⑤（2026-10-16 工作台做深色时补的）。

**① `trafficLightPosition` 在 `titleBarStyle: "Overlay"` 下不生效。**
Overlay 只给窗口加了 `fullSizeContentView`，**没有**真正的 `NSToolbar`。AppKit 摆灯有两档：

| 配置 | 标题栏高 | close 圆心 | min | zoom |
| --- | --- | --- | --- | --- |
| 只有 fullSizeContentView | 32 | (16, 16) | (39, 16) | (62, 16) |
| 带 `NSToolbar` `.unified` | 52 | (26, 26) | (49, 26) | (72, 26) |

所以装一个**空** `NSToolbar` + `NSWindowToolbarStyle::Unified`，把位置算回给系统；
`--titlebar-h` 必须是 52 灯才竖直居中，左侧占位 77px（AppKit 量出来的：灯组右缘 79、
第一个 toolbar item 左缘 97）。不要逐颗改 `standardWindowButton(...).frame` ——
resize / 进出全屏 / 切外观时 AppKit 都会重摆，手动补摆每次都有一帧错位。

**② 圆角是 tauri#14165。** 窗口的原生边框是圆的，但 WKWebView 没被裁 ——
它把内容画到圆角外面，看上去就是直角。`windowEffects.radius` 只圆了底下那层
NSVisualEffectView。

**现在的解法是自己裁**（2026-10-15 第六版）：给 `window.contentView` 挂 `CALayer`
圆角 + **连续曲率**（CALayer 默认是普通圆弧，贴在一起看得出"不是 mac 那种圆"）
+ `masksToBounds` —— **只裁，不铺色**。窗口是**不透明**的
（`transparent: false`；只有引导卡片那扇小窗才需要透明），界面底由 CSS 画满整扇窗
（`App.module.css` 的 `.shell` 渐变 + `global.css` 的 `body` 渐变），
原生侧一个颜色都不画。`macOSPrivateApi: true` 仍要留（红绿灯那套要用）。

**② 标题栏高度与红绿灯（2026-10-16）**

- **高度 52 → 38**（`--titlebar-h`），与 Windows 同高。作者：「它这个高度应该就可以和
  Windows 的一样高」。52 那档的来历是"迁就 AppKit"（装了统一工具栏之后它把灯心摆在 y=26），
  现在**灯由我们自己摆** ⇒ 那条约束作废。
- **红绿灯改为绝对定位**（`chrome.rs::reposition_traffic_lights`）：
  `LIGHTS_CENTER = 19`（灯心距左 = 距上；38/2 = 19 正好也是竖直居中，两个要求同一个数）、
  `LIGHTS_PITCH = 23`、`LIGHTS_DIAMETER = 14`（都量出来的）。
  ★ 原来写的是"AppKit 默认位置 + 偏移 `(-8,-7)`" —— 换成绝对值是因为作者要的是
  **"左 = 上"这个关系**，而相对偏移得先知道基准（基准随工具栏档位变）。
- ★★ **坐标系**：`standardWindowButton(...).frame()` 是 **NSView 坐标（原点在左下）**，
  要翻成"距窗口上边"得用**按钮自己的 superview** 高度 —— 用窗口高度算出的是
  "灯心距上 607"这种一眼假的值。
- `MAC_LIGHTS_INSET` 78 → **66**（作者：「这个字再往左靠一点，靠近那个红绿灯」）。

**③ 应用图标（squircle）**

- 母版 = `src-tauri/icons/source/icon-source.svg`（**作者提供**，1024 方角满幅）。
- `scripts/gen-icons.py` 套 **squircle 超椭圆蒙版**（`|x/a|^n + |y/a|^n ≤ 1`，n=5）
  —— Tauri 默认给的普通圆角在「直边 → 圆弧」处有转折点，macOS Big Sur 起要求连续曲率。
  作者：「圆角好像不自然，没有平滑过渡」。
- ★★★ **两个平台要的不是同一张图**（作者：「Windows 上那个图标小了一圈」）：
  macOS 会被 AppKit 再裁成 squircle ⇒ 图形留白多（**60%**）；Windows 方角满幅 ⇒
  图形顶满（**73%**）。所以 `gen-icons.py` 出**两个母版**，`npm run icons` 跑两次
  `tauri icon` 再**按文件名回填**（★ `tauri icon` 每次都写**全量**两个平台的产物，
  后跑的那次会把先跑的整个盖掉 —— 第一版脚本假设"各写各的"是错的）。

★★★ **半径必须等于窗口自己的圆角：`MAIN_RADIUS = 13`。** 这是本条的**唯一要点** ——
两个人都在裁，而且**窗口那个我们改不了**：

```text
  窗口本身（AppKit 的 NSThemeFrame）  → 圆角 13 逻辑点（量出来的）
  我们的 contentView.layer           → 圆角 MAIN_RADIUS
```

`NSThemeFrame` 的 layer `cornerRadius = 0` 但 `masksToBounds = true` ——
它的圆角**不在 layer 上**，是 AppKit 自己画的窗口形状，**没有公开常量可读**。
⇒ 两个半径不一致时，中间那圈夹缝会露出 `NSThemeFrame` 的底色（按**系统外观**渲染）：
「档位深色 + 系统浅色」时，深色界面的四角就是一整圈白。作者历轮报的
「边边角角有东西」「好像有两层」「本来就自身有一个圆角，然后我们又画了一个圆角」
都是这一件事；他最后那句**说得完全对**。

**③ 那圈白是怎么一步步被剥掉的**（四版，一层比一层深）：

| 版本 | 做了什么 | 为什么还不够 |
| --- | --- | --- |
| 三版 | 借 `window-vibrancy` 的 liquid glass 裁角 | 玻璃按**系统外观**渲染成白 |
| 四版 | "自己裁 + 自己铺色"（`window.backgroundColor` + `contentView.layer.backgroundColor` + 兄弟层三处刷界面底） | 白盖住了，但**同一块色铺两层**、两层颜色源不同（窗口外观 vs 用户档位）⇒ 切主题露"两层" |
| 五版 | 只裁不铺色 | **半径 20 ≠ 窗口的 13** ⇒ 夹缝照旧露白（作者第三次报，就是这么来的） |
| ★ 六版 | **半径对齐 13 + 只裁不铺色** | ✅ 深色角区 max 从 255 掉到 96（96 只是弧线抗锯齿） |

★ 中途试过 `titlebarAppearsTransparent = true`（猜"AppKit 不画 chrome 就好"）：**更糟** ——
AppKit 不再画深色底 ⇒ **整窗露白**；而且量过它**动不了那条外弧**（改前改后外弧逐行像素一模一样）。

★ 三条配套的账：
- **换了档仍要重跑一遍圆角那一步**（幂等、廉价）：`set_theme` 命令里 + 档位是"跟随系统"时
  听 `WindowEvent::ThemeChanged`。它**不再换色**，只是防 AppKit 切外观时把圆角弄丢。
- **别给 webview 套 `NSAppearance`**：那会把 CSS 的 `prefers-color-scheme` 一起改掉 ——
  "跟随系统"那一档就不再跟系统了（第一版这么干过，已删）。
- **别铺任何底色**：配色只有 CSS 一个数据源。

★★★ **验收怎么量**（这类"一闪而过"的 bug，肉眼截图抓不住）：

1. **抓单个窗口**：`CGWindowListCopyWindowInfo` 取「`ownerPID` == 本进程 && `layer` == 0」的
   `kCGWindowNumber`，再 `screencapture -x -o -l <id>`（`-o` 去掉窗口阴影，否则量到阴影）
   ⇒ 图里 `(0,0)` 就是窗口左上角，2x。
2. **判据 = 左上角沿"外弧"的像素**：从透明（`0`）往里走，若有一整片**纯白 255**
   （宽 2~3 逻辑点）就是那道夹缝；正常应该只有「桌面色 → 弧线抗锯齿（渐降）→ 界面底」。
   量到的实况：外弧 `y=0 → x=26`（2x）⇒ 逻辑半径 13。
3. **切主题要连拍**：`CGEvent` 驱动设置页那三个 radio（★ `System Events` 的 `click at`
   **点不中 webview**，必须 `<CGEventCreateMouseEvent>` + `CGEventPost`，且先点一下窗口内部
   激活它），同时 ~45ms 一帧连拍，逐帧读角区 `min/max`。
   修复后：深色 `min=26 max=96` / 浅色 `min=239 max=255`，且**一帧内完成**（无过渡帧）。
   修复前深色那档 `max=255`。

**④ 标题栏拖动与改大小由前端自己接管，不用 `data-tauri-drag-region`。**
Tauri 注入的 `drag.js` 在 Windows 上第一次 `mousedown`（`detail === 1`）就立刻发
`start_dragging`，系统随即进入模态拖窗循环，WebView2 收不到那次的 `mouseup`——
Chromium 的连击计数被打断，双击最大化要点得极快才触发。
`useTitlebarDrag` 把 `startDragging` 推迟到指针真的移动 4px 之后：
没移动就什么都不发，点击序列完整闭合，原生 `dblclick` 正常触发，
双击间隔等于系统的 `GetDoubleClickTime()`（和其它软件一致）。
`decorations: false` 之后系统的 resize 边框在可见窗口**之外** 8px，
`ResizeEdges` 在窗口**内侧**补一圈 5px 命中区（角 12px），
`mousedown` 调 `startResizeDragging(dir)`，两圈一夹，
抓取带跨在可见边界上。两个 API 都需要各自的 ACL 权限
（`allow-start-dragging` / `allow-start-resize-dragging`）。

**⑤ 工作台那扇窗的"原生那一层"是 `set_theme`（2026-10-16 工作台做深色时补）。**
同一个问题在**工作台**上换了另一条路：它**不无边框** —— 用的是系统原生装饰
（`titleBarStyle` 那一套只给客户端主窗口），CSS 只画得到内容区。所以深色那一刀在它这边
要动的是**窗口外观本身**：`win.set_theme(Some(Theme::Dark | Light))`；
**`None` = 交回系统** —— "跟随系统"那一档必须传 `None`，把系统现在这一档钉到窗口上，
之后系统再切它就不动了。

- 两个调用点：`workbench::open_window`（开场按盘上那一档设一次）、
  `ipc::prefs::set_theme`（人在工作台设置页换档时，`#[cfg(feature = "workbench")]`
  —— 客户端构建里那扇窗根本不存在）。
- ★ tao 在 macOS 上的 `set_ns_theme` 设的是 **`NSApplication`** 那一层（不是单窗）；
  工作台那份配置 `app.windows` 是**空数组**，这个进程里只有它一扇窗，所以等价。
- ★ **别把这条路搬去客户端主窗口**：那扇窗的"原生"是**圆角外那圈填色**（① / ③），
  给它套 `NSAppearance` 会把 CSS 的 `prefers-color-scheme` 一起改掉 ——
  "跟随系统"那一档就不再跟系统了（第一版干过，已删）。

## 8. 前端约定

- **密度档**由容器宽度决定（`useDensity`），四档 `mini / compact / wide / ultra`，
  切的是 CSS 变量，不是两套布局；
- **大图的尺寸与位置**由窗口宽高经固化曲线算出（`src/app/heroCurves.ts`）。
  那套值是在试验场（`mkp-adaptive-console`）用可视化曲线编辑器调出来的，产品仓只存结果；
  要改回试验场调，别在这里手改数字；
- **滚动条**统一在 `global.css` 里做成零占位（"幽灵滚动条"），组件里不要覆盖；
  Stylelint 有一条规则专门拦这件事；
- `overflow` 不许写成内联 style（ESLint 的 `no-restricted-syntax` 拦），否则绕过 Stylelint 检查。

## 9. 现状：还没做的（2026-10-02 刷新）

> 第一圈这句"本轮明确没做"下面列的已全部过期（预设管理 / 云端同步 / SHA / 归档后来都做了）。
> 逐条落地现状在 `docs/PROJECT-AUDIT.md`（四类清单），这里只留"工程侧还欠的"几句：

- **报告页**还是空态（`PagePlaceholder`）；**设置页** 2026-10-02 起是最小真页面
  （高级设置 → 预设数据源；「同步」页同日退役），「备份与恢复」的下一个家；
- **参数页的"保存"不落盘**（只并进前端内存的已保存层）；**切片器的"复制到切片器目录"
  真机未接**（`bridge` 里 `copyToSlicer` / `downloadFiles` 两个 `notWired`，页面如实说）；
- **`open_model` 只记日志**：测试模型的"下载 → 打开"链路缺最后一段（3mf 已经在 catalog）；
- Snap Layouts（Windows 悬停最大化键弹 Win11 布局菜单）尚未做，需要 Rust 侧接 `WM_NCHITTEST`；
- 撤销重做栈：不做通用 command pattern，将来在需要的地方用「编辑前快照 + 单层撤销」；
- **首圈的 `get_preset` 死命令已于 2026-10-02 清扫批次删除**（连同假后端夹具）——
  页面早已改走文件体系；同批清了 `getAppliedPreset`、重写了 `chain.mjs` / `params-sync.mjs`
  两个对退役结构（老底账键 / 老"获取数据包"流）的探针。

## 10. 版本身份与文件命名规范

来源：旧 spec `.comate/specs/b05-content-pipeline-charter/doc.md` §6（2026-10-11 已删，git 历史可查）。这一节是**唯一权威**，
工作台、构建器、发布器、消费端四方共用。

### 10.1 身份与文件名是两件事

| 概念 | 是什么 | 谁拥有 | 能不能变 |
| --- | --- | --- | --- |
| **内部身份** | 机型 id + 版本 id（`A1` + `FASTV3.3`） | 源定义文件 | 稳定。改它等于换一个业务对象 |
| **外部文件名** | 产物与交付文件叫什么 | **唯一的命名函数** | 可以调整，因为它是算出来的 |

**不变式：身份稳定，文件名可算。**
文件名不承担业务身份，不承担版本关系，不承担消费端寻址之外的任何职责。

### 10.2 规则

```text
文件名 = <机型 id> + "-" + <版本 id 转小写> + ".toml"
```

| 项 | 定 | 为什么 |
| --- | --- | --- |
| 分量 | 只有机型 id 与版本 id | 多一个分量就等于把关系塞进文件名 |
| 分隔符 | `-` | 机型 id 本身含 `_`（`A1_MINI`），用 `_` 会歧义 |
| 大小写 | 身份保持原样，文件名里**版本 id 转小写**；机型 id 不动 | 转换只在命名函数里发生一次 |
| 扩展名 | `.toml` | —— |
| 方向 | **单向可算**：身份 → 文件名 | 反向查找走目录 JSON，不解析文件名 |

例：`A1` + `FASTV3.3` → `A1-fastv3.3.toml`；`A1_MINI` + `STANDARD` → `A1_MINI-standard.toml`。

### 10.3 必须覆盖的五个使用点

版本定义 · 参数源关联 · 构建产物 · 消费端查找 · 发布文件名。
**五处共用同一个函数**，不许任何一处自己拼字符串。

### 10.4 大小写带来的唯一性约束

文件名里版本 id 转小写，所以**仅大小写不同的 id 会塌成同一个文件**。

因此唯一性检查必须是**大小写不敏感**的，覆盖四类：机型 id（全局）、版本 id（机型内）、
资产 id（全局）、套餐 id（全局）。只比字面量会放过 `Fast` 与 `FAST` 这种冲突，
而冲突的表现不是报错，是后写的产物**静默覆盖**先写的。

### 10.5 历史包袱：曾经有三套命名（已收口）

| 套 | 样本 | 曾经在哪 | 现状 |
| --- | --- | --- | --- |
| A 产物命名 | `A1-fastv3.3.toml` | 入库产物目录、`BUILTIN_PRESETS` | 标准 |
| B 云端历史命名 | `A1F_260628.toml` | 对照基线目录、机型定义的 `presetFile`、IR 夹具 | 已从**基线夹具**消失（b05 Task 5）；**`presetFile` 已从代码删除（G-2 已办，2026-10-02 核对全仓无命中）**；旧仓与用户目录里仍是这些名字 |
| C 消费端期望 | `A1-fastv3.3.toml` | 发布路径（多做一次 `to_lowercase()`） | 标准，且与 A **合并成同一份实现**（b05 Task 2） |

A 与 C 形状相同但曾是两份独立实现，B 与 C 对不上——**后果不是报错，是消费端找不到文件**。
本规范取 A/C 的形状作为唯一标准：现在只有 `preset::preset_file_name` 一处实现
（`src-tauri` 侧转调它），对照基线与入库产物**同名**，配对按名字直配、不再读文件头。

B 只作为一次性迁移输入：旧名到新身份的映射表在旧 spec 的 `migration-map.md`
（`.comate/specs/b05-content-pipeline-charter/`，2026-10-11 已删，git 历史可查），**迁移完成后即失效**，
不进入任何长期代码路径。B 套名字怎么读（`M`=mini、`F`=快拆、`_260628`=开源版日期）
也记在那份映射表里，那是历史解释，不是规则。

### 10.6 对照基线的维护：它是判据资产，不是产物副本

`crates/postprocess/tests/fixtures/presets/*.toml`（9 份）是**判据资产**：
它守的不是「数值对」（那是 `presets diff` / `check:artifacts` 的事），而是「**没有未经审阅的变化**」。
它和入库产物看起来同名同内容，但职责不同，**不合并它们** ——
合了就等于让产物自己给自己当期望值，判据从「证明」退化成「自比自」。

| 项 | 定 |
| --- | --- |
| 是什么 | 上一次人工审阅通过的样子。**不是**产物的副本，**不是**交付文件 |
| 谁可改 | 只有**显式同步**一个动作：工作台 `wb_sync_baseline`（2026-11-04 起唯一入口；旧 `gen-presets --sync-baseline` 已随 bin 退役）。它要求人先看过差异 |
| 何时更新 | 只在「本次变更确实**预期**产物变化」时。它既不是生成/发布的自动步骤，也不是每次发布的必经步骤 |
| 生成与发布路径 | **不写基线目录**。判据两条：`write_discipline_scan.rs::the_baseline_has_exactly_one_write_path`（源码扫描 —— 调用点只有工作台那一个命令）与 `tests/baseline_stays_untouched_on_the_generate_path.rs`（真跑一遍生成/检查路径，基线逐份 sha256 不变） |
| 落点闸 | `generate::check_baseline_target`：只允许真基线目录或系统临时目录，别处一律拒绝 |
| 删除后 | **不可自动恢复** —— 「恢复」等于无条件接受当前值，安全网就废了（doc §3.8） |
| 工作台入口（**已做**：`wb_sync_baseline`） | 必须是**显式、带 diff 确认的独立入口**，不出现在「新增版本」的必经步骤里（doc §4.3 第 10 步） |

两条判据各堵一半，缺一条都留口子：源码扫描证明**没有别的调用点**，
运行时那条证明**真跑起来确实没动**（「没有调用」这件事本身没有运行时表现）。

## 11. 构建产物与增量缓存：两种「只有 clean 才好」的真因

### 11.1 现场（2026-12-07 实测）

| 观察 | 数值 |
| --- | --- |
| `target/debug/deps/libmkp_support_ease_lib.{rlib,a,dylib}` | **没有 metadata 后缀**；`.a` 229 MB / 1733 个成员 |
| 同 workspace 的 `libpostprocess-9ed33d1d21f317e3.rlib` / `libpreset-4166fb9092fab961.rlib` | **有**后缀，同一个 target 里可以有多份 |
| `cargo build -p mkp-support-ease`（默认 feature） | `…-<hex>.rlib` 141,319,496 B |
| `cargo build -p mkp-support-ease --no-default-features`（**`tauri dev` 自己加的那个参数**） | `…-<另一个 hex>.rlib` 141,321,600 B —— 与上一行**不是同一个 unit** |
| 同一 target 里再跑 `cargo build -p mkp-support-ease --features workbench` | `…-<第三个 hex>.rlib` 210,281,816 B |

后缀是 `crate-type` 决定的：`[lib]` 里带 `staticlib` / `cdylib` 时 rustc 对**这个 crate 的
rlib 也不加 metadata 后缀**（那两种产物本来就要固定名字给外部链接器用）。
`staticlib` / `cdylib` 是 Tauri 移动端模板留下的，桌面端一颗可执行物都不用它们
（`src-tauri/src/main.rs` 走 `mkp_support_ease_lib::run`，全仓没有 `.a` / `.dylib` 的消费方）。

### 11.2 那次 `cc` 失败的真因：增量编译自相矛盾

真正的报错只有一句（前面几十行全是 `ring` 的 deployment-target 警告）：

```text
ld: symbol(s) not found for architecture arm64
"_anon.d0a475c333e0873a502a20f6683a28b0.43.llvm.13598750668637238624", referenced from:
    ...driftsort_main... in libpostprocess-<hash>.rlib[70](postprocess-….rcgu.o)
```

`_anon.*.llvm.<id>` 是 LLVM 匿名常量，`<id>` 是**上一次增量会话的 CGU 编号**。
增量编译复用上一会话里"没变"的 CGU 目标文件；改一行导致 CGU 划分变了以后，
被复用的那份仍按旧编号引用常量，定义它的那份却按新编号重编了 —— **同一个 rlib 内部
自相矛盾**，链接器找不到定义。

- 谁受害：被改得最多的那个 crate（这里是 `crates/postprocess`），报错里的 `referenced from`
  全落在它自己的 `.rcgu.o` 上。
- 为什么 `cargo clean -p mkpse-postprocess -p mkp-support-ease` 有效：它顺手删掉了这份增量缓存。
- 对照实测：同样一次构建，`CARGO_INCREMENTAL=0` **1m01s 通过**；开着增量则 `ld` 报上面那句。
- 处置：`Cargo.toml` 的 `[profile.dev]` 写死 `incremental = false`（代价在本仓量不出来：
  开关前后都是 36s ~ 1m44s 这一档，`opt-level = 1` 加三次链接本来就占满这一段）。

判据：开回增量，改 `crates/postprocess` 任意一行再 `cargo build -p mkp-support-ease`，
报 `_anon.*` 就是它。

### 11.3 另一个真问题：同名产物被三条线互相覆盖

这一条**不产生** `cc` 失败（试过三种强制重链，cargo 都会自己重编），但它会静默串味、
每次白编一分钟。变成哈希文件之后这个隐患才彻底消失。

cargo 判「产物新不新」只看两样：dep-info 里的 **mtime**，与 `.fingerprint/*.json` 里那几个哈希
（本仓实测 `"checksum": false` —— **不校验内容**）。于是同一个文件名下：

1. 三条线各写一份：`tauri dev`（`--no-default-features`）、裸 `cargo build` / `cargo test`
   （不带这个参数）、任何带 `--features workbench` 的（`npm run presets`、`preview:*`、`ship`、
   `check:rust` 的两条、**IDE 里点一条 `cargo test … --features workbench`**）；
2. 三者的指纹分住在各自目录里，都认为自己是新的；
3. 于是下游可能拿到另一档的 rlib，内容与它自己的指纹无关，**cargo 不会发现**。

### 11.4 判定表（下次链接失败先对这张表）

| `ld` 报告 | 归因 | 对策 |
| --- | --- | --- |
| `_anon.*.llvm.<id>` 缺失 | 增量缓存里 CGU 编号过期（§11.2） | `CARGO_INCREMENTAL=0` 验证；本仓已关增量 |
| `Undefined symbols`，符号看不出归属 | 链到了另一档的 rlib（§11.3） | `ls target/debug/deps` 里同名产物有几份、mtime 谁新 |
| `duplicate symbol` | 同一份 C 静态库被两条线各带一份（`ring` / `objc2-exception-helper` / `libwebp`） | `ls target/debug/build/<crate>-*/out/*.a` 数份数 |
| `file too small` / `archive has no index` / `not a mach-o file` | 链接被打断留下的截断产物（`tauri dev` 重启会杀自己的 cargo） | 记录被打断的那一步；cargo 写指纹在产物之后，正常情况会自愈 |
| `library not found for -lX` | 某个 `-sys` 的 `build/<crate>-<hash>/out` 没了而 rlib 还在 | 查是谁清了 build 目录 |
| 只有 `linking with cc failed` 一句 | **证据不足**，别改配置 | 重跑一次并把 `= note:` 之后整段存进 `.scratch/` |

### 11.5 三条规矩

- **dev 档不参与增量编译**（`Cargo.toml` 的 `[profile.dev] incremental = false`）：理由与判据见 §11.2。
- **`crate-type` 只留 `rlib`**（`src-tauri/Cargo.toml`）：产物带哈希后缀，三条线在同一 target 里
  也不会互相覆盖；顺带每次改 Rust 少写 229~289 MB 静态库、少一次 dylib 链接。
- **feature 决定 target 目录**：客户端档 → `target/`，工作台档（任何 `--features workbench`）→
  `target-workbench/`。唯一出处 `scripts/target-dirs.mjs`；`scripts/cargo-workbench.mjs` 是
  `npm run presets` / `preview:*` 的 cargo 入口（`package.json` 里不写 `VAR=x cargo`，
  Windows 的 cmd 不认那套前缀）。
  判据：跑完工作台档命令，`target/debug/deps/libmkp_support_ease_lib-*.rlib` 的 mtime 不变。

### 11.6 不做的事

- 不在启动前自动 `cargo clean`、不改 `scripts/clean-target.sh`。
- `check-calibration-assets.mjs` 只编 `mkpse-postprocess`，产物带哈希，
  不参与上面那条冲突 —— 别顺手把它也搬进 `target-workbench`。
- `check/run.mjs` 的两条 workbench step 留在 `target/`：clippy 只出元数据（`.rmeta` 本来就带哈希），
  `cargo test --features workbench` 现在写成另一个哈希文件、不再覆盖客户端那份；
  搬进 `target-workbench` 会让 CI 白编一整套依赖。

