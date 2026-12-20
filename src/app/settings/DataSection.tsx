/*
 * 设置页「数据与维护 / 清理与卸载」那两块。
 *
 * 这一份做三件（外加一行打开目录）：
 *   1. 「预设位置」= 打开 `presets-local/` 那个目录（**只是打开文件夹**，不读不写内容）
 *   2. 「清理数据」= 默认清理**执行记录**（报告页那棵 `gcode_history` 树）：
 *      框里显示占用大小、按日期从新到旧列出每天记录、开关「保留最近 3 天」；
 *      清完不退出程序，预设与偏好不动。
 *      框里另有一级「清理整个软件的数据」= 原来的全量清理（删整棵数据根并退出），
 *      住在二级页里再确认。
 *   3. 「卸载」= 删程序本体；连不连数据一起删，在卸载那一扇框里用开关点名
 *
 * 两条都是不可逆动作 ⇒ 版面上只有一颗按钮（清理 / 卸载），**真正动手在模态框里**
 * 那颗红的确认键上。「卸载时一并删除数据」那颗开关也住在卸载那一扇框里 ——
 * 它只对那一次卸载有效，摆在版面上会被读成一项常驻设置。
 *
 * 全量清完 / 卸完后端都会 `exit` —— 这一屏看不到"成功"，只有失败才会回到这里；
 * 清理执行记录不退出，成功就在框里说清删了几条、多大，列表跟着重读。
 *
 * ★ 文案走字典。风险那一段里"您的数据会保留"是加粗的中间一段（三个键拼起来），
 *   它跟着框里那颗开关换档：界面上的字与后端那两个分支必须一一对上
 *   （关 = 只删本体 / 开 = 先清后删）。
 */

import { useState, type ReactNode } from 'react'

import { msg, useText, type Text } from '../../i18n'

import { api, errorText, type DataUsage, type ReportHistoryUsage } from '../../api'
import { clearClientPrefs } from '../../api/storageKeys'
import { useT } from '../../i18n'
import { Btn } from '../ui/Controls'
import Modal from '../../components/modal/Modal'
import AutoHeight from '../../components/motion/AutoHeight'
import { Tip } from '../../components/tooltip'
import { Switch } from '../../components/switch'
import { SectionHead } from './SectionHead'
import LogExportModal from './LogExportModal'
import { sizeText } from './sizeText'
import { REPORT_HISTORY_CLEARED } from '../report/historyEvents'
import s from './PageSettings.module.css'

/** 「清理数据」框里的两页：默认清执行记录；二级页才是清整个软件的数据 */
type ClearStep = 'records' | 'whole'

/**
 * `host`：两扇确认框共用（遮罩铺满标题栏以下那一块），原样传下去。
 * `children`：**这一页自己画的那些行**（2026-11-09：自动清理执行记录那一格，
 * 它的状态住在 `PageSettings`）—— 排在「预设位置」后面、「清理与卸载」前面，
 * 于是「预设位置 / 自动清理 / 清理数据 + 卸载」读下来是同一件事：这块盘怎么维护。
 */
