/**
 * 「应用历史」模态框：台账只记元数据；选中一条按记录的正式 SHA
 * 先看工作区 / 再从 git 提交历史里取那一版 `calibration_models.toml` 的线条，
 * 画出那一版的运动路径，并可「载入为草稿」（不直接改正式配置）。
 */
import { useEffect, useMemo, useState } from 'react'
import ModalC14 from '../../c14/ModalC14'
import {
  isAppError,
  wb,
  type CalibHistoryEntry,
  type CalibHistoryVersion,
  type CalibHistoryView,
  type CalibStroke,
  type RectGlueDoc,
  type RingGridDoc,
} from '../../api'
import c from '../../c14.module.css'
import s from './CalibPathModals.module.css'
import {
  DEFAULT_OPT,
  allSteps,
  expandRectGlueSteps,
  expandRingSteps,
  planRectGlue,
  planRingGrid,
  rectGlueBounds,
  ringTravelDistance,
  type RingGrid,
  type Stroke,
  type WalkOpt,
} from './strokes'
import { slotsFor } from './modelSpec'
import { changeKind, changeKindLabel, shortSha, strokeCoords, walkLabel, walkValue } from './applyDiff'

interface Props {
  /** 当前盘是否映射到后处理档位（只有映射盘能载入为草稿） */
  canLoad: boolean
  /** 当前选中的是不是圆环盘（历史版本要按同一类型载入） */
  ringBoard: boolean
  /** 当前选中的是不是第 7 盘矩形涂胶盘 */
  rectBoard: boolean
  onLoadDraft: (
    strokes: CalibStroke[],
    ringGrid?: RingGridDoc | null,
    rectGlue?: RectGlueDoc | null,
  ) => void
  onClose: () => void
}

const errText = (e: unknown): string => (isAppError(e) ? e.message : String(e))

const PREVIEW_W = 58.545
const PREVIEW_H = 59.18

function ringGridOf(version: CalibHistoryVersion): RingGrid | null {
  const rg = version.ringGrid
  if (!rg) return null
  return {
    ...rg,
    order: rg.order === 'row' || rg.order === 'col' ? rg.order : 'shortest',
    start: rg.start === 'first' ? 'first' : 'center',
  }
}

