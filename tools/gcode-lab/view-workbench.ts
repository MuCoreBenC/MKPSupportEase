import type { GeometryRefsResolution } from '../../src/app/glueLab/geometryRefs'
import type { WorkbenchModel, WorkbenchMode } from '../../src/app/glueLab/pipelineEvents'
import type { LineRange, TraceDocument } from '../../src/app/glueLab/trace'

export interface WorkbenchDom {
  root: HTMLElement
  left: HTMLElement
  right: HTMLElement
  timeline: HTMLElement
  status: HTMLElement
  pipeline: HTMLElement
}

export interface WorkbenchCallbacks {
  onMode: (mode: WorkbenchMode) => void
  onEvent: (eventKey: string) => void
  onGeometryRef: (eventKey: string, index: number) => void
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
  private resolution: GeometryRefsResolution | null = null
  private mode: WorkbenchMode = 'pipeline'
  private eventKey = ''

  constructor(dom: WorkbenchDom, cb: WorkbenchCallbacks) {
    this.dom = dom
    this.cb = cb
  }

  setModel(model: WorkbenchModel | null, trace: TraceDocument | null): void {
    this.model = model
    this.trace = trace
    if (model === null || model.events.length === 0) {
      this.eventKey = ''
    } else if (model.byInstance.get(this.eventKey) === undefined) {
      this.eventKey = model.events[0]?.instanceKey ?? ''
    }
    this.render()
  }

  setMode(mode: WorkbenchMode): void {
    this.mode = mode
    this.render()
  }

  setEvent(eventKey: string): void {
    if (this.eventKey === eventKey) return
    this.eventKey = eventKey
    this.render()
  }

  setResolution(resolution: GeometryRefsResolution | null): void {
    this.resolution = resolution
    this.renderRight()
  }

  get currentEventKey(): string {
    return this.eventKey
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
        button.className = 'wb-event' + (event.instanceKey === this.eventKey ? ' on' : '')
        button.textContent = `${event.order} · ${event.name}`
        button.title = `${event.instanceKey} · ${event.id}`
        button.addEventListener('click', () => this.cb.onEvent(event.instanceKey))
        root.appendChild(button)
      }
    }
  }

  private renderRight(): void {
    const root = this.dom.right
    root.innerHTML = ''
    const model = this.model
    const event = model?.byInstance.get(this.eventKey)
    if (event === undefined) {
      this.appendEmpty(root, '选一个事件看细节')
      return
    }
    const head = document.createElement('div')
    head.className = 'wb-detail-head'
    head.textContent = event.name
    root.appendChild(head)

    const rows: [string, string][] = [
      ['实例', String(event.order)],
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

    if (event.geometryRefs.length > 0) {
      const title = document.createElement('div')
      title.className = 'wb-side-title'
      title.textContent = `几何引用 · ${event.geometryRefs.length}`
      root.appendChild(title)
      const resolved = new Map(this.resolution?.resolved.map((r) => [r.index, r]) ?? [])
      const unresolved = new Map(this.resolution?.unresolved.map((r) => [r.index, r]) ?? [])
      event.geometryRefs.forEach((ref, index) => {
        const hit = resolved.get(index)
        const miss = unresolved.get(index)
        const button = document.createElement('button')
        button.type = 'button'
        button.className = `wb-geo${hit === undefined ? ' unresolved' : ''}`
        const label = event.featureIds[index] ?? ref.id
        button.textContent = hit === undefined
          ? `${label} · ${miss?.reason ?? '未解析'}`
          : hit.global === undefined
            ? `${label} · 第 ${hit.blockIndex + 1} 块 · 移动 ${hit.moveIndex + 1}`
            : `${label} · 行 ${hit.line + 1} · 层 ${hit.layerIndex ?? '—'}`
        button.title = hit === undefined
          ? miss?.reason ?? '没有坐标，不能定位'
          : `第 ${hit.line + 1} 行 · 对象 ${hit.objectId ?? '—'} · ${hit.printKind ?? hit.kind}`
        button.disabled = hit === undefined
        button.addEventListener('click', () => this.cb.onGeometryRef(event.instanceKey, index))
        root.appendChild(button)
      })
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
    const idx = Math.max(0, model.events.findIndex((e) => e.instanceKey === this.eventKey))
    const label = document.createElement('span')
    label.className = 'wb-timeline-label'
    label.textContent = `${idx + 1} / ${model.events.length}`
    root.appendChild(label)
    const prev = document.createElement('button')
    prev.type = 'button'
    prev.className = 'btn'
    prev.textContent = '上一步'
    prev.disabled = idx <= 0
    prev.addEventListener('click', () => this.cb.onEvent(model.events[idx - 1]?.instanceKey ?? ''))
    const next = document.createElement('button')
    next.type = 'button'
    next.className = 'btn'
    next.textContent = '下一步'
    next.disabled = idx >= model.events.length - 1
    next.addEventListener('click', () => this.cb.onEvent(model.events[idx + 1]?.instanceKey ?? ''))
    root.append(prev, next)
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
