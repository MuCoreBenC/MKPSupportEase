# 资产怎么来 · 以后加新机型怎么生成

> 这份文档回答一个问题：**界面上的那些图（引导图 / 机型图 / 品牌 logo）是谁生成的、放在哪、以后加了新机型要怎么补。**
> 只写怎么做；为什么这样分（三层生成物）见 `AGENTS.md §1` / `§3.5`。

## 1. 两类图，别混

| 类别 | 是什么 | 在哪 | 谁给它登记 |
|---|---|---|---|
| **「打开方式」引导图** | 教用户在系统里怎么把本程序设成 `.3mf` 的打开方式（浅 / 深两版） | `presets/assets/guides/` | `presets/assets.toml` |
| **机型图** | 每个机型一张外观图（卡片 / 详情用） | `presets/assets/printers/` | `presets/assets.toml` |
| **品牌 logo** | 厂商标识 | `presets/assets/brands/` | `presets/assets.toml` |

工作台标注台那套（PS 式源稿 + 渲染成品）也在 `presets/assets/` 下，属于**引导图/标注**这一类，
源稿与成品一起入库。

## 2. 目录长什么样

```text
presets/assets/                  ← 唯一源（入库）
├── guides/
│   ├── open-with-light.rendered.webp     ← 成品（界面实际用这个）
│   ├── open-with-dark.rendered.webp
│   ├── open-with.anno.json               ← 标注源稿（工作台标注台读写）
│   └── source/                           ← 原图档案（<干名>.<原扩展名>，原字节；见 IMAGE-INTAKE-SOP.md）
├── printers/
│   └── a1.webp / p1s.webp / …
└── brands/
    └── bambu-lab-logo.svg
presets/assets.toml              ← 台账：path / type / delivery
client-assets/                   ← 生成物（**不入库**，删了会自动重建）
```

`client-assets/` 里那份 `GENERATED.md` 是给读的人看的，程序只读 `manifest.json` 与 `assets/**`。

## 3. 怎么生成（不需要记命令）

同步**只由 vite 插件触发**（`tools/assets/plugin.mjs` → `tools/assets/sync.mjs`）：

```text
presets/assets.toml (delivery 的唯一输入) + presets/assets/** (文件唯一源)
        │
        │  npm run build / build:workbench / npx vite build 都会先经过
        ▼
client-assets/assets/<与 URL 同形的树>
```

对账语义是「目标文件本身就是状态」：期望有、目标没有 ⇒ 写入；两边 SHA 不同 ⇒ 覆盖；
SHA 相同 ⇒ skip；目标有、期望没有 ⇒ **删除**。所以**永远不用手工删 `client-assets/`**，
把台账改对再构建一次就同步了。

## 4. 加一个新机型要做什么

1. 把机型图放进 `presets/assets/printers/<机型>.webp`（推荐 webp，小；与现有图同尺寸比例）。
2. 在 `presets/assets.toml` 里加一行登记：

   ```toml
   [entries."printers/<机型>.webp"]
   path = "printers/<机型>.webp"
   type = "printer"
   delivery = "bundled"
   ```

3. 跑一次构建（`npm run build`），`client-assets/` 会自己多出这一份。
4. 跑 `npm run check:artifacts` —— 三层生成物的闸。

**只改 `client-assets/` 是白改**：它是产物，下一次构建会被台账覆盖回去。

## 5. 以后要换引导图

改 `presets/assets/guides/` 里的**成品**（`.rendered.webp`）；源稿 `source/*.png` 与
`open-with.anno.json` 一起留着，标注台还能再编辑。台账里的 path 不用动 —— 名字没变，
对账会按 SHA 判定「改过 ⇒ 覆盖」。

## 6. 判据在哪

| 守什么 | 判据 |
|---|---|
| 台账与目录一份不差、文件字节与台账一致 | `crates/preset/tests/` 里 `builtin_presets_match_dir` 同族的资产断言 + `npm run check:artifacts` |
| 三层生成物不许「顺手带上」 | `scripts/check-artifact-boundary.mjs`（`npm run check:artifacts`） |
| 客户端能解析内置预设（含 `mkp_source` 语义） | `builtin_presets_are_readable_by_the_client_without_legacy_header` |

## 7. 加投影（同族变体，2026-12-02）

工作台 → 资产库 → 选中一张图 → 详情卡里的「加投影…」。

它把那张图**缩小居中、四周留白、切圆角、垫一层柔和阴影**，产出一张**新图**：
`guides/bambu-menu.rendered.webp` → `guides/bambu-menu.rendered.frame.webp`。
**画布尺寸与原图一致**（内容占比 88%），客户端那边所有 `max-width` / 宽高比都不用动。

### 三条口径

