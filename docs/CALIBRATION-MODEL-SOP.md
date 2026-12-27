# 校准模型接入 SOP（新 3MF / STL / G-code → 工作台原型 → 后处理）

> 适用：作者新增一块校准板（或替换多合一 3MF 的某一盘）时，从零抓到真实尺寸、在工作台看得见、最后接进后处理与正式档表。
> 原则：**只读测量先行 → 工作台预览认可 → 才改后处理与正式配置**；不手改生成物、不按经验猜尺寸。

## 0. 一条命令先看真实数据

```powershell
node scripts/calib-inspect.mjs --3mf <新多合一.3mf> --stl <模型.stl> --stl <带涂胶.stl> --gcode <切片.gcode>
# 或者：npm run calib:inspect -- --3mf ... --stl ... --gcode ...
# 机器读取：追加 --json
```

脚本只读、不写盘、不联网，输出三类事实：

| 输入 | 输出 |
| --- | --- |
| `--3mf` | `MKPSE:Calibration` 身份、各盘 `plateId / objectId / 对象名 / 网格 W×H×zMax / 顶点数`，以及同名盘警告 |
| `--stl` | 全局包围盒、Z 层、连通部件；识别独立的水平矩形面片（单个宽高、数量、X 间距、总范围） |
| `--gcode` | 层数与各层 Z、逐 `FEATURE` 挤出包围盒、**排除 `Support*` 的模型挤出包围盒**、长轴直线段统计 |

## 1. 新 3MF：先抓盘清单与网格包围盒

1. 用 `--3mf` 看有几盘、盘号/对象名/对象 id、每盘网格 `W×H×zMax`。
2. 找**同盘异形 / 同名盘**：多合一里盘 5 与盘 7 都可能叫 `校准模型-wPlane.005.stl`，不能只按名字认板；必须按外形尺寸区分，草稿键也要唯一（见 `src/workbench/views/calibPath/modelSpec.ts` 的 `matchBoardKey`，尺寸判定必须排在名称判定前）。
3. 记录新盘身份：是不是 `Combined`（多合一）、是否要新增独立校准身份（不要硬塞进已有身份）。

## 2. STL：抓几何特征与涂胶范围

1. 用 `--stl` 看包围盒、Z 层与连通部件：
   - 底板 / 支撑垫块 / 独立特征分别多大、在哪一层；
   - 带涂胶版本里多出来的**水平矩形面片**就是涂胶范围：输出单个 `W×H`、数量、X 间距、总 X/Y 范围。
2. **口径定死**：用户给的 STL 矩形是多大，路径就按多大——不要按线宽额外放大或内缩；工作台半透明范围画的也是路径外框本身。
3. 宽度高度直接取 `rectW/rectH`；**位置按“四档参照 STL 的矩形左缘”建模**，不要直接照抄旧 G-code 里错误的 17mm 间距：
   - `centerX=71.75` = **中位锚点 / 中间矩形左缘**（对齐中间垫块中心；参照 STL 中矩形左缘落在垫块中心线上，矩形自身中心 = `centerX + rectW/2 = 77.0895`）；`centerY=13.5306` = 矩形中心 Y；
   - `pitch` = 模型垫块中心距（本盘 15）；
   - 后处理识别到第 7 盘后会先问**校准精度**（0.2 / 0.5 / 1.0 / 2.0 mm），选择写入 IR 的 `x_calibration_precision`；各精度档统一在 `X_CALIBRATION_LAYOUTS`（Rust）/ `RECT_PRECISION_PRESETS`（TS）：
     - 四档统一 **9 槽位布局**（中间 + 左 4 + 右 4），中位锚点不动；
     - `0.2` → 9 槽位全画（`reserveRight=false`，实际涂 9 格）；
     - `0.5` → 9 槽位全画（`reserveRight=false`，实际涂 9 格）；
     - `1.0` → 9 槽位但最右 1 格 `reserveRight=true` 预留不涂胶（实际涂 8 格）；
     - `2.0` → 9 槽位但最右 1 格 `reserveRight=true` 预留不涂胶（实际涂 8 格）。
   - 实际相邻矩形中心距 = `pitch + 精度`；中位左缘锚点（中间垫块中心）始终不动，左右按 `(i − 中心下标) × (pitch + 精度)` 展开矩形左缘，相对各自垫块错开 `step、2step、3step…`。
