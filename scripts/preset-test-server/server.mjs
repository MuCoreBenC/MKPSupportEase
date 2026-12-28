#!/usr/bin/env node
/*
 * **本地官方源测试服务**（2026-10-08）。
 *
 * # 它解决的那件事
 *
 * 「我只是想测更新功能，为什么每次都要真的发布到云端？」
 *
 * 这个服务把一份**已发布形状的交付根**（`source.json` + `catalog.json` + `manifest.json`
 * + `release.json` + 交付文件）用普通 HTTP 端出去，客户端**不知道它是测试源** ——
 * 它还是走 catalog / manifest / 寻址规则 / SHA 校验 / 下载管道那一条真链。
 * 生产也还是同一个客户端逻辑，换的只是源地址（见 `dev.mjs` 注入的
 * `MKPSE_PRESET_SOURCE_URL`，只在 debug 构建里生效）。
 *
 * # 用法
 *
 * ```bash
 * npm run preset-source:dev            # 端仓库里的 presets（默认 127.0.0.1:8787）
 * node server.mjs --root <某预设根> --port 8787
 * ```
 *
 * # 端哪一份：`--root` → `PRESET_TEST_ROOT` → 仓库 `presets/`
 *
 * 第二档那个环境变量是给**工作台那颗按钮**用的（2026-10-08）：它起的永远是
 * `npm run preset-source:dev` 这同一条命令（`package.json` 里那行是契约），
 * 换源换的是环境变量 —— 于是"换源"不必给这条命令另开一条 argv 路径。
 * 参数仍然优先（手敲命令时照旧 `--root` 说了算）。
 *
 * # 开发快照身份（2026-12-10 起，旧 bump-serial 退役）
 *
 * `--channel development`（或默认开发模式）时，返回的 `catalog.json` 显式声明
 * `sourceChannel=development` + `developmentRevision`，并给 `assetReleases` 的每项
 * 换成开发快照 Tag（`dev-<revision>-<assetKey>`）—— **只改响应，盘上一个字节不动**。
 *
 * 为什么不再拨正式号：正式身份已是 Tag，没有序号可拨。开发源反复生成新内容时，
 * 客户端靠开发快照身份判「这是新快照」⇒ 正常更新，不再误报正式源的数据异常。
 * 开发快照与正式 Tag 共用同一套解析/SHA/兼容/下载逻辑，只是身份来源不同。
 *
 * ★ `publishedAt` 不改写：它是发布时刻，只做展示。
 *
 * 起好之后可以把它填进「设置 → 高级设置 → 预设数据源 → 自定义地址」，
 * 或者用 `npm run dev:test-update` 让 dev 脚本自动注入。
 *
 * # 本地发布覆盖（2026-11-06）
 *
 * `--local-release [目录]`（或 `PRESET_TEST_LOCAL_RELEASE`）打开一份**覆盖层**：
 * 请求 `/delivery/<名字>` 时**先在本地发布目录里找**，找到就用它，找不到才回落到
 * 仓库里的 `preset-data/production/delivery/`。默认目录是 `target/local-release`
 * （由 `scripts/local-release.mjs` 写）。
 *
 * 这样"测一次更新"不用发版：本地清单里那支 zip 就是刚编出来的 `.app.zip`，
 * 客户端照旧走 catalog / manifest / 寻址 / SHA / 下载 / 替换那条真链。
 *
 * ★ **只改响应，盘上一个字节不动**（与 `--bump-serial` 同一个口径）：
 *   `preset-data/production/delivery/release-preview.json` 是发过的产物，不许为了测试去改它。
 *
 * ★ **不引任何依赖**（`node:http` + `node:fs`）：它是个测试脚手架，不该进 package.json
 * 的依赖树，也不该被 `check-zero-network.mjs`（那份只扫 `src-tauri/src` 与 `src/api`）
 * 牵连 —— 客户端正式代码里一个网络符号都不多。
 */

