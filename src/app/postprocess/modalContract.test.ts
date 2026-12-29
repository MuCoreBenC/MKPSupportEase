/*
 * 后处理模态框的样式契约。
 *
 * 这一组不测组件渲染（Vitest 是 node 环境），而是把已经定稿、靠肉眼很难守住的
 * 几个数字读源码锁住：
 *
 *   · 15 扇后处理框固定高度，正文自己滚，页脚不被顶掉；
 *   · 跨文件复用的 z-index 只能写在 tokens.css 的 --z-* 里；
 *   · 页面放大层 91 < 框内放大层 95 < 后处理层 97 < 嵌套教程 98 <
 *     后处理内放大层 99 < 标题栏 99999；
 *   · morph 飞行层 100000 只在过场期间生效，落位后由 data-morph-phase 降回 97。
 */

import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..')
const read = (file: string): string => readFileSync(resolve(ROOT, file), 'utf8')

const TOKENS_CSS = read('src/styles/tokens.css')
const PP_CSS = read('src/app/postprocess/PostProcessModal.module.css')
const PP_TSX = read('src/app/postprocess/PostProcessModal.tsx')
const APP_TSX = read('src/app/App.tsx')
const MODAL_CSS = read('src/components/modal/Modal.module.css')
const MODAL_TSX = read('src/components/modal/Modal.tsx')
const WB_MODAL_CSS = read('src/workbench/components/modal/Modal.module.css')
const WB_MODAL_TSX = read('src/workbench/components/modal/Modal.tsx')
const WB_APP_TSX = read('src/workbench/App.tsx')
const MORPH_TS = read('src/components/modal/morph.ts')
const ZOOM_CSS = read('src/components/zoom/ZoomLayer.module.css')
const ZOOM_TSX = read('src/components/zoom/ZoomLayer.tsx')
const TOPTABS_CSS = read('src/app/components/TopTabs.module.css')

function ruleBody(css: string, selector: string): string {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const match = css.match(new RegExp(`(?:^|\\})\\s*${escaped}\\s*\\{([^}]*)\\}`, 'm'))
  expect(match, `CSS rule ${selector} 不存在`).not.toBeNull()
  return match?.[1] ?? ''
}

function declaration(css: string, selector: string, property: string): string {
  const value = ruleBody(css, selector).match(new RegExp(`${property}:\\s*([^;]+);`))?.[1]
  expect(value, `${selector} 缺 ${property}`).toBeDefined()
  return value?.trim() ?? ''
}

function token(name: string): string {
  const value = TOKENS_CSS.match(new RegExp(`${name}:\\s*([^;]+);`))?.[1]
  expect(value, `token ${name} 不存在`).toBeDefined()
  return value?.trim() ?? ''
}

function tokenNumber(name: string): number {
  expect(token(name)).toMatch(/^\d+$/)
  return Number(token(name))
}

function zIndexVar(css: string, selector: string): string {
  const value = declaration(css, selector, 'z-index')
  expect(value).toMatch(/^var\(--z-[\w-]+\)$/)
  return value.slice(4, -1)
}

const radiusPx = () => Number.parseFloat(token('--modal-radius'))