4. **单模板复用**：矩形轨迹模板只生成一份（`buildRectGlueTemplate` / Rust `build_rect_glue_template`：内圈 + 外圈 + 45° 之字填充都相对矩形左下角 `0,0`），各槽位只记录摆放位置（`x0 = centerX + (i − 中心下标) × (pitch + 精度)`、`y0 = centerY − rectH/2`；矩形中心 = `x0 + rectW/2`），预留格只占位不输出路径；绘制/展开/后处理输出都按摆放平移同一份模板，不按数量重复生成 9 份路径几何。
5. 后处理结果模态框（`PostProcessModal`）：**信息页保持左右各 4 行不加行**；本次所选精度/槽位/预留/左右偏移放在**「说明」页**，X 校准成功后默认打开说明页。
6. **X 校准精度选择页（2026-12-27）**：中间「说明」页不再摆两栏事实，而是 `XPrecisionChooser`（`role=radiogroup` 的 2×2 精度卡片，选中项高亮、清晰 focus ring）；页脚固定给「终止」与「确认」两个按钮（选中后 Enter 也可确认）。键盘（标准 WAI-ARIA）：方向键**线性顺序**推进并切换选项（Right / Down 下一个，含从第一行末尾跨到第二行开头；Left / Up 上一个；到首尾停住不环绕，不「打转」）、Home/End、Space 选中、Enter 确认、Tab 不拦（roving tabindex 让选项组占一个 Tab 位，Tab 直接去页脚「终止/确认」）；所有已消费的键 `stopPropagation()` 绝不穿透背后页面。纯键盘焦点环由 `src/styles/global.css` 的 `:focus-visible` 兜底（鼠标点击不触发，不画绿圈）。弹框焦点锁由 Radix `FocusScope` 接管（focusin 兜底 + Tab 循环），背景 `[data-a11y-stage]` 内非本框分支加 `inert`，顶层可见页与可见模态由 `components/a11y/keyboard.ts` 统一仲裁。

### 本次第 7 盘实例与四份参照 STL（2026-12-27）

- `--3mf`：`MKPSE:Calibration = Combined`，共 7 盘；盘 7 对象 14 名 `校准模型-wPlane.005.stl`，网格 **143.5 × 27.061 × 0.996 mm**；与盘 5 同名。
- 参照 STL（垫块中心 raw X=20+15i，9 个；矩形左缘 raw = 垫块中心 + (i-4)*精度，即中间矩形左缘在中间垫块中心 raw 80；对应 3MF 归零局部 centerX=71.75，矩形中心局部 77.0895）：
  - `校准模型-带涂胶.stl`（0.2）：9 块，间距 15.2；
  - `校准模型-带涂胶0.5.stl`：9 块，间距 15.5；
  - `校准模型-带涂胶1.0.stl`：8 块，间距 16（最右缺一块 = 预留）；
  - `校准模型-带涂胶2.0.stl`：8 块，间距 17（最右缺一块 = 预留）。
- 修正后工作台/档表默认参数（对应 0.2 档）：`rectW=10.679, rectH=21.674, count=9, reserveRight=false, centerX=71.75, centerY=13.5306, pitch=15, offsetStep=0.2, loopInset=0.457, fillInset=0.846, fillStep=0.656` → 相邻中心距 15.2；矩形左缘局部 **X 10.95–132.55**、外框范围 **X 10.95–143.229 / Y 2.6936–24.3676 mm**（矩形中心 X 16.2895–137.8895，与参照 STL 一致）。
- 说明页排版（2026-12-27）：标题与「中位锚点」两行紧贴同块，不画中间分隔线（`.top` 无 `border`、`.rows` 无 `border-top`），减小行距/内距，避免说明页内容超出出现滚动。

## 3. G-code：看切片后的真实挤出盒与走线

1. 用 `--gcode` 看：
   - 每层 Z 与哪些层有模型挤出（`Support*` 层不算模型）；
   - **模型挤出包围盒**（排除 `Support*`）——这才是后处理认档的 `footprintW / footprintH`；
   - 该盘实际层高、是否有中途插入空间（例如 0.4 层之后、0.6 层之前）。
2. 与网格包围盒比较：通常切片实测挤出盒 = 网格尺寸每边内缩约 0.25 mm（线宽一半）；`datumX/datumY = -0.25` 把模型归零坐标对到挤出包围盒坐标系。
3. 涂胶参考 G-code（如 `校准模型涂胶矩形_PETG_8m4s.gcode`）：看它的层高、双周圈与 45° 之字填充风格；注意其外圈中心线（10.18×21.174）是 0.5 线宽内缩后的结果，**不要拿它去反过来改用户给定的路径外框尺寸**。

### 本次第 7 盘实例

- **新 X 校准模型（2026-12-27 更新）**：`校准模型-x校准.stl` 外形 **151.5 × 27.061 × 0.8 mm**；`校准模型-x校准_PETG_14m36s.gcode` 共 4 层 Z=0.20/0.40/0.60/0.80，排除 `Support interface` 后模型挤出盒 **X 52.575–203.425 / Y 114.794–141.206 = 150.850 × 26.412 mm**。
  - 单边内缩 0.325 = 外壁 0.25 + 象脚补偿 `elefant_foot_compensation = 0.075`；
  - 新 STL 基板比旧 Combined 第 7 盘局部加宽（左 +3 / 右 +5），新 STL 网格归零后旧图案局部零点落在 STL x=8.25；故 `datumX = 8.25 − (5.25 + 0.325) = 2.675`、`datumY = -0.3246`，保持 `centerX = 71.75` 仍对准中间垫块中心（床面 x=127 / y=128）。
