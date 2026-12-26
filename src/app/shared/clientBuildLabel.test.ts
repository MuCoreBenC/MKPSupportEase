import { describe, expect, it } from 'vitest'
import { clientBuildLabelOf, isPreviewClient, isPreviewVersion } from './clientBuildLabel'

const tr = ((key: string) => key) as never

describe('客户端构建标签', () => {
  it('dev 固定为开发版，安装/绿色按版本号分正式与测试', () => {
    expect(clientBuildLabelOf('dev', '0.0.20-preview.6', tr)).toBe('settings.update.buildDev')
    expect(clientBuildLabelOf('installed', '0.0.20', tr)).toBe(
      'settings.update.buildStableInstalled',
    )
    expect(clientBuildLabelOf('portable', '0.0.20', tr)).toBe(
      'settings.update.buildStablePortable',
    )
    expect(clientBuildLabelOf('installed', '0.0.20-preview.6', tr)).toBe(
      'settings.update.buildPreviewInstalled',
    )
    expect(clientBuildLabelOf('portable', '0.0.20-preview.6', tr)).toBe(
      'settings.update.buildPreviewPortable',
    )
  })

  it('版本号缺失时退回通用安装版/绿色版，不冒充正式版', () => {
    expect(clientBuildLabelOf('installed', null, tr)).toBe('settings.update.buildInstalled')
    expect(clientBuildLabelOf('portable', '', tr)).toBe('settings.update.buildPortable')
    expect(clientBuildLabelOf('unknown', '0.0.20', tr)).toBeNull()
  })

  it('dev 或 preview 版本算测试版客户端', () => {
    expect(isPreviewVersion('0.0.20-preview.6')).toBe(true)
    expect(isPreviewVersion('0.0.20')).toBe(false)
    expect(isPreviewClient('dev', '0.0.20')).toBe(true)
    expect(isPreviewClient('installed', '0.0.20-preview.6')).toBe(true)
    expect(isPreviewClient('installed', '0.0.20')).toBe(false)
  })
})
