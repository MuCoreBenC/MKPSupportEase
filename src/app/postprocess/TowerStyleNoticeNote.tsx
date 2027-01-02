/*
 * 多耗材擦料塔样式提醒说明页：搬用修改参数面板的字段行（名称 + Tooltip + 右侧控件），
 * 父字段 wiping.tower_style 的选项和子参数都来自运行时参数注册表；子参数随样式条件显示，
 * 也可以在这里一起改。改完仍写回当前本地预设并记入修改历史。
 */

import { useEffect, useMemo, useState } from 'react'
import { api } from '../../api'
import type { CatalogParamDef, RuntimeCatalog } from '../../api/contract'
import { useLocale, useT, type Locale } from '../../i18n'
import FieldControl from '../../components/field/FieldControl'
import type { FieldSchema } from '../../components/field'
import { Tip } from '../../components/tooltip'
import { localizeParamDef } from '../shared/dataLabel'
import { testCondition } from '../params/paramRegistry'
import s from './TowerStyleNoticeNote.module.css'

const TOWER_STYLE_KEY = 'wiping.tower_style'
const TOWER_CHILD_KEYS = [
  'wiping.tower_cross_random_start',
  'wiping.tower_wipe_enabled',
  'wiping.tower_speed_ramp',
]

interface NoteDef {
  key: string
  label: string
  desc: string
  field: FieldSchema
  showWhen?: CatalogParamDef['showWhen']
}

let defsCache: { locale: Locale; promise: Promise<Record<string, NoteDef>> } | null = null

function controlOf(rd: CatalogParamDef): FieldSchema['control'] {
  if (rd.uiComponent === 'gcode') return 'gcode'
  if (rd.uiComponent === 'switch') return 'switch'
  if (rd.uiComponent === 'segmented' || rd.uiComponent === 'select') return 'choice'
  if (rd.uiComponent === 'number') return 'number'
  return 'text'
}

function buildDef(rd: CatalogParamDef, locale: Locale): NoteDef {
  const raw = {
    label: rd.label,
    labelEn: rd.labelEn,
    labelJa: rd.labelJa,
    labelTw: rd.labelTw,
    desc: rd.desc,
    descEn: rd.descEn,
    descJa: rd.descJa,
    descTw: rd.descTw,
    unit: rd.unit,
    field: {
      key: rd.key,
      label: rd.label,
      desc: rd.desc,
      unit: rd.unit,
      control: controlOf(rd),
      choices: rd.choices?.map((c) => ({
        value: c.value,
        label: c.label,
        labelEn: c.labelEn,
        labelJa: c.labelJa,
        labelTw: c.labelTw,
        deprecated: c.deprecated === true ? true : undefined,
      })),
    },
  }
  const loc = localizeParamDef(raw, locale)
  return {
    key: rd.key,
    label: loc.label,
    desc: loc.desc,
    field: loc.field,
    showWhen: rd.showWhen,
  }
}

function loadTowerDefs(locale: Locale): Promise<Record<string, NoteDef>> {
  if (defsCache !== null && defsCache.locale === locale) return defsCache.promise
  const promise = api.getRuntimeCatalog().then((world: RuntimeCatalog) => {
    const byKey = new Map(world.registry.params.map((p) => [p.key, p]))
    const out: Record<string, NoteDef> = {}
    for (const key of [TOWER_STYLE_KEY, ...TOWER_CHILD_KEYS]) {
      const rd = byKey.get(key)
      if (rd !== undefined) out[key] = buildDef(rd, locale)
    }
    return out
  })
  defsCache = { locale, promise }
  return promise
}

interface Props {
  values: Record<string, string>
  dirty: boolean
  savingKey: string | null
  /** 已点强制继续 / 已提交答复：控件立即变虚线禁用，防止钩子清问句前继续改 */
  disabled?: boolean
  error: string | null
  onChange?: (key: string, next: string, label: string) => void
}

export default function TowerStyleNoticeNote({
  values,
  dirty,
  savingKey,
  disabled: disabledProp = false,
  error,
  onChange,
}: Props) {
  const tr = useT()
  const locale = useLocale()
  const [defs, setDefs] = useState<Record<string, NoteDef> | null>(null)

  useEffect(() => {
    let alive = true
    void loadTowerDefs(locale)
      .then((d) => {
        if (alive) setDefs(d)
      })
      .catch(() => {
        if (alive) setDefs({})
      })
    return () => {
      alive = false
    }
  }, [locale])

  const fallbackParent = useMemo<NoteDef>(
    () => ({
      key: TOWER_STYLE_KEY,
      label: tr('postproc.tower.styleParamLabel'),
      desc: '',
      field: {
        key: TOWER_STYLE_KEY,
        label: tr('postproc.tower.styleParamLabel'),
        desc: '',
        control: 'choice',
        choices: [
          { value: 'cross', label: tr('postproc.tower.styleCross') },
          { value: 'slicer', label: tr('postproc.tower.styleSlicer') },
        ],
      },
    }),
    [tr],
  )

  const parent = defs?.[TOWER_STYLE_KEY] ?? fallbackParent
  const children = defs === null
    ? []
    : TOWER_CHILD_KEYS
        .map((key) => defs[key])
        .filter((d): d is NoteDef => d !== undefined)
        .filter((d) => {
          if (d.showWhen === undefined) return true
          return testCondition(d.showWhen.op, values[d.showWhen.key] ?? '', d.showWhen.value)
        })
  const rows = [parent, ...children]
  const disabled = disabledProp === true || savingKey !== null || onChange === undefined

  return (
    <div className={s.note}>
      <div className={s.paramList}>
        {rows.map((row, index) => (
          <div className={index === 0 ? s.row : `${s.row} ${s.rowChild}`} key={row.key}>
            <span className={s.left}>
              <span className={s.head}>
                <span className={s.label}>{row.label}</span>
                <Tip text={row.desc || tr('params.rowTitle')} decorative />
              </span>
              {(savingKey === row.key || (savingKey === '*' && index === 0)) && (
                <span className={s.saving}>{tr('postproc.tower.saving')}</span>
              )}
            </span>
            <span className={s.right}>
              <FieldControl
                field={row.field}
                raw={values[row.key] ?? ''}
                form="row"
                disabled={disabled}
                onChange={(next) => onChange?.(row.key, next, row.label)}
              />
            </span>
          </div>
        ))}
      </div>
      <p className={s.hint}>{dirty ? tr('postproc.tower.switchedHint') : ''}</p>
      {error !== null && error !== '' && (
        <p className={s.error} role="alert">{error}</p>
      )}
    </div>
  )
}
