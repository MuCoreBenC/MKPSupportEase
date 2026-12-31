/*
 * 教程「方案 / 小节 / 参数项」编辑器（工艺页多方案表）。
 *
 * 一个教程可以用 profiles 描述多套参数表（如 0.2 喷嘴 / 0.4 喷嘴 两个下拉选项），
 * 每个方案下同时展开多个小节（如 混合树 / 普通支撑），每个小节是若干「要改的项」。
 * 这里只改草稿；保存仍由 TutorialsPage 的 usePageActions('tutorials') 整份写回。
 */

import { useState } from 'react'

import type { Tutorial, TutorialItem, TutorialProfile, TutorialSection } from '../api'
import c from '../c14.module.css'
import SelectField from '../c14/field/SelectField'
import s from './TutorialsPage.module.css'

export type EditorLang = 'zh' | 'tw' | 'ja' | 'en'
const SUFFIX: Record<EditorLang, string> = { zh: '', tw: 'Tw', ja: 'Ja', en: 'En' }

function getText(obj: object, base: string, lang: EditorLang): string {
  const v = (obj as Record<string, unknown>)[base + SUFFIX[lang]]
  return typeof v === 'string' ? v : ''
}

function withText<T extends object>(obj: T, base: string, lang: EditorLang, value: string): T {
  const key = base + SUFFIX[lang]
  const next = { ...obj } as Record<string, unknown>
  if (lang !== 'zh' && value.trim() === '') delete next[key]
  else next[key] = value
  return next as T
}

function move<T>(arr: T[], i: number, dir: -1 | 1): T[] {
  const j = i + dir
  if (j < 0 || j >= arr.length) return arr
  const next = [...arr]
  ;[next[i], next[j]] = [next[j]!, next[i]!]
  return next
}

function uniqueId(base: string, taken: string[]): string {
  const used = new Set(taken.map((x) => x.toLowerCase()))
  if (!used.has(base.toLowerCase())) return base
  let n = 2
  while (used.has(`${base}-${n}`.toLowerCase())) n += 1
  return `${base}-${n}`
}

function clamp(i: number, len: number): number {
  return len <= 0 ? 0 : Math.min(Math.max(0, i), len - 1)
}

