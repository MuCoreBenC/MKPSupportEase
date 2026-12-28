import { useEffect, useRef, useState } from 'react'
import { api, apiSource } from '../../api'
import type { VisionFrame, VisionMeasurement, VisionObservations, VisionPoint, VisionResult } from '../../api'
import { Check } from '../../components/check'
import { Modal } from '../../components/modal'
import { useT } from '../../i18n'
import { Btn } from '../ui/Controls'
import { copyValues, detection, observations, reason, type Shot } from './vision'
import s from './VisionCalibration.module.css'

type Mode = VisionObservations['kind']

function fileData(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = reader.onabort = () => reject(reader.error)
    reader.onload = () => resolve(String(reader.result).split(',')[1])
    reader.readAsDataURL(file)
  })
}

function Preview({ frame, mode, picked, onPick }: {
  frame: VisionFrame
  mode: Mode
  picked?: VisionPoint
  onPick?: (point: VisionPoint) => void
}) {
  const tr = useT()
  const [zoom, setZoom] = useState(false)
  const [x, y] = frame.origin
  const contact = mode === 'contact' ? (picked ?? frame.contact) : null
  const view = zoom ? '0.3 0.3 0.4 0.4' : '0 0 1 1'
  const [vx, vy, vw, vh] = view.split(' ').map(Number)
  function pick(e: React.MouseEvent<SVGSVGElement>) {
    if (!onPick) return
    const rect = e.currentTarget.getBoundingClientRect()
    const u = vx + ((e.clientX - rect.left) / rect.width) * vw
    const v = vy + ((e.clientY - rect.top) / rect.height) * vh
    onPick([Math.min(1, Math.max(0, u)), Math.min(1, Math.max(0, v))])
  }
  return (
    <div className={s.previewWrap}>
      {onPick ? (
        <svg className={s.preview} viewBox={view} onClick={pick} role="button" aria-label={tr('vision.pickTip')}>
          <image href={`data:image/jpeg;base64,${frame.preview}`} width="1" height="1" />
          <g fill="none" strokeWidth="0.004">
            {frame.marks.map(([u, v], i) => <circle key={i} cx={u} cy={v} r="0.014" stroke="#54ceff" />)}
            <circle cx={x} cy={y} r={frame.radius} stroke="#21d993" />
            {contact && (
              <>
                <circle cx={contact[0]} cy={contact[1]} r="0.012" stroke="#ff962d" />
                <line x1={contact[0] - 0.022} y1={contact[1]} x2={contact[0] + 0.022} y2={contact[1]} stroke="#ff962d" />
                <line x1={contact[0]} y1={contact[1] - 0.022} x2={contact[0]} y2={contact[1] + 0.022} stroke="#ff962d" />
              </>
            )}
          </g>
        </svg>
      ) : (
        <button type="button" className={s.preview} aria-label={tr('vision.zoom')} aria-pressed={zoom} onClick={() => setZoom(!zoom)}>
          <svg viewBox={view}>
            <image href={`data:image/jpeg;base64,${frame.preview}`} width="1" height="1" />
            <g fill="none" strokeWidth="0.004">
              {frame.marks.map(([u, v], i) => <circle key={i} cx={u} cy={v} r="0.014" stroke="#54ceff" />)}
              <circle cx={x} cy={y} r={frame.radius} stroke="#21d993" />
              {frame.axis?.sides.map(([[u, v], [a, b]], i) => (
                <line key={i} x1={u} y1={v} x2={a} y2={b} stroke="#ff962d" />
              ))}
            </g>
          </svg>
        </button>
      )}
      <button type="button" className={s.zoomBtn} aria-pressed={zoom} onClick={() => setZoom(!zoom)}>
        {tr('vision.zoom')}
      </button>
    </div>
  )
}