import { createServer } from 'node:http'
import { readFile } from 'node:fs/promises'
import { existsSync, statSync } from 'node:fs'
import { extname, join, normalize, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = fileURLToPath(new URL('.', import.meta.url))

const argv = process.argv.slice(2)
const argOf = (name, fallback) => {
  const at = argv.indexOf(name)
  return at >= 0 && argv[at + 1] !== undefined ? argv[at + 1] : fallback
}

const PORT = Number(argOf('--port', process.env.PRESET_TEST_PORT ?? 8787))
const HOST = argOf('--host', '127.0.0.1')
/* 端哪一份：`--root` 参数 → `PRESET_TEST_ROOT`（工作台换源走这一条）→ 仓库正式交付的发布根
   （presets/ 的唯一正式交付面是 preset-data/production/delivery；filesRoot=".." 的上一级是 production） */
const ROOT = resolve(
  argOf('--root', process.env.PRESET_TEST_ROOT ?? join(HERE, '..', '..', 'preset-data', 'production')),
)
/* 开发渠道：显式声明 sourceChannel=development + 开发快照身份。
   旧 --bump-serial / PRESET_TEST_BUMP_SERIAL 已退役，不再存在。 */
const DEV_CHANNEL = argOf('--channel', '') === 'development'
const DEV_REVISION = argOf('--dev-revision', `dev-${Date.now().toString(36)}`)

/* 本地发布覆盖层：`--local-release [目录]` → `PRESET_TEST_LOCAL_RELEASE` → 关。
   给了这一格，`/delivery/<名字>` 会**先**去那份目录里找（找到就顶掉仓库里那一份）。 */
const DEFAULT_LOCAL_ROOT = join(HERE, '..', '..', 'target', 'local-release')
const LR_AT = argv.indexOf('--local-release')
const LR_ENV = process.env.PRESET_TEST_LOCAL_RELEASE
const LOCAL_ROOT = (() => {
  if (LR_AT >= 0) {
    const next = argv[LR_AT + 1]
    return resolve(next !== undefined && !next.startsWith('--') ? next : DEFAULT_LOCAL_ROOT)
  }
  if (LR_ENV === undefined || LR_ENV === '') return ''
  return resolve(LR_ENV === '1' ? DEFAULT_LOCAL_ROOT : LR_ENV)
})()

/** 那份目录里有没有一份现成的清单（决定要不要提醒"你忘了打开覆盖"） */
const localManifestName = () =>
  ['release-preview.json', 'release.json'].find((n) =>
    existsSync(join(DEFAULT_LOCAL_ROOT, n)),
  ) ?? null

/** `path` 是不是在 `dir` 底下（防穿越；`dir` 自身也算） */
const inside = (path, dir) => path === dir || path.startsWith(dir + sep)

/**
 * 这一条请求本地有没有货。
 *
 * 只在 `/delivery/…` 这一层覆盖：`source.json` / `catalog.json` 仍然来自仓库那份
 * ——本地发布只声明"软件新版本在哪儿"，不参与预设数据。
 */
function localOverride(rel) {
  if (LOCAL_ROOT === '' || !rel.startsWith('delivery/')) return null
  const cand = resolve(LOCAL_ROOT, normalize(rel.slice('delivery/'.length)))
  if (!inside(cand, LOCAL_ROOT)) return null
  if (!existsSync(cand) || !statSync(cand).isFile()) return null
  return cand
}

const TYPES = {
  '.json': 'application/json; charset=utf-8',
  '.toml': 'text/plain; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
  '.log': 'text/plain; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.zip': 'application/zip',
  '.dmg': 'application/x-apple-diskimage',
}

const server = createServer((req, res) => {
  const url = new URL(req.url ?? '/', `http://${HOST}:${PORT}`)
  const rel = decodeURIComponent(url.pathname).replace(/^\/+/, '')
  /* 目录访问试 `source.json`：写地址时少写一截也能用（与客户端那两条读法同一套宽容） */
  const target =
    localOverride(rel) ??
    resolve(ROOT, normalize(rel === '' || rel.endsWith('/') ? `${rel}source.json` : rel))
  /* 防穿越：只端出 ROOT（或本地发布目录）底下的东西 */
  if (!inside(target, ROOT) && !(LOCAL_ROOT !== '' && inside(target, LOCAL_ROOT))) {
    res.writeHead(403, { 'content-type': 'text/plain; charset=utf-8' }).end('只能读测试根底下的文件')
    return
  }
  readFile(target).then(
    (buf) => {
      /* 只碰 `catalog.json` 这一份响应，其余字节原样（盘上一个字节不动） */
      if (DEV_CHANNEL && target.endsWith(`${sep}catalog.json`)) {
        try {
          const catalog = JSON.parse(buf.toString('utf8'))
          /* 开发渠道：身份来自快照 ID，不是正式 Tag；每次 generate 得到新快照身份。
             客户端据此判正常更新，不误报正式源的数据异常。 */
          catalog.sourceChannel = 'development'
          catalog.developmentRevision = DEV_REVISION
          if (Array.isArray(catalog.assetReleases)) {
            catalog.assetReleases = catalog.assetReleases.map((r) => ({
              ...r,
              tag: `dev-${DEV_REVISION}-${r.assetKey ?? 'asset'}`,
            }))
          }
          buf = Buffer.from(JSON.stringify(catalog, null, 2), 'utf8')
        } catch {
          /* 读不出 JSON 就照原样端出去 —— 客户端那边会如实说"目录读不出来"，
             比在这里编一份坏目录强 */
        }
      }
      res
        .writeHead(200, {
          'content-type': TYPES[extname(target)] ?? 'application/octet-stream',
          'content-length': buf.length,
          /* 测试源要能"改了立刻看见"：别让任何一层缓存住旧字节 */
          'cache-control': 'no-store',
        })
        .end(buf)
    },
    () => {
      res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' }).end(`没有这个资源：${rel}`)
    },
  )
})

server.listen(PORT, HOST, () => {
  console.log(`[preset-test-server] 根：${ROOT}`)
  console.log(`[preset-test-server] 地址：http://${HOST}:${PORT}`)
  console.log('[preset-test-server] 填进「设置 → 高级设置 → 预设数据源 → 自定义地址」，')
  console.log('[preset-test-server] 或 `npm run dev:test-update` 自动注入（debug 构建才认）')
  if (LOCAL_ROOT !== '') {
    const has = ['release-preview.json', 'release.json'].filter((n) =>
      existsSync(join(LOCAL_ROOT, n)),
    )
    if (has.length > 0) {
      console.log(`[preset-test-server] ★ 本地发布覆盖：${LOCAL_ROOT}（${has.join('、')}）`)
      console.log('[preset-test-server]   客户端「重新检查」看到的就是这一份，不用发版')
    } else {
      console.log(`[preset-test-server] 本地发布覆盖开着，但 ${LOCAL_ROOT} 里没有清单 ——`)
      console.log('[preset-test-server]   先跑 npm run local-release')
    }
  } else {
    /*
     * ★ 2026-11-06 作者真踩过一次：`npm run local-release` 造好了 preview.4，
     *   起服务时忘了 `--local-release`，客户端拿到的还是仓库里那份（preview.2），
     *   界面上写着"已是最新" —— 而**终端里一个字都没有**，看不出来服务端给的是谁。
     *   所以这里主动喊一声：清单在，只是这次没打开覆盖。
     */
    const manifest = localManifestName()
    if (manifest !== null) {
      console.log('')
      console.log('\u001b[33m⚠ 本地发布已就绪，但这次**没打开覆盖**\u001b[0m')
      console.log(`  ${DEFAULT_LOCAL_ROOT} 里有 ${manifest}，可是现在端的是仓库里那份`)
      console.log('  preset-data/production/delivery/ —— 客户端「重新检查」看到的还是已发布的那一版。')
      console.log('  要测更新请这样起：npm run preset-source:dev -- --local-release')
      console.log('')
    }
  }
})