- 由此定档：`xoffset-rect`、`mode = ['XOffset']`、`footprintW = 150.85`、`footprintH = 26.412`、`tolerance = 0.5`、`insertBeforeZ = 0.4`、`noDwell = true`、`datumX = 2.675`、`datumY = -0.3246`。
- 旧记录（历史，已不命中当前档表）：`校准模型-wPlane.005_PETG_16m7s.gcode` 5 层，排除 Support 后挤出盒 143.000×26.562（X 18.500–161.500 / Y 76.719–103.281），`datumX=datumY=-0.25`。

## 4. 归位清单：新模型要改哪些地方

按从外到内的顺序，别漏：

1. **资产与来源**
   - `presets/assets/models/<name>.3mf` 替换 / 新增字节；
   - `presets/assets.toml` 对应资产的注释（身份、盘数、尺寸）；**不手改** `preset-data/production/delivery/**` 与 `crates/preset/assets/**`，改完运行生成器。
2. **工作台认板与原型**
   - `src/workbench/views/calibPath/modelSpec.ts`：`BoardKey`、尺寸优先的 `matchBoardKey`、默认参数（`DEFAULT_RECT_GLUE` 等）；
   - `src/workbench/views/calibPath/strokes.ts` + 测试：纯函数规划与导出（`planRectGlue` / `expandRectGlueSteps` / `genRectGlue*`）；
   - `CalibPathPage.tsx` / `CalibTopSvg.tsx` / `CalibHistoryModal.tsx` / `CalibApplyModal.tsx` / `applyDiff.ts` / `api.ts` / `dev/mockBackend.ts`；
   - 同名盘的唯一草稿键：旧盘保留原键，新盘按盘号追加 `#p7`（如 `calibration-combined::校准模型-wPlane.005.stl#p7`）。
3. **后处理档表**
   - `presets/calibration_models.toml` 与 OTA 副本 `presets/assets/calibration/calibration_models.toml` **逐字节一致**地加档；
   - `crates/postprocess/src/postproc/calib_models.rs`：新 `ModelProfile` 字段（如 `RectGlue`）、`XyPattern` 新分支、mount 校验；
   - `crates/postprocess/src/postproc/calibration.rs`：新身份入 `Mode`、`parse_mode_id` / `mode_to_calibration_string` / `mode_display_name` / `is_dynamic` / 中途插 `is_new_calibration_mode`；
   - `crates/postprocess/src/postproc/disk/calibration.rs`：`plan_*` + `emit_*`、路由与中途插入（`insertBeforeZ`）、单测；其它按编译器提示补 `Mode` 穷尽匹配。
4. **工作台正式应用链路**
   - `src-tauri/src/workbench/app/calib_strokes.rs`：草稿文档字段与校验（旧草稿不写字段仍可读）；
   - `src-tauri/src/workbench/app/calib_apply.rs`：`BOARD_MAPPINGS` 加板键→档 id→`BoardKind`，预演/确认写正式档表、OTA 副本、append-only 台账，差异/历史返回新字段。
5. **实测与验收**
   - 前端：`npx tsc -b --pretty false`、ESLint 改动文件、`npx vitest --run src/workbench/views/calibPath`；
   - Rust：`cargo fmt --all --check`、`cargo test -p mkpse-postprocess <新测试>`、`node scripts/cargo-workbench.mjs test -p mkp-support-ease --features workbench --lib workbench::app::calib_apply`；
   - 生成与校验（**有正在运行的工作台占用 `workbench/.draft` 时**，用临时工作区目录，结束后删掉）：
     ```powershell
     $ws = Join-Path $env:TEMP 'mkpse-cli-ws'
     $env:MKPSE_WORKSPACE_DIR = $ws
     npm run presets -- generate
     npm run presets -- verify --allow-unpublished
     Remove-Item -LiteralPath $ws -Recurse -Force
     ```
   - `npm run check:calibration-assets`。
   - 工作台预览确认后才调用 `应用为正式配置`；默认不提交、不推送、不开 PR，不跑 `preset:publish` / `ship`。

## 5. 常见坑

- **同名盘**：只按盘名会把第 7 盘误认成第 5 盘圆环，草稿也串键；先尺寸、再名字，新盘用 `#p<盘号>`。
- **支撑当模型**：`--gcode` 的模型挤出盒必须排除 `FEATURE: Support*`；否则 `support interface` 的 0.4/0.6 层会污染认档。
- **STL 是范围、G-code 是中心线**：用户给的 STL 矩形是路径外框；参考 G-code 外圈中心线因 0.5 线宽内缩 0.25，不要把两者混用。
- **中线/路径放大**：本仓矩形涂胶不做“按线宽外扩 0.5 mm”；半透明范围 = 路径外框。
- **生成物**：`preset-data/**`、`crates/preset/assets/**`、`src-tauri/src/runtime/catalog.generated.json` 只由 `presets generate` 产出，不手改。
- **运行中进程**：直接跑 `presets generate` 若报「旧目录让位失败：workbench\.draft\presets」，用 `MKPSE_WORKSPACE_DIR` 指到临时目录，不要杀正在运行的工作台。
