import type { WorkbenchModel, WorkbenchMode } from '../../src/app/glueLab/pipelineEvents'
import type { LineRange, TraceDocument } from '../../src/app/glueLab/trace'

export interface WorkbenchDom {
  root: HTMLElement
  left: HTMLElement
  right: HTMLElement
  timeline: HTMLElement
  status: HTMLElement
  pipeline: HTMLElement
  canvas: HTMLCanvasElement
}

export interface WorkbenchCallbacks {
  onMode: (mode: WorkbenchMode) => void
  onEvent: (id: string) => void
  onFocusRange: (range: LineRange) => void
}

const STATUS_LABEL: Record<string, string> = {
  identified: '已识别',
  candidate: '候选',
  excluded: '排除',
  marker: '特殊标记',
}

export class WorkbenchView {
  private dom: WorkbenchDom
  private cb: WorkbenchCallbacks
  private model: WorkbenchModel | null = null
  private trace: TraceDocument | null = null
  private mode: WorkbenchMode = 'pipeline'
  private eventId = ''

  constructor(dom: WorkbenchDom, cb: WorkbenchCallbacks) {
    this.dom = dom
    this.cb = cb
  }

  setModel(model: WorkbenchModel | null, trace: TraceDocument | null): void {
    this.model = model
    this.trace = trace
    if (model === null || model.events.length === 0) {
      this.eventId = ''
    } else if (model.byId.get(this.eventId) === undefined) {
      this.eventId = model.events[0]?.id ?? ''
    }
    this.render()
  }

  setMode(mode: WorkbenchMode): void {
    this.mode = mode
    this.render()
  }

  setEvent(id: string): void {
    if (this.eventId === id) return
    this.eventId = id
    this.render()
  }

  get currentEventId(): string {
    return this.eventId
  }

  render(): void {
    const model = this.model
    this.dom.status.textContent = model === null
      ? '没有事件 trace'
      : `${model.events.length} 事件 · ${model.features.length} 特征 · ${model.annotations.length} 注释`
    this.dom.root.dataset.mode = this.mode
    this.renderPipeline()
    this.renderLeft()
    this.renderRight()
    this.renderTimeline()
    this.drawCenter()
  }

  private renderPipeline(): void {
    this.dom.pipeline.classList.toggle('hidden', this.mode !== 'pipeline')
  }

  private renderLeft(): void {
    const root = this.dom.left
    root.innerHTML = ''
    const model = this.model
    if (model === null) return

    if (this.mode === 'spatial') {
      const title = document.createElement('div')
      title.className = 'wb-side-title'
      title.textContent = '扫描对象'
      root.appendChild(title)
      for (const feature of model.features) {
        const button = document.createElement('button')
        button.type = 'button'
        button.className = `wb-feature ${feature.status}`
        button.textContent = feature.label
        button.title = `${STATUS_LABEL[feature.status] ?? feature.status} · ${feature.id}`
        button.addEventListener('click', () => this.cb.onEvent(feature.eventId))
        root.appendChild(button)
      }
      if (model.features.length === 0) this.appendEmpty(root, '旧 trace 无特征坐标')
      return
    }

    if (this.mode === 'trace') {
      const title = document.createElement('div')
      title.className = 'wb-side-title'
      title.textContent = '注释 / 处理任务'
      root.appendChild(title)
      for (const annotation of model.annotations) {
        const button = document.createElement('button')
        button.type = 'button'
        button.className = 'wb-annotation'
        button.textContent = annotation.id
        button.title = `产生：${annotation.createdBy} · 消费：${annotation.consumedBy.join('、') || '未消费'}`
        button.addEventListener('click', () => {
          const target = annotation.consumedBy[0] ?? annotation.createdBy
          if (target !== '') this.cb.onEvent(target)
        })
        root.appendChild(button)
      }
      if (model.annotations.length === 0) this.appendEmpty(root, '旧 trace 无注释事件')
      return
    }

    for (const pass of [1, 2] as const) {
      const title = document.createElement('div')
      title.className = 'wb-side-title'
      title.textContent = `Pass ${pass}`
      root.appendChild(title)
      for (const event of model.events.filter((e) => e.pass === pass)) {
        const button = document.createElement('button')
        button.type = 'button'
        button.className = 'wb-event' + (event.id === this.eventId ? ' on' : '')
        button.textContent = event.name
        button.title = event.id
        button.addEventListener('click', () => this.cb.onEvent(event.id))
        root.appendChild(button)
      }
    }
  }

