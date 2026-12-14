import type { ContextMenuEntry } from '../../components/menu'
import { ContextMenu, useContextMenu } from '../../components/menu'
import { Btn } from '../ui/Controls'
import { useT } from '../../i18n'
import type { ManagedFileRow } from './fileDerivedState'
import s from './FileManagerTable.module.css'

interface Props {
  rows: ManagedFileRow[]
  busy: boolean
  onAction: (row: ManagedFileRow) => void
}

/** 文件管理表格：只渲染派生结果，不自行判本地状态或新旧架构。 */
export default function FileManagerTable({ rows, busy, onAction }: Props) {
  const tr = useT()
  const menu = useContextMenu<ManagedFileRow>()

  const entries = (row: ManagedFileRow | null): ContextMenuEntry[] => {
    if (row === null) return []
    const out: ContextMenuEntry[] = []
    if (row.action !== 'none' && row.actionKey !== null) {
      out.push({ id: 'primary', label: tr(row.actionKey), onSelect: () => onAction(row) })
    }
    if (row.localState !== 'missing') {
      out.push({ id: 'reveal', label: tr('files.action.reveal'), onSelect: () => onAction({ ...row, action: 'reveal' }) })
    }
    return out
  }

  return (
    <div className={s.wrap}>
      <table className={s.table}>
        <thead>
          <tr>
            <th>{tr('files.col.name')}</th>
            <th>{tr('files.col.kind')}</th>
            <th>{tr('files.col.sourceVersion')}</th>
            <th>{tr('files.col.state')}</th>
            <th>{tr('files.col.size')}</th>
            <th>{tr('files.col.action')}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key} {...menu.triggerProps(row)} data-tip={row.why === null ? undefined : tr(row.why.text, row.why.params)}>
              <td>
                <span className={s.name}>{row.name}</span>
                <span className={s.path}>{row.cloudPath}</span>
              </td>
              <td>{tr(row.kindKey)}</td>
              <td>{row.sourceVersion ?? '—'}</td>
              <td>
                <span className={s.state} data-state={row.localState}>
                  {tr(row.stateKey)}
                </span>
              </td>
              <td>{row.sizeText}</td>
              <td>
                {row.actionKey !== null && (
                  <Btn size="sm" disabled={busy} onClick={() => onAction(row)}>
                    {tr(row.actionKey)}
                  </Btn>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {rows.length === 0 && <p className={s.empty}>{tr('files.page.empty')}</p>}
      <ContextMenu at={menu.at} entries={entries(menu.target)} onClose={menu.close} />
    </div>
  )
}
