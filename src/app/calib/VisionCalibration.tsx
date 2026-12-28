import { useEffect, useRef, useState } from 'react'
import { api, apiSource } from '../../api'
import type { VisionFrame, VisionMeasurement, VisionPoint, VisionResult } from '../../api'
import { Modal } from '../../components/modal'
import { useT } from '../../i18n'
import { Btn } from '../ui/Controls'
import { boardToPhoto, copyValues, detection, observations, reason, type Shot } from './vision'
import s from './VisionCalibration.module.css'

function fileData(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = reader.onabort = () => reject(reader.error)
    reader.onload = () => resolve(String(reader.result).split(',')[1])
    reader.readAsDataURL(file)
  })
}

function PhotoView({ photo, frame, picked, onPick, onClear }: {
  photo: string
  frame: VisionFrame | null
  picked?: VisionPoint
  onPick?: (point: VisionPoint) => void
  onClear?: () => void
}) {
  const tr = useT()
  const [zoom, setZoom] = useState(1)
  const [pan, setPan] = useState<VisionPoint>([0, 0])
  const [overTip, setOverTip] = useState(false)
  const [menu, setMenu] = useState<{ x: number; y: number; point?: VisionPoint } | null>(null)
  const drag = useRef<{
    kind: 'pan' | 'tip'
    x: number; y: number
    px: number; py: number
    tip?: VisionPoint
    moved: boolean
  } | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const wrap = useRef<HTMLDivElement>(null)

  function coords(e: React.MouseEvent): VisionPoint | null {
    const el = box.current
    if (!el) return null
    const rect = el.getBoundingClientRect()
    if (e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom) {
      return null
    }
    return [
      Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width)),
      Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height)),
    ]
  }
  const tip = picked ?? null
  function nearTip(e: React.MouseEvent): boolean {
    const el = box.current
    if (!el || !tip) return false
    const rect = el.getBoundingClientRect()
    const dx = e.clientX - (rect.left + tip[0] * rect.width)
    const dy = e.clientY - (rect.top + tip[1] * rect.height)
    return Math.hypot(dx, dy) <= 16
  }
  function down(e: React.MouseEvent) {
    if (tip && nearTip(e)) {
      drag.current = { kind: 'tip', x: e.clientX, y: e.clientY, px: pan[0], py: pan[1], tip, moved: false }
    } else {
      drag.current = { kind: 'pan', x: e.clientX, y: e.clientY, px: pan[0], py: pan[1], moved: false }
    }
  }
  function move(e: React.MouseEvent) {
    const d = drag.current
    if (!d) {
      setOverTip(nearTip(e))
      return
    }
    const dx = e.clientX - d.x
    const dy = e.clientY - d.y
    if (Math.hypot(dx, dy) > 3) d.moved = true
    if (d.kind === 'pan') {
      if (d.moved) setPan([d.px + dx, d.py + dy])
    } else if (d.moved && d.tip && onPick) {
      const rect = box.current?.getBoundingClientRect()
      if (rect) {
        // The rect already includes the zoom scale, so higher zoom gives finer
        // control automatically; Shift adds an extra precision step.
        const step = e.shiftKey ? 0.2 : 1
        onPick([
          Math.min(1, Math.max(0, d.tip[0] + (dx / rect.width) * step)),
          Math.min(1, Math.max(0, d.tip[1] + (dy / rect.height) * step)),
        ])
      }
    }
  }
  function up(e: React.MouseEvent) {
    const d = drag.current
    drag.current = null
    if (!d || d.moved || d.kind === 'tip') return
    const p = coords(e)
    if (p && onPick) onPick(p)
  }
  function rescale(next: number) {
    setZoom(next)
    if (next <= 1) setPan([0, 0])
  }

  const toPhoto = (p: VisionPoint) => (frame ? boardToPhoto(p, frame) : p)
  const origin = frame ? toPhoto(frame.origin) : null
  const rx = frame && origin
    ? Math.abs(toPhoto([frame.origin[0] + frame.radius, frame.origin[1]])[0] - origin[0])
    : 0
  const ry = frame && origin
    ? Math.abs(toPhoto([frame.origin[0], frame.origin[1] + frame.radius])[1] - origin[1])
    : 0
  const pick = picked ?? null

  return (
    <div ref={wrap} className={s.previewWrap}>
      <div
        className={s.viewport}
        onWheel={e => {
          // A plain wheel event belongs to the modal/page scroll container.
          // Zoom is an explicit gesture so browsing a tall photo list does not
          // unexpectedly magnify the image under the pointer.
          if (!e.ctrlKey && !e.metaKey) return
          e.preventDefault()
          const delta = e.deltaY !== 0 ? e.deltaY : e.deltaX
          rescale(Math.min(6, Math.max(1, zoom * Math.exp(-delta / 360))))
        }}
        onContextMenu={e => {
          e.preventDefault()
          const p = coords(e)
          const rect = wrap.current?.getBoundingClientRect()
          if (!rect) return
          setMenu({ x: e.clientX - rect.left, y: e.clientY - rect.top, point: p ?? undefined })
        }}
        onClick={() => menu && setMenu(null)}
      >
        <div
          ref={box}
          className={`${s.canvas} ${overTip ? s.overTip : ''}`}
          style={{ transform: `translate(${pan[0]}px, ${pan[1]}px) scale(${zoom})` }}
          onMouseDown={down}
          onMouseMove={move}
          onMouseUp={up}
          onMouseLeave={() => { drag.current = null }}
        >
          <img src={photo} alt="" draggable={false} className={s.photo} />
          {frame && (
            <svg className={s.overlay} viewBox="0 0 1 1" preserveAspectRatio="none">
              <g fill="none" strokeWidth={0.003 / zoom}>
                {frame.marks.map((p, i) => {
                  const [cx, cy] = toPhoto(p)
                  return <circle key={i} cx={cx} cy={cy} r={0.012 / zoom} stroke="#54ceff" />
                })}
                {origin && <ellipse cx={origin[0]} cy={origin[1]} rx={rx} ry={ry} stroke="#21d993" />}
                {pick && (() => {
                  const [cx, cy] = pick
                  const r = 0.014 / zoom
                  const arm = 0.024 / zoom
                  return (
                    <g stroke="#ff962d">
                      <circle cx={cx} cy={cy} r={r} />
                      <line x1={cx - arm} y1={cy} x2={cx + arm} y2={cy} />
                      <line x1={cx} y1={cy - arm} x2={cx} y2={cy + arm} />
                      {pick && <circle cx={cx} cy={cy} r={0.005 / zoom} fill="#ff962d" />}
                    </g>
                  )
                })()}
              </g>
            </svg>
          )}
        </div>
      </div>
      <div className={s.zoomRow}>
        <button type="button" className={s.zoomBtn} onClick={() => rescale(Math.min(6, zoom + 0.5))} aria-label={tr('vision.zoomIn')}>+</button>
        <button type="button" className={s.zoomBtn} onClick={() => rescale(Math.max(1, zoom - 0.5))} aria-label={tr('vision.zoomOut')}>−</button>
        <button type="button" className={s.zoomBtn} onClick={() => { setZoom(1); setPan([0, 0]) }}>{tr('vision.reset')}</button>
        <span className={s.zoomHint}>{tr('vision.panHint')}</span>
      </div>
      {menu && (
        <div className={s.menu} style={{ left: menu.x, top: menu.y }} onClick={e => e.stopPropagation()}>
          {onPick && menu.point && (
            <button type="button" onClick={() => { onPick(menu.point!); setMenu(null) }}>
              {tr('vision.menuMarkTip')}
            </button>
          )}
          {onClear && pick && (
            <button type="button" onClick={() => { onClear(); setMenu(null) }}>
              {tr('vision.menuClearTip')}
            </button>
          )}
          <button type="button" onClick={() => { rescale(Math.min(6, zoom + 1)); setMenu(null) }}>
            {tr('vision.zoomIn')}
          </button>
          <button type="button" onClick={() => { setZoom(1); setPan([0, 0]); setMenu(null) }}>
            {tr('vision.reset')}
          </button>
        </div>
      )}
    </div>
  )
}

