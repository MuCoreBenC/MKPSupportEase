import { chromium } from '/Users/wzy/projects/MKPSupportEase/node_modules/playwright-core/index.mjs'
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'

const [url, outDir, widthRaw, heightRaw, fpsRaw, scaleRaw, screenRaw] = process.argv.slice(2)
const width = parseInt(widthRaw || '900', 10)
const height = parseInt(heightRaw || '640', 10)
const fps = Math.max(1, parseInt(fpsRaw || '60', 10))
const scale = parseFloat(scaleRaw || '1')
const screen = String(screenRaw || '0')
const pixelW = Math.round(width * scale)
const pixelH = Math.round(height * scale)

fs.mkdirSync(outDir, { recursive: true })
const video = path.join(outDir, 'capture.mkv')
const logPath = path.join(outDir, 'capture-ffmpeg.log')
const readyPath = path.join(outDir, 'ready')
const startPath = path.join(outDir, 'video-start.json')

const browser = await chromium.launch({
  channel: 'chrome',
  headless: false,
  args: ['--disable-frame-rate-limit', '--disable-gpu-vsync'],
})
const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: scale })
const page = await context.newPage()

const target = url + (url.includes('?') ? '&' : '?') + 'capture=1'
await page.goto(target, { waitUntil: 'load' })
await page.bringToFront()
try { execFileSync('osascript', ['-e', 'tell application "Google Chrome" to activate'], { stdio: 'ignore' }) } catch {}
await page.waitForTimeout(500)

/* 录 Chrome 页面内容矩形；screenX/Y 是 CSS 点，乘 dpr 才是 ffmpeg 物理像素。 */
const geom = await page.evaluate(() => {
  const dpr = window.devicePixelRatio || 1
  const chromeH = Math.max(0, window.outerHeight - window.innerHeight)
  return {
    dpr,
    raw: {
      screenX: window.screenX,
      screenY: window.screenY,
      outerHeight: window.outerHeight,
      innerHeight: window.innerHeight,
      innerWidth: window.innerWidth,
    },
    crop: {
      x: Math.round(window.screenX * dpr),
      y: Math.round((window.screenY + chromeH) * dpr),
      w: Math.round(window.innerWidth * dpr),
      h: Math.round(window.innerHeight * dpr),
    },
  }
})
fs.writeFileSync(path.join(outDir, 'viewport.json'), JSON.stringify(geom, null, 2))

const logFd = fs.openSync(logPath, 'w')
let ffmpeg = null
try {
  ffmpeg = spawn('ffmpeg', [
    '-hide_banner', '-loglevel', 'error', '-nostats', '-y',
    '-f', 'avfoundation', '-framerate', String(fps), '-pixel_format', 'uyvy422',
    '-i', `${screen}:none`,
    '-vf', `crop=${geom.crop.w}:${geom.crop.h}:${geom.crop.x}:${geom.crop.y}`,
    '-c:v', 'ffv1', '-level', '3', '-coder', '1', '-context', '1', '-g', '1',
    '-progress', 'pipe:1',
    video,
  ], { cwd: process.cwd(), stdio: ['pipe', 'pipe', logFd] })
} catch (e) {
  fs.closeSync(logFd)
  throw e
}

/*
 * 录制时只写连续视频，不做逐帧写盘。
 * ffmpeg 报告第一帧时才写墙钟起点，避免把 spawn 延迟算进 marker。
 */
let firstFrame = false
let progressBuf = ''
ffmpeg.stdout.on('data', chunk => {
  progressBuf += chunk.toString()
  const lines = progressBuf.split('\n')
  progressBuf = lines.pop() || ''
  for (const line of lines) {
    if (!line.startsWith('frame=')) continue
    const n = parseInt(line.slice(6).trim(), 10)
    if (n >= 1 && !firstFrame) {
      firstFrame = true
      fs.writeFileSync(startPath, JSON.stringify({ ts: Date.now() / 1000, fps, crop: geom.crop }))
    }
  }
})

const deadline = Date.now() + 10000
while (Date.now() < deadline) {
  if (ffmpeg.exitCode !== null) break
  if (firstFrame && fs.existsSync(video) && fs.statSync(video).size > 0) break
  await new Promise(resolve => setTimeout(resolve, 25))
}
if (ffmpeg.exitCode !== null || !firstFrame || !fs.existsSync(video) || fs.statSync(video).size === 0) {
  const tail = fs.existsSync(logPath) ? fs.readFileSync(logPath, 'utf8').slice(-600) : ''
  console.error('[capture-html] ffmpeg failed', tail)
  process.exit(1)
}

fs.writeFileSync(readyPath, 'ok')
console.log('[capture-html] ready', `${width}x${height} @${scale}x = ${pixelW}x${pixelH}`, `${fps}fps`, target, JSON.stringify(geom.crop))

async function shutdown() {
  if (ffmpeg && ffmpeg.exitCode === null) {
    try { ffmpeg.stdin.write('q\n') } catch {}
    const exited = new Promise(resolve => ffmpeg.once('exit', resolve))
    const timer = setTimeout(() => { if (ffmpeg.exitCode === null) ffmpeg.kill('SIGTERM') }, 3000)
    await exited
    clearTimeout(timer)
  }
  try { await browser.close() } catch {}
  try { fs.closeSync(logFd) } catch {}
  process.exit(0)
}
process.on('SIGTERM', shutdown)
process.on('SIGINT', shutdown)
setInterval(() => {}, 1000)
