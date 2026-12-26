/*
 * 当前客户端身份的唯一前端快照：版本号 + 构建类型 + 构建指纹。
 *
 * `APP_VERSION` 与 `BUILD_KIND` 在 Rust 里都是编译期常量；同一个运行期里不会变，
 * 所以只需问一次 IPC。参数能力、预设兼容、软件更新、历史弹窗都读这一处，
 * 避免每个页面各自取、各自在异步空窗里用不同身份做判断。
 *
 * 构建类型必须来自后端的显式声明（`dev` / `installed` / `portable`），
 * 前端不许按版本号形状或运行环境自己猜。
 */

import { useEffect, useState } from 'react'
import { api } from '../../api'
import type { ClientBuildKind } from '../../api/contract'

export interface ClientIdentitySnapshot {
  version: string
  /** 拿不到就 `null` —— 界面不显示徽章，不冒充安装版 */
  buildKind: ClientBuildKind | null
  fingerprint: string
  /**
   * 客户端能**解析**的字段（取路径末段：`toolhead.MKP_retract` → `MKP_retract`）。
   * 来自能力清单 `parsed`（结构体自身反射），不是发布方写的表；没上报 ⇒ `null`。
   */
  knownFields: string[] | null
}

const EMPTY: ClientIdentitySnapshot = {
  version: '',
  buildKind: null,
  fingerprint: '',
  knownFields: null,
}

let cached: ClientIdentitySnapshot = EMPTY
let loading: Promise<ClientIdentitySnapshot> | null = null
const listeners = new Set<(value: ClientIdentitySnapshot) => void>()

function read(): Promise<ClientIdentitySnapshot> {
  if (loading !== null) return loading
  loading = api
    .getClientIdentity()
    .then(
      (value): ClientIdentitySnapshot => {
        const parsed = value.capabilities?.parsed ?? null
        const knownFields =
          parsed === null
            ? null
            : Array.from(new Set(parsed.map((p) => p.split('.').at(-1) ?? p)))
        return {
          version: value.version,
          buildKind: value.buildKind,
          fingerprint: value.fingerprint,
          knownFields,
        }
      },
    )
    .catch(() => EMPTY)
  void loading.then((value) => {
    cached = value
    loading = null
    for (const notify of listeners) notify(value)
  })
  return loading
}

/** 组件订阅：首帧读缓存，后台只发一次 IPC。 */
export function useClientIdentity(): ClientIdentitySnapshot {
  const [identity, setIdentity] = useState(cached)
  useEffect(() => {
    if (cached.version !== '') {
      setIdentity(cached)
      return
    }
    const notify = (value: ClientIdentitySnapshot) => setIdentity(value)
    listeners.add(notify)
    void read()
    return () => {
      listeners.delete(notify)
    }
  }, [])
  return identity
}

/** 只要版本号的地方（参数能力、软件更新、历史弹窗）。 */
export function useClientVersion(): string {
  return useClientIdentity().version
}

/** 参数能力判定用：当前客户端能解析的字段（末段名）；没上报 ⇒ `null`。 */
export function useClientKnownFields(): string[] | null {
  return useClientIdentity().knownFields
}

/** handler 里要读身份时用；同样共享那一次 IPC。 */
export async function currentClientIdentity(): Promise<ClientIdentitySnapshot> {
  return cached.version !== '' ? cached : read()
}

/** handler 里只要版本号时用。 */
export async function currentClientVersion(): Promise<string> {
  return (await currentClientIdentity()).version
}
