import { buildDoc } from './core/build.ts'
import type { Config, Doc } from './core/types.ts'

export interface Req {
  buf: ArrayBuffer
  model: string
  cfg: Config
}

export type Res = { ok: true; doc: Doc } | { ok: false; error: string }

/** Worker 上下文：不引 webworker lib，避免与 DOM lib 的声明冲突 */
const ctx = globalThis as unknown as {
  postMessage: (msg: Res) => void
  addEventListener: (type: 'message', cb: (e: MessageEvent<Req>) => void) => void
}

ctx.addEventListener('message', (e) => {
  const { buf, model, cfg } = e.data
  try {
    ctx.postMessage({ ok: true, doc: buildDoc(buf, model, cfg) })
  } catch (err) {
    ctx.postMessage({ ok: false, error: err instanceof Error ? err.message : String(err) })
  }
})
