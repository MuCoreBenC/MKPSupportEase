import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { useT } from '../../i18n'
import s from './ParamLayoutEditor.module.css'

interface Option {
  id: string
  label: string
}

interface Props {
  rowLabel: string
  current: string
  options: Option[]
  onMove: (sectionId: string) => void
}

interface Pos {
  left: number
  top?: number
  bottom?: number
  width: number
}

const MENU_WIDTH = 184

export default function ParamMoveMenu({ rowLabel, current, options, onMove }: Props) {
  const tr = useT()
  const [open, setOpen] = useState(false)
  const [pos, setPos] = useState<Pos | null>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const menuRef = useRef<HTMLDivElement>(null)

  const close = () => {
    setOpen(false)
    setPos(null)
  }

  useLayoutEffect(() => {
    if (!open) return
    const el = triggerRef.current
    if (el === null) return
    const r = el.getBoundingClientRect()
    const estH = Math.min(options.length, 8) * 30 + 16
    const up = window.innerHeight - r.bottom < estH + 10
    const left = Math.max(8, Math.min(r.right - MENU_WIDTH, window.innerWidth - MENU_WIDTH - 8))
    setPos(
      up
        ? { left, bottom: window.innerHeight - r.top + 4, width: MENU_WIDTH }
        : { left, top: r.bottom + 4, width: MENU_WIDTH },
    )
  }, [open, options.length])

  useEffect(() => {
    if (!open) return
    const onDown = (e: MouseEvent) => {
      const t = e.target as Node
      if (menuRef.current?.contains(t) === true) return
      if (triggerRef.current?.contains(t) === true) return
      close()
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      e.stopPropagation()
      close()
    }
    const onViewportChange = () => close()
    window.addEventListener('mousedown', onDown)
    window.addEventListener('keydown', onKey, true)
    window.addEventListener('resize', onViewportChange)
    window.addEventListener('scroll', onViewportChange, true)
    return () => {
      window.removeEventListener('mousedown', onDown)
      window.removeEventListener('keydown', onKey, true)
      window.removeEventListener('resize', onViewportChange)
      window.removeEventListener('scroll', onViewportChange, true)
    }
  }, [open])

  return (
    <span className={s.menuWrap}>
      <button
        ref={triggerRef}
        type="button"
        className={open ? `${s.moveBtn} ${s.moveBtnOpen}` : s.moveBtn}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={tr('params.layout.moveAria', { row: rowLabel })}
        onClick={() => {
          if (open) {
            close()
            return
          }
          setOpen(true)
        }}
      >
        <span>{tr('params.layout.moveToGroup')}</span>
        <span className={s.moveChevron} aria-hidden="true">▾</span>
      </button>
      {open &&
        pos &&
        createPortal(
          <div
            ref={menuRef}
            className={s.moveMenu}
            role="menu"
            aria-label={tr('params.layout.moveAria', { row: rowLabel })}
            style={{ left: pos.left, top: pos.top, bottom: pos.bottom, width: pos.width }}
          >
            {options.map((opt) => {
              const on = opt.id === current
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="menuitemradio"
                  aria-checked={on}
                  className={on ? `${s.moveOption} ${s.moveOptionOn}` : s.moveOption}
                  onClick={() => {
                    if (!on) onMove(opt.id)
                    close()
                  }}
                >
                  <span className={s.moveOptionLabel}>{opt.label}</span>
                  <span className={s.moveOptionCheck} aria-hidden="true">{on ? '✓' : ''}</span>
                </button>
              )
            })}
          </div>,
          document.body,
        )}
    </span>
  )
}
