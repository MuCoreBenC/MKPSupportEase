/*
 * 客户端模态框的预览清单（`/?modal=list`，dev-only）。
 * 所有模态框都在这里，一行一个；点进去是 `/?modal=<id>`。
 */
import s from './ModalPreview.module.css'
import { MODAL_GROUPS, MODAL_SCENES } from './modalScenes'

export default function ModalPreviewIndex() {
  return (
    <div className={s.scroll}>
      <div className={s.page}>
        <h1 className={s.title}>客户端模态框预览</h1>
        <p className={s.lead}>
          所有框都列在这里。点一行打开那一屏；序号也认 —— <code>/?modal=12</code>。
          `?pp=` 的后处理弹框不在这里重复做。
        </p>
        {MODAL_GROUPS.map((group) => {
          const rows = MODAL_SCENES.filter((scene) => scene.group === group.id)
          return (
            <section className={s.group} key={group.id}>
              <div className={s.groupHead}>
                <span className={s.groupName}>{group.name}</span>
                <span className={s.groupNote}>{group.note} · {rows.length} 个</span>
              </div>
              <div className={s.rows}>
                {rows.map((scene) => (
                  <a
                    className={s.row}
                    key={scene.id}
                    href={scene.ppId !== undefined ? `/?pp=${scene.ppId}` : `/?modal=${scene.id}`}
                  >
                    <div>
                      <span className={s.rowName}>{scene.name}</span>
                      <span className={s.rowNote}>{scene.note}</span>
                    </div>
                    <div className={s.rowUrl}>
                      {scene.ppId !== undefined ? `/?pp=${scene.ppId}` : `/?modal=${scene.id}`}
                    </div>
                  </a>
                ))}
              </div>
            </section>
          )
        })}
      </div>
    </div>
  )
}
