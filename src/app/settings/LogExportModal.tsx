/*
 * 「导出诊断包」那一框。
 *
 * # 它回答什么
 *
 * 用户遇到问题了要能干活：点开这一框，看见"会打包哪几份日志、附带哪几次后处理"，
 * 确认之后落一个 zip 在桌面。成与不成**都留在框里**（与报告页那扇导出框同一条口径）：
 * 成功之后最要紧的下一步是"去那个文件夹里看看"，框一关路径就没了。
 *
 * # 三条纪律
 *
 * 1. **清单是后端给的**：份数、日期范围、附带条数全来自 `log_export_plan`，
 *    界面不自己算 —— 否则"框里写三份、包里只有两份"没有任何东西咬得住。
 * 2. **三态就地切、不新增行**：确认 / 成功 / 失败三层叠在同一块里，只切 opacity；
 *    落点胶囊那颗按钮就地换字，框高不变。图标与文案各两层，成功翻绿勾。
 * 3. **隐私不摆到界面**：脱敏仍在后端逐行做，框里不再列明细。
 */

import { useEffect, useRef, useState } from 'react'

import { api, errorText } from '../../api'
import type { LogExport, LogPlan } from '../../api/contract'
import Icon from '../../components/Icon'
import Modal from '../../components/modal/Modal'
import AutoHeight from '../../components/motion/AutoHeight'
import { useT, type StringKey } from '../../i18n'
import PathPill from '../shared/PathPill'
import { Btn } from '../ui/Controls'
import s from './LogExportModal.module.css'

/** 三条流的行（与后端 `stream` 一一对应）。摘要单独一行，它固定一份。 */
const STREAMS = ['app', 'ui', 'hook'] as const

/** 行名各自一条键 —— 不用模板拼键：字典是**编译期**的类型，拼出来的串它认不出 */
const ROW_KEY: Record<(typeof STREAMS)[number], StringKey> = {
  app: 'settings.logExport.row.app',
  ui: 'settings.logExport.row.ui',
  hook: 'settings.logExport.row.hook',
}

function fmtBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`
  return `${bytes} B`
}

export default function LogExportModal({
  open,
  host,
  onClose,
}: {
  open: boolean
  host: HTMLElement | null
  onClose: () => void
}) {
  const tr = useT()
  const [dir, setDir] = useState('')
  const [plan, setPlan] = useState<LogPlan | null>(null)
  const [planErr, setPlanErr] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [fail, setFail] = useState<string | null>(null)
  const [done, setDone] = useState<LogExport | null>(null)

  /* 每次打开都重读：日志是活的，上一次那几份不能代表这一次 */
  useEffect(() => {
    if (!open) return
    setDone(null)
    setFail(null)
    setPlanErr(null)
    setPlan(null)
    void api.defaultLogDir().then(setDir, (e: unknown) => setPlanErr(errorText(e)))
    void api.logExportPlan().then(setPlan, (e: unknown) => setPlanErr(errorText(e)))
  }, [open])

  /** 「更改位置」：取消（`null`）保持原来那个位置，不是错误 */
  const changeDir = () => {
    void api.pickExportDir(dir).then((next) => {
      if (next === null) return
      setDir(next)
      /* 换了位置就是"再导一份"：上一次那句"已打包"不再成立 */
      setDone(null)
    })
  }

  const openAt = () => {
    if (done === null) return
    setFail(null)
    api.revealLogExport(done.path).catch((e: unknown) => setFail(errorText(e)))
  }

  const confirm = () => {
    if (busy || dir === '') return
    setBusy(true)
    setFail(null)
    void api.exportLogs(dir).then(
      (out) => {
        setDone(out)
        setBusy(false)
      },
      (e: unknown) => {
        setFail(errorText(e))
        setBusy(false)
      },
    )
  }

  const countOf = (stream: (typeof STREAMS)[number]): number =>
    plan === null ? 0 : plan.files.filter((f) => f.stream === stream).length
  const bytesOf = (stream: (typeof STREAMS)[number]): number =>
    plan === null ? 0 : plan.files.reduce((sum, f) => (f.stream === stream ? sum + f.bytes : sum), 0)
  const empty = plan !== null && plan.files.length === 0
  /** 三态：同一对 DOM 只切 opacity，不卸载、不新增行 */
  const phase: 'confirm' | 'done' | 'fail' =
    done !== null ? 'done' : fail !== null ? 'fail' : 'confirm'
  const confirmRef = useRef<HTMLDivElement>(null)
  const resultRef = useRef<HTMLDivElement>(null)
  /* 只切 opacity 的叠层也要退出 Tab 与读屏树，否则隐藏层文字留在无障碍树里 */
  useEffect(() => {
    for (const [el, hidden] of [
      [confirmRef.current, phase !== 'confirm'],
      [resultRef.current, phase === 'confirm'],
    ] as const) {
      if (el === null) continue
      if (hidden) {
        el.setAttribute('inert', '')
        el.setAttribute('aria-hidden', 'true')
      } else {
        el.removeAttribute('inert')
        el.removeAttribute('aria-hidden')
      }
    }
  }, [phase])

  return (
    <Modal
      open={open}
      title={tr('settings.logExport.title')}
      subtitle={tr('settings.logExport.desc')}
      size="md"
      host={host}
      hideClose={busy}
      closeOnEsc={!busy}
      onClose={onClose}
      footer={
        <>
          <span className={s.footNote} data-show={phase === 'done' ? 'true' : undefined}>
            {tr('settings.logExport.done', { count: String(done?.files ?? 0) })}
          </span>
          <Btn disabled={busy} onClick={onClose}>
            {phase === 'done' ? tr('common.close') : tr('common.cancel')}
          </Btn>
          {phase !== 'done' && (
            <Btn
              variant="accent"
              disabled={busy || dir === '' || plan === null || empty}
              onClick={confirm}
            >
              {busy ? tr('settings.logExport.exporting') : tr('settings.logExport.confirm')}
            </Btn>
          )}
        </>
      }
    >
      {/* 清单 loading ↔ 实际行数：交给 AutoHeight 平滑换高 */}
      <AutoHeight open>
      <div className={s.body} data-phase={phase}>
        {/* 结果层与清单层叠在同一块：只切 opacity，框高不变 */}
        <div className={s.stage}>
          <div
            ref={confirmRef}
            className={s.confirmLayer}
            data-show={phase === 'confirm' ? 'true' : undefined}
          >
            <section className={s.block} aria-label={tr('settings.logExport.plan')}>
              <h3 className={s.blockHead}>{tr('settings.logExport.plan')}</h3>
              {/*
               * 骨架等高：plane 还没读到时也把 5 行连同值位摆出来（值位写 …）。
               * 否则 loading 只有一行、数据到了变 5 行，AutoHeight 让整只框边开边长高。
               */}
              <ul className={s.rows}>
                {STREAMS.map((stream) => (
                  <li key={stream} className={s.row}>
                    <span className={s.rowName}>{tr(ROW_KEY[stream])}</span>
                    <span className={s.rowMeta}>
                      {plan === null
                        ? '…'
                        : `${tr('settings.logExport.count', { count: String(countOf(stream)) })}${countOf(stream) > 0 ? ` · ${fmtBytes(bytesOf(stream))}` : ''}`}
                    </span>
                  </li>
                ))}
                <li className={s.row}>
                  <span className={s.rowName}>{tr('settings.logExport.row.summary')}</span>
                  <span className={s.rowMeta}>{plan === null ? '…' : tr('settings.logExport.single')}</span>
                </li>
                <li className={s.row}>
                  <span className={s.rowName}>{tr('settings.logExport.row.reports')}</span>
                  <span className={s.rowMeta}>
                    {plan === null
                      ? '…'
                      : tr('settings.logExport.count', { count: String(plan.reportCount) })}
                  </span>
                </li>
              </ul>
              <p className={`${s.note} ${plan === null ? s.skeletonNote : ''}`}>
                {plan !== null && plan.from !== null && plan.to !== null
                  ? tr('settings.logExport.range', { from: plan.from, to: plan.to })
                  : '…'}
              </p>
              <p className={s.note}>{tr('settings.logExport.retention')}</p>
              {empty && <p className={s.note}>{tr('settings.logExport.empty')}</p>}
              {planErr !== null && (
                <p className={`${s.note} ${s.noteBad}`}>
                  {tr('settings.logExport.planFailed', { detail: planErr })}
                </p>
              )}
            </section>
          </div>

          <div
            ref={resultRef}
            className={s.resultLayer}
            data-show={phase !== 'confirm' ? 'true' : undefined}
          >
            {/* 图标两层叠加：成功绿勾，失败用同尺寸的文字徽记 */}
            <span className={s.resultIcon}>
              <span className={s.iconLayer} data-show={phase === 'done' ? 'true' : undefined} aria-hidden={phase !== 'done'}>
                <Icon name="check" size={22} />
              </span>
              <span className={`${s.iconLayer} ${s.iconFail}`} data-show={phase === 'fail' ? 'true' : undefined} aria-hidden={phase !== 'fail'}>
                !
              </span>
            </span>
            {/* 文案两层：成 / 败 */}
            <span className={s.resultText}>
              <span className={s.textLayer} data-show={phase === 'done' ? 'true' : undefined} aria-hidden={phase !== 'done'}>
                {tr('settings.logExport.done', { count: String(done?.files ?? 0) })}
              </span>
              <span className={`${s.textLayer} ${s.noteBad}`} data-show={phase === 'fail' ? 'true' : undefined} aria-hidden={phase !== 'fail'}>
                {tr('settings.logExport.exportFailed', { detail: fail ?? '' })}
              </span>
            </span>
          </div>
        </div>

        {/*
         * 保存位置钉在下面（与报告页那扇导出框同一个位置）：清单在上、落点在下。
         * 形状走共用件 `app/shared/PathPill`。成了之后按钮就地翻成「打开位置」。
         */}
        <div className={s.foot}>
          {dir === '' ? (
            <PathPill gauge />
          ) : (
            <PathPill
              path={done === null ? dir : done.path}
              folder={done === null}
              opened={done !== null}
              action={done === null ? tr('settings.logExport.change') : tr('settings.logExport.open')}
              onAction={done === null ? changeDir : openAt}
            />
          )}
        </div>
      </div>
      </AutoHeight>
    </Modal>
  )
}