  private renderRight(): void {
    const root = this.dom.right
    root.innerHTML = ''
    const model = this.model
    const event = model?.byId.get(this.eventId)
    if (event === undefined) {
      this.appendEmpty(root, '选一个事件看细节')
      return
    }
    const head = document.createElement('div')
    head.className = 'wb-detail-head'
    head.textContent = event.name
    root.appendChild(head)

    const rows: [string, string][] = [
      ['事件 ID', event.id],
      ['Pass', event.pass === undefined ? '未记' : `Pass ${event.pass}`],
      ['阶段', event.stage ?? '未记'],
      ['输入行', rangeText(event.inputRange)],
      ['输出行', rangeText(event.outputRange)],
      ['层号', event.layerIndices.length === 0 ? '未记层号' : event.layerIndices.map((n) => `第 ${n + 1} 层`).join(' · ')],
      ['特征', event.featureIds.join('、') || '未记'],
      ['注释', event.annotationIds.join('、') || '未记'],
      ['操作', event.operations.map((op) => op.type).join('、') || '旧记录无操作细节'],
      ['原因', event.reason ?? '未记'],
    ]
    for (const [key, value] of rows) {
      const row = document.createElement('div')
      row.className = 'wb-detail-row'
      const k = document.createElement('span')
      k.textContent = key
      const v = document.createElement('span')
      v.textContent = value
      row.append(k, v)
      root.appendChild(row)
    }

    const record = this.trace?.records.find((r) => r.id === event.id)
    const hunk = record?.hunks[0]
    if (hunk !== undefined) {
      const code = document.createElement('div')
      code.className = 'wb-code'
      code.textContent = [...hunk.before.map((l) => `- ${l}`), ...hunk.after.map((l) => `+ ${l}`)].join('\n')
      root.appendChild(code)
    }
  }

  private renderTimeline(): void {
    const root = this.dom.timeline
    root.innerHTML = ''
    const model = this.model
    if (model === null || model.events.length === 0) return
    const idx = Math.max(0, model.events.findIndex((e) => e.id === this.eventId))
    const label = document.createElement('span')
    label.className = 'wb-timeline-label'
    label.textContent = `${idx + 1} / ${model.events.length}`
    root.appendChild(label)
    const prev = document.createElement('button')
    prev.type = 'button'
    prev.className = 'btn'
    prev.textContent = '上一步'
    prev.disabled = idx <= 0
    prev.addEventListener('click', () => this.cb.onEvent(model.events[idx - 1]?.id ?? ''))
    const next = document.createElement('button')
    next.type = 'button'
    next.className = 'btn'
    next.textContent = '下一步'
    next.disabled = idx >= model.events.length - 1
    next.addEventListener('click', () => this.cb.onEvent(model.events[idx + 1]?.id ?? ''))
    root.append(prev, next)
  }

  private drawCenter(): void {
    const canvas = this.dom.canvas
    const ctx = canvas.getContext('2d')
    if (ctx === null) return
    const rect = canvas.getBoundingClientRect()
    const dpr = window.devicePixelRatio || 1
    canvas.width = Math.max(1, Math.round(rect.width * dpr))
    canvas.height = Math.max(1, Math.round(rect.height * dpr))
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    ctx.clearRect(0, 0, rect.width, rect.height)
    const event = this.model?.byId.get(this.eventId)
    const text = event === undefined
      ? '没有选中事件'
      : event.geometryRefs.length === 0
        ? '这一事件没有几何坐标，只显示行区间'
        : `${event.geometryRefs.length} 个几何引用 · ${event.name}`
    ctx.fillStyle = '#8b949e'
    ctx.font = '12px ui-monospace, monospace'
    ctx.fillText(text, 16, 24)
    if (event?.outputRange !== undefined) {
      ctx.fillText(`输出行 ${event.outputRange.start}–${event.outputRange.end}`, 16, 44)
    }
  }

  private appendEmpty(root: HTMLElement, text: string): void {
    const node = document.createElement('div')
    node.className = 'wb-empty'
    node.textContent = text
    root.appendChild(node)
  }
}

function rangeText(range: LineRange | undefined): string {
  return range === undefined ? '未记' : `${range.start}–${range.end}`
}
