import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..')
const read = (file: string): string => readFileSync(resolve(ROOT, file), 'utf8')

describe('成功挪塔结果页 HERO 与说明地图', () => {
  it('信息页保留可长按的四格 HERO，只有说明页把 lead 换成挪塔地图', () => {
    const modal = read('src/app/postprocess/PostProcessModal.tsx')
    expect(modal).toContain(
      'const showRelocateMapsInHero =\n        showsRelocateMaps && (activeTab === \'note\' || !metricsReady(finished.result))',
    )
    expect(modal).toContain('<MetricsStrip')
    expect(modal).toContain('onLongPress={longPressEditPreset}')
    expect(modal).toContain('<RelocateMaps')
  })
})