export default function TutorialProfilesEditor({
  tutorial,
  lang,
  patch,
}: {
  tutorial: Tutorial
  lang: EditorLang
  patch: (fn: (t: Tutorial) => Tutorial) => void
}) {
  const [pi, setPi] = useState(0)
  const [si, setSi] = useState(0)
  const profiles = tutorial.profiles ?? []
  const pIdx = clamp(pi, profiles.length)
  const prof: TutorialProfile | undefined = profiles[pIdx]
  const sections = prof?.sections ?? []
  const sIdx = clamp(si, sections.length)
  const sec: TutorialSection | undefined = sections[sIdx]
  const items = sec?.items ?? []

  const updateProfiles = (fn: (list: TutorialProfile[]) => TutorialProfile[]) => {
    patch((t) => ({ ...t, profiles: fn(t.profiles ?? []) }))
  }
  const patchProfile = (fn: (p: TutorialProfile) => TutorialProfile) => {
    if (prof === undefined) return
    updateProfiles((list) => list.map((p, i) => (i === pIdx ? fn(p) : p)))
  }
  const patchSection = (fn: (sc: TutorialSection) => TutorialSection) => {
    if (prof === undefined || sec === undefined) return
    patchProfile((p) => ({
      ...p,
      sections: p.sections.map((sc, j) => (j === sIdx ? fn(sc) : sc)),
    }))
  }
  const patchItems = (fn: (list: TutorialItem[]) => TutorialItem[]) => {
    patchSection((sc) => ({ ...sc, items: fn(sc.items) }))
  }

  const addProfile = () => {
    const n = profiles.length + 1
    const id = uniqueId(`profile-${n}`, profiles.map((x) => x.id))
    updateProfiles((list) => [
      ...list,
      {
        id,
        label: `方案 ${n}`,
        sections: [{ id: 'section-1', label: '小节 1', items: [] }],
      },
    ])
    setPi(profiles.length)
    setSi(0)
  }
  const delProfile = () => {
    if (prof === undefined) return
    updateProfiles((list) => list.filter((_, i) => i !== pIdx))
    setPi(clamp(pIdx - 1, profiles.length - 1))
    setSi(0)
  }
  const addSection = () => {
    if (prof === undefined) return
    const n = sections.length + 1
    const id = uniqueId(`section-${n}`, sections.map((x) => x.id))
    patchProfile((p) => ({
      ...p,
      sections: [...p.sections, { id, label: `小节 ${n}`, items: [] }],
    }))
    setSi(sections.length)
  }
  const delSection = () => {
    if (prof === undefined || sec === undefined) return
    patchProfile((p) => ({ ...p, sections: p.sections.filter((_, j) => j !== sIdx) }))
    setSi(clamp(sIdx - 1, sections.length - 1))
  }
  const addItem = () => {
    patchItems((list) => [
      ...list,
      { key: '', kind: 'text', visible: true, label: '', value: '' },
    ])
  }

  return (
    <section className={s.card}>
      <header className={s.cardHead}>
        <h2 className={s.cardTitle}>方案与要改的项</h2>
        <span className={s.count}>
          {profiles.length} 方案 · {sections.length} 小节 · {items.length} 项
        </span>
      </header>
      <p className={s.langHint}>
        方案 = 客户端顶部下拉选项（如 0.2 喷嘴 / 0.4 喷嘴）；每个方案下同时展开多个小节（混合树 / 普通支撑）。
        勾上「显示」客户端才显示这一项；顺序就是表里从上到下的顺序；四语留空回落简体中文。
      </p>
      {profiles.length > 0 && (
        <label
          className={s.visWrap}
          title="勾上=客户端顶部显示「喷嘴」下拉这一行；取消=这一项不显示，直接按第一个方案展开参数表"
        >
          <input
            type="checkbox"
            className={s.visChk}
            checked={tutorial.profilesVisible !== false}
            onChange={(e) => {
              const on = e.currentTarget.checked
              patch((t) => {
                if (on) {
                  const next = { ...t }
                  delete next.profilesVisible
                  return next
                }
                return { ...t, profilesVisible: false }
              })
            }}
          />
          <span>显示顶部「喷嘴」选择</span>
        </label>
      )}

      {profiles.length === 0 ? (
        <p className={s.langHint}>还没有方案（简单教程不需要这一节）。</p>
      ) : (
        <>
          <div className={s.barRow}>
            <span className={c.dimSrc}>方案</span>
            <span className={s.barSel}>
              <SelectField
                label="方案"
                size="sm"
                value={String(pIdx)}
                options={profiles.map((pr, i) => ({
                  value: String(i),
                  label: pr.label || pr.id,
                }))}
                onChange={(v) => {
                  setPi(Number(v))
                  setSi(0)
                }}
              />
            </span>
            <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={addProfile}>
              ＋ 新建方案
            </button>
            <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={delProfile}>
              删除方案
            </button>
          </div>
          {prof !== undefined && (
            <div className={s.barRow}>
              <input
                className={`${s.inpSm} ${s.barId}`}
                value={prof.id}
                placeholder="方案 id（如 0.2）"
                onChange={(e) => {
                  const v = e.currentTarget.value
                  patchProfile((p) => ({ ...p, id: v }))
                }}
              />
              <input
                className={s.inp}
                value={getText(prof, 'label', lang)}
                placeholder={lang === 'zh' ? '方案名（如 0.2 喷嘴）' : '留空回落中文'}
                onChange={(e) => {
                  const v = e.currentTarget.value
                  patchProfile((p) => withText(p, 'label', lang, v))
                }}
              />
            </div>
          )}

          {prof !== undefined && (
            <>
              <div className={s.barRow}>
                <span className={c.dimSrc}>小节</span>
                <span className={s.barSel}>
                  <SelectField
                    label="小节"
                    size="sm"
                    value={String(sIdx)}
                    options={sections.map((sc, i) => ({
                      value: String(i),
                      label: sc.label || sc.id,
                    }))}
                    onChange={(v) => setSi(Number(v))}
                  />
                </span>
                <button
                  type="button"
                  className={`${c.btn} ${c.btnSm}`}
                  disabled={sections.length === 0}
                  onClick={addSection}
                >
                  ＋ 新建小节
                </button>
                <button
                  type="button"
                  className={`${c.btn} ${c.btnSm}`}
                  disabled={sec === undefined}
                  onClick={delSection}
                >
                  删除小节
                </button>
              </div>
              {sec !== undefined && (
                <div className={s.barRow}>
                  <input
                    className={`${s.inpSm} ${s.barId}`}
                    value={sec.id}
                    placeholder="小节 id（如 hybrid-tree）"
                    onChange={(e) => {
                      const v = e.currentTarget.value
                      patchSection((sc) => ({ ...sc, id: v }))
                    }}
                  />
                  <input
                    className={s.inp}
                    value={getText(sec, 'label', lang)}
                    placeholder={lang === 'zh' ? '小节名（如 混合树）' : '留空回落中文'}
                    onChange={(e) => {
                      const v = e.currentTarget.value
                      patchSection((sc) => withText(sc, 'label', lang, v))
                    }}
                  />
                </div>
              )}
            </>
          )}

          {sec !== undefined && (
            <>
              <div className={s.rows}>
                {items.map((it, i) => {
                  const isCheck = it.kind === 'check'
                  return (
                    <div key={i} className={s.stepRow}>
                      <label className={s.visWrap} title="勾上=客户端显示这一项；取消=隐藏">
                        <input
                          type="checkbox"
                          className={s.visChk}
                          checked={it.visible !== false}
                          onChange={(e) => {
                            const on = e.currentTarget.checked
                            patchItems((list) =>
                              list.map((x, j) => (j === i ? { ...x, visible: on } : x)),
                            )
                          }}
                        />
                        <span>显示</span>
                      </label>
                      <span className={`${s.rowNo} ${c.tnum}`}>{i + 1}</span>
                      <div className={s.itemFields}>
                        <div className={s.itemLine}>
                          <input
                            className={s.inpSm}
                            value={it.key}
                            placeholder="字段 key（如 support_style）"
                            onChange={(e) => {
                              const v = e.currentTarget.value
                              patchItems((list) =>
                                list.map((x, j) => (j === i ? { ...x, key: v } : x)),
                              )
                            }}
                          />
                          <SelectField
                            label="渲染类型"
                            size="sm"
                            value={it.kind === 'check' ? 'check' : 'text'}
                            options={[
                              { value: 'text', label: '文字值' },
                              { value: 'check', label: '复选框' },
                            ]}
                            onChange={(v) =>
                              patchItems((list) =>
                                list.map((x, j) => (j === i ? { ...x, kind: v } : x)),
                              )
                            }
                          />
                        </div>
                        <div className={s.pageLine}>
                          <input
                            className={s.inp}
                            value={getText(it, 'label', lang)}
                            placeholder={lang === 'zh' ? '参数名' : '留空回落中文'}
                            onChange={(e) => {
                              const v = e.currentTarget.value
                              patchItems((list) =>
                                list.map((x, j) => (j === i ? withText(x, 'label', lang, v) : x)),
                              )
                            }}
                          />
                          <input
                            className={s.inp}
                            value={getText(it, 'value', lang)}
                            disabled={isCheck}
                            placeholder={
                              isCheck ? '复选框不需要值' : lang === 'zh' ? '改成什么' : '留空回落中文'
                            }
                            onChange={(e) => {
                              const v = e.currentTarget.value
                              patchItems((list) =>
                                list.map((x, j) => (j === i ? withText(x, 'value', lang, v) : x)),
                              )
                            }}
                          />
                        </div>
                        <input
                          className={s.inpSm}
                          value={getText(it, 'hint', lang)}
                          placeholder={lang === 'zh' ? '可选小字备注' : '留空回落中文'}
                          onChange={(e) => {
                            const v = e.currentTarget.value
                            patchItems((list) =>
                              list.map((x, j) => (j === i ? withText(x, 'hint', lang, v) : x)),
                            )
                          }}
                        />
                      </div>
                      <div className={s.rowOps}>
                        <button
                          type="button"
                          className={s.iconBtn}
                          title="上移"
                          disabled={i === 0}
                          onClick={() => patchItems((list) => move(list, i, -1))}
                        >
                          ↑
                        </button>
                        <button
                          type="button"
                          className={s.iconBtn}
                          title="下移"
                          disabled={i === items.length - 1}
                          onClick={() => patchItems((list) => move(list, i, 1))}
                        >
                          ↓
                        </button>
                        <button
                          type="button"
                          className={s.iconBtn}
                          title="删除这一项"
                          onClick={() => patchItems((list) => list.filter((_, j) => j !== i))}
                        >
                          ✕
                        </button>
                      </div>
                    </div>
                  )
                })}
              </div>
              <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={addItem}>
                ＋ 添加一项
              </button>
            </>
          )}
        </>
      )}
      {profiles.length === 0 && (
        <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={addProfile}>
          ＋ 新建方案
        </button>
      )}
    </section>
  )
}