describe('后处理框样式契约', () => {
  it('15 扇框共用固定高度，正文超高时内部滚动', () => {
    expect(declaration(PP_CSS, '.fixedBox.fixedBox', 'height')).toBe(
      'var(--postproc-modal-height)',
    )
    expect(token('--postproc-modal-height')).toBe('412px')
    expect(token('--postproc-modal-width')).toBe('500px')
    expect(declaration(PP_CSS, '.fixedBox.fixedBox.fixedBox', 'width')).toBe(
      'var(--postproc-modal-width)',
    )
    expect(declaration(PP_CSS, '.scrollBody.scrollBody', 'overflow-y')).toBe('auto')
    expect(declaration(PP_CSS, '.scrollBody.scrollBody', 'padding-bottom')).toBe(
      'var(--pp-body-pad-bottom, 0)',
    )
    expect(declaration(PP_CSS, '.body', 'gap')).toBe('var(--pp-body-gap, 26px)')
    expect(declaration(PP_CSS, ".body[data-boundary='true']", 'gap')).toBe(
      'var(--pp-boundary-gap, 12px)',
    )
    expect(token('--pp-head-h')).toBe('46px')
    expect(token('--pp-foot-h')).toBe('54px')
    expect(declaration(MODAL_CSS, '.head[data-solo]', 'height')).toBe('var(--pp-head-h, 46px)')
    expect(declaration(PP_CSS, '.fixedBox.fixedBox > footer', 'height')).toBe(
      'var(--pp-foot-h, 54px)',
    )
    expect(declaration(PP_CSS, '.fixedBox.fixedBox > footer > button', 'height')).toBe('32px')
    expect(declaration(PP_CSS, '.fixedBox.fixedBox > footer', 'padding')).toBe(
      '0 var(--pp-foot-x, 12px)',
    )
    expect(declaration(PP_CSS, '.scrollBody.scrollBody', 'flex')).toBe('1')
    expect(declaration(PP_CSS, '.fixedBox.fixedBox > footer', 'align-items')).toBe('center')

    expect(PP_TSX).toContain('boxClass={s.fixedBox}')
    expect(PP_TSX).toContain('bodyClass={s.scrollBody}')
    expect(PP_TSX).toContain('subtitleInline')
    expect(PP_TSX).toContain("data-boundary={isBoundaryFail && activeTab === 'note' ? 'true' : undefined}")
    expect(MODAL_CSS).toContain('.subInline')
    expect(MODAL_TSX).toMatch(/className=\{boxClass === undefined \? s\.box :/)
    expect(MODAL_TSX).toMatch(/className=\{\[s\.body, bodyClass, bodyFill \? s\.bodyFill : ''\]/)
  })

  it('跨文件层级只由 tokens.css 的 --z-* 定义', () => {
    expect(zIndexVar(ZOOM_CSS, '.layer')).toBe('--z-zoom-page')
    expect(zIndexVar(PP_CSS, '.layer')).toBe('--z-postprocess')
    expect(zIndexVar(ZOOM_CSS, ".layer[data-tier='elevated']")).toBe('--z-zoom-elevated')
    expect(zIndexVar(ZOOM_CSS, ".layer[data-tier='postprocess']")).toBe('--z-zoom-postprocess')
    expect(zIndexVar(TOPTABS_CSS, '.bar')).toBe('--z-titlebar')
    expect(zIndexVar(MODAL_CSS, '.morphFrame')).toBe('--z-morph-frame')

    const pageZoom = tokenNumber('--z-zoom-page')
    const elevatedZoom = tokenNumber('--z-zoom-elevated')
    const postprocess = tokenNumber('--z-postprocess')
    const nested = tokenNumber('--z-modal-nested')
    const postprocessZoom = tokenNumber('--z-zoom-postprocess')
    const titlebar = tokenNumber('--z-titlebar')
    const morphFrame = tokenNumber('--z-morph-frame')

    expect([pageZoom, elevatedZoom, postprocess, nested, postprocessZoom, titlebar, morphFrame]).toEqual([
      91, 95, 97, 98, 99, 99999, 100000,
    ])
    expect(pageZoom).toBeLessThan(postprocess)
    expect(elevatedZoom).toBeLessThan(postprocess)
    expect(postprocess).toBeLessThan(nested)
    expect(nested).toBeLessThan(postprocessZoom)
    /* 例外：从后处理内部点开的放大层必须盖过后处理那一整屏，但仍低于标题栏 */
    expect(postprocessZoom).toBeGreaterThan(postprocess)
    expect(postprocessZoom).toBeLessThan(titlebar)
    expect(morphFrame).toBeGreaterThan(titlebar)
    /* 档位由状态机按来源判定，调用点不许再写死 elevated */
    expect(ZOOM_TSX).toContain('data-tier={tier}')
    expect(ZOOM_TSX).not.toContain('elevated?: boolean')
    expect(read('src/app/report/CollisionMap.tsx')).not.toContain('elevated={insideModal}')
    expect(read('src/app/report/CompactTowerBoards.tsx')).not.toContain('elevated={insideModal}')
    expect(read('src/app/postprocess/RelocatePanel.tsx')).not.toContain('elevated={insideModal}')
  })

  it('模态框圆角由 CSS token 统一控制，morph 也读同一个值', () => {
    expect(declaration(MODAL_CSS, '.box', 'border-radius')).toBe('var(--modal-radius)')
    expect(token('--modal-radius')).toBe('22px')
    expect(radiusPx()).toBe(22)
    expect(MORPH_TS).toContain("getPropertyValue('--modal-radius')")
    expect(MORPH_TS).toContain('sampleMorph(dir, raw, from, to, radiusCap)')
  })

  it('morph 落位后降回后处理层，不再写 z-index 数字', () => {
    expect(declaration(MODAL_CSS, ".morphFrame[data-morph-phase='settled']", 'z-index')).toBe(
      'var(--z-postprocess)',
    )
    expect(MORPH_TS).toContain("frame.dataset.morphPhase = 'flying'")
    expect(MORPH_TS).toContain("frame.dataset.morphPhase = 'settled'")
    expect(MORPH_TS).not.toContain('frame.style.zIndex')
  })

  it('模态框按页签隐藏而非关闭；遮罩只归顶层可见框', () => {
    expect(MODAL_TSX).toContain('useModalSession')
    expect(MODAL_TSX).toContain('data-modal-active')
    expect(MODAL_CSS).toContain(".scrim[data-modal-active='false']")

    expect(PP_TSX).toContain('const pageBehind = hasPageModalOpen()')
    expect(PP_TSX).toContain('if (pageBehind) setScrimActive(false)')
    expect(PP_TSX).toContain('morphScrimSeamless={hasPageModalOpen()}')
    expect(MODAL_TSX).toContain('morphScrimSeamless = false')
    expect(MODAL_TSX).toContain("morphScrimSeamlessRef.current ? 'var(--scrim)' : undefined")
    expect(MORPH_TS).toContain('Math.max(sample.scrimP, o.scrimFloor ?? 0)')
    expect(MORPH_TS).toContain("o.scrimColor ?? 'rgba(0,0,0,0.42)'")
    expect(PP_TSX).toContain('modalPriority={MODAL_PRIORITY_POSTPROCESS}')
    /* scrim 按实例取；morph 节点在 body portal，必须从 frame 里取 */
    expect(PP_TSX).toContain('data-testid="postprocess-layer"')
    expect(PP_TSX).toContain('layerRef.current?.querySelector<HTMLElement>')
    expect(PP_TSX).toContain(
      'frame?.querySelector<HTMLElement>(\'[data-testid="postprocess-dialog"]\')',
    )
    expect(MODAL_TSX).toContain("scrimTestId = 'modal-scrim-bg'")
    expect(PP_TSX).toContain('scrimTestId="postprocess-scrim-bg"')

    expect(APP_TSX).not.toContain('closePageModals')
    expect(APP_TSX).toContain('ModalOwnerContext.Provider')
    expect(APP_TSX).toContain('value={{ owner, active: !hidden }}')
    for (const owner of ['machine', 'preset', 'calib', 'bbs', 'report', 'settings']) {
      expect(APP_TSX).toContain(`owner="${owner}"`)
    }

    expect(WB_MODAL_TSX).toContain('useModalSession')
    expect(WB_MODAL_TSX).toContain('data-modal-active')
    expect(WB_MODAL_CSS).toContain(".hostLayer[data-modal-active='false']")
    expect(WB_APP_TSX).not.toContain('closePageModals')
    expect(WB_APP_TSX).toContain('value={{ owner: id, active }}')
  })

  it('morph 外壳不吞空白点击，只有框自己恢复命中', () => {
    const frame = ruleBody(MODAL_CSS, '.morphFrame')
    expect(frame).toContain('pointer-events: none')

    const frameBox = ruleBody(MODAL_CSS, '.morphFrame > .box')
    expect(frameBox).toContain('pointer-events: auto')
  })
})

describe('放大层多图切换', () => {
  it('单图不摆箭头；多图悬停显现，到边的那一侧整个消失', () => {
    expect(ZOOM_TSX).toContain('itemCount = 1')
    expect(ZOOM_TSX).toContain('const canNav = itemCount > 1 && onStep !== undefined')
    expect(ZOOM_TSX).toContain('disabled={index <= 0}')
    expect(ZOOM_TSX).toContain('disabled={index >= itemCount - 1}')
    expect(ZOOM_TSX).toContain('onPointerDown={(e) => e.stopPropagation()}')

    expect(declaration(ZOOM_CSS, '.nav', 'opacity')).toBe('0')
    expect(declaration(ZOOM_CSS, '.layer:hover .nav', 'opacity')).toBe('1')
    expect(declaration(ZOOM_CSS, '.nav:disabled', 'opacity')).toBe('0')
    expect(declaration(ZOOM_CSS, '.nav:disabled', 'visibility')).toBe('hidden')
  })

  it('多图常显第几/共几张，遮罩比之前更深', () => {
    expect(ZOOM_TSX).toContain("t('zoom.pageIndicator'")
    expect(declaration(ZOOM_CSS, '.counter', 'position')).toBe('absolute')
    expect(ZOOM_CSS).toContain('rgb(0 0 0 / 68%)')
  })

  it('切图撤掉进场动画、复位缩放并按新图重量基线', () => {
    expect(ZOOM_TSX).toContain('enterFlyRef.current?.cancel()')
    expect(ZOOM_TSX).toContain("el.style.setProperty('--zoom-k', '1')")
    expect(ZOOM_TSX).toContain('measureBase()')
  })
})
