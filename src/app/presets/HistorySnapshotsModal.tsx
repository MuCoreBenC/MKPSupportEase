/* 全局历史预设快照：按发布批次看完整预设列表，并允许强制下载指定发布。 */

import { useEffect, useMemo, useState } from 'react'
import { api, errorText } from '../../api'
import type { PresetAssetRelease } from '../../api/contract'
import { msg, useT, useText, type Msg } from '../../i18n'
import Modal from '../../components/modal/Modal'
import { Btn } from '../ui/Controls'
import { longStatText } from '../store/package'
import { compareReleaseVersions } from './versionRangeText'
import type { DeliveryPresetSource } from './presetTree'
import s from './HistorySnapshotsModal.module.css'

interface Props {
  open: boolean
  host: HTMLElement | null
  releases: PresetAssetRelease[]
  presets: DeliveryPresetSource[]
  onClose: () => void
  onFetch: (fileName: string, releaseVersion: string) => Promise<unknown>
  onSnapshotChange: () => void
  /** 云端文件名 → 本机实际下载过的发布版本；按文件认，不按同名版本猜 */
  downloadedByFile: Record<string, string[]>
}

interface Snapshot {
  version: string
  publishedAt: string
  releases: PresetAssetRelease[]
}

const key = (p: { machineId: string; versionId: string }) => `${p.machineId}/${p.versionId}`

function compatible(release: PresetAssetRelease, clientVersion: string): boolean {
  if (release.compatibility && release.compatibility.schemaVersion > 2) return false
  if (release.targetClientVersions === undefined || release.targetClientVersions.length === 0) return true
  return release.targetClientVersions.includes(clientVersion)
}

export default function HistorySnapshotsModal({
  open,
  host,
  releases,
  presets,
  onClose,
  onFetch,
  onSnapshotChange,
  downloadedByFile,
}: Props) {
  const tr = useT()
  const textOf = useText()
  const [clientVersion, setClientVersion] = useState('')
  const [picked, setPicked] = useState('')
  const [busy, setBusy] = useState('')
  const [error, setError] = useState('')
  const [receipt, setReceipt] = useState<Msg | null>(null)

  useEffect(() => {
    if (open) void api.getAppVersion().then(setClientVersion).catch(() => setClientVersion(''))
  }, [open])

  const snapshots = useMemo<Snapshot[]>(() => {
    const groups = new Map<string, Snapshot>()
    for (const r of releases) {
      const version = r.version
      const hit = groups.get(version) ?? { version, publishedAt: r.publishedAt, releases: [] }
      hit.releases.push(r)
      groups.set(version, hit)
    }
    return [...groups.values()].sort((a, b) => compareReleaseVersions(b.version, a.version))
  }, [releases])

  useEffect(() => {
    if (!picked && snapshots.length > 0) setPicked(snapshots[0].version)
  }, [picked, snapshots])

  const snapshot = snapshots.find((x) => x.version === picked)
  const releaseByUid = useMemo(() => {
    const map = new Map<string, PresetAssetRelease>()
    for (const r of snapshot?.releases ?? []) map.set(r.assetKey, r)
    return map
  }, [snapshot])

  const rows = useMemo(
    () =>
      presets
        .filter((p) => p.kind === 'mkp_preset')
        .map((p) => {
          const rel = releaseByUid.get(key(p))
          return { preset: p, release: rel, changed: rel !== undefined }
        }),
    [presets, releaseByUid],
  )

  const runFetch = async (fileName: string, version: string) => {
    setBusy(fileName)
    setError('')
    setReceipt(null)
    try {
      await onFetch(fileName, version)
      onSnapshotChange()
      setReceipt(msg('presets.history.fetched', { name: fileName, version }))
    } catch (e) {
      setError(errorText(e))
    } finally {
      setBusy('')
    }
  }

  const footer = (
    <div className={s.footer}>
      <span className={s.error} data-empty={error === '' ? true : undefined}>
        {error}
      </span>
      <span className={s.receipt} data-empty={receipt === null ? true : undefined}>
        {receipt === null ? '' : textOf(receipt)}
      </span>
      <Btn variant="ghost" onClick={onClose}>
        {tr('common.close')}
      </Btn>
    </div>
  )

  return (
    <Modal
      open={open}
      title={tr('presets.history.title')}
      subtitle={tr('presets.history.subtitle')}
      size="xl"
      host={host}
      fullWindow
      bodyFill
      onClose={onClose}
      footer={footer}
    >
      <div className={s.body}>
        <aside className={s.side}>
          {snapshots.map((snap) => (
            <button
              key={snap.version}
              type="button"
              className={s.snapBtn}
              data-on={snap.version === picked ? true : undefined}
              onClick={() => {
                setPicked(snap.version)
                setError('')
                onSnapshotChange()
              }}
            >
              <strong>{snap.version}</strong>
              <span>{snap.publishedAt ? (longStatText(snap.publishedAt) ?? snap.publishedAt) : '—'}</span>
            </button>
          ))}
          {snapshots.length === 0 && <p className={s.empty}>{tr('presets.history.empty')}</p>}
        </aside>
        <section className={s.list}>
          {rows.map(({ preset, release, changed }) => {
            const ok = release === undefined || compatible(release, clientVersion)
            const version = release?.version ?? picked
            const downloaded = (downloadedByFile[preset.fileName] ?? []).includes(version)
            return (
              <div className={s.row} key={preset.uid}>
                <div className={s.name}>
                  <strong>{preset.fileName}</strong>
                  <span>{preset.versionId}</span>
                </div>
                <div className={s.meta}>
                  <span>{version}</span>
                  <span>{changed ? tr('presets.history.changed') : tr('presets.history.unchanged')}</span>
                  {downloaded && (
                    <span data-ok>{tr('presets.history.doneVersion', { version })}</span>
                  )}
                  <span data-ok={ok ? true : undefined} data-bad={ok ? undefined : true}>
                    {ok ? tr('presets.history.ok') : tr('presets.history.bad')}
                  </span>
                </div>
                <Btn
                  size="sm"
                  className={s.download}
                  disabled={busy === preset.fileName}
                  onClick={() => void runFetch(preset.fileName, version)}
                >
                  {busy === preset.fileName
                    ? tr('presets.history.busy')
                    : downloaded
                      ? tr('presets.history.redownload')
                      : tr('presets.history.download')}
                </Btn>
              </div>
            )
          })}
        </section>
      </div>
    </Modal>
  )
}
