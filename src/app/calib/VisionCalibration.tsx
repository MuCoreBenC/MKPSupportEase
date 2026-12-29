import { useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { api, apiSource } from '../../api'
import type { VisionFrame, VisionMeasurement, VisionPoint, VisionResult } from '../../api'
import { Modal, useModalHeadSlot } from '../../components/modal'
import Icon from '../../components/Icon'
import ZoomLayer from '../../components/zoom/ZoomLayer'
import { useT } from '../../i18n'
import { Btn } from '../ui/Controls'
import CalibReadings from './CalibReadings'
import type { Axis, AxisView } from './calibAxes'
import type { AxisLimit, AxisLimits } from '../../api/contract'
import type { PresetPickerRow } from '../params/PresetPickerDrawer'
import type { PresetState } from './usePreset'
import { useCalibration } from './useCalibration'
import { boardToPhoto, detection, fileKey, observations, suspect, type Shot } from './vision'
import TutorialModal from '../guide/TutorialModal'
import type { GuideFigureSpec } from '../guide/GuideImage'
import type { TutorialViewDef } from '../guide/tutorials'
import s from './VisionCalibration.module.css'

/** Subset of the calibration state machine owned by PageCalib, so the visual
 * coarse calibration reads the same saved offsets and writes through the same
 * save path as the original XY fine calibration. */
export interface VisionCalibHandle {
  saved: Record<Axis, number> | null
  draft: Record<Axis, number> | null
  view: AxisView
  limits: AxisLimits
  dirty: boolean
  dirtyAxes: Axis[]
  canPick: boolean
  canSave: boolean
  typeAxis: (axis: Axis, raw: string) => void
  revertAxis: (axis: Axis) => void
  resetAxis: (axis: Axis) => void
  clearAll: () => void
  commitAll: () => void
}

const MAX_SHOTS = 30
/** Cap concurrent native analyses so dropping 30 photos queues work instead
 * of saturating every blocking worker thread at once. */
const MAX_CONCURRENT = 3
const OFFSET_KEYS = {
  x: 'toolhead.offset.x',
  y: 'toolhead.offset.y',
  z: 'toolhead.offset.z',
} as const
const SPEED_KEY = 'toolhead.speed_limit'
const IDLE_PRESET: PresetState = { status: 'idle' }

function fileData(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onerror = reader.onabort = () => reject(reader.error)
    reader.onload = () => resolve(String(reader.result).split(',')[1])
    reader.readAsDataURL(file)
  })
}

/** Load a local preset file into a PresetState so the vision modal can edit its
 * offsets via useCalibration without switching the app's active preset (底账). */
function usePresetAtRow(row: PresetPickerRow | null): PresetState {
  const [loaded, setLoaded] = useState<{ key: string; state: PresetState } | null>(null)
  useEffect(() => {
    if (row === null) {
      setLoaded(null)
      return
    }
    let alive = true
    const failed: PresetState = { status: 'failed', name: row.fileName }
    void Promise.all([
      api.readPresetParams(row.ref),
      api.getMachineParams(row.machineId, row.versionId).catch(() => []),
    ]).then(
      ([values, params]) => {
        if (!alive) return
        const num = (key: string): number | null => {
          const raw = values.values[key]
          if (raw === undefined) return null
          const n = Number(raw)
          return Number.isFinite(n) ? n : null
        }
        const x = num(OFFSET_KEYS.x)
        const y = num(OFFSET_KEYS.y)
        const z = num(OFFSET_KEYS.z)
        const speed = num(SPEED_KEY)
        if (values.problem !== null || x === null || y === null || z === null || speed === null) {
          setLoaded({ key: row.key, state: failed })
          return
        }
        const limitOf = (key: string): AxisLimit => {
          const p = params.find((q) => q.key === key)
          return { min: p?.min, max: p?.max }
        }
        setLoaded({
          key: row.key,
          state: {
            status: 'ready',
            preset: {
              name: row.fileName,
              bundleName: row.fileName,
              bundlePath: row.ref,
              path: row.ref,
              axes: { x, y, z },
              axisLimits: {
                x: limitOf(OFFSET_KEYS.x),
                y: limitOf(OFFSET_KEYS.y),
                z: limitOf(OFFSET_KEYS.z),
              },
              speed,
              local: { path: row.ref, fileName: row.fileName },
            },
          },
        })
      },
      () => {
        if (alive) setLoaded({ key: row.key, state: failed })
      },
    )
    return () => {
      alive = false
    }
  }, [row])
  return loaded !== null && loaded.key === row?.key ? loaded.state : IDLE_PRESET
}

