import { useCallback, useEffect, useMemo, useState } from 'react'
import { api, errorText } from '../../api'
import type { AssetResolution, RuntimeCatalog } from '../../api/contract'
import { CLIENT_ASSET_CAPABILITIES } from '../../api/assetCapabilities'
import { msg, useT, useText, type Text } from '../../i18n'
import { Btn } from '../ui/Controls'
import { identityRefOf, shortBranchOf, sourceLabelOf } from '../presets/presetTree'
import FileManagerTable from './FileManagerTable'
import { deriveManagedFileRow, type ManagedFileRow, type ManagedFileKind } from './fileDerivedState'
import s from './PageFiles.module.css'

type Filter = 'all' | ManagedFileKind

/** 文件管理页：所有事实来自当前数据源，所有状态来自统一派生出口。 */
export default function PageFiles() {
  const tr = useT()
  const textOf = useText()
  const [catalog, setCatalog] = useState<RuntimeCatalog | null>(null)
  const [downloaded, setDownloaded] = useState<Set<string>>(() => new Set())
  const [stale, setStale] = useState<Set<string>>(() => new Set())
  const [models, setModels] = useState<Array<{ id: string; fileName: string; ready: boolean }>>([])
  const [sourceIdentity, setSourceIdentity] = useState<string | null>(null)
  const [resolutions, setResolutions] = useState<Record<string, AssetResolution>>({})
  const [loading, setLoading] = useState(true)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [note, setNote] = useState<Text | null>(null)
  const [filter, setFilter] = useState<Filter>('all')
  const [query, setQuery] = useState('')

  const load = useCallback(() => {
    setLoading(true)
    Promise.all([
      api.getRuntimeCatalog(),
      api.getDownloadedFiles(),
      api.getStaleFiles(),
      api.getCalibModels(),
      api.getPresetSource(),
    ])
      .then(([nextCatalog, nextDownloaded, nextStale, nextModels, source]) => {
        const requests = nextCatalog.files
          .filter((f) => f.kind === 'mkp_preset')
          .map((f) => ({ assetKind: 'mkp' as const, assetKey: `${f.machineId}/${f.versionId}` }))
          .filter((r, i, all) => all.findIndex((x) => x.assetKey === r.assetKey) === i)
        setCatalog(nextCatalog)
        setDownloaded(new Set(nextDownloaded.map((f) => f.fileName)))
        setStale(new Set(nextStale.map((f) => f.fileName)))
        setModels(nextModels.map((m) => ({ id: m.id, fileName: m.fileName, ready: m.ready })))
        setSourceIdentity(source?.identity ?? null)
        setError('')
        return api
          .resolveAssetVersions(requests, CLIENT_ASSET_CAPABILITIES)
          .then((items) => setResolutions(Object.fromEntries(items.map((r) => [`${r.assetKind}:${r.assetKey}`, r]))))
          .catch((e: unknown) => {
            console.error('resolveAssetVersions', e)
            setResolutions({})
          })
      })
      .catch((e: unknown) => setError(errorText(e)))
      .finally(() => setLoading(false))
  }, [])

  useEffect(() => {
    load()
  }, [load])

  const rows = useMemo(() => {
    if (catalog === null) return []
    const readyModels = new Set(models.filter((m) => m.ready).map((m) => m.fileName))
    return catalog.files.map((file) =>
      deriveManagedFileRow({
        file,
        assets: catalog.assets ?? [],
        downloaded,
        stale,
        readyModels,
        sourceVersionOf: (f) =>
          resolutions[`mkp:${f.machineId}/${f.versionId}`]?.version ?? null,
      }),
    )
  }, [catalog, downloaded, stale, models, resolutions])

  const shown = useMemo(
    () =>
      rows.filter((row) => {
        if (filter !== 'all' && row.kind !== filter) return false
        if (query === '') return true
        return `${row.name} ${row.cloudPath} ${row.assetName}`.toLowerCase().includes(query.toLowerCase())
      }),
    [rows, filter, query],
  )

  const act = useCallback(
    (row: ManagedFileRow) => {
      if (busy) return
      setBusy(true)
      let work: Promise<void>
      let done: Text | null = null
      if (row.action === 'download') {
        work = api.downloadCatalogFile(row.name, undefined, false).then(() => undefined)
        done = msg('files.done.downloaded', { name: row.name })
      } else if (row.action === 'open') {
        const model = models.find((m) => m.fileName === row.name)
        if (model === undefined) {
          work = Promise.reject(new Error(textOf(msg('files.state.missingWhy'))))
        } else {
          work = api.openModel(model.id)
          done = msg('files.done.opened', { name: row.name })
        }
      } else {
        work = api.revealDeliveredFile(row.name)
        done = msg('files.done.revealed', { name: row.name })
      }
      work
        .then(() => {
          if (done !== null) setNote(done)
          load()
        })
        .catch((e: unknown) => setNote(msg('files.failed.action', { detail: errorText(e) })))
        .finally(() => setBusy(false))
    },
    [busy, load, models, textOf],
  )

  const sourceText = sourceLabelOf(sourceIdentity) ?? tr('files.source.none')
  const branch = shortBranchOf(identityRefOf(sourceIdentity))

  return (
    <div className={s.page}>
      <header className={s.head}>
        <div className={s.title}>
          <h1>{tr('files.page.title')}</h1>
          <p>{tr('files.page.subtitle')}</p>
        </div>
        <div className={s.source}>
          <span>
            {tr('files.source.address')} · {sourceText}
          </span>
          <span>
            {tr('files.source.branch')} · {branch ?? tr('files.source.none')}
          </span>
        </div>
        <Btn size="sm" disabled={loading} onClick={load}>
          {loading ? tr('files.page.refreshing') : tr('files.page.refresh')}
        </Btn>
      </header>

      <div className={s.toolbar}>
        <div className={s.filters}>
          {(['all', 'model', 'preset', 'asset'] as Filter[]).map((key) => (
            <button key={key} type="button" className={s.filter} data-on={filter === key || undefined} onClick={() => setFilter(key)}>
              {tr(key === 'all' ? 'files.filter.all' : `files.filter.${key}` as never)}
            </button>
          ))}
        </div>
        <input
          className={s.search}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={tr('files.page.search')}
          aria-label={tr('files.page.searchAria')}
        />
        <span className={s.count}>{tr('files.page.count', { count: shown.length })}</span>
      </div>

      {(note !== null || error !== '') && (
        <p className={error === '' ? s.note : s.error} role="status">
          {error === '' ? (note === null ? '' : textOf(note)) : tr('files.page.failed', { detail: error })}
        </p>
      )}

      <div className={s.content}>
        {loading ? (
          <p className={s.loading}>{tr('files.page.loading')}</p>
        ) : (
          <FileManagerTable rows={shown} busy={busy} onAction={act} />
        )}
      </div>
    </div>
  )
}