export default function DataSection({
  host,
  children,
}: {
  host: HTMLElement | null
  children?: ReactNode
}) {
  const tr = useT()
  const say = useText()
  const [folderBusy, setFolderBusy] = useState(false)
  /* 导出日志那一扇（2026-11-12）：框自己读清单、自己打包，这一页只负责开关它 */
  const [logOpen, setLogOpen] = useState(false)
  /** 成功时是**落点路径原样**（不翻），失败时是存键的那句话 —— 两种都住 [`Text`] */
  const [folderNote, setFolderNote] = useState<Text | null>(null)

  /* 清理数据：框开着 = 人已经在确认这一步上 */
  const [clearOpen, setClearOpen] = useState(false)
  const [clearStep, setClearStep] = useState<ClearStep>('records')
  const [clearBusy, setClearBusy] = useState(false)
  /** 成功与失败共住一格：`bad` 为真时摆红褐色那句 */
  const [clearNote, setClearNote] = useState<{ text: Text; bad?: boolean } | null>(null)
  /* 执行记录占用（默认页）：`null` = 还在统计；读失败单独记在 `usageErr` */
  const [usage, setUsage] = useState<ReportHistoryUsage | null>(null)
  const [usageErr, setUsageErr] = useState<string | null>(null)
  /* 「保留最近 3 天」那颗开关：默认关 = 清理全部执行记录 */
  const [keepRecent, setKeepRecent] = useState(false)
  /* 整个软件的数据占用（二级页）：进入那一页时才数，不挡开框 */
  const [dataUsage, setDataUsage] = useState<DataUsage | null>(null)

  /* 卸载：同一套；`cleanData` 那颗开关在框里，决定这一次删不删数据 */
  const [uninstallOpen, setUninstallOpen] = useState(false)
  const [uninstallBusy, setUninstallBusy] = useState(false)
  const [uninstallNote, setUninstallNote] = useState<Text | null>(null)
  const [cleanData, setCleanData] = useState(false)

  const openFolder = () => {
    setFolderBusy(true)
    setFolderNote(null)
    void api.openPresetFolder().then(
      (path) => {
        setFolderNote(path)
        setFolderBusy(false)
      },
      (e: unknown) => {
        setFolderNote(msg('settings.data.openFailed', { detail: errorText(e) }))
        setFolderBusy(false)
      },
    )
  }

  const loadUsage = (reset: boolean) => {
    if (reset) {
      setUsage(null)
      setUsageErr(null)
    }
    void api.getReportHistoryUsage().then(
      (got) => {
        setUsage(got)
        setUsageErr(null)
      },
      (e: unknown) => setUsageErr(errorText(e)),
    )
  }

  const openClear = () => {
    setClearStep('records')
    setClearNote(null)
    setKeepRecent(false)
    setDataUsage(null)
    setClearOpen(true)
    loadUsage(true)
  }

  /** 二级页：清整个软件的数据（先数一下整棵树的占用，再让人看） */
  const openWhole = () => {
    if (clearBusy) return
    setClearStep('whole')
    setClearNote(null)
    setDataUsage(null)
    void api.getDataUsage().then(setDataUsage, () => setDataUsage(null))
  }

  const backToRecords = () => {
    if (clearBusy) return
    setClearStep('records')
    setClearNote(null)
    loadUsage(false)
  }

  /** 跑着的时候不许收：那一刻只有"等它删完 / 退出"这一条路 */
  const closeClear = () => {
    if (clearBusy) return
    setClearOpen(false)
    setClearStep('records')
    setClearNote(null)
  }

  const openUninstall = () => {
    setUninstallNote(null)
    setUninstallOpen(true)
  }

  const closeUninstall = () => {
    if (uninstallBusy) return
    setUninstallOpen(false)
    setUninstallNote(null)
    /* 开关只对刚那一次成立：关框就回到"只删本体"那一档 */
    setCleanData(false)
  }

  /** 这一趟会清掉多少（受「保留最近 3 天」开关影响；界面只按后端给的 `keep` 算） */
  const plannedClear =
    usage === null
      ? { records: 0, bytes: 0 }
      : keepRecent
        ? usage.days.reduce(
            (acc, day) =>
              day.keep
                ? acc
                : { records: acc.records + day.records, bytes: acc.bytes + day.bytes },
            { records: 0, bytes: 0 },
          )
        : { records: usage.records, bytes: usage.bytes }

  /** 默认清理：只清执行记录，清完不退出程序 */
  const doClearRecords = () => {
    if (clearBusy || usage === null || plannedClear.records === 0) return
    setClearBusy(true)
    setClearNote(null)
    void api.clearReportHistory(keepRecent ? usage.keepDays : null).then(
      (result) => {
        setClearBusy(false)
        setClearNote({
          text: msg('settings.data.clearRecordsDone', {
            records: result.removedRecords,
            size: sizeText(result.removedBytes),
          }),
        })
        /* 报告页常驻挂载：广播一声让它重读列表与详情 */
        window.dispatchEvent(new Event(REPORT_HISTORY_CLEARED))
        loadUsage(false)
      },
      (e: unknown) => {
        setClearBusy(false)
        setClearNote({
          text: msg('settings.data.clearRecordsFailed', { detail: errorText(e) }),
          bad: true,
        })
      },
    )
  }

  const doClear = () => {
    if (clearBusy) return
    setClearBusy(true)
    setClearNote(null)
    /*
     * 先把 WebView 自己那些偏好抹掉再叫后端：
     * 后端删完会 `exit`，那个 `.then` 基本走不到。
     */
    clearClientPrefs()
    void api.clearAppData().then(
      /* 成功时后端已经 exit 了，这一行基本走不到；走到说明进程还活着 */
      () => setClearBusy(false),
      (e: unknown) => {
        setClearBusy(false)
        setClearNote({
          text: msg('settings.data.clearFailed', { detail: errorText(e) }),
          bad: true,
        })
      },
    )
  }

  const doUninstall = () => {
    if (uninstallBusy) return
    setUninstallBusy(true)
    setUninstallNote(null)
    /* 与「清理数据」同一条顺序：先抹 WebView 的偏好，再交给后端（后端删完会 exit） */
    if (cleanData) clearClientPrefs()
    void api.uninstall(cleanData).then(
      /* 成功时后端已经 exit 了，这一行基本走不到；走到说明进程还活着 */
      () => setUninstallBusy(false),
      (e: unknown) => {
        setUninstallBusy(false)
        setUninstallNote(msg('settings.data.uninstallFailed', { detail: errorText(e) }))
      },
    )
  }

  return (
    <>
      <section className={s.section} aria-label={tr('settings.data.title')}>
        <SectionHead
          icon="folder"
          title={tr('settings.data.title')}
          desc={tr('settings.data.desc')}
        />

        {/* 整行、不缩进：它是这一类里的**一行**（原来按"打开个目录"的附属动作缩进
            32px，可上面根本没有父行 —— 作者：「同样只有一个的不缩进，不是子项就不要
            缩进吧」）。缩进的唯一判据见 `CalibSection`。 */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.data.folder')}
              <Tip text={tr('settings.data.folderNote')} />
            </div>
            {/* 这一句是**运行结果/错误**，不是说明 —— 留在版面上（`.current` 是常显那档） */}
            {folderNote !== null && <p className={s.current}>{say(folderNote)}</p>}
          </div>
          <Btn disabled={folderBusy} onClick={openFolder}>
            {folderBusy ? tr('settings.data.opening') : tr('settings.data.open')}
          </Btn>
        </div>

        {children}

        {/*
         * 导出日志（2026-11-12）：与上面两行同一类 —— 这块盘怎么维护。
         * 说明只写后果（打包给谁、干什么用），机制（三条流、轮转）不进版面。
        */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.data.logs')}
              <Tip text={tr('settings.data.logsNote')} />
            </div>
          </div>
          <Btn onClick={() => setLogOpen(true)}>{tr('settings.data.logsAction')}</Btn>
        </div>

        <p className={s.noteHint}>{tr('settings.data.privacy')}</p>
      </section>

      <LogExportModal open={logOpen} host={host} onClose={() => setLogOpen(false)} />

      {/*
       * 「清理与卸载」是**类目里的一段**（2026-11-09）：它挂在「数据与维护」底下，
       * 所以标题降成小标题（`h3` + 一条橙色分组线），与「后处理」底下的
       * 「校准与补偿」「热床预涂胶」同一个层级 —— 一类里不许再冒出一个章。
       */}
      <section
        className={`${s.section} ${s.dangerBlock}`}
        aria-label={tr('settings.data.uninstallTitle')}
      >
        {/*
         * 风险句就是这张卡头的说明（参考稿的橙卡也是这么排的）：不再单独占一段、
         * 也不再加一个「危险操作」小标题 —— 整张卡是橙的，那两句就是"这块为什么危险"。
        */}
        <SectionHead
          icon="trash"
          level={3}
          title={tr('settings.data.uninstallTitle')}
          desc={tr('settings.data.dangerNote')}
        />

        {/* ① 清理数据：默认清执行记录，整个软件的数据在框里二级入口 */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={`${s.fieldTitle} ${s.dangerTitle}`}>
              {tr('settings.data.clear')}
              <Tip text={tr('settings.data.clearTip')} />
            </div>
          </div>
          <Btn variant="danger" onClick={openClear}>
            {tr('settings.data.clearAction')}
          </Btn>
        </div>

        {/* ② 卸载本体 */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={`${s.fieldTitle} ${s.dangerTitle}`}>
              {tr('settings.data.uninstall')}
              <Tip text={tr('settings.data.uninstallNote')} />
            </div>
          </div>
          <Btn variant="danger" onClick={openUninstall}>
            {tr('settings.data.uninstallAction')}
          </Btn>
        </div>
      </section>

      {/* 清理数据那一扇：默认页清执行记录，二级页清整个软件的数据 */}
      <Modal
        open={clearOpen}
        title={tr('settings.data.clear')}
        size="md"
        host={host}
        hideClose={clearBusy}
        closeOnEsc={!clearBusy}
        onClose={closeClear}
        footer={
          clearStep === 'whole' ? (
            <>
              <Btn disabled={clearBusy} onClick={backToRecords}>
                {tr('settings.data.clearBack')}
              </Btn>
              <Btn variant="danger" disabled={clearBusy} onClick={doClear}>
                {clearBusy ? tr('settings.data.clearing') : tr('settings.data.clearConfirm')}
              </Btn>
            </>
          ) : (
            <>
              <Btn disabled={clearBusy} onClick={closeClear}>
                {tr('common.cancel')}
              </Btn>
              <Btn
                variant="danger"
                disabled={clearBusy || usage === null || plannedClear.records === 0}
                onClick={doClearRecords}
              >
                {clearBusy
                  ? tr('settings.data.clearRecordsClearing')
                  : tr('settings.data.clearRecordsAction')}
              </Btn>
            </>
          )
        }
      >
        {/* 默认页 ↔ 二级页（两页高度不同）与列表载入：交给 AutoHeight 平滑换高，读成同一扇框 */}
        <AutoHeight open>
          {clearStep === 'whole' ? (
            <div className={s.dangerBody}>
              <div className={`${s.fieldTitle} ${s.dangerTitle}`}>
                {tr('settings.data.clearWholeTitle')}
              </div>
              <p className={s.dangerNote}>
                <span className={s.dangerNoteHead}>{tr('common.danger')}</span>
                {tr('settings.data.clearRisk')}
              </p>
              <p className={s.noteHint}>{tr('settings.data.clearNote')}</p>
              {dataUsage !== null && (
                <p className={s.noteHint}>
                  {say(
                    msg('settings.data.clearPathSize', {
                      path: dataUsage.root,
                      size: sizeText(dataUsage.bytes),
                    }),
                  )}
                </p>
              )}
              {clearNote !== null && (
                <p className={`${s.note} ${clearNote.bad === true ? s.noteBad : ''}`}>
                  {say(clearNote.text)}
                </p>
              )}
            </div>
          ) : (
            <div className={s.dangerBody}>
              <p className={s.dangerNote}>
                <span className={s.dangerNoteHead}>{tr('common.danger')}</span>
                {tr('settings.data.clearRecordsRisk')}
              </p>
              <p className={s.noteHint}>{tr('settings.data.clearRecordsNote')}</p>

              {usageErr !== null ? (
                <p className={`${s.note} ${s.noteBad}`}>
                  {tr('settings.data.clearRecordsFailed', { detail: usageErr })}
                </p>
              ) : usage === null ? (
                <p className={s.noteHint}>{tr('settings.data.clearRecordsLoading')}</p>
              ) : (
                <>
                  <p className={s.noteHint}>
                    {tr('settings.data.clearRecordsTotal', {
                      records: usage.records,
                      size: sizeText(usage.bytes),
                    })}
                  </p>

                  <div className={`${s.field} ${s.fieldRow}`}>
                    <div className={s.fieldText}>
                      <div className={s.fieldTitle}>
                        {tr('settings.data.clearRecordsKeep', { days: usage.keepDays })}
                        <Tip
                          text={tr('settings.data.clearRecordsKeepNote', { days: usage.keepDays })}
                        />
                      </div>
                    </div>
                    <Switch
                      checked={keepRecent}
                      ariaLabel={tr('settings.data.clearRecordsKeep', { days: usage.keepDays })}
                      disabled={clearBusy}
                      onChange={setKeepRecent}
                    />
                  </div>

                  {usage.days.length === 0 ? (
                    <p className={s.noteHint}>{tr('settings.data.clearRecordsEmpty')}</p>
                  ) : (
                    <div className={s.recScroll}>
                      <ul className={s.recList}>
                        {usage.days.map((row) => {
                          const kept = keepRecent && row.keep
                          return (
                            <li
                              key={row.day}
                              className={`${s.recItem} ${kept ? s.cleanKept : ''}`}
                            >
                              <div className={s.recText}>
                                <div className={s.recName}>{row.day}</div>
                                <div className={s.recMeta}>
                                  {tr('settings.data.clearRecordsDayMeta', {
                                    records: row.records,
                                  })}
                                </div>
                              </div>
                              <div className={s.cleanSide}>
                                {kept && (
                                  <span className={s.cleanTag}>
                                    {tr('settings.data.clearRecordsKept')}
                                  </span>
                                )}
                                <span className={s.cleanSize}>{sizeText(row.bytes)}</span>
                              </div>
                            </li>
                          )
                        })}
                      </ul>
                    </div>
                  )}

                  {keepRecent && (
                    <p className={s.noteHint}>
                      {tr('settings.data.clearRecordsPlan', {
                        records: plannedClear.records,
                        size: sizeText(plannedClear.bytes),
                      })}
                    </p>
                  )}
                </>
              )}

              {clearNote !== null && (
                <p className={`${s.note} ${clearNote.bad === true ? s.noteBad : ''}`}>
                  {say(clearNote.text)}
                </p>
              )}

              {/* 二级入口：清整个软件的数据（原来的全量清理，删完退出程序） */}
              <div className={s.cleanWhole}>
                <div className={s.fieldTitle}>
                  {tr('settings.data.clearWhole')}
                  <Tip text={tr('settings.data.clearNote')} />
                </div>
                <Btn disabled={clearBusy} onClick={openWhole}>
                  {tr('settings.data.clearWholeAction')}
                </Btn>
              </div>
            </div>
          )}
        </AutoHeight>
      </Modal>

      {/* 卸载那一扇：「一并删数据」那颗开关在框里，与上面那段风险句联动 */}
      <Modal
        open={uninstallOpen}
        title={tr('settings.data.uninstall')}
        size="md"
        host={host}
        hideClose={uninstallBusy}
        closeOnEsc={!uninstallBusy}
        onClose={closeUninstall}
        footer={
          <>
            <Btn disabled={uninstallBusy} onClick={closeUninstall}>
              {tr('common.cancel')}
            </Btn>
            <Btn variant="danger" disabled={uninstallBusy} onClick={doUninstall}>
              {uninstallBusy
                ? tr('settings.data.uninstalling')
                : tr('settings.data.uninstallConfirm')}
            </Btn>
          </>
        }
      >
        <div className={s.dangerBody}>
          <p className={s.dangerNote}>
            <span className={s.dangerNoteHead}>{tr('common.danger')}</span>
            {tr('settings.data.uninstallRiskPre')}
            <strong>
              {cleanData
                ? tr('settings.data.uninstallRiskWipe')
                : tr('settings.data.uninstallRiskKeep')}
            </strong>
            {cleanData
              ? tr('settings.data.uninstallRiskWipePost')
              : tr('settings.data.uninstallRiskPost')}
          </p>

          <div className={`${s.field} ${s.fieldRow}`}>
            <div className={s.fieldText}>
              <div className={s.fieldTitle}>
                {tr('settings.data.cleanOnUninstall')}
                <Tip text={tr('settings.data.cleanOnUninstallNote')} />
              </div>
            </div>
            <Switch
              checked={cleanData}
              ariaLabel={tr('settings.data.cleanOnUninstall')}
              disabled={uninstallBusy}
              onChange={setCleanData}
            />
          </div>

          <p className={s.noteHint}>{tr('settings.data.uninstallNote')}</p>
          {uninstallNote !== null && (
            <p className={`${s.note} ${s.noteBad}`}>{say(uninstallNote)}</p>
          )}
        </div>
      </Modal>
    </>
  )
}