function VersionPreview({ version }: { version: CalibHistoryVersion }) {
  const preview = useMemo(() => {
    const w = version.walk
    const opt: WalkOpt = w
      ? {
          ...DEFAULT_OPT,
          roundTrip: w.roundTrip,
          rightAngle: w.rightAngle,
          noDwell: w.noDwell,
          liftZ: w.liftZ,
          strokeOffsets: [...(w.strokeOffsets ?? [])],
        }
      : DEFAULT_OPT
    const grid = ringGridOf(version)
    if (version.kind === 'ringGrid' && grid) {
      const rings = planRingGrid(grid)
      const W = Math.max(grid.centerX * 2, (grid.columns - 1) * grid.spacing + grid.radius * 2 + 4)
      const H = Math.max(grid.centerY * 2, (grid.rows - 1) * grid.spacing + grid.radius * 2 + 4)
      return {
        kind: 'ring' as const,
        W,
        H,
        grid,
        rings,
        steps: expandRingSteps(rings, grid, opt, { W, H }),
        travel: ringTravelDistance(rings),
        rectCount: 0,
        rectLegend: '',
      }
    }
    if (version.kind === 'rectGlue' && version.rectGlue) {
      const spec = version.rectGlue
      const plan = planRectGlue(spec)
      const b = rectGlueBounds(plan.rects)
      const W = Math.max(b.maxX + 2, 10)
      const H = Math.max(b.maxY + 2, 10)
      return {
        kind: 'rect' as const,
        W,
        H,
        grid: null,
        rings: [],
        steps: expandRectGlueSteps(plan, opt, { W, H }),
        travel: 0,
        rectCount: plan.rects.filter((r) => !r.reserved).length,
        rectLegend: `精度 ${spec.offsetStep} mm · ${plan.rects.length} 槽位${spec.reserveRight ? '（最右 1 格预留）' : ''} · 中间 0 点 (${spec.centerX}, ${spec.centerY}) · 中心距 ${Math.round((spec.pitch + spec.offsetStep) * 1000) / 1000} mm · 路径 ${spec.rectW}×${spec.rectH} mm`,
      }
    }
    const strokes: Stroke[] = version.strokes
    return {
      kind: 'strokes' as const,
      W: PREVIEW_W,
      H: PREVIEW_H,
      grid: null,
      rings: [],
      steps: allSteps(strokes, opt, 'ease', { W: PREVIEW_W, H: PREVIEW_H }),
      travel: 0,
      rectCount: 0,
      rectLegend: '',
    }
  }, [version])
  const slots = slotsFor('ease1')
  const { W, H, steps, rings, grid, kind, travel, rectCount, rectLegend } = preview

  if (!version.found) {
    return (
      <p className={s.muted}>
        {version.note ?? '这一版在 git 历史里找不到，无法回看或载入。'}
      </p>
    )
  }

  return (
    <div className={s.previewWrap}>
      <svg
        className={s.previewSvg}
        viewBox={`-2 -2 ${W + 4} ${H + 4}`}
        role="img"
        aria-label="这一版正式配置的路径预览"
      >
        <rect x={0} y={0} width={W} height={H} className={s.previewBoard} />
        {kind === 'strokes' &&
          slots.h.map((l, i) => (
            <line
              key={`sh${i}`}
              x1={l.x1}
              y1={H - l.y}
              x2={l.x2}
              y2={H - l.y}
              className={s.previewSlot}
            />
          ))}
        {kind === 'strokes' &&
          slots.v.map((l, i) => (
            <line
              key={`sv${i}`}
              x1={l.x}
              y1={H - l.y1}
              x2={l.x}
              y2={H - l.y2}
              className={s.previewSlot}
            />
          ))}
        {kind === 'ring' &&
          grid &&
          rings.map((r, i) => (
            <circle
              key={`rg${i}`}
              cx={r.cx}
              cy={H - r.cy}
              r={grid.radius}
              fill="none"
              stroke="var(--cp-ease, #3b82f6)"
              strokeWidth={0.3}
            />
          ))}
        {steps.map((st, i) => {
          if (!st.from) return null
          if (Math.abs(st.x - st.from.x) < 1e-6 && Math.abs(st.y - st.from.y) < 1e-6) return null
          return (
            <line
              key={`st${i}`}
              x1={st.from.x}
              y1={H - st.from.y}
              x2={st.x}
              y2={H - st.y}
              className={st.k === 'travel' ? s.previewTravel : s.previewGlue}
            />
          )
        })}
      </svg>
      <div className={s.previewLegend}>
        {kind === 'ring' ? (
          <span>
            圆环 <b>{rings.length}</b> 环 · 半径 {grid ? grid.radius : '—'} mm · 最短空驶{' '}
            {travel.toFixed(2)} mm
          </span>
        ) : kind === 'rect' ? (
          <span>
            矩形 <b>{rectCount}</b> 个 · {rectLegend}
          </span>
        ) : (
          <span>
            线条 <b>{version.strokes.length}</b> 条
          </span>
        )}
        <span className={s.legendRow}>
          <i className={s.legendSwatch} />
          涂胶路径
        </span>
        <span className={s.legendRow}>
          <i className={s.legendSwatchTravel} />
          空驶
        </span>
        <span>
          {version.fromWorkingTree ? '取自当前正式配置' : `取自 git 提交 ${version.gitCommit ?? ''}`}
        </span>
        {version.note && <span>{version.note}</span>}
      </div>
    </div>
  )
}

