import { chromium } from '/Users/wzy/projects/MKPSupportEase/node_modules/playwright-core/index.mjs'
import fs from 'node:fs'
import path from 'node:path'

const [url, outDir, widthRaw, heightRaw, fpsRaw, scaleRaw] = process.argv.slice(2)
const width = parseInt(widthRaw || '900', 10)
const height = parseInt(heightRaw || '640', 10)
const fps = parseInt(fpsRaw || '60', 10)
const scale = parseFloat(scaleRaw || '1')
const pixelW = Math.round(width * scale)
const pixelH = Math.round(height * scale)

fs.mkdirSync(outDir, { recursive: true })
const framesDir = path.join(outDir, 'frames')
fs.mkdirSync(framesDir, { recursive: true })
const manifest = path.join(outDir, 'manifest.jsonl')
fs.writeFileSync(manifest, '')

const browser = await chromium.launch({
  channel: 'chrome',
  headless: false,
  args: ['--disable-frame-rate-limit', '--disable-gpu-vsync'],
})
const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: scale })
const page = await context.newPage()
const cdp = await context.newCDPSession(page)

let seq = 0
cdp.on('Page.screencastFrame', async ({ data, sessionId, metadata }) => {
  const name = `frame-${String(seq++).padStart(6, '0')}.jpg`
  fs.writeFileSync(path.join(framesDir, name), Buffer.from(data, 'base64'))
  fs.appendFileSync(manifest, JSON.stringify({ ts: Number(metadata.timestamp), file: name }) + '\n')
  try { await cdp.send('Page.screencastFrameAck', { sessionId }) } catch {}
})

await cdp.send('Page.enable')
await cdp.send('Page.startScreencast', {
  format: 'jpeg',
  quality: 100,
  everyNthFrame: 1,
  /* 不缩小：逻辑视口 × Retina 倍数，输出原始物理像素 */
  maxWidth: pixelW,
  maxHeight: pixelH,
})

const target = url + (url.includes('?') ? '&' : '?') + 'capture=1'
await page.goto(target, { waitUntil: 'load' })

/* CDP screencast 只在画面有变化时出帧；这个 1px 泵让静态页也持续产生帧。 */
await page.evaluate(() => {
  const pump = document.createElement('div')
  pump.style.cssText = 'position:fixed;right:0;bottom:0;width:1px;height:1px;pointer-events:none;z-index:2147483647'
  document.body.appendChild(pump)
  const tick = () => {
    pump.style.transform = `translateX(${Math.round(performance.now()) % 2}px)`
    requestAnimationFrame(tick)
  }
  requestAnimationFrame(tick)
})

fs.writeFileSync(path.join(outDir, 'ready'), 'ok')
console.log('[capture-html] ready', `${width}x${height} @${scale}x = ${pixelW}x${pixelH}`, fps, target)

async function shutdown() {
  try { await cdp.send('Page.stopScreencast') } catch {}
  await browser.close()
  process.exit(0)
}
process.on('SIGTERM', shutdown)
process.on('SIGINT', shutdown)
setInterval(() => {}, 1000)
