/*
 * 当前客户端版本的唯一前端快照。
 *
 * `APP_VERSION` 在 Rust 里是编译期常量；同一个运行期里不会变，所以只需问一次 IPC。
 * 参数能力、预设兼容、软件更新、历史弹窗都读这一处，避免每个页面各自取、各自在异步
 * 空窗里用不同版本做判断。
 */

import { useEffect, useState } from 'react'
import { api } from '../../api'

let cached = ''
let loading: Promise<string> | null = null
const listeners = new Set<(value: string) => void>()

function read(): Promise<string> {
  if (loading !== null) return loading
  loading = api.getAppVersion().catch(() => '')
  void loading.then((value) => {
    cached = value
    loading = null
    for (const notify of listeners) notify(value)
  })
  return loading
}

/** 组件订阅：首帧读缓存，后台只发一次 IPC。 */
export function useClientVersion(): string {
  const [version, setVersion] = useState(cached)
  useEffect(() => {
    if (cached !== '') {
      setVersion(cached)
      return
    }
    const notify = (value: string) => setVersion(value)
    listeners.add(notify)
    void read()
    return () => {
      listeners.delete(notify)
    }
  }, [])
  return version
}

/** handler 里要读版本时用；同样共享那一次 IPC。 */
export async function currentClientVersion(): Promise<string> {
  return cached !== '' ? cached : read()
}
