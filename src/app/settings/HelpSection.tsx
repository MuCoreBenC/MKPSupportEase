/*
 * 设置页「帮助与诊断」卡片：导出诊断包 + 打开日志目录。
 *
 * 这一张是给遇到问题的人准备的：一行把日志（连同摘要、预设与设置）打成包发给开发者，
 * 一行直接打开本机日志文件夹看完整运行日志；底注保留「3MF 不读不改」那句承诺。
 * 导出诊断包那一扇框仍在 `LogExportModal` 里，这一页只负责开关它。
 */

import { useState } from 'react'

import { api, errorText } from '../../api'
import { msg, useText, useT, type Text } from '../../i18n'
import { Btn } from '../ui/Controls'
import { Tip } from '../../components/tooltip'
import { SectionHead } from './SectionHead'
import LogExportModal from './LogExportModal'
import s from './PageSettings.module.css'

export default function HelpSection({
  host,
}: {
  /** 导出诊断包那一扇框共用（遮罩铺满标题栏以下那一块） */
  host: HTMLElement | null
}) {
  const tr = useT()
  const say = useText()
  /* 导出诊断包那一扇：框自己读清单、自己打包，这一页只负责开关它 */
  const [logOpen, setLogOpen] = useState(false)
  const [folderBusy, setFolderBusy] = useState(false)
  /** 成功时是落点路径原样，失败时是那句带原因的错误 */
  const [folderNote, setFolderNote] = useState<Text | null>(null)

  const openFolder = () => {
    setFolderBusy(true)
    setFolderNote(null)
    void api.openLogFolder().then(
      (path) => {
        setFolderNote(path)
        setFolderBusy(false)
      },
      (e: unknown) => {
        setFolderNote(msg('settings.help.logFolderFailed', { detail: errorText(e) }))
        setFolderBusy(false)
      },
    )
  }

  return (
    <>
      <section className={s.section} aria-label={tr('settings.help.title')}>
        <SectionHead icon="doc" title={tr('settings.help.title')} desc={tr('settings.help.desc')} />

        {/* 导出诊断包：沿用原来那一扇框（清单 / 落点 / 成功失败三态） */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.help.logs')}
              <Tip text={tr('settings.help.logsNote')} />
            </div>
          </div>
          <Btn onClick={() => setLogOpen(true)}>{tr('settings.help.logsAction')}</Btn>
        </div>

        {/* 打开日志目录：直接在文件管理器里看 `logs/`，不打包、不读内容 */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.help.logFolder')}
              <Tip text={tr('settings.help.logFolderNote')} />
            </div>
            {folderNote !== null && <p className={s.current}>{say(folderNote)}</p>}
          </div>
          <Btn disabled={folderBusy} onClick={openFolder}>
            {folderBusy
              ? tr('settings.help.logFolderOpening')
              : tr('settings.help.logFolderAction')}
          </Btn>
        </div>

        <p className={s.noteHint}>{tr('settings.help.privacy')}</p>
      </section>

      <LogExportModal open={logOpen} host={host} onClose={() => setLogOpen(false)} />
    </>
  )
}
