/*
 * 工艺页里的耗材参数对照（只在开发构建里由工具条开关打开）。
 *
 * 只读：数据来自 `materialReference.ts`，链接走 `api.openUrl` 在系统浏览器打开；
 * 打开失败用通知说明，不在这里改任何预设或写盘。
 */

import { api, errorText } from '../../api'
import { useT } from '../../i18n'
import { notify } from '../notify/notify'
import {
  MATERIAL_GENERAL_LINKS,
  MATERIAL_REFERENCE_ROWS,
  type MaterialLink,
} from './materialReference'
import s from './MaterialReferencePanel.module.css'

export default function MaterialReferencePanel() {
  const tr = useT()

  const open = async (link: MaterialLink) => {
    try {
      await api.openUrl(link.url)
    } catch (e) {
      notify({
        kind: 'bad',
        title: tr('bbs.material.openFailed'),
        text: errorText(e),
        ttl: 3200,
      })
    }
  }

  const linkButton = (link: MaterialLink, key: string) => (
    <button
      key={key}
      type="button"
      className={s.link}
      onClick={() => void open(link)}
    >
      {tr(link.label)}
    </button>
  )

  return (
    <div className={s.panel} data-material-panel="">
      <div className={s.head}>
        <h2 className={s.title}>{tr('bbs.material.title')}</h2>
        <p className={s.intro}>{tr('bbs.material.intro')}</p>
      </div>

      <div className={s.scroll}>
        <table className={s.table}>
          <colgroup>
            <col style={{ width: 84 }} />
            <col style={{ width: 168 }} />
            <col style={{ width: 104 }} />
            <col style={{ width: 168 }} />
            <col style={{ width: 128 }} />
            <col style={{ width: 152 }} />
            <col style={{ width: 72 }} />
            <col style={{ width: 104 }} />
            <col style={{ width: 158 }} />
          </colgroup>
          <thead>
            <tr className={s.headRow}>
              <th scope="col" className={s.nameCell}>{tr('bbs.material.col.name')}</th>
              <th scope="col">{tr('bbs.material.col.trait')}</th>
              <th scope="col">{tr('bbs.material.col.nozzle')}</th>
              <th scope="col">{tr('bbs.material.col.bed')}</th>
              <th scope="col">{tr('bbs.material.col.speed')}</th>
              <th scope="col">{tr('bbs.material.col.dry')}</th>
              <th scope="col">{tr('bbs.material.col.enclosure')}</th>
              <th scope="col">{tr('bbs.material.col.ams')}</th>
              <th scope="col">{tr('bbs.material.col.source')}</th>
            </tr>
          </thead>
          <tbody>
            {MATERIAL_REFERENCE_ROWS.map((row) => (
              <tr key={row.id} className={s.row}>
                <th scope="row" className={s.nameCell}>{tr(row.name)}</th>
                <td>{tr(row.trait)}</td>
                <td>{tr(row.nozzle)}</td>
                <td>{tr(row.bed)}</td>
                <td>{tr(row.speed)}</td>
                <td>{tr(row.dry)}</td>
                <td>{tr(row.enclosure)}</td>
                <td>{tr(row.ams)}</td>
                <td>
                  <span className={s.linkStack}>
                    {row.links.map((link, i) => linkButton(link, `${row.id}-${i}`))}
                  </span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <div className={s.sources}>
        <span className={s.sourcesTitle}>{tr('bbs.material.sourcesTitle')}</span>
        {MATERIAL_GENERAL_LINKS.map((link, i) => linkButton(link, `general-${i}`))}
      </div>
    </div>
  )
}
