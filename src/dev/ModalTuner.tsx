/*
 * 模态框预览的场景面板（dev-only）：浮在页面右侧，像后处理调参台那样
 * 一组按钮摆全部场景，点一下就地切 `?modal=<id>`，不刷新。
 *
 * 清单页（/?modal=list）还在；这一面板只给"单场景预览"用，方便一个个对着看。
 */
import { useState } from 'react'
import { createPortal } from 'react-dom'

import { MODAL_GROUPS, MODAL_SCENES } from './modalScenes'
import s from './ModalTuner.module.css'

export default function ModalTuner() {
  const scene = new URLSearchParams(window.location.search).get('modal') ?? ''
  const [open, setOpen] = useState(true)

  const go = (id: string) => {
    window.location.href = `/?modal=${id}`
  }

  return createPortal(
    <div className={s.panel}>
      <div className={s.head}>
        <span className={s.title}>模态框场景</span>
        <button type="button" className={s.fold} onClick={() => setOpen((v) => !v)}>
          {open ? '收起' : '展开'}
        </button>
      </div>
      {open && (
        <div className={s.scroll}>
          {MODAL_GROUPS.map((group) => (
            <section className={s.group} key={group.id}>
              <h4 className={s.groupTitle}>{group.name}</h4>
              <div className={s.scenes}>
                {MODAL_SCENES.filter((item) => item.group === group.id).map((item) => (
                  <button
                    type="button"
                    key={item.id}
                    title={item.note}
                    className={`${s.scene} ${scene === item.id ? s.sceneOn : ''}`}
                    onClick={() => go(item.id)}
                  >
                    {item.name}
                  </button>
                ))}
              </div>
            </section>
          ))}
        </div>
      )}
    </div>,
    document.body,
  )
}
