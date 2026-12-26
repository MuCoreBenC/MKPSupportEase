# SOP：测试三个编译

> 用户说「**测试三个编译**」「编三个让我试试」，就走这一页，不要再问一遍细节。

## 1. 一句话

给一个起点版本，**往后**编三个连续预览号的 `.app`，编完版本号**停在起点**，再生成对应三批测试预设。

```text
起点 0.1.1-preview.4  →  编 4 / 5 / 6  →  版本号停在 4
起点 0.0.20-preview.6 →  编 6 / 7 / 8  →  版本号停在 6
```

## 2. 起点怎么定

| 情况 | 起点 |
| --- | --- |
| 用户直接说了号（「测 6/7/8」） | 用他说的最小号 |
| 没说号，只说了「三个编译」 | 读 `version.toml` 的当前号 |
| 工作区停在某个测试号（如 6） | 就是这个号，不要再往前推 |

**方向永远是往后**。不要「从当前版本往前推三个」——那是另一种需求，要单独确认。

## 3. 命令

```bash
# 起点 6，编 6/7/8，编完停在 6
npm run build:three -- --from 0.0.20-preview.6 --force --presets

# 先看会做什么，不写一个字节
npm run build:three -- --from 0.0.20-preview.6 --dry-run
```

参数：

| 参数 | 作用 |
| --- | --- |
| `--from <x.y.z-preview.N>` | 起点；缺省读 `version.toml` |
| `--force` | 已存在的 `.app` 也重编（**换了代码就要加**） |
| `--presets` | 编完顺手生成 development 测试预设 |
| `--only <N>` | 只编三个里的一个号（断点续跑） |
| `--features <name>` | 给这次构建加 cargo feature（用于真实改变能力清单） |
| `--out-name <dir>` | 换产物目录名，避免覆盖普通测试包 |
| `--dry-run` | 只打印计划，不改版本、不编译 |

结构能力差异验收要编**第四个**客户端（不是只改版本号）：

```bash
npm run build:three -- --from 0.0.20-preview.8 --only 8 --force \
  --features compat-probe-limited --out-name probe-limited-preview.8
```

`compat-probe-limited` 会把探针字段从**编进二进制的能力清单**（`parsed` / `editable`）里真的去掉，
不是改测试数据、也不是伪造 IPC 返回值；所以同一份 `requiredFields` 在它上面会判「缺字段」。

## 4. 产物与验收

```text
target/local-clients/preview.<N>/SupportEase.app
```

- 只有 `.app`，**不留 dmg**（脚本会把目录里遗留的 dmg 删掉）。
- 包自报版本必须等于目录名：脚本用
  `plutil -extract CFBundleShortVersionString raw` 读 `Info.plist`，不等就停下，不把错号包放进目录。
- 双击后设置页应显示「安装版」徽章（构建类型由入口注入，不从路径推断）。

## 5. 测试预设对应关系

`--presets` 会跑 `node scripts/make-development-snapshot.mjs --from <起点>`，在 development 空间生成三批：

| 批次 | Tag | 内容差异 | `targetClientVersions` |
| --- | --- | --- | --- |
| 第 1 批（起点） | `test-preset-v<base>.<N>` | compat 预设零字段 | `[起点]` |
| 第 2 批（+1） | `test-preset-v<base>.<N+1>` | 加 A–G 字段 | `[起点, +1]` |
| 第 3 批（+2） | `test-preset-v<base>.<N+2>` | 改值 / 删字段 | `[+1, +2]` |

于是三个客户端各自只看到自己那批：起点只认第 1 批、+1 认 1+2、+2 认 2+3。
基准（`<base>`）与三个号都从起点推导，换基准（`0.1.1-preview.4`）不用改代码。

不再生成 development 测试预设快照（生成器已删）。需要在隔离数据根造旧版样本时，用
`node scripts/seed-legacy-samples.mjs --data-root <隔离根>`；它不碰仓库交付目录。
**不跑** `presets generate` / `presets publish`。

## 6. 版本号与发布

- 「停在起点」会把 `version.toml` 与四个派生文件（`package.json`、`tauri.conf.json`、`Cargo.toml`、`Cargo.lock`）写回起点。**不要提交这次回退**，它是本地测试痕迹。
- 只有**没打过 tag** 的号才能这么往回停。动手前确认：`git tag -l 'v<base>-preview*'`；已经发过的号不许回退。
- 真发版前必须跑 `npm run version:ensure`：它按远端状态收敛到下一个待交付号，会把测试号自动纠正回来。

## 7. 失败恢复

| 现象 | 怎么办 |
| --- | --- |
| 编译中途 Ctrl-C / 报错 | 脚本 `finally` 会把版本号写回起点；直接重跑同一条命令，已完成的包会跳过 |
| 进程被强杀，版本停在中间号 | `node scripts/version.mjs sync` 按 `version.toml` 重算派生；再把 `version.toml` 改回起点 |
| 包内版本与目录名不等 | 脚本已拦下；删掉那个目录重跑，别手改 `Info.plist` |
| 三个包都编完但预设不对 | 重跑 `node scripts/make-development-snapshot.mjs --from <起点>` |

## 8. 收工口径

报告里给：起点、三个号、每个 `.app` 的路径与包内版本、三批预设的 Tag 与 `targetClientVersions`、
以及最后 `version.toml` 停在哪个号。
