/**
 * 「应用为正式配置」三阶段模态框：预演（只读）→ 确认 → 结果。
 *
 * - 打开就调 `wb_calib_apply_preview`（后端一个字节都不写）；
 * - 展示：候选校验结果、逐条线差异 / 走法差异、目标文件与前后哈希、一致性提醒；
 * - 点「确认应用」带预演时的草稿 SHA + 正式 SHA 走 `wb_calib_apply_confirm`（乐观锁）；
 * - 成功后切成结果页，不自动关框（与 GenerateDiffModal 同口径）。
 */
import { useCallback, useEffect, useState } from 'react'
import ModalC14 from '../../c14/ModalC14'
import { isAppError, wb, type CalibApplyPreview, type CalibApplyResult } from '../../api'
import c from '../../c14.module.css'
import s from './CalibPathModals.module.css'
import {
  changeKind,
  changeKindLabel,
  rectLabel,
  ringLabel,
  ringValue,
  shortSha,
  strokeCoords,
  walkLabel,
  walkValue,
} from './applyDiff'

interface Props {
  boardKey: string
  onClose: () => void
  onApplied: (res: CalibApplyResult) => void
}

const errText = (e: unknown): string => (isAppError(e) ? e.message : String(e))

export default function CalibApplyModal({ boardKey, onClose, onApplied }: Props) {
  const [preview, setPreview] = useState<CalibApplyPreview | null>(null)
  const [loadErr, setLoadErr] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [confirmErr, setConfirmErr] = useState<string | null>(null)
  const [result, setResult] = useState<CalibApplyResult | null>(null)

  const load = useCallback(() => {
    setPreview(null)
    setLoadErr(null)
    setConfirmErr(null)
    void wb
      .calibApplyPreview(boardKey)
      .then(setPreview)
      .catch((e: unknown) => setLoadErr(errText(e)))
  }, [boardKey])

  useEffect(() => {
    load()
  }, [load])

  const confirm = (): void => {
    if (!preview || busy) return
    setBusy(true)
    setConfirmErr(null)
    void wb
      .calibApplyConfirm(boardKey, preview.draftSha256, preview.formalSha256)
      .then((res) => {
        setResult(res)
        onApplied(res)
      })
      .catch((e: unknown) => setConfirmErr(errText(e)))
      .finally(() => setBusy(false))
  }

  const close = (): void => {
    if (busy) return
    onClose()
  }

  if (result !== null) {
    return (
      <ModalC14
        open
        size="md"
        title="已应用为正式配置"
        subtitle={`写入正式档表与 OTA 副本 · 台账第 ${result.recordIndex + 1} 条`}
        closeOnScrim={false}
        onClose={close}
        closeTitle="完成"
        footer={
          <button type="button" className={`${c.btn} ${c.btnPrimary}`} onClick={close}>
            完成
          </button>
        }
      >
        <div className={s.body}>
          <div className={s.resultMeta}>
            <div className={s.resultRow}>
              <span className={s.resultLabel}>应用时间</span>
              <span>{result.appliedAt}</span>
            </div>
            <div className={s.resultRow}>
              <span className={s.resultLabel}>正式配置</span>
              <span className={s.mono}>{result.formalSha256}</span>
            </div>
            <div className={s.resultRow}>
              <span className={s.resultLabel}>OTA 副本</span>
              <span className={s.mono}>{result.otaSha256}</span>
              <span className={s.muted}>（同字节）</span>
            </div>
            <div className={s.resultRow}>
              <span className={s.resultLabel}>本次改动</span>
              <span>
                {result.kind === 'ringGrid'
                  ? `${result.ringChanges.length} 项圆环参数 · ${result.walkChanges.length} 项走法`
                  : result.kind === 'rectGlue'
                    ? `${result.rectChanges.length} 项矩形参数 · ${result.walkChanges.length} 项走法`
                    : result.kind === 'zGlue'
                      ? `${(result.zChanges ?? []).length} 项 Z 格子参数`
                      : `${result.changes.length} 条线 · ${result.walkChanges.length} 项走法`}
              </span>
            </div>
            <div className={s.resultRow}>
              <span className={s.resultLabel}>台账</span>
              <span>presets/calibration_models.history.toml 已追加一条记录</span>
            </div>
          </div>
          {result.warnings.length > 0 && (
            <div className={s.warnBox}>
              {result.warnings.map((w, i) => (
                <div key={i} className={s.warnItem}>
                  <span>·</span>
                  <span>{w}</span>
                </div>
              ))}
            </div>
          )}
          <p className={s.muted}>
            正式档表与 OTA 副本已同字节写完；交付目录里的目录 / 清单 SHA 与运行时取到的档表还要走常规生成流程刷新。
          </p>
        </div>
      </ModalC14>
    )
  }

  const canConfirm = preview !== null && preview.valid && !preview.unchanged && !busy
  const changeSummary =
    preview === null
      ? ''
      : preview.kind === 'ringGrid'
        ? `${preview.ringChanges.length} 项圆环参数 / ${preview.walkChanges.length} 项走法变化`
        : preview.kind === 'rectGlue'
          ? `${preview.rectChanges.length} 项矩形参数 / ${preview.walkChanges.length} 项走法变化`
          : preview.kind === 'zGlue'
            ? `${(preview.zChanges ?? []).length} 项 Z 格子参数变化`
            : `${preview.changedStrokeCount} 条线 / ${preview.walkChanges.length} 项走法变化`
  const subtitle =
    loadErr !== null
      ? '预演失败（没有写入任何文件）'
      : preview === null
        ? '正在预演：校验草稿、算差异（只读，不写盘）…'
        : !preview.valid
          ? '候选正式档表校验不过，不能应用'
          : preview.unchanged
            ? '草稿与正式配置一致，无需应用'
            : `将改写正式配置与 OTA 副本 · ${changeSummary}`

  return (
    <ModalC14
      open
      size="lg"
      title="应用为正式配置"
      subtitle={subtitle}
      closeOnScrim={false}
      onClose={close}
      closeTitle="取消（不应用）"
      footLead={
        loadErr !== null || preview === null ? undefined : !preview.valid ? (
          '校验不过，一个字节都不会写。'
        ) : preview.unchanged ? (
          '没有需要应用的改动。'
        ) : (
          '确认前零写入；确认后才会改正式配置、同步 OTA 副本并记台账。'
        )
      }
      footer={
        <>
          <button type="button" className={c.btn} onClick={close} disabled={busy}>
            取消
          </button>
          {loadErr !== null ? (
            <button type="button" className={`${c.btn} ${c.btnPrimary}`} onClick={load}>
              重新预演
            </button>
          ) : (
            <button
              type="button"
              className={`${c.btn} ${c.btnPrimary}`}
              onClick={confirm}
              disabled={!canConfirm}
            >
              {busy ? '应用中…' : '确认应用'}
            </button>
          )}
        </>
      }
    >
      <div className={s.body}>
        {loadErr !== null && <div className={s.err}>{loadErr}</div>}
        {confirmErr !== null && <div className={s.err}>应用失败：{confirmErr}</div>}
        {preview === null && loadErr === null && <div className={s.center}>正在预演…</div>}
        {preview !== null && (
          <>
            <div className={s.summary}>
              <span className={s.mono}>{preview.boardKey}</span>
              <span>·</span>
              <span>
                档位 <code>{preview.profileId}</code>
              </span>
              {preview.kind === 'ringGrid' ? (
                <span className={s.badge}>
                  {preview.nextRingGrid
                    ? `${preview.nextRingGrid.columns}×${preview.nextRingGrid.rows} 圆环 · 半径 ${preview.nextRingGrid.radius}`
                    : '圆环阵列'}
                </span>
              ) : preview.kind === 'rectGlue' ? (
                <span className={s.badge}>
                  {preview.nextRectGlue
                    ? `${preview.nextRectGlue.count} 槽位${preview.nextRectGlue.reserveRight ? '（最右预留）' : ''} · 精度 ${preview.nextRectGlue.offsetStep} mm · ${preview.nextRectGlue.rectW}×${preview.nextRectGlue.rectH} mm`
                    : '矩形涂胶'}
                </span>
              ) : preview.kind === 'zGlue' ? (
                <span className={s.badge}>
                  {preview.nextZGlue
                    ? `${preview.nextZGlue.rows.length} 排 · 平移 (${preview.nextZGlue.shiftX}, ${preview.nextZGlue.shiftY})`
                    : 'Z 涂胶格子'}
                </span>
              ) : (
                <span className={s.badge}>{preview.strokeCountBefore} → {preview.strokeCountAfter} 条线</span>
              )}
              {preview.valid ? (
                <span className={`${s.badge} ${s.badgeOk}`}>候选校验通过</span>
              ) : (
                <span className={`${s.badge} ${s.badgeBad}`}>候选校验不过</span>
              )}
              {!preview.formalMatchesOta && (
                <span className={`${s.badge} ${s.badgeWarn}`}>当前正式配置与 OTA 不一致</span>
              )}
            </div>

            {!preview.valid && (
              <div className={s.err}>{preview.validationError ?? '候选正式档表校验不过'}</div>
            )}

            <div className={s.section} hidden={preview.kind === 'rectGlue' || preview.kind === 'zGlue'}>
              <div className={s.sectionHead}>
                <span>线条差异</span>
                <span className={s.sectionMeta}>{preview.changes.length} 条变化</span>
              </div>
              {preview.changes.length === 0 ? (
                <p className={s.muted}>线条坐标没有变化。</p>
              ) : (
                <div className={s.list}>
                  {preview.changes.map((ch) => {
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
              )}
            </div>

            <div className={s.section} hidden={preview.kind === 'zGlue'}>
              <div className={s.sectionHead}>
                <span>走法差异</span>
                <span className={s.sectionMeta}>{preview.walkChanges.length} 项变化</span>
              </div>
              {preview.walkChanges.length === 0 ? (
                <p className={s.muted}>
                  走法没有变化（回程 / 直落 / 抬笔高度 / 无等待都沿用正式配置）。
                </p>
              ) : (
                <div className={s.list}>
                  {preview.walkChanges.map((wc) => (
                    <div key={wc.key} className={`${s.row} ${s.rowEdit}`}>
                      <span className={s.rowTag}>{walkLabel(wc.key)}</span>
                      <span className={`${s.mono} ${s.rowOld}`}>{walkValue(wc.before)}</span>
                      <span className={s.rowArrow}>→</span>
                      <span className={s.mono}>{walkValue(wc.after)}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {preview.kind === 'ringGrid' && (
              <div className={s.section}>
                <div className={s.sectionHead}>
                  <span>圆环阵列差异</span>
                  <span className={s.sectionMeta}>{preview.ringChanges.length} 项变化</span>
                </div>
                {preview.ringChanges.length === 0 ? (
                  <p className={s.muted}>圆环阵列参数没有变化。</p>
                ) : (
                  <div className={s.list}>
                    {preview.ringChanges.map((rc) => (
                      <div key={rc.key} className={`${s.row} ${s.rowEdit}`}>
                        <span className={s.rowTag}>{ringLabel(rc.key)}</span>
                        <span className={`${s.mono} ${s.rowOld}`}>{ringValue(rc.before)}</span>
                        <span className={s.rowArrow}>→</span>
                        <span className={s.mono}>{ringValue(rc.after)}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}

            {preview.kind === 'rectGlue' && (
              <div className={s.section}>
                <div className={s.sectionHead}>
                  <span>矩形涂胶差异</span>
                  <span className={s.sectionMeta}>{preview.rectChanges.length} 项变化</span>
                </div>
                {preview.rectChanges.length === 0 ? (
                  <p className={s.muted}>矩形涂胶参数没有变化。</p>
                ) : (
                  <div className={s.list}>
                    {preview.rectChanges.map((rc) => (
                      <div key={rc.key} className={`${s.row} ${s.rowEdit}`}>
                        <span className={s.rowTag}>{rectLabel(rc.key)}</span>
                        <span className={`${s.mono} ${s.rowOld}`}>{rc.before}</span>
                        <span className={s.rowArrow}>→</span>
                        <span className={s.mono}>{rc.after}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}

            {preview.kind === 'zGlue' && (
              <div className={s.section}>
                <div className={s.sectionHead}>
                  <span>Z 涂胶格子差异</span>
                  <span className={s.sectionMeta}>{(preview.zChanges ?? []).length} 项变化</span>
                </div>
                {(preview.zChanges ?? []).length === 0 ? (
                  <p className={s.muted}>Z 涂胶格子参数没有变化。</p>
                ) : (
                  <div className={s.list}>
                    {(preview.zChanges ?? []).map((zc) => (
                      <div key={zc.key} className={`${s.row} ${s.rowEdit}`}>
                        <span className={s.rowTag}>{zc.key}</span>
                        <span className={`${s.mono} ${s.rowOld}`}>{zc.before}</span>
                        <span className={s.rowArrow}>→</span>
                        <span className={s.mono}>{zc.after}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            )}

            <div className={s.section}>
              <div className={s.sectionHead}>
                <span>目标文件</span>
                <span className={s.sectionMeta}>一次确认同时改写，任一份失败整批回滚</span>
              </div>
              <div className={s.files}>
                <div className={s.fileRow}>
                  <span className={s.fileLabel}>正式配置</span>
                  <span className={s.filePath}>{preview.formalPath}</span>
                  <span className={s.mono}>
                    {shortSha(preview.formalSha256, 12)} → {shortSha(preview.candidateFormalSha256, 12)}
                  </span>
                </div>
                <div className={s.fileRow}>
                  <span className={s.fileLabel}>OTA 副本</span>
                  <span className={s.filePath}>{preview.otaPath}</span>
                  <span className={s.mono}>同步为同一份字节（{shortSha(preview.candidateOtaSha256, 12)}）</span>
                </div>
                <div className={s.fileRow}>
                  <span className={s.fileLabel}>应用台账</span>
                  <span className={s.filePath}>presets/calibration_models.history.toml</span>
                  <span className={s.muted}>追加一条记录（只记元数据与变更摘要）</span>
                </div>
                <div className={s.fileRow}>
                  <span className={s.fileLabel}>草稿</span>
                  <span className={s.filePath}>{preview.draftPath}</span>
                  <span className={s.muted}>保持不动（{shortSha(preview.draftSha256, 12)}）</span>
                </div>
              </div>
            </div>

            <div className={s.section}>
              <div className={s.sectionHead}>
                <span>一致性</span>
                <span className={s.sectionMeta}>应用后与运行时 / 交付目录的差距</span>
              </div>
              <div className={s.consistency}>
                <div className={s.consRow}>
                  <span className={s.consLabel}>OTA 副本</span>
                  <span className={preview.formalMatchesOta ? `${s.badge} ${s.badgeOk}` : `${s.badge} ${s.badgeWarn}`}>
                    {preview.formalMatchesOta ? '当前一致' : '当前不一致（本次会一起改写）'}
                  </span>
                </div>
                <div className={s.consRow}>
                  <span className={s.consLabel}>运行时档表</span>
                  <span className={preview.runtimeMatchesCandidate ? `${s.badge} ${s.badgeOk}` : `${s.badge} ${s.badgeWarn}`}>
                    {preview.runtimeMatchesCandidate ? '与候选一致' : `当前会读 ${preview.runtime.source} · ${shortSha(preview.runtime.sha256, 10)}`}
                  </span>
                </div>
                <div className={s.consRow}>
                  <span className={s.consLabel}>交付目录</span>
                  <span className={preview.deliveredMatchesCandidate ? `${s.badge} ${s.badgeOk}` : `${s.badge} ${s.badgeWarn}`}>
                    {preview.deliveredMatchesCandidate ? '已刷新到候选' : '尚未刷新（需重新生成）'}
                  </span>
                </div>
              </div>
            </div>

            {preview.warnings.length > 0 && (
              <div className={s.warnBox}>
                {preview.warnings.map((w, i) => (
                  <div key={i} className={s.warnItem}>
                    <span>·</span>
                    <span>{w}</span>
                  </div>
                ))}
              </div>
            )}

            <p className={s.muted}>
              {preview.kind === 'ringGrid'
                ? '只写入 圆环阵列参数 与 直落 / 抬笔高度 / 无等待 三项走法；页面上涂胶速度、空驶速度、首层高、胶面 Z 偏移、等待秒数只影响预览与导出。'
                : preview.kind === 'rectGlue'
                  ? '只写入 矩形涂胶参数 与 直落 / 抬笔高度 / 无等待 三项走法；页面上涂胶速度、空驶速度、首层高、胶面 Z 偏移、等待秒数只影响预览与导出。'
                  : preview.kind === 'zGlue'
                    ? '只写入 [models.glue]（或旧式 datumX/datumY/squareSpacing/squareCount）的涂胶格子位置；页面上走法参数只影响预览与导出。'
                    : '只写入 线条清单 与 来回 / 直落 / 抬笔高度 / 无等待 四项走法；页面上涂胶速度、空驶速度、首层高、胶面 Z 偏移、等待秒数、线序只影响预览与导出。'}
            </p>
          </>
        )}
      </div>
    </ModalC14>
  )
}