- **原图不动**：新图是另一个文件；原图与标注源稿原地留着，随时能切回去。
- **客户端零改动**：客户端只读 `path` 指向的那张字节，不做任何渲染。缓冲、生成都在工作台。
- **可叠加**：拿 `.rendered.webp` 加投影就是「标注 + 圆角」；反过来先加投影再去标注台，
  得到的是「圆角 + 标注」。两条路都不用动 `AnnoDoc` 的坐标 —— 这是纯栅格操作。

### 同族怎么记

`presets/assets.toml` 的 `[[assets]]` 多一格（可缺省）：

```toml
[[assets]]
id = 'guide-bambu-menu'
path = 'guides/bambu-menu.rendered.frame.webp'   # 当前选用的那张
variants = ['guides/bambu-menu.rendered.webp']   # 同族里其余的（原图）
```

- `path` = **当前选用的那一张**，交付链与客户端只认它；
- `variants` = 同族其余成员，只留档，不进交付；
- 切换 = 把两者**对调**（详情卡「同族」那一行点一下），一个文件都不搬、不覆盖。

### 参数

弹窗右边五个格子都能改：内边距 % / 圆角 px / 阴影模糊 / 向下偏移 px / 阴影浓度 %。
出厂那套是 6% / 12px / **10** / 8px / 28%（`FrameParams::default()`），对着 macOS 窗口截图的
常见近似值取的：Big Sur 起窗口圆角 10~12px，阴影约 `0 8px 30px rgba(0,0,0,.3)`。

阴影在合成时是**两层**，八个旋钮全在界面上：

| 组 | 参数 | 出厂 | 作用 |
|---|---|---|---|
| 形状 | 左右留白 / 上下留白 / 圆角 | 6% / 6% / 12px | 两个方向分开填（截图多半是横向的） |
| 接触阴影 | 模糊 / 下移 / 浓度 | 10 / 8px / 28% | 贴边那一层，决定边缘立不立得住 |
| 环境光 | 模糊 / 下移 / 浓度 | 30 / 20px / 12.6% | 大而淡那一层，决定"离地多高" |

### 调参台

「加投影」弹窗右上角那颗**「调参台…」**打开的是另一套东西：**不碰任何资产**。

- 左边一张、右边一张，每张都可以**从资产库选**或**从本地文件选**；
- 同一套参数渲两次，并排比；
- **左槽是原图**（选完立刻显示，不过后端渲染），右槽才是加投影的结果；
- 「渲染预览」才渲（不自动、不闪）、跑在**非主线程**（`#[tauri::command(async)]`），
  渲的时候有一条走的细进度条；两张都能点开放大；
- 「用这套参数」把结果送回加投影弹窗；「回到上次」退回打开时那套；
- 调好的几套可以**命名保存**（`localStorage` 的 `mkpse.framePresets`）、点一下换回来、可删。
  它只是这台机器上的偏好，不进 `presets/`、不进交付。

对照台在弹窗左侧：**原图（未处理）与加投影后并排**，同一块底色、同一显示高度 ——
调参数时看的就是这一对。点任意一张都能放大，放大层里也能切白 / 深。

- **改参数不会自动重渲**：点「预览」才用当前这组数渲一次。
- 「应用」只认**预览过的那组**（参数改了没预览时它是灰的）—— 看到的和落盘的必须是同一份。
- 越界值后端会夹（`FrameParams::sanitized`）：留白最多 45%、浓度 0~1、模糊 0~80。

浅色预览的底是**纯白**，深色是 `#1c1d1f`；点图放大后还能切「白 / 深 / 无」三种底看观感。

### 干名：变体必须与源图同名

派生后缀一律折回同一个干名（`presetdata::assets::base_stem`）：

```
bambu-menu.rendered.frame.webp  →  bambu-menu
bambu-menu.rendered.webp        →  bambu-menu
```

原因：标注台按**干名**去找 `guides/source/<干名>.png` 与 `<干名>.anno.json`。
干名跟着 `.frame` 变过一次，结果是「标注台画布全黑、源稿另起一份」。两处
（`annotation::source_image_rel_of` 与 `Assets::anno_stem_of`）用的是同一个函数，别再各写一份。

### 用回原图

- 弹窗底部：已经加过投影的那张会多一颗「用回原图」，一点就把台账指回同族里上一张。
- 详情卡「同族」那一行：点任意文件名即可切过去。两处都不搬文件、不重新渲染。

## 8. 原图档案（收图 SOP，2026-12-31）

用户给的任何图片，**先原样复制进 `presets/assets/guides/source/`、改好名，再谈加工**：
文件名 `<干名>.<原始扩展名>`、字节与原件逐字节一致（SHA256 相同）、不裁剪不缩放不转码，
也不加圆角 / 阴影。完整步骤、归档台账与禁止项见
[`docs/IMAGE-INTAKE-SOP.md`](IMAGE-INTAKE-SOP.md)。

同族按干名在 `source/` 里找 `<干名>.png|jpg|jpeg|webp` 作「原图」；原图那份永远留在原地。
`guides/source/` 里出现加工后的图（或被改过字节的原图）就是做错了。
