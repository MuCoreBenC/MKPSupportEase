/*
 * 「关于 SupportEase」：软件内部的模态框（不是新窗，也不是系统消息框）。
 * 原生菜单那颗「关于」推 ABOUT_EVENT，这里接住并弹到 `.stage` 的中线。
 * 只显示后端给的事实；标签、按钮、版权全走文案表。
 */
import { useEffect, useRef, useState } from 'react'

import { api, type AboutInfo } from '../../api'
import Modal from '../../components/modal/Modal'
import { useT } from '../../i18n'
import { Btn } from '../ui/Controls'
import s from './AboutModal.module.css'

/** 与 Rust 侧 `ipc::about::ABOUT_EVENT` 同名 */
export const ABOUT_EVENT = 'about-requested'

export default function AboutModal({
  open,
  onClose,
}: {
  open: boolean
  onClose: () => void
}) {
  const tr = useT()
  const [info, setInfo] = useState<AboutInfo | null>(null)
  const [copied, setCopied] = useState(false)
  const copyTimer = useRef(0)

  useEffect(() => {
    if (!open) return
    let alive = true
    void api.getAboutInfo().then(
      (next) => {
        if (alive) setInfo(next)
      },
      () => {
        if (alive) setInfo(null)
      },
    )
    return () => {
      alive = false
    }
  }, [open])

  useEffect(() => {
    if (open) return
    setCopied(false)
    window.clearTimeout(copyTimer.current)
    copyTimer.current = 0
  }, [open])

  useEffect(
    () => () => {
      window.clearTimeout(copyTimer.current)
    },
    [],
  )

  const unknown = tr('about.unknown')
  const rows: [string, string][] = [
    [tr('about.version'), info?.version ?? unknown],
    [tr('about.buildKind'), info?.buildKind ?? unknown],
    [tr('about.buildTier'), info?.buildTier ?? unknown],
    [tr('about.commit'), info?.commit ?? unknown],
    [tr('about.builtAt'), info?.builtAt ?? unknown],
    [tr('about.os'), info?.os ?? unknown],
    [tr('about.arch'), info?.arch ?? unknown],
  ]

  const copy = () => {
    const text = [
      tr('about.name'),
      ...rows.map(([key, value]) => `${key}：${value}`),
      '',
      tr('about.copyright'),
    ].join('\n')
    void api.copyText(text).then(() => {
      setCopied(true)
      window.clearTimeout(copyTimer.current)
      copyTimer.current = window.setTimeout(() => setCopied(false), 1200)
    })
  }

  const footer = (
    <div className={s.foot}>
      <Btn onClick={copy}>{copied ? tr('about.copied') : tr('about.copy')}</Btn>
      <Btn variant="accent" onClick={onClose}>
        {tr('about.ok')}
      </Btn>
    </div>
  )

  return (
    <Modal
      open={open}
      title={tr('about.title')}
      size="sm"
      footer={footer}
      hideClose
      closeOnScrim={false}
      onClose={onClose}
    >
      <div className={s.name}>{tr('about.name')}</div>
      <div className={s.rows}>
        {rows.map(([key, value]) => (
          <div className={s.row} key={key}>
            <span className={s.key}>{key}</span>
            <span className={s.value}>{value}</span>
          </div>
        ))}
      </div>
      <div className={s.copyright}>{tr('about.copyright')}</div>
    </Modal>
  )
}
