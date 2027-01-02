import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..')
const read = (file: string): string => readFileSync(resolve(ROOT, file), 'utf8')

describe('结果页扇形页面菜单', () => {
  it('所有结果页（含提问历史）原样进入菜单，而不是被过滤掉', () => {
    const modal = read('src/app/postprocess/PostProcessModal.tsx')
    expect(modal).toContain('items={buildPageFanItems(pages, (tab) => pageLabel(tab))}')
    expect(modal).toContain('historyQuestionPages')
    expect(modal).toContain('`question-${i}`')
    const toggle = read('src/app/postprocess/ResultPageToggle.tsx')
    expect(toggle).toContain('PageFanMenu')
    expect(toggle).toContain('FAN_MENU_MIN_PAGES')
    const pageToggle = read('src/components/modal/PageToggle.tsx')
    expect(pageToggle).toContain('aria-expanded')
  })

  it('扇形菜单提供 menu/menuitemradio、外点关闭与 Esc 关闭', () => {
    const menu = read('src/app/postprocess/PageFanMenu.tsx')
    expect(menu).toContain('role="menu"')
    expect(menu).toContain('role="menuitemradio"')
    expect(menu).toContain('aria-checked={active}')
    expect(menu).toContain("e.key !== 'Escape'")
    expect(menu).toContain('e.stopPropagation()')
    expect(menu).toContain('onSelect(item.id)')
    expect(menu).toContain('onClose')
    expect(menu).toContain('className={s.fanClip}')
    expect(menu).toContain("data-closing={closing ? 'true' : undefined}")
    const toggle = read('src/app/postprocess/ResultPageToggle.tsx')
    expect(toggle).toContain('FAN_CLOSE_MS')
    const css = read('src/app/postprocess/PageFanMenu.module.css')
    expect(css).toContain('fanBackdrop')
    expect(css).toContain('mask-image')
    expect(css).toContain('fan-stage-in')
    expect(css).toContain('fan-stage-out')
    expect(css).not.toContain('border: 1px')
  })
})
