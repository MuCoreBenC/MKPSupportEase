/*
 * **模态框左下角那颗翻页小钮**（「信息」/「说明」/「警告」）—— 唯一出口。
 *
 * 形状：细边胶囊 + 一枚圆 i，**比页脚正按钮小一档**（正按钮 32px 高）—— 它是个
 * "翻过去看看"的小动作，不该与主动作抢同一档的分量。
 *
 * 互动：页面只有两页时点击直接翻页；页面多时作为扇形菜单触发器，由调用方接
 * `hasPopup` / `expanded`（`aria-haspopup="menu"`），点击展开全部页面气泡。
 *
 * 那颗 i 是**画出来的 SVG**：字体里的 `ⓘ` 自带基线偏移，`align-items: center` 居中的
 * 是行盒不是字形，看上去会偏低（与全站"圈里记号一律 SVG"同一条）。
 */

import { forwardRef } from 'react'

import s from './PageToggle.module.css'

function InfoGlyph() {
  return (
    <svg viewBox="0 0 12 12" width="12" height="12" fill="none" aria-hidden="true">
      <circle cx="6" cy="6" r="4.6" stroke="currentColor" strokeWidth="1.1" />
      <path d="M6 5.4v3" stroke="currentColor" strokeWidth="1.1" strokeLinecap="round" />
      <circle cx="6" cy="3.7" r="0.62" fill="currentColor" />
    </svg>
  )
}

export interface PageToggleProps {
  /** 钮面上的字 —— **当前页名**（「信息」「说明」「警告」） */
  label: string
  /**
   * 读屏用的全句（「切换：显示这一趟的警告」）。
   *
   * 钮面只写得下一个词，光念那个词听不出"点了会发生什么" —— 这一格说全。
   * 不给就用 `label`（那一页的名字本身就是全部意思时）。
   */
  ariaLabel?: string
  /** 悬停说明（可选，与 `ariaLabel` 同一句也行） */
  tip?: string
  /** 两态开关那一类用法才给（导出框的「文件 ↔ 信息」）；翻页用不给 */
  pressed?: boolean
  /** 点击展开页面菜单（多页时由调用方给；false/缺省 = 普通翻页钮） */
  hasPopup?: boolean
  /** 扇形菜单是否展开（配合 hasPopup 给 aria-expanded） */
  expanded?: boolean
  onClick: () => void
}

export const PageToggle = forwardRef<HTMLButtonElement, PageToggleProps>(
  function PageToggle({ label, ariaLabel, tip, pressed, hasPopup, expanded, onClick }, ref) {
    return (
      <button
        ref={ref}
        type="button"
        className={s.toggle}
        data-open={hasPopup === true && expanded === true ? 'true' : undefined}
        aria-label={ariaLabel ?? label}
        aria-pressed={pressed}
        aria-haspopup={hasPopup === true ? 'menu' : undefined}
        aria-expanded={hasPopup === true ? expanded === true : undefined}
        data-tip={tip}
        onClick={onClick}
      >
        <InfoGlyph />
        {label}
      </button>
    )
  },
)
