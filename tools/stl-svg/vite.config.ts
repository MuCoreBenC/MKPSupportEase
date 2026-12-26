// 校准板「模型 → 可点击 SVG」工作台的独立 dev server 配置。
// 只跑工作台（calibFs 写盘端点只在这里生效，不进产品 vite.config.ts）。
import { defineConfig } from 'vite'
import { readFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'
import { calibFs } from './server/calibFs.mjs'

const ROOT = fileURLToPath(new URL('../..', import.meta.url))

/** 用户交付的两份 STL 就在 F: 盘，本地直接读出来给页面用（只读，不谈网络） */
const SAMPLES = {
  'ease2-zoffset': 'F:/工程文件/3D打印/[v2.0]A1MINI新型MKP组件全盘1026/校准模型-ZOffset EASE2svg.stl',
  'ease1-precise': 'F:/工程文件/3D打印/[v2.0]A1MINI新型MKP组件全盘1026/校准模型-Precise EASE1svg.stl',
}

function sampleStl() {
  return {
    name: 'stl-svg-sample',
    apply: 'serve',
    configureServer(server) {
      server.middlewares.use('/__stl', async (req, res) => {
        const key = (req.url ?? '').replace(/^\//, '').split('?')[0]
        const file = SAMPLES[key]
        if (!file) {
          res.statusCode = 404
          res.end('unknown sample')
          return
        }
        try {
          const buf = await readFile(file)
          res.statusCode = 200
          res.setHeader('Content-Type', 'application/octet-stream')
          res.setHeader('Content-Length', String(buf.length))
          res.setHeader('Cache-Control', 'no-store')
          res.end(buf)
        } catch (e) {
          res.statusCode = 500
          res.end(String(e))
        }
      })
    },
  }
}

export default defineConfig({
  root: ROOT,
  plugins: [calibFs(), sampleStl()],
  server: {
    host: '127.0.0.1',
    port: 5323,
    strictPort: true,
    open: process.env.STL_SVG_OPEN === '0' ? false : '/tools/stl-svg/index.html',
    /* 与仓库根 vite.config.ts 同一个坑：不忽略构建产物目录，Windows 上 chokidar
      会把整个 target/ 抓进来，首个请求之后整台 dev server 被拖死（页面白屏/无样式） */
    watch: {
      ignored: [
        /[\\/](node_modules|\.git|target|target-workbench|target-installer|dist|dist-portable|dist-presets|client-assets|tmp-shots|tmp-port|local-reference|\.scratch|\.codebuddy|\.playwright-cli)($|[\\/])/,
        /[\\/]src-tauri($|[\\/])/,
        /[\\/]installer($|[\\/])/,
        /[\\/]crates[\\/][^\\/]+[\\/]target[\\/]/,
      ],
    },
  },
  clearScreen: false,
})
