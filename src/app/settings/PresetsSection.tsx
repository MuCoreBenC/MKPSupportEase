/*
 * 设置页「预设」那一块：预设页怎么算 / 替不替用户做下一步的三格偏好。
 *   ① **下载之后自动使用**（出厂 = 开）—— 在云端点「下载」之后直接设为使用中
 *   ② **复制出来的那一份跟不跟云端更新**（出厂 = 关）
 *   ③ **使用之后自动复制后处理脚本**（出厂 = 开）—— 换了「使用中」那一份就把它的
 *      后处理命令抄进剪贴板
 *
 * 读写都走 `state/presetPrefs` 的唯一共享快照：状态页三行、预设页、参数页读同一份；
 * 还没读到 / 读失败时状态里是真的 loading / error（不猜初值、不冒充出厂），
 * 写入成功才更新快照并广播 `presetPrefsMutated()`。
 *
 * 组件单独一个文件是为了让 `PageSettings.tsx` 不至再长。
 */
import { useState } from 'react'

import { errorText } from '../../api'
import { useT, type StringKey } from '../../i18n'
import { setPresetPref, usePresetPref, type PresetPrefKey } from '../state/presetPrefs'
import { Switch } from '../../components/switch'
import { Tip } from '../../components/tooltip'
import { SectionHead } from './SectionHead'
import s from './PageSettings.module.css'

/**
 * 一行布尔开关：左标题 + 气泡说明，右圆钮。
 * 还没读回来时不画开关；读失败保留错误原文（不显示成"关"）。
 */
function BoolRow({
  label,
  note,
  prefKey,
}: {
  label: StringKey
  note: StringKey
  prefKey: PresetPrefKey
}) {
  const tr = useT()
  const pref = usePresetPref(prefKey)
  const [busy, setBusy] = useState(false)
  const [saveErr, setSaveErr] = useState<string | null>(null)

  const save = (next: boolean) => {
    if (busy) return
    setBusy(true)
    setSaveErr(null)
    void setPresetPref(prefKey, next).then(
      () => {
        setBusy(false)
      },
      (e: unknown) => {
        /* 写失败：快照保持盘上原值，这里只把原因说出来 */
        setSaveErr(errorText(e))
        setBusy(false)
      },
    )
  }

  return (
    <>
      <div className={`${s.field} ${s.fieldRow}`}>
        <div className={s.fieldText}>
          <div className={s.fieldTitle}>
            {tr(label)}
            <Tip text={tr(note)} />
          </div>
        </div>
        {pref.status === 'loading' ? (
          <p className={s.fieldNote}>{tr('common.loading')}</p>
        ) : pref.status === 'ready' ? (
          <Switch checked={pref.value} disabled={busy} ariaLabel={tr(label)} onChange={save} />
        ) : null}
      </div>

      {pref.status === 'error' && (
        <p className={`${s.note} ${s.noteBad}`}>
          {tr('settings.presets.readFailed', { detail: pref.detail })}
        </p>
      )}
      {saveErr !== null && (
        <p className={`${s.note} ${s.noteBad}`}>
          {tr('settings.presets.saveFailed', { detail: saveErr })}
        </p>
      )}
    </>
  )
}

export default function PresetsSection() {
  const tr = useT()

  return (
    <section className={s.section} aria-label={tr('settings.presets.title')}>
      <SectionHead
        icon="presets"
        title={tr('settings.presets.title')}
        desc={tr('settings.presets.desc')}
      />

      <BoolRow
        label="settings.presets.autoUse"
        note="settings.presets.autoUseNote"
        prefKey="autoUseAfterDownload"
      />
      <BoolRow
        label="settings.presets.copies"
        note="settings.presets.copiesNote"
        prefKey="copiesFollowCloud"
      />
      <BoolRow
        label="settings.presets.autoCopy"
        note="settings.presets.autoCopyNote"
        prefKey="autoCopyScript"
      />
    </section>
  )
}