export default function VisionCalibration({ onClose }: { onClose: () => void }) {
  const tr = useT()
  const input = useRef<HTMLInputElement>(null)
  const loadGeneration = useRef(0)
  const measureGeneration = useRef(0)
  const shotsRef = useRef<Shot[]>([])
  const [shots, setShots] = useState<Shot[]>([])
  const [current, setCurrent] = useState(0)
  const [result, setResult] = useState<VisionResult<VisionMeasurement> | null>(null)
  const [copy, setCopy] = useState<'copy' | 'copied' | 'copyError'>('copy')
  const [analysisPending, setAnalysisPending] = useState(0)
  const [measuring, setMeasuring] = useState(false)
  const [limit, setLimit] = useState(false)
  useEffect(() => {
    shotsRef.current = shots
  }, [shots])
  useEffect(() => () => {
    loadGeneration.current++
    measureGeneration.current++
    shotsRef.current.forEach(shot => {
      if (shot.photo) URL.revokeObjectURL(shot.photo)
    })
  }, [])

  function clearResult() {
    measureGeneration.current++
    setResult(null)
    setCopy('copy')
    setMeasuring(false)
  }

  async function load(files: File[]) {
    if (!files.length) return
    const token = ++loadGeneration.current
    measureGeneration.current++
    setResult(null)
    setCopy('copy')
    setMeasuring(false)
    shotsRef.current.forEach(shot => {
      if (shot.photo) URL.revokeObjectURL(shot.photo)
    })
    setCurrent(0)
    setLimit(files.length > 16)
    if (files.length > 16) {
      setShots([])
      shotsRef.current = []
      setAnalysisPending(0)
      return
    }
    const batch: Shot[] = files.map(file => ({
      name: file.name,
      photo: URL.createObjectURL(file),
    }))
    shotsRef.current = batch
    setShots(batch)
    setAnalysisPending(files.length)

    // Start every native analysis independently. Tauri runs the CPU-heavy
    // decoder in its blocking pool, while the UI remains free to switch shots,
    // pick a point, or choose another batch.
    for (const [index, file] of files.entries()) {
      void (async () => {
        let analysis: VisionResult<VisionFrame>
        try {
          analysis = file.size > 24 * 1024 * 1024
            ? { rejected: 'size' }
            : await api.analyzeXyPhoto(await fileData(file))
        } catch {
          analysis = { rejected: 'failed' }
        }
        if (token !== loadGeneration.current) return
        setShots(prev => prev.map((shot, i) => i === index ? { ...shot, analysis } : shot))
        setAnalysisPending(prev => Math.max(0, prev - 1))
      })()
    }
  }

  const shot = shots[current]
  const frame = shot?.analysis && 'value' in shot.analysis ? shot.analysis.value : null
  const issue = shot && reason(shot)
  const request = observations(shots, current)

  async function measure() {
    if (!request) return
    clearResult()
    const token = ++measureGeneration.current
    setMeasuring(true)
    try {
      const out = await api.measureXy(request)
      if (token === measureGeneration.current) setResult(out)
    } catch {
      if (token === measureGeneration.current) setResult({ rejected: 'failed' })
    } finally {
      if (token === measureGeneration.current) setMeasuring(false)
    }
  }

  async function copyResult() {
    if (!result || !('value' in result)) return
    try {
      await api.copyText(copyValues(result.value))
      setCopy('copied')
    } catch {
      setCopy('copyError')
    }
  }

  return (
    <Modal
      open
      size="xl"
      title={tr('vision.title')}
      subtitle={tr('vision.subtitle')}
      onClose={onClose}
      footer={
        <>
          <input
            ref={input}
            hidden
            type="file"
            accept=".jpg,.jpeg,.png"
            multiple
            onChange={e => {
              const files = Array.from(e.target.files ?? [])
              e.target.value = ''
              void load(files)
            }}
          />
          <Btn disabled={apiSource === 'mock'} onClick={() => input.current?.click()}>
            {tr(shots.length ? 'vision.replace' : 'vision.pick')}
          </Btn>
          <Btn variant="primary" disabled={!request || measuring} onClick={() => void measure()}>
            {tr('vision.confirmContact')}
          </Btn>
          {result && 'value' in result && <Btn onClick={() => void copyResult()}>{tr(`vision.${copy}`)}</Btn>}
        </>
      }
    >
      <div className={s.body} data-debug-id="calib.vision.photos">
        <p className={s.guide}>{tr('vision.guide')}</p>
        <p>{tr('vision.help.contact')}</p>
        {apiSource === 'mock' && <p>{tr('vision.issue.desktop')}</p>}
        {analysisPending > 0 && <p className={s.note} role="status">{tr('vision.loading')} · {analysisPending}</p>}
        {limit && <p role="alert">{tr('vision.limit')}</p>}
        {!shots.length && <p className={s.empty}>{tr('vision.capture')}</p>}
        {shot && (
          <div className={s.grid}>
            <div className={s.list}>
              {shots.map((row, i) => (
                <button
                  type="button"
                  key={i}
                  aria-pressed={current === i}
                  onClick={() => { clearResult(); setCurrent(i) }}
                >
                  <strong>{row.name}</strong>
                  <span>
                    {tr(detection(row))}
                  </span>
                </button>
              ))}
            </div>
            <div className={s.detail} aria-live="polite">
              {shot.photo && (
                <PhotoView
                  key={current}
                  photo={shot.photo}
                  frame={frame}
                  picked={shot.picked}
                  onPick={frame
                    ? point => {
                      clearResult()
                      setShots(prev => prev.map((row, i) => i === current
                        ? { ...row, picked: point } : row))
                    }
                    : undefined}
                  onClear={shot.picked
                    ? () => {
                      clearResult()
                      setShots(prev => prev.map((row, i) => i === current
                        ? { ...row, picked: undefined } : row))
                    }
                    : undefined}
                />
              )}
              {frame && <p>{tr('vision.overlay', { count: frame.marks.length })}</p>}
              {frame && (
                <p className={s.note}>{tr(shot.picked ? 'vision.tipPicked' : 'vision.pickTipHint')}</p>
              )}
              {frame && !frame.originVerified && (
                <p className={s.note}>{tr('vision.originInferred')}</p>
              )}
              {issue && <p className={s.error}>{tr(`vision.issue.${issue}`)}</p>}
            </div>
          </div>
        )}
        {result && ('rejected' in result
          ? <p className={s.error} role="alert">{tr(`vision.issue.${result.rejected}`)}</p>
          : (
            <div className={s.output} role="status" data-debug-id="calib.vision.result">
              <strong>{tr('vision.delta')} · mm</strong>
              <code>dX = {result.value.delta[0].toFixed(2)} · dY = {result.value.delta[1].toFixed(2)}</code>
              <strong>{tr('vision.compensation')} · mm</strong>
              <code>{copyValues(result.value)}</code>
              <p>{tr('vision.sign')}</p>
            </div>
          )
        )}
      </div>
    </Modal>
  )
}
