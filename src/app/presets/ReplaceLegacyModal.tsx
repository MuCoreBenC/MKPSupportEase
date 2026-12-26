/*
 * 旧版预设替换更新（两阶段模态框）：
 *   阶段 1 确认：旧版预设 / 已修改提示 → 单按钮「移入回收站并更新」
 *   阶段 2 结果：两条完成项（旧版进回收站 / 新版装好），提供「对比参数」入口
 * 不自动关闭；旧版无修改时弱化警告与差异提示。
 */
import type { ReactNode } from 'react'

import type { ReplaceLegacyResult, UpdateReason } from '../../api'
import Icon from '../../components/Icon'
import { Btn } from '../../app/ui/Controls'
import { Modal } from '../../components/modal'
import { useT } from '../../i18n'
import s from './ReplaceLegacyModal.module.css'

interface Props {
  open: boolean
  fileName: string
  oldModified: boolean
  reasons?: UpdateReason[]
  busy: boolean
  result: ReplaceLegacyResult | null
  error: string | null
  host?: HTMLElement | null
  onConfirm: () => void
  onCancel: () => void
  onCompare: () => void
  onDone: () => void
}

export default function ReplaceLegacyModal({
  open,
  fileName,
  oldModified,
  reasons = [],
  busy,
  result,
  error,
  host = null,
  onConfirm,
  onCancel,
  onCompare,
  onDone,
}: Props) {
  const tr = useT()
  const done = result !== null
  const reasonLines: string[] = []
  const contentReasons = reasons.filter((r) => r.kind === 'contentIncompatible')
  if (contentReasons.some((r) => r.compat === 'syntax')) {
    reasonLines.push(tr('presets.replace.reason.syntax'))
  }
  if (contentReasons.some((r) => r.compat !== 'syntax')) {
    reasonLines.push(tr('presets.replace.reason.structure'))
  }
  if (reasons.some((r) => r.kind === 'oldLayout')) {
    reasonLines.push(tr('presets.replace.reason.oldLayout'))
  } else if (reasons.some((r) => r.kind === 'incompleteSource')) {
    reasonLines.push(tr('presets.replace.reason.incompleteSource'))
  }

  const footer: ReactNode = done ? (
    <>
      <Btn variant="ghost" onClick={onDone}>
        {tr('presets.replace.done')}
      </Btn>
      <Btn variant="primary" onClick={onCompare}>
        {tr('presets.replace.compare')}
      </Btn>
    </>
  ) : (
    <>
      <Btn disabled={busy} onClick={onCancel}>
        {tr('presets.replace.cancel')}
      </Btn>
      <Btn variant="primary" disabled={busy} onClick={onConfirm}>
        {busy ? tr('presets.replace.working') : tr('presets.replace.confirm')}
      </Btn>
    </>
  )

  /*
   * 两张卡跨两态是同一对 DOM：位置与宽度由 CSS transition 过渡 ——
   * 点确认后右卡先落到第二行，两张卡再一起长成整宽的两条完成项。
   * 卡片里的图标与文案各叠两层，只做透明度切换 —— 字形不参与几何缩放。
   */
  const step = (which: 'trash' | 'install') => {
    const isTrash = which === 'trash'
    return (
      <div key={which} className={s.stepCard} data-step={which}>
        <span className={s.stepIcon}>
          <span className={s.iconLayer} data-show={done ? undefined : 'true'} aria-hidden={done}>
            <Icon name={isTrash ? 'trash' : 'download'} size={20} />
          </span>
          <span
            className={`${s.iconLayer} ${s.iconDone}`}
            data-show={done ? 'true' : undefined}
            aria-hidden={!done}
          >
            <Icon name="check" size={15} />
          </span>
        </span>
        <span className={s.stepText}>
          <span className={s.textLayer} data-show={done ? undefined : 'true'} aria-hidden={done}>
            <span className={s.stepTitle}>
              {tr(isTrash ? 'presets.replace.flow.trash' : 'presets.replace.flow.download')}
            </span>
            <span className={s.stepSub}>
              {tr(isTrash ? 'presets.replace.flow.trashSub' : 'presets.replace.flow.downloadSub')}
            </span>
          </span>
          <span className={s.textLayer} data-show={done ? 'true' : undefined} aria-hidden={!done}>
            <span className={s.stepTitle}>
              {tr(isTrash ? 'presets.replace.step.trash' : 'presets.replace.step.install')}
            </span>
            <span className={s.stepSub}>
              {tr(isTrash ? 'presets.replace.step.trashSub' : 'presets.replace.step.installSub')}
            </span>
          </span>
        </span>
      </div>
    )
  }

  return (
    <Modal
      open={open}
      title={tr(done ? 'presets.replace.title.done' : 'presets.replace.title.confirm')}
      size="md"
      host={host}
      closeTitle={tr('presets.replace.cancel')}
      onClose={busy ? () => {} : done ? onDone : onCancel}
      footer={footer}
    >
      <div className={s.body} data-done={done ? 'true' : 'false'}>
        <div className={s.fileLine}>
          <span className={s.fileTag}>
            {tr(done ? 'presets.replace.badge.downloaded' : 'presets.replace.badge.legacy')}
          </span>
          {!done && oldModified && (
            <span className={s.fileTag}>{tr('presets.replace.badge.modified')}</span>
          )}
          <span className={s.fileName} data-tip={done ? result?.newFileName : fileName}>
            {done ? result?.newFileName : fileName}
          </span>
        </div>

        <div className={s.copy}>
          <div className={s.copyLayer} data-show={done ? undefined : 'true'} aria-hidden={done}>
            <div className={s.ask}>{tr('presets.replace.ask')}</div>
            <div className={s.reason}>
              {reasonLines.length > 0 ? reasonLines.join(' ') : tr('presets.replace.desc')}
            </div>
          </div>
          <div className={s.copyLayer} data-show={done ? 'true' : undefined} aria-hidden={!done}>
            <div className={s.ask}>{tr('presets.replace.step.trash')}</div>
            <div className={s.reason}>{tr('presets.replace.noModified')}</div>
          </div>
        </div>

        {/* 原子操作：没有箭头、没有先后顺序；两张卡布局换位置，看着它们自己走过去 */}
        <div className={s.cards}>
          {step('trash')}
          {step('install')}
        </div>

        {!done && error !== null && (
          <div className={s.error}>{tr('presets.replace.failed', { detail: error })}</div>
        )}
      </div>
    </Modal>
  )
}
