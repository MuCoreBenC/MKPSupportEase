/*
 * 「打开模型」弹窗里那一行**模型版本**（2026-11-12）。
 *
 * # 为什么抽出来
 *
 * 校准页与首页各有一个「打开模型」入口，弹窗本身是两份（文案键不同），但版本这一行
 * 必须一模一样 —— 首页原来根本没有这一行，于是它永远只开原版。抽成一件之后
 * 两页说的是同一份清单（`calibVersions.ts`），不会再漂。
 *
 * # 为什么是下拉而不是平铺按钮
 *
 * 全部模型（校准模型 + 测试模型）平铺会把那一行撑成多行。下拉用共用件 `SelectField`
 * （与设置页、BBS 抽屉同一件）—— 本仓 2026-10-13 起就没有原生 `<select>` 了。
 *
 * 名字保持短（`多合一` / `Z · 改版` / `支撑测试模型`），说明走选项右侧的 `note`：
 * 触发器里是 `nowrap + ellipsis`，把「名字 — 长描述」拼进去会被截断且看不见全文。
 * 选项按 `group` 分组（校准模型 / 测试模型）—— 下拉里一眼分得清哪份是校准板、
 * 哪份是测试件（2026-12-24 作者：「得明确这个是校准模型…也是用那个下拉菜单，但是要用区分度」）。
 *
 * 骨架（标签列 + 控件）走 `modelOpen.module.css` —— 与下面「用哪个打开」那一行同源，
 * 两个下拉的左缘 / 右缘才对得齐。
 */

import { SelectField } from '../../components/field'
import { useT } from '../../i18n'
import { MODEL_GROUPS, type CalibVersion } from './calibVersions'
import o from './modelOpen.module.css'

export default function ModelVersionRow({
  versions,
  value,
  onChange,
}: {
  /** 可以不传：单版清单（长度 < 2）不出这一行 */
  versions?: readonly CalibVersion[]
  value: string
  onChange: (id: string) => void
}) {
  const tr = useT()
  /* 单版 / 没有版本清单都不出这一行 */
  if (versions === undefined || versions.length < 2) return null
  return (
    <div className={o.fieldRow}>
      <span className={o.fieldLabel}>{tr('calib.board.modelVersion')}</span>
      <div className={o.fieldControl}>
        <SelectField
          label={tr('calib.board.modelVersion')}
          value={value}
          options={versions.map((v) => ({
            value: v.id,
            label: tr(v.label),
            group: tr(MODEL_GROUPS[v.group]),
            ...(v.note === undefined ? {} : { note: tr(v.note) }),
            ...(v.deprecated ? { deprecated: true } : {}),
          }))}
          onChange={onChange}
        />
      </div>
    </div>
  )
}
