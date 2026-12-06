import type {
  GeometryRef,
  LineRange,
  TraceDocument,
  TraceOperation,
  TraceRecord,
} from './trace'

export type WorkbenchMode = 'pipeline' | 'spatial' | 'trace'

export type FeatureStatus = 'identified' | 'candidate' | 'excluded' | 'marker'

export interface WorkbenchEvent {
  /** 事件类型；同一类型会在每一层重复出现 */
  id: string
  /** 事件实例身份：同一 trace 里唯一 */
  instanceKey: string
  order: number
  name: string
  pass?: 1 | 2
  stage?: string
  inputRange?: LineRange
  outputRange?: LineRange
  layerIndices: number[]
  featureIds: string[]
  annotationIds: string[]
  operations: TraceOperation[]
  geometryRefs: GeometryRef[]
  reason?: string
  hasDetails: boolean
}

export interface WorkbenchFeature {
  id: string
  eventId: string
  status: FeatureStatus
  label: string
  layerIndices: number[]
  range?: LineRange
}

export interface WorkbenchAnnotation {
  id: string
  createdBy: string
  consumedBy: string[]
  featureIds: string[]
}

export interface WorkbenchModel {
  events: WorkbenchEvent[]
  features: WorkbenchFeature[]
  annotations: WorkbenchAnnotation[]
  byId: Map<string, WorkbenchEvent>
  byInstance: Map<string, WorkbenchEvent>
  byFeature: Map<string, WorkbenchEvent[]>
  byAnnotation: Map<string, WorkbenchEvent[]>
}

function statusOf(record: {
  operations: TraceOperation[]
  annotationIds: string[]
  featureIds: string[]
}): FeatureStatus {
  if (record.operations.some((op) => op.type === 'delete')) return 'excluded'
  if (record.annotationIds.some((id) => id.includes('MARKER') || id.startsWith('disk-wipe-'))) return 'marker'
  if (record.featureIds.length > 0) return 'identified'
  return 'candidate'
}

function hasDetails(record: TraceRecord): boolean {
  return (
    record.pass !== undefined ||
    record.stage !== undefined ||
    record.inputRange !== undefined ||
    record.outputRange !== undefined ||
    record.featureIds.length > 0 ||
    record.annotationIds.length > 0 ||
    record.operations.length > 0 ||
    record.geometryRefs.length > 0 ||
    record.reason !== undefined
  )
}

export function eventInstanceKey(order: number, id: string): string {
  return `${order}:${id}`
}

/** 把 trace 记录摊成工作台事件；没有的字段保持空，不推断几何。 */
export function buildWorkbenchModel(doc: TraceDocument | null): WorkbenchModel {
  const events: WorkbenchEvent[] = (doc?.records ?? []).map((record) => ({
    id: record.id,
    instanceKey: eventInstanceKey(record.order, record.id),
    order: record.order,
    name: record.name,
    ...(record.pass === undefined ? {} : { pass: record.pass }),
    ...(record.stage === undefined ? {} : { stage: record.stage }),
    ...(record.inputRange === undefined ? {} : { inputRange: record.inputRange }),
    ...(record.outputRange === undefined ? {} : { outputRange: record.outputRange }),
    layerIndices: [...record.layerIndices],
    featureIds: [...record.featureIds],
    annotationIds: [...record.annotationIds],
    operations: record.operations.map((op) => ({ ...op })),
    geometryRefs: record.geometryRefs.map((ref) => ({ ...ref })),
    ...(record.reason === undefined ? {} : { reason: record.reason }),
    hasDetails: hasDetails(record),
  }))
  const byId = new Map<string, WorkbenchEvent>()
  const byInstance = new Map(events.map((event) => [event.instanceKey, event]))
  for (const event of events) {
    if (!byId.has(event.id)) byId.set(event.id, event)
  }
  const byFeature = new Map<string, WorkbenchEvent[]>()
  const byAnnotation = new Map<string, WorkbenchEvent[]>()

  for (const event of events) {
    for (const id of event.featureIds) {
      const list = byFeature.get(id) ?? []
      list.push(event)
      byFeature.set(id, list)
    }
    for (const id of event.annotationIds) {
      const list = byAnnotation.get(id) ?? []
      list.push(event)
      byAnnotation.set(id, list)
    }
  }

  const features: WorkbenchFeature[] = []
  const seen = new Set<string>()
  for (const event of events) {
    const status = statusOf(event)
    for (const id of event.featureIds) {
      if (seen.has(id)) continue
      seen.add(id)
      features.push({
        id,
        eventId: event.instanceKey,
        status,
        label: `${event.name} · ${id}`,
        layerIndices: [...event.layerIndices],
        ...(event.inputRange === undefined ? {} : { range: event.inputRange }),
      })
    }
  }

  const annotationIds = new Set(events.flatMap((event) => event.annotationIds))
  const annotations: WorkbenchAnnotation[] = [...annotationIds].map((id) => ({
    id,
    createdBy: byAnnotation.get(id)?.[0]?.instanceKey ?? '',
    consumedBy: (byAnnotation.get(id) ?? []).slice(1).map((event) => event.instanceKey),
    featureIds: byAnnotation.get(id)?.[0]?.featureIds ?? [],
  }))

  return { events, features, annotations, byId, byInstance, byFeature, byAnnotation }
}

export function eventsOfPass(model: WorkbenchModel, pass: 1 | 2): WorkbenchEvent[] {
  return model.events.filter((event) => event.pass === pass)
}