/** Board outline (yellow), locator contours (red/orange), blue corroborated
 * marks, green center-hole ellipse and the orange picked tip. Normalized 0..1
 * coordinates on the enlarged photo inside the zoom preview. */
function PhotoMarks({ frame, picked, zoomK, menuPoint }: {
  frame: VisionFrame
  picked?: VisionPoint
  /** Current zoom scale; markers are UI affordances so they keep a constant
   * on-screen size (divide by zoomK) instead of ballooning when zoomed in. */
  zoomK: number
  /** Right-click preview point: a small red dot showing where「标记笔尖位置」lands. */
  menuPoint?: VisionPoint
}) {
  const toPhoto = (p: VisionPoint) => boardToPhoto(p, frame)
  const origin = toPhoto(frame.origin)
  /* the center-hole ellipse is real geometry on the photo: it scales with zoom */
  const rx = Math.abs(toPhoto([frame.origin[0] + frame.radius, frame.origin[1]])[0] - origin[0])
  const ry = Math.abs(toPhoto([frame.origin[0], frame.origin[1] + frame.radius])[1] - origin[1])
  const u = (v: number) => v / Math.max(0.1, zoomK)
  return (
    <svg className={s.overlay} viewBox="0 0 1 1" preserveAspectRatio="none">
      <g fill="none" strokeWidth={u(0.0022)}>
        {frame.outline.map((poly, i) => {
          if (poly.length < 3) return null
          // outline points are already normalized photo coordinates.
          const d = poly.map(([x, y], j) => `${j ? 'L' : 'M'}${x} ${y}`).join(' ') + ' Z'
          return <path key={i} d={d} stroke={i === 0 ? '#ffe14d' : '#ff6a5b'} strokeWidth={u(i === 0 ? 0.0028 : 0.0022)} />
        })}
        {frame.marks.map((p, i) => {
          const [cx, cy] = toPhoto(p)
          return <circle key={i} cx={cx} cy={cy} r={u(0.009)} stroke="#54ceff" />
        })}
        <ellipse cx={origin[0]} cy={origin[1]} rx={rx} ry={ry} stroke="#21d993" strokeWidth={u(0.0022)} />
        {picked && (() => {
          const [cx, cy] = picked
          const arm = u(0.015)
          const shape = (
            <>
              <circle cx={cx} cy={cy} r={u(0.008)} />
              <line x1={cx - arm} y1={cy} x2={cx + arm} y2={cy} />
              <line x1={cx} y1={cy - arm} x2={cx} y2={cy + arm} />
            </>
          )
          return (
            <g>
              {/* dark halo so the orange marker stays readable on bright photos */}
              <g fill="none" stroke="#1b2026" strokeWidth={u(0.004)} opacity={0.7}>
                {shape}
              </g>
              <g fill="none" stroke="#ff962d" strokeWidth={u(0.0022)}>
                {shape}
                <circle cx={cx} cy={cy} r={u(0.0026)} fill="#ff962d" stroke="none" />
              </g>
              {/* grab area for dragging the tip instead of panning the photo */}
              <circle cx={cx} cy={cy} r={u(0.03)} fill="transparent" data-zoom-drag="true" className={s.tipHandle} />
            </g>
          )
        })()}
        {menuPoint && (
          <g>
            <circle cx={menuPoint[0]} cy={menuPoint[1]} r={u(0.007)} fill="#fff" opacity={0.9} />
            <circle cx={menuPoint[0]} cy={menuPoint[1]} r={u(0.0045)} fill="#ff3b30" />
          </g>
        )}
      </g>
    </svg>
  )
}

