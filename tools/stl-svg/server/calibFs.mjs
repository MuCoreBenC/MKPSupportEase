/**
 * 只在 dev 生效的写盘端点：工作台是浏览器页面，没有文件系统，
 * 「打开正在用的板」与「写回项目」都要靠它落地。
 *
 * 三个端点：
 *   GET  /__calib/list           → { models }            扫 src/calib/*.generated.ts
 *   GET  /__calib/read?model=x   → { model, ts, config }  config 缺失给 null
 *   POST /__calib/write          → { ok, wrote }          同时覆盖 src/calib 与 public/calib
 *
 * 安全边界：板名白名单 + 只允许四个固定文件名 + 落点必须仍在这两个目录内，
 * 三道一起卡住路径穿越；`apply: 'serve'` 保证生产构建里根本不存在这些端点。
 *
 * 跟 scripts/*.mjs 一样写成 .mjs：这个仓库没装 @types/node，Node 侧的代码都不进 tsc。
 * 类型给在同名 .d.mts 里，vite.config.ts 那边照样有提示。
 */
import { promises as fs } from 'node:fs'
import path from 'node:path'

/** 板名：小写字母数字连字符 —— 与工作台 loadFile() 的 id 规则同口径 */
const MODEL = /^[a-z0-9][a-z0-9-]{0,60}$/

/** 允许写的四种产物，别的名字一律拒绝 */
const KINDS = ['generated.ts', 'svg', 'hotspots.json', 'config.json']

const TS_SUFFIX = '.generated.ts'
const MAX_BODY = 8 * 1024 * 1024

const json = (res, code, body) => {
  res.statusCode = code
  res.setHeader('Content-Type', 'application/json; charset=utf-8')
  res.setHeader('Cache-Control', 'no-store')
  res.end(JSON.stringify(body))
}

async function readBody(req) {
  const chunks = []
  let size = 0
  for await (const c of req) {
    size += c.length
    if (size > MAX_BODY) throw new Error('请求体过大')
    chunks.push(c)
  }
  return Buffer.concat(chunks).toString('utf8')
}

export function calibFs() {
  return {
    name: 'calib-fs',
    apply: 'serve',
    configureServer(server) {
      const root = server.config.root
      const srcDir = path.resolve(root, 'src/calib')
      const pubDir = path.resolve(root, 'public/calib')

      /** 落点必须仍在这两个目录里 —— 白名单之外的第二道闸 */
      const inside = (file) =>
        file.startsWith(`${srcDir}${path.sep}`) || file.startsWith(`${pubDir}${path.sep}`)

      const target = (model, kind) => path.join(pubDir, model, `${model}.${kind}`)
      /** 应用真正 import 的那一份，另外单独占一个落点 */
      const srcTarget = (model) => path.join(srcDir, `${model}${TS_SUFFIX}`)

      server.middlewares.use('/__calib/list', async (_req, res) => {
        try {
          const names = (await fs.readdir(srcDir))
            .filter((f) => f.endsWith(TS_SUFFIX))
            .map((f) => f.slice(0, -TS_SUFFIX.length))
            .filter((m) => MODEL.test(m))
            .sort()
          json(res, 200, { models: names })
        } catch (err) {
          json(res, 500, { error: `列不出板：${err.message}` })
        }
      })

      server.middlewares.use('/__calib/read', async (req, res) => {
        const model = new URL(req.url ?? '', 'http://x').searchParams.get('model') ?? ''
        if (!MODEL.test(model)) return json(res, 400, { error: `板名不合法：${model}` })
        try {
          const ts = await fs.readFile(srcTarget(model), 'utf8')
          // config.json 是可选的：只补 hover 三个开关那类产物里没有的参数，缺了也能编辑
          const config = await fs.readFile(target(model, 'config.json'), 'utf8').catch(() => null)
          json(res, 200, { model, ts, config })
        } catch (err) {
          json(res, 404, { error: `读不到「${model}」：${err.message}` })
        }
      })

      server.middlewares.use('/__calib/write', async (req, res) => {
        if (req.method !== 'POST') return json(res, 405, { error: '只接受 POST' })
        const wrote = []
        try {
          const body = JSON.parse(await readBody(req))
          const model = body.model ?? ''
          if (!MODEL.test(model)) return json(res, 400, { error: `板名不合法：${model}` })

          // 先把四份都校验齐再动手：写一半的板比不写更难收拾
          const files = body.files ?? {}
          for (const kind of KINDS) {
            if (typeof files[kind] !== 'string' || !files[kind]) {
              return json(res, 400, { error: `缺少 ${kind}` })
            }
          }

          await fs.mkdir(path.join(pubDir, model), { recursive: true })
          // 五个落点：public 四份归档 + src 那份「应用 import 的真身」
          const jobs = [
            ...KINDS.map((kind) => [target(model, kind), files[kind]]),
            [srcTarget(model), files['generated.ts']],
          ]
          for (const [file, text] of jobs) {
            if (!inside(file)) return json(res, 400, { error: `落点越界：${file}` })
            await fs.writeFile(file, text, 'utf8')
            wrote.push(path.relative(root, file).replace(/\\/g, '/'))
          }
          json(res, 200, { ok: true, wrote })
        } catch (err) {
          json(res, 500, { error: err.message, wrote })
        }
      })
    },
  }
}
