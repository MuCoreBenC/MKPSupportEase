/*
 * 「用哪个打开」那一行（摆进打开模型的模态框正文里）。
 *
 * 选项与设置页「切片」那格**同一份**（`slicerOptionsOf` + 最后那条动作项「其他应用…」）：
 * 在框里就能挑一台新机器上的切片软件，不用先绕去设置页挑完再回来。
 *
 * ★ 2026-12-02（作者）：去掉「仅这一次」勾选 —— 「这上面都可以选择」，勾不勾没差别。
 *   于是这里选中的**就是默认**（写 `STORAGE.clientSlicer`），紧挨着传给这一次的打开；
 *   状态口径见 `shared/slicer.ts` 头注释。
 *
 * ★ 拆成单独文件是为了 react-refresh（一个文件只许出一个组件）。
 */

import { useState } from 'react'
import { api, errorText } from '../../api'
import { SelectField } from '../../components/field'
import { useT } from '../../i18n'
import {
  SLICER_CHOOSE,
  slicerOptionsOf,
  systemSlicerLine,
  useSlicerAppPref,
  useSystemSlicerApp,
  type SlicerId,
} from './slicer'
import s from './slicer.module.css'
import o from './modelOpen.module.css'

export function SlicerPickView({
  value,
  onChange,
}: {
  value: SlicerId
  onChange: (id: SlicerId) => void
}) {
  const tr = useT()
  /* 从磁盘指定的那个（挑中就地写回，与设置页同一个格） */
  const [app, setApp] = useSlicerAppPref()
  /* 「跟随系统默认」到底指谁（作者 2026-10-16）：问壳要一次，问到就摆出来 */
  const systemApp = useSystemSlicerApp()
  /*
   * 挑应用要开系统对话框：挑的过程中下拉先禁用，挑失败照实说一句。
   * `err` 只存**技术细节**（`errorText` 那份原文），那句话在渲染时现翻 ——
   * 存 `tr()` 的结果会让切语言不跟着变（字典闸会拦）。
   */
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  /* 'custom' 但记录不在（清过缓存）：按跟随系统显示 —— 值不在选项里时触发器显示原值，更难懂 */
  const shown = value === 'custom' && app === null ? 'system' : value

  /*
   * 选中一条：值项直接生效；「其他应用…」是**动作项**（`SLICER_CHOOSE`，不是真的档位）——
   * 走系统对话框挑一个，挑中 = 存下并切到它。取消（`null`）什么都不写：
   * 值没动过，弹层自己关，不需要"恢复"代码。
   */
  const pick = (raw: string) => {
    if (raw !== SLICER_CHOOSE) {
      onChange(raw as SlicerId)
      return
    }
    if (busy) return
    setBusy(true)
    setErr(null)
    void (async () => {
      try {
        const picked = await api.pickSlicerApp()
        if (picked === null) return
        setApp(picked)
        onChange('custom')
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
            disabled={busy}
            value={shown}
            options={[
              ...slicerOptionsOf(tr, app, systemApp),
              {
                value: SLICER_CHOOSE,
                label: tr('settings.slicer.other'),
                note: tr('settings.slicer.otherNote'),
              },
            ]}
            onChange={pick}
          />
        </div>
      </div>
      {/*
       * 选着「跟随系统默认」时，把它**在这台机器上指谁**摆在下拉下面：
       * 下拉合着的时候只看得到那四个字，光看名字认不出是哪个软件。
       * 问不出来就回落那档自己的说明（`systemSlicerLine`），**不编一个名字**。
       */}
      {shown === 'system' && <p className={o.fieldNote}>{systemSlicerLine(tr, systemApp)}</p>}
      {err !== null && (
        <p className={o.fieldError}>{tr('settings.slicer.pickFailed', { detail: err })}</p>
      )}
    </div>
  )
}
