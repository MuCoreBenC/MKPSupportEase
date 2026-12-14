/** 从唯一人工源同步共享资产到三个新架构空间。 */
import { DATA_SPACES, syncSharedAssets } from './lib/shared-assets.mjs'

const root = process.cwd()
for (const space of DATA_SPACES) {
  const result = syncSharedAssets(root, space)
  const summary = Object.entries(result.byKind)
    .filter(([, n]) => n > 0)
    .map(([kind, n]) => `${kind} ${n}`)
    .join('、')
  console.log(`✓ ${space}: 同步 ${result.count} 项（${summary}）`)
}
