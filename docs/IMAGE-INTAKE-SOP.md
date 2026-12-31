# 图片原图档案与收图 SOP

> 一句话：**用户给的任何图片，先原样复制进原图档案、改好名，再谈加工。**
> 原图永远不裁、不缩、不转码、不加圆角阴影；所有加工都是另起文件名的派生。
>
> 相关：`docs/ASSETS-GUIDE.md`（资产怎么生成 / 同族与投影）· `AGENTS.md §1.2`（资产库与数据空间）·
> `docs/DOC-INDEX.md`。

## 1. 原图档案在哪、叫什么

唯一原图档案位：**`presets/assets/guides/source/`**

| 项 | 约定 |
|---|---|
| 文件名 | `<干名>.<原始扩展名>`，原扩展名一概保留（`png` / `jpg` / `jpeg` / `webp`） |
| 干名 | 台账那条 `path` 的文件名抹掉 `.rendered` / `.frame` / `.compressed` 后缀（`base_stem`），例如 `vision-calib-01.compressed.webp` → `vision-calib-01` |
| 字节 | **与用户给的原件逐字节相同**（SHA256 一致） |
| 台账 | `source/` 不写进 `presets/assets.toml`、不进交付目录、不被客户端下载 |

原图放在 `source/` 里，成品放在上一层 `guides/`，两层目录差是刻意的：客户端只读成品，
标注台 / 压缩面板读原图。

## 2. 收到图片就做这三步

1. **原样复制**进 `presets/assets/guides/source/`，用上面的规范名（原扩展名照旧）。
   ```powershell
   Copy-Item -LiteralPath "<用户给的图>" -Destination "presets/assets/guides/source/<干名>.<原扩展名>"
   ```
2. **核对字节**：原件与档案里那份 SHA256 必须相同。不同就回去查，不许"为了对齐"重存一遍。
   ```powershell
   (Get-FileHash "<原件>" -Algorithm SHA256).Hash -eq (Get-FileHash "<档案里那份>" -Algorithm SHA256).Hash
   ```
3. **登记**：在本文件 §5 的归档台账追加一行（日期 / 原件位置 / 档案名 / SHA256）。

不管图是从哪儿给的（聊天窗口贴图、本地路径、手机、截图、`.scratch/` 临时目录），
都走这三步。**`source/` 里之前没有卡片式的原图，就先归档再干活**；`.scratch/` 随时会丢，不能当档案。

## 3. 原图之上的派生（只许另起名字）

| 要做什么 | 产出 | 谁来做 |
|---|---|---|
| 加圆角 + 两层投影 | `guides/<干名>.rendered.frame.webp` | 工作台「加投影」或 `cargo run --features workbench --bin guide-frame -- <src> <out-frame.webp> <out-compressed.webp>` |
| 有损压缩（客户端交付那份） | `guides/<干名>.compressed.webp` | 工作台「同族 · 压缩」→ 以「原图」为源 → 生成并采用 |
| 烧标注框 | `guides/<干名>.rendered.webp` | 工作台标注台 |

- 台账 `path` = 当前选用的那一张，`variants` = 同族其余成员；同族按**干名**归族
  （`base_stem` 折回同一个干名）。
- 原图不动：任何派生都不覆盖、不改名 `source/` 里那份。

**禁止**

- 把裁剪 / 缩放 / 转格式 / 加阴影之后的图存成 `source/` 里的原图；
- 覆盖已有原图改名换图（换素材 = 新干名或新文件，旧原图留着）；
- 手改 `preset-data/` 交付生成物与清单（生成逻辑见 `AGENTS.md §1.2`）。

## 4. 同族怎么认原图

- 工作台「同族 · 压缩」与压缩面板按**干名**在 `guides/source/` 下找
  `<干名>.png` / `.jpg` / `.jpeg` / `.webp`（`wb_asset_family` / `resolve_source`），
  找到就标「原图」、排在族员表第一位，也能点「用」切成当前。
- 标注台的源图约定仍是 `source/<干名>.png`（`annotation::source_image_rel_of`）；
  非 png 的原图若以后要进标注台，在同一目录另留一份同干名的 png，原图那份不动。

## 5. 归档台账（追加，不改旧行）

| 日期 | 原件位置 | 档案名 | SHA256 |
|---|---|---|---|
| 2026-12-31 | `G:\pirten-isolation\pirten-workspace\MKPSupportEase\.scratch\5\image.png` | `guides/source/vision-calib-01.png` | `70c6f8140e3f2a899310ab8a48d0292ef7d31fb4b3d8ef2f1bd06cec0375e010` |
| 2026-12-31 | `.scratch\5\IMG20261229135636.jpg`（原 `vision-calib-02-home-z.jpg` 同字节改名） | `guides/source/vision-calib-02.jpg` | `dec21e4897429f1f10dd3f50be24faee9524239d560dc3e0bb2b26319d56916c` |
| 2026-12-31 | 原 `vision-calib-03-photo.jpg`（`.scratch\5` 无对应照片原件） | `guides/source/vision-calib-03.jpg` | `bb3bcb46aaebc797291c21508ba9394596f11bce7e2eb3b3e3eb47ff20c430ad` |
| 2026-12-31 | `.scratch\5\image copy.png`（原 `vision-calib-04-pick.png` 同字节改名） | `guides/source/vision-calib-04.png` | `6da174c6a0d2f1ab6a746e9220a96a84174b447b99e5574a4de6caa2d59de997` |
| 2026-12-31 | `C:\Users\WZY\Downloads\Snipaste_2026-12-31_18-46-56.png` | `guides/source/bbs-support-settings.png` | `3112754727b2274e6bdc2d3173df400d1eabf104e154e9ee84f5d85241271e8f` |
| 2026-12-31 | `.scratch\image.png`（支撑耗材面板截图：支撑/筏层界面 = 1 PETG、界面材料不用于主体） | `guides/source/bbs-support-interface-material.png` | `741254e0759260a14d557a821aecddbcd783787480bff1ae3496bd7190514ae2` |
| 2026-12-31 | `.scratch\image copy.png`（MKP 修改参数「涂胶」页：仅涂模型接触区域开关） | `guides/source/bbs-glue-contact-region.png` | `6d2d87a56c4a7cf1e52fdbb776ca23ac40ba413a3329767732efa381d921a166` |
| 2026-12-31 | `C:\Users\WZY\Downloads\Snipaste_2026-12-31_22-35-06.png`（校准页：X/Y/Z 偏移参数不要改，先校 Z 再校 XY） | `guides/source/calib-z-xy-params.png` | `7cd17b32ff0a5699ea5031494f48d4fa7be830fdc79e4918b16d8aaf7a343045` |

> 2026-12-31 归档时清掉了旧 `guides/source/vision-calib-01-slice.png`（1080×738，
> 是 `.scratch/5/image.png`（1154×789）的缩小重存版，不是原图）。以后不许再发生。

## 6. 常见坑

- `vision-calib-01` 早期把原图缩成 1080×738 再存成 `source/vision-calib-01-slice.png`：
  字节已变、干名也对不上（`vision-calib-01-slice` ≠ `vision-calib-01`），
  结果工作台同族里找不到「原图」，只剩两张带阴影的加工图。**原图别动字节，干名要对上。**
- 未采用的候选照片（如 `.scratch/5` 里那 6 张 `IMG2026*.jpg`）先留在临时素材区，不进档案；
  被采用时再按 §2 归档，免得大图堆进仓库。
- `.scratch/5/overlay_result.png` 是程序输出的检测叠加图，不是原件，不入档案。