/** 教程入口：与 PresetPicker 同借 Modal 标题栏动作槽，落在标题与预设选择器之间。 */
function TutorialButton({ label, onClick }: { label: string; onClick: () => void }) {
  const slot = useModalHeadSlot()
  const node = (
    <button
      type="button"
      className={s.tutorialBtn}
      data-debug-id="calib.vision.tutorial"
      data-tip={label}
      aria-label={label}
      onClick={onClick}
    >
      <span>{label}</span>
    </button>
  )
  return slot === null ? node : createPortal(node, slot)
}

/** 预设选择器：借 Modal 的标题栏动作槽落在 × 左边，下拉向下展开不被裁。
 *  ★ 必须是 Modal 的子组件 —— 动作槽的 Context Provider 在 Modal 内部，
 *    在外层调用 useModalHeadSlot() 永远拿到 null。 */
function PresetPicker({
  rows, editedKey, editedName, loading, onSelect,
  label, noneLabel, inUseLabel, loadingLabel,
}: {
  rows: PresetPickerRow[]
  editedKey: string | null
  editedName: string | null
  loading: boolean
  onSelect: (row: PresetPickerRow) => void
  label: string
  noneLabel: string
  inUseLabel: string
  loadingLabel: string
}) {
  const slot = useModalHeadSlot()
  const [open, setOpen] = useState(false)
  const node = (
    <div className={s.presetRow}>
      <button
        type="button"
        className={s.presetBtn}
        aria-label={label}
        data-tip={label}
        aria-expanded={open}
        onClick={() => setOpen(v => !v)}
      >
        <strong>{editedName ?? noneLabel}</strong>
        <span className={s.presetCue}>
          {loading ? loadingLabel : ''}
          <Icon name="chevron" size={13} />
        </span>
      </button>
      {open && <div className={s.presetBackdrop} onClick={() => setOpen(false)} />}
      {open && (
        <div className={s.presetList}>
          {rows.map((row) => (
            <button
              type="button"
              key={row.key}
              aria-pressed={row.key === editedKey}
              onClick={() => {
                onSelect(row)
                setOpen(false)
              }}
            >
              <span className={s.presetItemMain}>
                <strong>{row.fileName}</strong>
                <span>{row.machineDisplay} · {row.versionName}</span>
              </span>
              {row.key === editedKey && <em className={s.presetInUse}>{inUseLabel}</em>}
            </button>
          ))}
          {!rows.length && <p className={s.note}>{noneLabel}</p>}
        </div>
      )}
    </div>
  )
  return slot === null ? node : createPortal(node, slot)
}

