/*
 * 设置页「回收站」：当前生命周期的唯一保留区。
 * 回收站条目保留真实文件与管理记录快照：可恢复、参数对比、永久删除；
 * 删除记录（墓碑）只留元数据，不可读取参数，可清除。
 */
import { useEffect, useState } from 'react'

import { api, errorText } from '../../api'
import type {
  DeletedPresetRecord,
  LocalPresetFile,
  RecoveryEntry,
} from '../../api/contract'
import Modal from '../../components/modal/Modal'
import { msg, useText, useT, type Text } from '../../i18n'
import { deliveryMutated, useDeliveryRevision } from '../state/deliveryState'
import CompareModal from '../presets/CompareModal'
import { Btn } from '../ui/Controls'
import { Tip } from '../../components/tooltip'
import s from './PageSettings.module.css'

const CONFIRM_MS = 3000

function when(epoch: number): string {
  try {
    return new Date(epoch * 1000).toLocaleString()
  } catch {
    return '—'
  }
}

export default function RecoverySection({
  host,
  nested = false,
}: {
  host: HTMLElement | null
  nested?: boolean
}) {
  const tr = useT()
  const say = useText()
  const revision = useDeliveryRevision()
  const [entries, setEntries] = useState<RecoveryEntry[] | null>(null)
  const [deleted, setDeleted] = useState<DeletedPresetRecord[]>([])
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState<string | null>(null)
  const [note, setNote] = useState<Text | null>(null)
  const [armedEmpty, setArmedEmpty] = useState(false)
  const [armedClearDeleted, setArmedClearDeleted] = useState(false)
  const [compareOpen, setCompareOpen] = useState(false)
  const [compareFiles, setCompareFiles] = useState<LocalPresetFile[]>([])
  const [comparePreselect, setComparePreselect] = useState<string[]>([])

  const load = () => {
    void Promise.all([api.listRecovery(), api.listDeletedPresets()]).then(
      ([list, tombstones]) => {
        setEntries(list)
        setDeleted(tombstones)
      },
      (e: unknown) => {
        setEntries([])
        setDeleted([])
        setNote(msg('settings.recovery.failed', { detail: errorText(e) }))
      },
    )
  }

  useEffect(load, [revision])

  useEffect(() => {
    if (!armedEmpty) return
    const t = window.setTimeout(() => setArmedEmpty(false), CONFIRM_MS)
    return () => window.clearTimeout(t)
  }, [armedEmpty])

  useEffect(() => {
    if (!armedClearDeleted) return
    const t = window.setTimeout(() => setArmedClearDeleted(false), CONFIRM_MS)
    return () => window.clearTimeout(t)
  }, [armedClearDeleted])

  const close = () => {
    setOpen(false)
    setArmedEmpty(false)
    setArmedClearDeleted(false)
    setNote(null)
  }

  const restore = (entry: RecoveryEntry) => {
    setBusy(entry.id)
    setNote(null)
    void api.restoreLocalPreset(entry.id).then(
      (path) => {
        setBusy(null)
        setNote(msg('settings.recovery.restored', { name: path.split('/').pop() ?? entry.fileName }))
        deliveryMutated()
        load()
      },
      (e: unknown) => {
        setBusy(null)
        setNote(msg('settings.recovery.failed', { detail: errorText(e) }))
      },
    )
  }

  const purge = (entry: RecoveryEntry) => {
    setBusy(entry.id)
    setNote(null)
    void api.purgeRecovery(entry.id).then(
      () => {
        setBusy(null)
        deliveryMutated()
        load()
      },
      (e: unknown) => {
        setBusy(null)
        setNote(msg('settings.recovery.failed', { detail: errorText(e) }))
      },
    )
  }

  const empty = () => {
    if (!armedEmpty) {
      setArmedEmpty(true)
      return
    }
    setArmedEmpty(false)
    setBusy('empty')
    void api.emptyRecovery().then(
      (n) => {
        setBusy(null)
        setNote(msg('settings.recovery.emptied', { count: n }))
        deliveryMutated()
        load()
      },
      (e: unknown) => {
        setBusy(null)
        setNote(msg('settings.recovery.failed', { detail: errorText(e) }))
      },
    )
  }

  const clearDeleted = () => {
    if (!armedClearDeleted) {
      setArmedClearDeleted(true)
      return
    }
    setArmedClearDeleted(false)
    setBusy('clearDeleted')
    void api.clearDeletedPresets().then(
      (n) => {
        setBusy(null)
        setNote(msg('settings.recovery.deletedCleared', { count: n }))
        load()
      },
      (e: unknown) => {
        setBusy(null)
        setNote(msg('settings.recovery.failed', { detail: errorText(e) }))
      },
    )
  }

  const openCompare = (entry: RecoveryEntry) => {
    if (entry.canCompare === false) return
    setBusy(`compare:${entry.id}`)
    setNote(null)
    void api.getLocalPresetFiles().then(
      (list) => {
        const locals = list.filter((f) => f.kind === 'mkp_preset' && f.state !== 'unreadable')
        const recoveryKeys = (entries ?? [])
          .filter((e) => e.canCompare !== false)
          .map((e) => `recovery:${e.id}`)
        const recoveryKey = `recovery:${entry.id}`
        const second = locals[0]?.path ?? recoveryKeys.find((k) => k !== recoveryKey)
        const picks = [recoveryKey, ...(second !== undefined ? [second] : [])]
        setBusy(null)
        if (picks.length < 2) {
          setNote(msg('presets.cmp.needTwo'))
          return
        }
        setCompareFiles(locals)
        setComparePreselect(picks)
        setCompareOpen(true)
      },
      (e: unknown) => {
        setBusy(null)
        setNote(msg('settings.recovery.failed', { detail: errorText(e) }))
      },
    )
  }

  const count = entries?.length ?? 0

  const body = (
    <>
      <div className={`${s.field} ${s.fieldRow}`}>
        <div className={s.fieldText}>
          <div className={s.fieldTitle}>
            {tr('settings.recovery.title')}
            <Tip text={tr('settings.recovery.note')} />
          </div>
        </div>
        <Btn disabled={entries === null} onClick={() => setOpen(true)}>
          {count > 0
            ? tr('settings.recovery.openWithCount', { count: String(count) })
            : tr('settings.recovery.open')}
        </Btn>
      </div>

      <Modal
        open={open}
        title={tr('settings.recovery.title')}
        subtitle={tr('settings.recovery.subtitle')}
        size="md"
        host={host}
        onClose={close}
        footer={
          <>
            {count > 0 && (
              <Btn variant="danger" disabled={busy !== null} onClick={empty}>
                {busy === 'empty'
                  ? tr('settings.recovery.emptying')
                  : armedEmpty
                    ? tr('settings.recovery.emptyConfirm')
                    : tr('settings.recovery.empty')}
              </Btn>
            )}
            <Btn onClick={close}>{tr('common.close')}</Btn>
          </>
        }
      >
        {entries === null && <p className={s.noteHint}>{tr('settings.recovery.loading')}</p>}
        {entries !== null && entries.length === 0 && (
          <p className={s.noteHint}>{tr('settings.recovery.emptyList')}</p>
        )}

        {entries !== null && entries.length > 0 && (
          <div className={s.recScroll}>
            <ul className={`${s.recList} ${s.recListAlive}`}>
              {entries.map((entry) => (
                <li key={entry.id} className={s.recItem}>
                  <div className={s.recText}>
                    <div className={s.recName} data-tip={entry.fileName}>
                      {entry.fileName}
                    </div>
                    <div className={s.recMeta}>
                      {when(entry.deletedAt)} · {entry.path}
                      {entry.platform ? ` · ${entry.platform}` : ''}
                      {entry.hasDraft ? ` · ${tr('settings.recovery.hasDraft')}` : ''}
                    </div>
                  </div>
                  <div className={s.recBtns}>
                    <button
                      type="button"
                      className={s.recBtn}
                      disabled={busy !== null || entry.canCompare === false}
                      onClick={() => openCompare(entry)}
                    >
                      {tr('settings.recovery.compare')}
                    </button>
                    <button
                      type="button"
                      className={s.recBtn}
                      disabled={busy !== null}
                      onClick={() => restore(entry)}
                    >
                      {busy === entry.id
                        ? tr('settings.recovery.restoring')
                        : tr('settings.recovery.restore')}
                    </button>
                    <button
                      type="button"
                      className={`${s.recBtn} ${s.recBtnDanger}`}
                      disabled={busy !== null}
                      onClick={() => purge(entry)}
                    >
                      {tr('settings.recovery.purge')}
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          </div>
        )}

        <div className={s.fieldTitle} style={{ marginTop: 16 }}>
          {tr('settings.recovery.deletedTitle')}
          <Tip text={tr('settings.recovery.deletedNote')} />
        </div>
        {deleted.length === 0 ? (
          <p className={s.noteHint}>{tr('settings.recovery.deletedEmpty')}</p>
        ) : (
          <>
            <ul className={`${s.recList} ${s.recListDeleted}`}>
              {deleted.map((d) => (
                <li key={d.id} className={s.recItem}>
                  <div className={s.recText}>
                    <div className={s.recName} data-tip={d.originalPath}>
                      {d.name}
                    </div>
                    <div className={s.recMeta}>
                      {tr('settings.recovery.deletedMeta', { when: when(d.deletedAt) })}
                    </div>
                  </div>
                </li>
              ))}
            </ul>
            <div style={{ marginTop: 8 }}>
              <Btn variant="danger" disabled={busy !== null} onClick={clearDeleted}>
                {armedClearDeleted
                  ? tr('settings.recovery.clearDeletedConfirm')
                  : tr('settings.recovery.clearDeleted')}
              </Btn>
            </div>
          </>
        )}

        {note !== null && <p className={s.noteHint}>{say(note)}</p>}
      </Modal>

      <CompareModal
        open={compareOpen}
        files={compareFiles}
        recovery={entries ?? []}
        deleted={deleted}
        preselect={comparePreselect}
        host={host}
        onClose={() => setCompareOpen(false)}
        onSaved={(text) => {
          setNote(text)
          deliveryMutated()
        }}
      />
    </>
  )

  return nested ? (
    body
  ) : (
    <section className={s.section} aria-label={tr('settings.recovery.title')}>
      {body}
    </section>
  )
}