export default function CalibHistoryModal({ canLoad, ringBoard, rectBoard, onLoadDraft, onClose }: Props) {
  const [view, setView] = useState<CalibHistoryView | null>(null)
  const [loadErr, setLoadErr] = useState<string | null>(null)
  const [selected, setSelected] = useState<number | null>(null)
  const [version, setVersion] = useState<CalibHistoryVersion | null>(null)
  const [verErr, setVerErr] = useState<string | null>(null)
  const [verLoading, setVerLoading] = useState(false)

  const load = (): void => {
    setView(null)
    setLoadErr(null)
    void wb.calibApplyHistory()
      .then((v) => {
        setView(v)
        setSelected(v.entries[0]?.index ?? null)
      })
      .catch((e: unknown) => setLoadErr(errText(e)))
  }

  useEffect(() => {
    load()
  }, [])

  useEffect(() => {
    if (selected === null) {
      setVersion(null)
      return
    }
    let alive = true
    setVersion(null)
    setVerErr(null)
    setVerLoading(true)
    void wb.calibHistoryVersion(selected)
      .then((v) => {
        if (alive) setVersion(v)
      })
      .catch((e: unknown) => {
        if (alive) setVerErr(errText(e))
      })
      .finally(() => {
        if (alive) setVerLoading(false)
      })
    return () => {
      alive = false
    }
  }, [selected])

  const entry: CalibHistoryEntry | null =
    view?.entries.find((e) => e.index === selected) ?? null
  const versionKindOk =
    version !== null &&
    (ringBoard
      ? version.kind === 'ringGrid' && version.ringGrid !== null
      : rectBoard
        ? version.kind === 'rectGlue' && version.rectGlue !== null
        : version.kind === 'strokes')
  const canUse = version !== null && version.found && canLoad && versionKindOk

  return (
    <ModalC14
      open
      size="lg"
      title="应用历史"
      subtitle="台账只记元数据；路径预览与载入按记录的正式 SHA 从 git 取对应版本"
      closeOnScrim={false}
      onClose={onClose}
      footLead={
        canLoad
          ? '载入只写草稿，不直接改正式配置；之后仍走「保存改动」→「应用为正式配置」。'
          : '当前盘不参与后处理：先把模型切到多合一盘的 Precise EASE、wPlane.005 圆环盘或第 7 盘矩形涂胶盘再载入。'
      }
      footer={
        <>
          <button type="button" className={c.btn} onClick={onClose}>
            关闭
          </button>
          <button
            type="button"
            className={`${c.btn} ${c.btnPrimary}`}
            disabled={!canUse}
            onClick={() => {
              if (!version || !canUse) return
              onLoadDraft(version.strokes, version.ringGrid, version.rectGlue)
              onClose()
            }}
          >
            载入为草稿
          </button>
        </>
      }
    >
      <div className={s.body}>
        {loadErr !== null && (
          <div className={s.err}>
            {loadErr}
            <button type="button" className={`${c.btn} ${c.btnSm}`} style={{ marginLeft: 8 }} onClick={load}>
              重试
            </button>
          </div>
        )}
        {view === null && loadErr === null && <div className={s.center}>正在读取应用历史…</div>}
        {view !== null && view.entries.length === 0 && (
          <p className={s.muted}>还没有正式应用记录：先在「校准路径」页把草稿应用为正式配置。</p>
        )}
        {view !== null && view.entries.length > 0 && (
          <div className={s.historyPanes}>
            <div className={s.histList}>
              {view.entries.map((e) => (
                <button
                  key={e.index}
                  type="button"
                  className={`${s.histItem} ${selected === e.index ? s.histItemOn : ''}`}
                  onClick={() => setSelected(e.index)}
                >
                  <span className={s.histTitle}>
                    <b>{e.record.appliedAt}</b>
                    {e.isCurrent && <span className={s.tagOn}>当前</span>}
                    {e.inGit ? (
                      <span className={s.tag}>git {e.gitCommit ?? ''}</span>
                    ) : (
                      <span className={s.tagWarn}>未入 git</span>
                    )}
                  </span>
                  <span className={s.histMeta}>
                    {e.record.kind === 'ringGrid'
                      ? `改动 ${(e.record.ringChanges ?? []).length} 项圆环参数 · ${e.record.walkChanges.length} 项走法`
                      : e.record.kind === 'rectGlue'
                        ? `改动 ${(e.record.rectChanges ?? []).length} 项矩形参数 · ${e.record.walkChanges.length} 项走法`
                        : `改动 ${e.record.changedStrokeCount} 条线 · ${e.record.walkChanges.length} 项走法`}
                  </span>
                  <span className={`${s.histMeta} ${s.mono}`}>
                    {shortSha(e.record.target.sha256, 12)}
                  </span>
                </button>
              ))}
            </div>
            <div className={s.histDetail}>
              {entry === null ? (
                <p className={s.muted}>左边点一条记录查看它的路径。</p>
              ) : (
                <>
                  <div className={s.histDetailHead}>
                    <span>{entry.record.appliedAt}</span>
                    {entry.isCurrent && <span className={s.tagOn}>当前正式配置</span>}
                    {entry.inGit ? (
                      <span className={s.tag}>已入 git {entry.gitCommit ?? ''}</span>
                    ) : (
                      <span className={s.tagWarn}>未入 git</span>
                    )}
                  </div>
                  <div className={s.resultMeta}>
                    <div className={s.resultRow}>
                      <span className={s.resultLabel}>来源草稿</span>
                      <span className={s.mono}>{entry.record.source.draftPath}</span>
                      <span className={`${s.mono} ${s.muted}`}>
                        {shortSha(entry.record.source.draftSha256, 12)}
                      </span>
                    </div>
                    <div className={s.resultRow}>
                      <span className={s.resultLabel}>正式配置</span>
                      <span className={`${s.mono} ${s.muted}`}>
                        {shortSha(entry.record.target.previousSha256, 12)}
                      </span>
                      <span className={s.rowArrow}>→</span>
                      <span className={s.mono}>{shortSha(entry.record.target.sha256, 12)}</span>
                    </div>
                    <div className={s.resultRow}>
                      <span className={s.resultLabel}>OTA 副本</span>
                      <span className={s.mono}>{shortSha(entry.record.target.otaSha256, 12)}</span>
                      <span className={s.muted}>（同字节）</span>
                    </div>
                    <div className={s.resultRow}>
                      <span className={s.resultLabel}>条目</span>
                      <span>
                        {entry.record.source.plate} ·{' '}
                        {entry.record.kind === 'ringGrid'
                          ? `圆环阵列 · 改动 ${(entry.record.ringChanges ?? []).length} 项`
                          : entry.record.kind === 'rectGlue'
                            ? `矩形涂胶 · 改动 ${(entry.record.rectChanges ?? []).length} 项`
                            : `${entry.record.strokeCount} 条线 · 改动 ${entry.record.changedStrokeCount} 条`}
                      </span>
                    </div>
                  </div>

                  {(entry.record.ringChanges ?? []).length > 0 && (
                    <div className={s.section}>
                      <div className={s.sectionHead}>
                        <span>当次圆环参数变更</span>
                        <span className={s.sectionMeta}>{(entry.record.ringChanges ?? []).length} 项</span>
                      </div>
                      <div className={s.list}>
                        {(entry.record.ringChanges ?? []).map((rc, i) => (
                          <div key={`${rc.key}-${i}`} className={`${s.row} ${s.rowEdit}`}>
                            <span className={s.rowTag}>{rc.key}</span>
                            <span className={`${s.mono} ${s.rowOld}`}>{rc.before}</span>
                            <span className={s.rowArrow}>→</span>
                            <span className={s.mono}>{rc.after}</span>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {(entry.record.rectChanges ?? []).length > 0 && (
                    <div className={s.section}>
                      <div className={s.sectionHead}>
                        <span>当次矩形涂胶参数变更</span>
                        <span className={s.sectionMeta}>{(entry.record.rectChanges ?? []).length} 项</span>
                      </div>
                      <div className={s.list}>
                        {(entry.record.rectChanges ?? []).map((rc, i) => (
                          <div key={`${rc.key}-${i}`} className={`${s.row} ${s.rowEdit}`}>
                            <span className={s.rowTag}>{rc.key}</span>
                            <span className={`${s.mono} ${s.rowOld}`}>{rc.before}</span>
                            <span className={s.rowArrow}>→</span>
                            <span className={s.mono}>{rc.after}</span>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {entry.record.changes.length > 0 && (
                    <div className={s.section}>
                      <div className={s.sectionHead}>
                        <span>当次线条变更</span>
                        <span className={s.sectionMeta}>{entry.record.changes.length} 条</span>
                      </div>
                      <div className={s.list}>
                        {entry.record.changes.map((ch) => {
                          const kind = changeKind(ch)
                          return (
                            <div
                              key={ch.index}
                              className={`${s.row} ${
                                kind === 'add' ? s.rowAdd : kind === 'del' ? s.rowDel : s.rowEdit
                              }`}
                            >
                              <span className={s.rowIdx}>#{ch.index + 1}</span>
                              <span className={s.rowTag}>{changeKindLabel(kind)}</span>
                              <span className={`${s.mono} ${s.rowOld}`}>
                                {ch.before ? strokeCoords(ch.before) : '—'}
                              </span>
                              <span className={s.rowArrow}>→</span>
                              <span className={s.mono}>
                                {ch.after ? strokeCoords(ch.after) : '—'}
                              </span>
                            </div>
                          )
                        })}
                      </div>
                    </div>
                  )}

                  {entry.record.walkChanges.length > 0 && (
                    <div className={s.section}>
                      <div className={s.sectionHead}>
                        <span>当次走法变更</span>
                        <span className={s.sectionMeta}>{entry.record.walkChanges.length} 项</span>
                      </div>
                      <div className={s.list}>
                        {entry.record.walkChanges.map((wc, i) => (
                          <div key={`${wc.key}-${i}`} className={`${s.row} ${s.rowEdit}`}>
                            <span className={s.rowTag}>{walkLabel(wc.key)}</span>
                            <span className={`${s.mono} ${s.rowOld}`}>{walkValue(wc.before)}</span>
                            <span className={s.rowArrow}>→</span>
                            <span className={s.mono}>{walkValue(wc.after)}</span>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  <div className={s.section}>
                    <div className={s.sectionHead}>
                      <span>这一版的运动路径</span>
                      <span className={s.sectionMeta}>按正式 SHA 取对应版本</span>
                    </div>
                    {verLoading && <p className={s.muted}>正在取这一版的线条…</p>}
                    {verErr !== null && <div className={s.err}>{verErr}</div>}
                    {!verLoading && verErr === null && version !== null && (
                      <VersionPreview version={version} />
                    )}
                  </div>
                </>
              )}
            </div>
          </div>
        )}
      </div>
    </ModalC14>
  )
}
