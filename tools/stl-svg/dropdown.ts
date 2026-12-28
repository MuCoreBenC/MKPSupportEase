/*
 * 轻量自定义下拉（替代原生 <select>）：原生弹出菜单在 Windows 上是系统样式，
 * 无法跟着主软件的主题走 —— 统一换成圆角卡片浮层，与主软件的选择器观感一致。
 *
 * 用法：
 *   const dd = createDropdown({ options, value, placeholder, onChange })
 *   host.append(dd.el)
 *   dd.setOptions(...) / dd.setValue(...) / dd.getValue() / dd.setHidden(true)
 */

export interface DropdownOption {
  value: string
  label: string
}

export interface DropdownOptions {
  options?: DropdownOption[]
  value?: string
  placeholder?: string
  className?: string
  title?: string
  onChange?: (value: string) => void
}

export interface DropdownHandle {
  readonly el: HTMLButtonElement
  setOptions(options: DropdownOption[]): void
  setValue(value: string): void
  getValue(): string
  setHidden(hidden: boolean): void
}

interface OpenState {
  anchor: HTMLButtonElement
  menu: HTMLDivElement
  close: () => void
}

let currentOpen: OpenState | null = null

function closeCurrent() {
  if (!currentOpen) return
  const { anchor, menu, close } = currentOpen
  close()
  anchor.setAttribute('aria-expanded', 'false')
  menu.remove()
  currentOpen = null
}

export function closeDropdowns() {
  closeCurrent()
}

export function createDropdown(config: DropdownOptions): DropdownHandle {
  let options: DropdownOption[] = config.options ?? []
  let value = config.value ?? ''
  let hidden = false

  const btn = document.createElement('button')
  btn.type = 'button'
  btn.className = `dd-btn${config.className ? ` ${config.className}` : ''}`
  btn.setAttribute('aria-haspopup', 'listbox')
  btn.setAttribute('aria-expanded', 'false')
  if (config.title) btn.title = config.title

  const label = document.createElement('span')
  label.className = 'dd-label'
  btn.append(label)

  const labelOf = (v: string) => options.find((o) => o.value === v)?.label ?? config.placeholder ?? ''

  const sync = () => {
    const text = labelOf(value)
    label.textContent = text || config.placeholder || ''
    btn.dataset.empty = String(value === '' || !options.some((o) => o.value === value))
    btn.hidden = hidden
  }

  const pick = (next: string) => {
    if (next === value) return
    value = next
    sync()
    config.onChange?.(next)
  }

  const open = () => {
    if (btn.disabled || options.length === 0) return
    if (currentOpen?.anchor === btn) {
      closeCurrent()
      return
    }
    closeCurrent()

    const menu = document.createElement('div')
    menu.className = 'dd-menu'
    menu.setAttribute('role', 'listbox')
    if (config.title) menu.setAttribute('aria-label', config.title)

    for (const opt of options) {
      const item = document.createElement('button')
      item.type = 'button'
      item.className = 'dd-item'
      item.setAttribute('role', 'option')
      item.setAttribute('aria-selected', String(opt.value === value))
      if (opt.value === value) item.dataset.selected = 'true'
      item.textContent = opt.label
      item.addEventListener('click', () => {
        closeCurrent()
        pick(opt.value)
        btn.focus()
      })
      menu.append(item)
    }

    document.body.append(menu)

    // 先量尺寸再定位；下方放不下就向上弹
    const rect = btn.getBoundingClientRect()
    const mw = Math.max(rect.width, 180)
    const mh = menu.offsetHeight
    const gap = 6
    const left = Math.min(Math.max(8, rect.left), Math.max(8, window.innerWidth - mw - 8))
    const below = rect.bottom + gap
    const top = below + mh > window.innerHeight - 8 && rect.top - gap - mh > 8 ? rect.top - gap - mh : below
    menu.style.minWidth = `${mw}px`
    menu.style.left = `${left}px`
    menu.style.top = `${top}px`

    const onPointer = (e: PointerEvent) => {
      const t = e.target as Node | null
      if (!t) return
      if (menu.contains(t) || btn.contains(t)) return
      closeCurrent()
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        closeCurrent()
        btn.focus()
      }
    }
    const onScroll = (e: Event) => {
      const t = e.target as Node | null
      if (t && menu.contains(t)) return
      closeCurrent()
    }
    const onResize = () => closeCurrent()

    document.addEventListener('pointerdown', onPointer, true)
    document.addEventListener('keydown', onKey, true)
    window.addEventListener('scroll', onScroll, true)
    window.addEventListener('resize', onResize)

    currentOpen = {
      anchor: btn,
      menu,
      close: () => {
        document.removeEventListener('pointerdown', onPointer, true)
        document.removeEventListener('keydown', onKey, true)
        window.removeEventListener('scroll', onScroll, true)
        window.removeEventListener('resize', onResize)
      },
    }
    btn.setAttribute('aria-expanded', 'true')
  }

  btn.addEventListener('click', (e) => {
    e.stopPropagation()
    open()
  })
  btn.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault()
      open()
    }
  })

  sync()

  return {
    el: btn,
    setOptions(next) {
      options = next
      if (value !== '' && !options.some((o) => o.value === value)) value = ''
      sync()
    },
    setValue(next) {
      value = next
      sync()
    },
    getValue() {
      return value
    },
    setHidden(next) {
      hidden = next
      if (next) closeCurrent()
      sync()
    },
  }
}
