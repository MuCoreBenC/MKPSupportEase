/**
 * 工作台档的 cargo 入口（`npm run presets` / `preview:deliver` / `preview:recover`）。
 *
 * 它只做一件事：把 `CARGO_TARGET_DIR` 钉成 `target-workbench`，再原样转调 cargo 并透传退出码。
 * 理由见 `scripts/target-dirs.mjs` —— 本包 lib 的三份产物没有 metadata 后缀，
 * 两档编译写同一个路径会互相覆盖，而 cargo 只看 mtime、不校验内容。
 *
 * 为什么不直接在 `package.json` 里写 `CARGO_TARGET_DIR=target-workbench cargo …`：
 * 那套前缀赋值只有 POSIX shell 认，Windows 的 cmd 不认；而这个仓有 Windows CI 与 installer crate。
 *
 * 用法：`node scripts/cargo-workbench.mjs run --quiet -p mkp-support-ease --features workbench --bin presets --`
 */
import { spawn } from 'node:child_process'
import { WORKBENCH_TARGET } from './target-dirs.mjs'

const argv = process.argv.slice(2)
if (argv.length === 0) {
  console.error('用法：node scripts/cargo-workbench.mjs <cargo 子命令> [参数…]')
  process.exit(2)
}

const child = spawn('cargo', argv, {
  stdio: 'inherit',
  env: { ...process.env, CARGO_TARGET_DIR: WORKBENCH_TARGET },
})

child.on('exit', (code, signal) => {
  process.exit(code ?? (signal ? 1 : 0))
})
