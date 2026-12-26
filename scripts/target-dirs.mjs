/**
 * 两档构建的产物目录（唯一出处）。
 *
 * 规矩只有一条：**feature 决定目录**。
 *
 * ```text
 * 客户端档（默认 feature）              → <repo>/target
 * 工作台档（cargo … --features workbench）→ <repo>/target-workbench
 * ```
 *
 * # 为什么这是硬规矩，不是口味
 *
 * `src-tauri/Cargo.toml` 的 `[lib]` 带 `staticlib` / `cdylib`（Tauri 移动端模板留下的），
 * 而 rustc 给这两种产物**不加 metadata 哈希后缀**：`libmkp_support_ease_lib.{rlib,a,dylib}`
 * 三个名字是固定的（同 workspace 的 `crates/postprocess` / `crates/preset` 产物带
 * `-<16 位 hex>`，能共存）。于是同一个 target 目录里，两套 feature 组合会写同一个路径。
 *
 * 更麻烦的是 cargo **发现不了**：判「新不新」只看 dep-info 的 mtime 与
 * `.fingerprint/*.json` 里那几个哈希，文件内容是 `checksum:false`（不校验）。
 * 后到的覆盖先到的，两边都以为自己的产物是新的。
 *
 * # 判据
 *
 * 跑完任何工作台档命令，`target/debug/deps/libmkp_support_ease_lib.rlib` 的 mtime 必须不变。
 * 变了就是有人绕过了这里（手敲 `cargo … --features workbench` 也算）。
 */
import { fileURLToPath } from 'node:url'
import { join, resolve } from 'node:path'

/** 仓库根（`scripts/` 的上一级）。 */
export const REPO_ROOT = resolve(fileURLToPath(new URL('../', import.meta.url)))

/** 客户端档：`npm run tauri -- dev|build`、`cargo build -p mkp-support-ease`。 */
export const CLIENT_TARGET = join(REPO_ROOT, 'target')

/** 工作台档：`npm run tauri:workbench:*`、`npm run presets`、`check:rust` 的 workbench 那两条。 */
export const WORKBENCH_TARGET = join(REPO_ROOT, 'target-workbench')