export default function VisionCalibration({ onClose }: { onClose: () => void }) {
  const tr = useT()
  const input = useRef<HTMLInputElement>(null)
  const generation = useRef(0)
  const [shots, setShots] = useState<Shot[]>([])
  const [current, setCurrent] = useState(0)
  const [mode, setMode] = useState<Mode>('shaft')
  const [result, setResult] = useState<VisionResult<VisionMeasurement> | null>(null)
  const [copy, setCopy] = useState<'copy' | 'copied' | 'copyError'>('copy')
  const [busy, setBusy] = useState(false)
  const [limit, setLimit] = useState(false)
  useEffect(() => () => { generation.current++ }, [])

  function reset() {
    generation.current++
    setResult(null)
    setCopy('copy')
  }

  async function load(files: File[]) {
    if (!files.length) return
    reset()
    const token = generation.current
    setCurrent(0)
    setLimit(files.length > 16)
    if (files.length > 16) {
      setShots([])
      return
    }
    const batch: Shot[] = files.map(file => ({ name: file.name }))
    setShots(batch)
    setBusy(true)
    // A batch can hold several 12 MP originals. Decode sequentially and keep
    // only the small rectified previews after the native command returns.
    for (const [index, file] of files.entries()) {
      let analysis: VisionResult<VisionFrame>
      try {
        analysis = file.size > 24 * 1024 * 1024
          ? { rejected: 'size' }
          : await api.analyzeXyPhoto(await fileData(file))
      } catch {
        analysis = { rejected: 'failed' }
      }
      if (token !== generation.current) return
      setShots(prev => prev.map((shot, i) => i === index ? { ...shot, analysis } : shot))
    }
    setBusy(false)
  }

  const shot = shots[current]
  const frame = shot?.analysis && 'value' in shot.analysis ? shot.analysis.value : null
  const issue = shot && reason(shot, mode)
  const request = observations(shots, current, mode)

  async function measure() {
    if (!request) return
    reset()
    const token = generation.current
    setBusy(true)
    try {
      const out = await api.measureXy(request)
      if (token === generation.current) setResult(out)
    } catch {
      if (token === generation.current) setResult({ rejected: 'failed' })
    } finally {
      if (token === generation.current) setBusy(false)
    }
  }

  async function copyResult() {
    if (!result || !('value' in result)) return
    const token = generation.current
    try {
      await api.copyText(copyValues(result.value))
      if (token === generation.current) setCopy('copied')
    } catch {
      if (token === generation.current) setCopy('copyError')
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
          <Btn disabled={busy || apiSource === 'mock'} onClick={() => input.current?.click()}>
            {tr(shots.length ? 'vision.replace' : 'vision.pick')}
          </Btn>
          <Btn variant="primary" disabled={!request || busy} onClick={() => void measure()}>
            {tr(mode === 'contact' ? 'vision.confirmContact' : 'vision.calculate')}
          </Btn>
          {result && 'value' in result && <Btn onClick={() => void copyResult()}>{tr(`vision.${copy}`)}</Btn>}
        </>
      }
    >
      <div className={s.body} data-debug-id="calib.vision.photos">
        <div className={s.modes}>
          {(['shaft', 'contact'] as const).map(item => (
            <button
              key={item}
              type="button"
              aria-pressed={item === mode}
              disabled={busy}
              onClick={() => {
                reset()
                setMode(item)
                setShots(prev => prev.map(row => ({ ...row, confirmed: false })))
              }}
            >{tr(`vision.mode.${item}`)}</button>
          ))}
        </div>
        <p className={s.guide}>{tr('vision.guide')}</p>
        <p>{tr(`vision.help.${mode}`)}</p>
        {apiSource === 'mock' && <p>{tr('vision.issue.desktop')}</p>}
        {limit && <p role="alert">{tr('vision.limit')}</p>}
        {!shots.length && <p className={s.empty}>{tr('vision.capture')}</p>}
        {shot && (
          <div className={s.grid}>
            <div className={s.list}>
              {shots.map((row, i) => (
                <button
                  type="button"
                  key={i}
                  disabled={busy}
                  aria-pressed={current === i}
                  onClick={() => { reset(); setCurrent(i) }}
                >
                  <strong>{row.name}</strong>
                  <span>
                    {tr(detection(row))}
                    {row.confirmed ? ` · ${tr('vision.included')}` : ''}
                  </span>
                </button>
              ))}
            </div>
            <div className={s.detail} aria-live="polite">
              {frame && (
                <Preview
                  key={current}
                  frame={frame}
                  mode={mode}
                  picked={shot.picked}
                  onPick={mode === 'contact'
                    ? point => {
                      reset()
                      setShots(prev => prev.map((row, i) => i === current
                        ? { ...row, picked: point } : row))
                    }
                    : undefined}
                />
              )}
              {frame && <p>{tr('vision.overlay', { count: frame.marks.length })}</p>}
              {frame && mode === 'contact' && (
                <p className={s.note}>{tr(shot.picked ? 'vision.tipPicked' : 'vision.pickTipHint')}</p>
              )}
              {frame && !frame.originVerified && (
                <p className={s.note}>{tr('vision.originInferred')}</p>
              )}
              {issue && <p className={s.error}>{tr(`vision.issue.${issue}`)}</p>}
              {frame && !issue && mode === 'shaft' && (
                <Check
                  className={s.confirm}
                  checked={!!shot.confirmed}
                  disabled={busy}
                  onChange={() => {
                    reset()
                    setShots(prev => prev.map((row, i) => i === current
                      ? { ...row, confirmed: !row.confirmed } : row))
                  }}
                >
                  {tr('vision.confirmAxis')}
                </Check>
              )}
            </div>
          </div>
        )}
        {mode === 'shaft' && shots.length > 0 && (
          <p>{tr('vision.count', { count: shots.filter(row => row.confirmed).length })}</p>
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
