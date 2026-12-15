import type { ClientBuildKind } from '../../api/contract'
import type { StringKey, Tr } from '../../i18n'

/** 版本号是不是测试版（`x.y.z-preview.N`）。 */
export function isPreviewVersion(version: string | null | undefined): boolean {
  return typeof version === 'string' && /-preview\.\d+$/i.test(version.trim())
}

/** dev 或测试版客户端显示测试版范围；正式版显示正式范围。 */
export function isPreviewClient(
  buildKind: ClientBuildKind | string | null | undefined,
  version: string | null | undefined,
): boolean {
  return buildKind === 'dev' || isPreviewVersion(version)
}

const LABEL_KEYS: Record<
  'installed' | 'portable',
  { stable: StringKey; preview: StringKey; generic: StringKey }
> = {
  installed: {
    stable: 'settings.update.buildStableInstalled',
    preview: 'settings.update.buildPreviewInstalled',
    generic: 'settings.update.buildInstalled',
  },
  portable: {
    stable: 'settings.update.buildStablePortable',
    preview: 'settings.update.buildPreviewPortable',
    generic: 'settings.update.buildPortable',
  },
}

/**
 * 客户端构建标签：dev 开发版 / 正式安装版 / 正式绿色版 / 测试安装版 / 测试绿色版。
 * 正式与测试只按版本号是否 `-preview.` 判断；版本缺失时退回通用安装版 / 绿色版。
 */
export function clientBuildLabelOf(
  buildKind: ClientBuildKind | string | null | undefined,
  version: string | null | undefined,
  tr: Tr,
): string | null {
  if (buildKind === 'dev') return tr('settings.update.buildDev')
  if (buildKind !== 'installed' && buildKind !== 'portable') return null
  const keys = LABEL_KEYS[buildKind]
  if (version === null || version === undefined || version.trim() === '') {
    return tr(keys.generic)
  }
  return tr(isPreviewVersion(version) ? keys.preview : keys.stable)
}
