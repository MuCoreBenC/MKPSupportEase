/*
 * 「用哪个打开」那一行（摆进打开模型的模态框正文里）。
 *
 * 选项、当前值、说明与写入都来自 `shared/slicer` 的同一份状态机与派生
 * （`useSlicerView` + `selectSlicer`）—— 与设置页「切片」那格是同一个 store、
 * 同一份选项表，选中的就是默认（写回 `STORAGE.clientSlicer`），没有"临时选择"。
 *
 * 拆成单独文件是为了 react-refresh（一个文件只许出一个组件）。
 */

import { useState } from 'react'
import { errorText } from '../../api'
import { SelectField } from '../../components/field'
import { useT } from '../../i18n'
import { SLICER_CHOOSE, selectSlicer, useSlicerView } from './slicer'
import s from './slicer.module.css'
import o from './modelOpen.module.css'

export function SlicerPickView({ tourAnchor }: { tourAnchor?: string }) {
  const tr = useT()
  const view = useSlicerView()
  /*
   * 挑应用要开系统对话框：挑的过程中下拉先禁用，挑失败照实说一句。
   * `err` 只存**技术细节**（`errorText` 那份原文），那句话在渲染时现翻 ——
   * 存 `tr()` 的结果会让切语言不跟着变。
   */
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)

  const pick = (raw: string) => {
    if (busy) return
    setErr(null)
    if (raw !== SLICER_CHOOSE) {
      void selectSlicer(raw)
      return
    }
    setBusy(true)
    void (async () => {
      try {
        await selectSlicer(raw)
      } catch (e) {
        setErr(errorText(e))
      } finally {
        setBusy(false)
      }
    })()
  }

  return (
    <div className={s.wrap} aria-label={tr('slicer.pickLabel')}>
      <div className={o.fieldRow}>
        <span className={o.fieldLabel}>{tr('slicer.pickLabel')}</span>
        <div className={o.fieldControl}>
          <SelectField
            label={tr('slicer.pickLabel')}
            size="sm"
            tourAnchor={tourAnchor}
            disabled={busy}
            value={view.shown}
            options={view.options}
            onChange={pick}
          />
        </div>
      </div>
      {/*
       * 选着「跟随系统默认」时，把它在这台机器上指谁摆在下拉下面：
       * 下拉合着的时候只看得到那四个字，光看名字认不出是哪个软件。
       */}
      {view.shown === 'system' && <p className={o.fieldNote}>{view.systemLine}</p>}
      {err !== null && (
        <p className={o.fieldError}>{tr('settings.slicer.pickFailed', { detail: err })}</p>
      )}
    </div>
  )
}