export default function VisionCalibration({ onClose, tutorial, tutorialFigures, calib: activeCalib, presetRows, activeKey }: {
  onClose: () => void
  /** 由 PageCalib 按当前语言算好的图片教程（与测试模型教程同源） */
  tutorial: TutorialViewDef
  tutorialFigures: readonly GuideFigureSpec[]
  /** 当前在用那份预设的偏移状态机；选了别份预设时由弹窗自己的那份接管 */
  calib: VisionCalibHandle
  /** 本机真有的预设列表（与校准页抽屉同一份数据） */
  presetRows: PresetPickerRow[]
  /** 在用那份的行键（机型/版本/文件名） */
  activeKey: string | null
}) {
  const tr = useT()
  const [tutorialOpen, setTutorialOpen] = useState(false)
  const [selectedKey, setSelectedKey] = useState<string | null>(null)
  const selectedRow = selectedKey === null
    ? null
    : presetRows.find((r) => r.key === selectedKey) ?? null
  const otherPreset = usePresetAtRow(selectedRow)
  const otherCalib = useCalibration(otherPreset)
  const calib: VisionCalibHandle = selectedRow === null ? activeCalib : otherCalib
  const editedKey = selectedRow?.key ?? activeKey
  const editedName = selectedRow?.fileName
    ?? presetRows.find((r) => r.key === activeKey)?.fileName
    ?? null
  const input = useRef<HTMLInputElement>(null)
  const activeAnalyses = useRef(0)
  const analysisQueue = useRef<Array<() => Promise<void>>>([])
  const loadGeneration = useRef(0)
  const measureGeneration = useRef(0)
  const shotsRef = useRef<Shot[]>([])
  const [shots, setShots] = useState<Shot[]>([])
  const [current, setCurrent] = useState(0)
  const [result, setResult] = useState<VisionResult<VisionMeasurement> | null>(null)
  /** Snapshot of the draft before the last compensation apply, so it can be undone. */
  const [applied, setApplied] = useState<Record<Axis, number> | null>(null)
  const [analysisPending, setAnalysisPending] = useState(0)
  const [measuring, setMeasuring] = useState(false)
  const [limit, setLimit] = useState(false)
  /** Enlarged photo preview (the shared zoom layer): click the thumbnail to fly
   * it up, zoom / pan inside it and click the photo to place the pen tip. */
  const [zoom, setZoom] = useState(false)
  const [zoomK, setZoomK] = useState(1)
  const [closeSignal, setCloseSignal] = useState(0)
  const [menu, setMenu] = useState<{ x: number; y: number; point?: VisionPoint } | null>(null)
  const fromRef = useRef<DOMRect | null>(null)
  const thumbRef = useRef<HTMLButtonElement>(null)
  const thumbImgRef = useRef<HTMLImageElement>(null)
  const ratioRef = useRef(1.5)
  const naturalRef = useRef<{ w: number; h: number } | null>(null)
  /** Exact contained-image box inside the thumbnail, so the overlay lines up
   * with the photo (and the marks are visible without enlarging). */
  const [thumbFit, setThumbFit] = useState<{ w: number; h: number } | null>(null)
  function recomputeThumbFit() {
    const el = thumbRef.current
    const nat = naturalRef.current
    if (!el || !nat) return
    const cs = getComputedStyle(el)
    const padX = parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight)
    const padY = parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom)
    const availW = el.clientWidth - padX
    const availH = el.clientHeight - padY
    if (availW <= 0 || availH <= 0) return
    const scale = Math.min(availW / nat.w, availH / nat.h)
    setThumbFit({ w: Math.max(1, Math.floor(nat.w * scale)), h: Math.max(1, Math.floor(nat.h * scale)) })
  }
  const hasShot = shots.length > 0
  useEffect(() => {
    const el = thumbRef.current
    if (!el) return
    const observer = new ResizeObserver(recomputeThumbFit)
    observer.observe(el)
    recomputeThumbFit()
    return () => observer.disconnect()
  }, [hasShot])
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
    setApplied(null)
    setMeasuring(false)
  }

  /** Importing more photos appends to the current batch; existing shots, their
   * analyses and picked tips stay intact. Only unmount revokes object URLs. */
  async function load(files: File[]) {
    if (!files.length) return
    const existing = new Set(shotsRef.current.map(shot => shot.key).filter(Boolean))
    const fresh: File[] = []
    for (const file of files) {
      const key = fileKey(file)
      if (existing.has(key)) continue
      existing.add(key)
      fresh.push(file)
    }
    if (!fresh.length) return
    const room = MAX_SHOTS - shotsRef.current.length
    if (room <= 0) {
      setLimit(true)
      return
    }
    const accepted = fresh.slice(0, room)
    setLimit(fresh.length > room)
    const token = loadGeneration.current
    const firstNew = shotsRef.current.length
    const batch: Shot[] = accepted.map(file => ({
      name: file.name,
      key: fileKey(file),
      photo: URL.createObjectURL(file),
    }))
    shotsRef.current = [...shotsRef.current, ...batch]
    setShots(shotsRef.current)
    setAnalysisPending(prev => prev + accepted.length)

    // Run analyses through a small concurrency gate: Tauri's blocking pool is
    // CPU-bound, so queuing 30 photos beats launching 30 heavy jobs at once.
    const pump = () => {
      while (activeAnalyses.current < MAX_CONCURRENT && analysisQueue.current.length > 0) {
        const next = analysisQueue.current.shift()!
        activeAnalyses.current += 1
        void next().then(() => {
          activeAnalyses.current -= 1
          pump()
        }, () => {
          activeAnalyses.current -= 1
          pump()
        })
      }
    }
    for (const [offset, file] of accepted.entries()) {
      const index = firstNew + offset
      analysisQueue.current.push(async () => {
        let analysis: VisionResult<VisionFrame>
        try {
          analysis = file.size > 24 * 1024 * 1024
            ? { rejected: 'size' }
            : await api.analyzeXyPhoto(await fileData(file))
        } catch {
          analysis = { rejected: 'failed' }
        }
        if (token === loadGeneration.current) {
          setShots(prev => prev.map((shot, i) => i === index ? { ...shot, analysis } : shot))
        }
        setAnalysisPending(prev => Math.max(0, prev - 1))
      })
    }
    pump()
  }

  const shot = shots[current]
  const frame = shot?.analysis && 'value' in shot.analysis ? shot.analysis.value : null
  const request = observations(shots, current)

  function openZoom() {
    fromRef.current = thumbImgRef.current?.getBoundingClientRect()
      ?? thumbRef.current?.getBoundingClientRect()
      ?? new DOMRect(0, 0, 0, 0)
    setZoom(true)
  }

  /** Drag the orange tip marker inside the zoom layer: move only the pick,
   * never pan the photo (ZoomLayer hands this pointer to us via data-zoom-drag). */
  function onTipDragStart(e: PointerEvent, content: HTMLElement) {
    const start = shotsRef.current[current]?.picked
    if (!start) return
    e.preventDefault()
    const pointerId = e.pointerId
    const x0 = e.clientX
    const y0 = e.clientY
    const onMove = (ev: PointerEvent) => {
      if (ev.pointerId !== pointerId) return
      const r = content.getBoundingClientRect()
      if (r.width <= 0 || r.height <= 0) return
      const step = ev.shiftKey ? 0.2 : 1
      const next: VisionPoint = [
        Math.min(1, Math.max(0, start[0] + ((ev.clientX - x0) / r.width) * step)),
        Math.min(1, Math.max(0, start[1] + ((ev.clientY - y0) / r.height) * step)),
      ]
      clearResult()
      setShots(prev => prev.map((row, i) => i === current ? { ...row, picked: next } : row))
    }
    const onUp = () => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
    }
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    window.addEventListener('pointercancel', onUp)
  }

  async function measure() {
    if (!request) return
    /** Keep the earliest snapshot across repeated measures on the same pick,
     * so「撤销应用」always goes back to the draft before compensation. */
    const before = applied ?? (calib.draft ? { ...calib.draft } : null)
    clearResult()
    const token = ++measureGeneration.current
    setMeasuring(true)
    try {
      const out = await api.measureXy(request)
      if (token !== measureGeneration.current) return
      setResult(out)
      /** Write the measured compensation into the shared XY calibration draft as
       * the target X/Y offsets (not an increment on top of the saved values).
       * Z is untouched, and the snapshot makes it undoable. */
      if ('value' in out && before) {
        const [cx, cy] = out.value.compensation
        calib.typeAxis('x', cx.toFixed(2))
        calib.typeAxis('y', cy.toFixed(2))
        setApplied(before)
      }
    } catch {
      if (token === measureGeneration.current) setResult({ rejected: 'failed' })
    } finally {
      if (token === measureGeneration.current) setMeasuring(false)
    }
  }

  function undoApply() {
    if (!applied) return
    calib.typeAxis('x', applied.x.toFixed(2))
    calib.typeAxis('y', applied.y.toFixed(2))
    setApplied(null)
  }
  function cancelEdits() {
    calib.clearAll()
    setApplied(null)
    setResult(null)
  }

  return (
    <Modal
      open
      size="xl"
      bodyFill
      title={tr('vision.title')}
      subtitle={tr('vision.subtitle')}
      onClose={onClose}
      overlay={
        zoom && shot?.photo ? (
          <>
            <ZoomLayer
              from={fromRef.current ?? new DOMRect(0, 0, 0, 0)}
              returnTo={() => thumbImgRef.current?.getBoundingClientRect() ?? null}
              onGone={() => { setZoom(false); setMenu(null) }}
              label={tr('vision.zoomClose')}
              closeOnBlank={false}
              closeSignal={closeSignal}
              closePlacement="bottom-right"
              onScaleChange={setZoomK}
              onContextMenuAt={info => setMenu({ x: info.clientX, y: info.clientY, point: info.point })}
              hint={
                <span className={s.zoomHint}>
                  <span className={s.legend}>
                    <span><i className={s.dotMark} />{tr('vision.legend.marks')}</span>
                    <span><i className={s.dotOrigin} />{tr('vision.legend.origin')}</span>
                    <span><i className={s.dotTip} />{tr('vision.legend.tip')}</span>
                  </span>
                  <span className={s.zoomTip}>{tr('vision.zoomPreviewHint')}</span>
                  {frame && suspect(frame) && (
                    <span className={s.zoomWarn} role="alert">{tr('vision.lowConfidence')}</span>
                  )}
                  {frame && !frame.originVerified && (
                    <span className={s.zoomTip}>{tr('vision.originInferred')}</span>
                  )}
                </span>
              }
              /* 只有第一次还没有笔尖时点照片才落点；已有橙圈后点空白不动，只能拖橙圈 */
              onPick={frame && !shot.picked
                ? point => {
                  clearResult()
                  setShots(prev => prev.map((row, i) => i === current
                    ? { ...row, picked: point } : row))
                }
                : undefined}
              onDragStart={frame ? onTipDragStart : undefined}
            >
              <div
                className={s.zoomPhoto}
                style={{ width: `min(86vw, calc(78vh * ${ratioRef.current.toFixed(4)}), 1100px)` }}
              >
                <img src={shot.photo} alt="" className={s.zoomImg} draggable={false} />
                {frame && (
                  <PhotoMarks
                    frame={frame}
                    picked={shot.picked}
                    zoomK={zoomK}
                    menuPoint={menu?.point}
                  />
                )}
              </div>
            </ZoomLayer>
            {menu && (
              <>
                <div
                  className={s.menuBackdrop}
                  onClick={() => setMenu(null)}
                  onContextMenu={e => e.preventDefault()}
                />
                <div className={s.menu} style={{ left: menu.x, top: menu.y }}>
                  {frame && menu.point && (
                    <button type="button" onClick={() => {
                      clearResult()
                      setShots(prev => prev.map((row, i) => i === current
                        ? { ...row, picked: menu.point } : row))
                      setMenu(null)
                    }}>
                      {tr('vision.menuMarkTip')}
                    </button>
                  )}
                  {shot.picked && (
                    <button type="button" onClick={() => {
                      clearResult()
                      setShots(prev => prev.map((row, i) => i === current
                        ? { ...row, picked: undefined } : row))
                      setMenu(null)
                    }}>
                      {tr('vision.menuClearTip')}
                    </button>
                  )}
                  <button type="button" onClick={() => {
                    setMenu(null)
                    setCloseSignal(n => n + 1)
                  }}>
                    {tr('vision.zoomClose')}
                  </button>
                </div>
              </>
            )}
          </>
        ) : undefined
      }
      footer={
        <>
          <Btn disabled={!calib.dirty} onClick={cancelEdits}>
            {tr('vision.cancelEdits')}
          </Btn>
          <Btn
            variant="accent"
            disabled={!calib.canSave || !calib.dirty}
            onClick={calib.commitAll}
          >
            {tr('vision.saveOffsets')}
          </Btn>
        </>
      }
    >
      <div className={s.shell} data-debug-id="calib.vision.photos">
        <div className={s.workspace}>
          <div className={s.side}>
            <div className={s.sideHead}>
              <span>
                {tr('vision.shots')}
                {shots.length > 0 && ` ${shots.length}`}
              </span>
              <span className={s.sideTools}>
                {analysisPending > 0 && <span className={s.note} role="status">{analysisPending}</span>}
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
                <Btn
                  size="sm"
                  disabled={apiSource === 'mock' || shots.length >= MAX_SHOTS}
                  onClick={() => input.current?.click()}
                >
                  {tr('vision.pick')}
                </Btn>
              </span>
            </div>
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
                    {row.analysis && 'value' in row.analysis && suspect(row.analysis.value)
                      && ` · ${tr('vision.lowConfidence')}`}
                  </span>
                </button>
              ))}
              {limit && <p role="alert">{tr('vision.limit')}</p>}
              {apiSource === 'mock' && <p>{tr('vision.issue.desktop')}</p>}
              {!shots.length && <p className={s.empty}>{tr('vision.capture')}</p>}
            </div>
          </div>
          <div className={s.detail} aria-live="polite">
            {shot?.photo ? (
              <button
                type="button"
                ref={thumbRef}
                className={s.thumb}
                onClick={openZoom}
                aria-label={tr('vision.zoomPreview')}
              >
                <span
                  className={s.thumbCanvas}
                  style={thumbFit ? { width: thumbFit.w, height: thumbFit.h } : undefined}
                >
                  <img
                    ref={thumbImgRef}
                    src={shot.photo}
                    alt=""
                    className={s.thumbImg}
                    onLoad={e => {
                      const img = e.currentTarget
                      if (img.naturalWidth > 0 && img.naturalHeight > 0) {
                        naturalRef.current = { w: img.naturalWidth, h: img.naturalHeight }
                        ratioRef.current = img.naturalWidth / img.naturalHeight
                        recomputeThumbFit()
                      }
                    }}
                  />
                  {frame && (
                    <PhotoMarks
                      frame={frame}
                      picked={shot.picked}
                      zoomK={thumbFit && thumbFit.w > 0 ? thumbFit.w / 1000 : 0.5}
                    />
                  )}
                </span>
                <span className={s.thumbCue}>{tr('vision.zoomPreview')}</span>
                {frame && suspect(frame) && <span className={s.thumbWarn}>{tr('vision.lowConfidence')}</span>}
                {shot.picked && <span className={s.thumbBadge}>{tr('vision.picked')}</span>}
              </button>
            ) : (
              <div className={s.thumbPlaceholder}>{tr('vision.capture')}</div>
            )}
          </div>
        </div>
        {!zoom && (
          <TutorialButton label={tr('vision.tutorial')} onClick={() => setTutorialOpen(true)} />
        )}
        {!zoom && (
          <PresetPicker
            rows={presetRows}
            editedKey={editedKey}
            editedName={editedName}
            loading={calib.view === 'loading'}
            onSelect={row => {
              clearResult()
              setSelectedKey(row.key === activeKey ? null : row.key)
            }}
            label={tr('vision.preset')}
            noneLabel={tr('vision.presetNone')}
            inUseLabel={tr('params.picker.inUse')}
            loadingLabel={tr('calib.loadingPreset')}
          />
        )}
        <div className={s.readings} data-debug-id="calib.vision.result">
          <div className={s.readingsHead}>
            <strong>{tr('vision.offsets')}</strong>
            <span className={s.readingsActs}>
              {result && 'value' in result && (
                <span className={s.deltaTag}>
                  {tr('vision.compensationHint')}: {result.value.compensation[0].toFixed(2)}, {result.value.compensation[1].toFixed(2)} mm
                </span>
              )}
              <Btn size="sm" disabled={!request || measuring} onClick={() => void measure()}>
                {tr('vision.confirmContact')}
              </Btn>
              {applied && (
                <button type="button" className={s.linkBtn} onClick={undoApply}>
                  {tr('vision.undoApply')}
                </button>
              )}
            </span>
          </div>
          <CalibReadings
            saved={calib.saved}
            draft={calib.draft}
            view={calib.view}
            limits={calib.limits}
            activeAxis="xy"
            canType={calib.canPick}
            onType={calib.typeAxis}
            onRevert={calib.revertAxis}
            onReset={calib.resetAxis}
          />
          {result && 'rejected' in result && (
            <p className={s.error} role="alert">{tr(`vision.issue.${result.rejected}`)}</p>
          )}
        </div>
      </div>
      <TutorialModal
        open={tutorialOpen}
        tutorial={tutorial}
        figures={tutorialFigures}
        host={typeof document === 'undefined' ? null : document.body}
        nested
        onClose={() => setTutorialOpen(false)}
      />
    </Modal>
  )
}
