import type { PresetTransaction } from '../../api/contract'
import type { Tr } from '../../i18n'
import { clientBuildLabelOf } from '../shared/clientBuildLabel'

export function clientTextOf(tx: PresetTransaction, tr: Tr): string {
  const build = clientBuildLabelOf(tx.clientBuildKind, tx.clientVersion, tr)
  if (tx.clientVersion == null || tx.clientVersion === '') {
    return tr('presets.transactions.unknown')
  }
  return `${tx.clientVersion}${build === null ? '' : ` · ${build}`}`
}

export function versionTextOf(tx: PresetTransaction, tr: Tr): string {
  const before = tx.beforeReleaseVersion ?? null
  const after = tx.afterReleaseVersion ?? null
  if (before === null && after === null) return tr('presets.transactions.unknown')
  return `${before ?? '—'} → ${after ?? tr('presets.transactions.unknown')}`
}

export function shaTextOf(tx: PresetTransaction, tr: Tr): string {
  return tx.afterSha256 ?? tx.sourceSha256 ?? tr('presets.transactions.unknown')
}
