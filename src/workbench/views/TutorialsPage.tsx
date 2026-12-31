/*
 * 「图片教程」页：模态框图片教程（`presets/tutorials.toml`）的编辑台。
 *
 * 一条教程 = 一扇客户端弹窗（`TutorialModal`）：
 *   标题 / 开头一句 / 编号步骤（可选小字）/ 结尾补充 / 有序图片页（每页：图 + 说明 + 可选对应步骤）。
 * 文案四语言分别维护（中文打底 + `*Tw` / `*Ja` / `*En`，留空回落中文）；语言页签切换全页字段。
 *
 * 保存：页头那一槽由 `usePageActions('tutorials', …)` 接管，一次保存整份写回源文件
 * （`wb_tutorials_write` 直接写仓库真源）；本地草稿按字段修改，未保存时页头显示有改动。
 * 每页卡片上可一键跳标注台（`onGoto('annotate', { key: assetId })`）。
 */

import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'

import {
  assetUrl,
  isAppError,
  wb,
  type AssetView,
  type Tutorial,
} from '../api'
import { assetsBus } from '../assetsBus'
import { tutorialsBus } from '../tutorialsBus'
import { usePageActions } from '../pageActions'
import { toasts } from '../c14/toast'
import ModalC14 from '../c14/ModalC14'
import type { GotoFocus } from '../c14/types'
import c from '../c14.module.css'
import SelectField from '../c14/field/SelectField'
import s from './TutorialsPage.module.css'
import TutorialPreviewModal from './TutorialPreviewModal'
import TutorialProfilesEditor from './TutorialProfilesEditor'

interface Props {
  onGoto: (view: string, focus?: GotoFocus) => void
}

type Lang = 'zh' | 'tw' | 'ja' | 'en'
const LANGS: { id: Lang; label: string }[] = [
  { id: 'zh', label: '简体中文' },
  { id: 'tw', label: '繁體中文' },
  { id: 'ja', label: '日本語' },
  { id: 'en', label: 'English' },
]
const SUFFIX: Record<Lang, string> = { zh: '', tw: 'Tw', ja: 'Ja', en: 'En' }
const PLATFORMS: { value: string; label: string }[] = [
  { value: '', label: '所有平台' },
  { value: 'macos', label: '仅 macOS' },
  { value: 'windows', label: '仅 Windows' },
]

const cloneTutorials = (list: Tutorial[]): Tutorial[] =>
  JSON.parse(JSON.stringify(list)) as Tutorial[]

function getText(obj: object, base: string, lang: Lang): string {
  const v = (obj as Record<string, unknown>)[base + SUFFIX[lang]]
  return typeof v === 'string' ? v : ''
}

function withText<T extends object>(obj: T, base: string, lang: Lang, value: string): T {
  const key = base + SUFFIX[lang]
  const next = { ...obj } as Record<string, unknown>
  const isEmpty = value.trim() === ''
  if ((lang === 'zh' && base === 'note' && isEmpty) || (lang !== 'zh' && isEmpty)) {
    delete next[key]
  } else {
    next[key] = value
  }
  return next as T
}

function sigOf(tutorials: Tutorial[] | null): string {
  return JSON.stringify(tutorials ?? [])
}

export default function TutorialsPage({ onGoto }: Props) {
  const [baseline, setBaseline] = useState<Tutorial[] | null>(null)
  const [drafts, setDrafts] = useState<Tutorial[] | null>(null)
  const [assets, setAssets] = useState<AssetView[] | null>(null)
  const [sel, setSel] = useState(0)
  const [lang, setLang] = useState<Lang>('zh')
  const [path, setPath] = useState('presets/tutorials.toml')
  const [saving, setSaving] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const [delOpen, setDelOpen] = useState(false)
  /** 客户端效果预览开着没（当前草稿 + 当前语言） */
  const [previewOpen, setPreviewOpen] = useState(false)

  const assetsRev = useSyncExternalStore(assetsBus.subscribe, assetsBus.get)
  const tutorialsRev = useSyncExternalStore(tutorialsBus.subscribe, tutorialsBus.get)
  const dirty = baseline !== null && drafts !== null && sigOf(baseline) !== sigOf(drafts)
  const dirtyRef = useRef(dirty)
  useEffect(() => {
    dirtyRef.current = dirty
  })

  const loadTutorials = useCallback(() => {
    void wb
      .tutorialsRead()
      .then((v) => {
        if (dirtyRef.current) return
        setPath(v.path)
        setBaseline(cloneTutorials(v.tutorials))
        setDrafts(cloneTutorials(v.tutorials))
        setSel((i) => Math.min(i, Math.max(0, v.tutorials.length - 1)))
        setErr(null)
      })
      .catch((e: unknown) => setErr(isAppError(e) ? e.message : String(e)))
  }, [])

  useEffect(loadTutorials, [loadTutorials, tutorialsRev])

  useEffect(() => {
    void wb
      .assets(null, null, null, null, null, null, null, null)
      .then((l) => setAssets(l.assets.filter((a) => a.kind === 'guide')))
      .catch((e: unknown) => setErr(isAppError(e) ? e.message : String(e)))
  }, [assetsRev])

  const guideAssets = useMemo(() => (assets ?? []).filter((a) => a.kind === 'guide'), [assets])
  const assetById = useMemo(() => new Map(guideAssets.map((a) => [a.id, a])), [guideAssets])
  const cur = drafts !== null && drafts.length > 0 ? drafts[Math.min(sel, drafts.length - 1)] : null

  const patchCur = useCallback(
    (fn: (t: Tutorial) => Tutorial) => {
      setDrafts((list) => (list === null ? list : list.map((t, i) => (i === sel ? fn(t) : t))))
    },
    [sel],
  )

  const save = useCallback(() => {
    if (drafts === null || saving) return
    setSaving(true)
    setErr(null)
    void wb
      .tutorialsWrite(drafts)
      .then((v) => {
        setPath(v.path)
        setBaseline(cloneTutorials(v.tutorials))
        setDrafts(cloneTutorials(v.tutorials))
        tutorialsBus.bump()
        toasts.push(`已写进仓库：${v.path}`)
      })
      .catch((e: unknown) => {
        const msg = isAppError(e) ? e.message : String(e)
        setErr(msg)
        toasts.push(`写不进仓库：${msg}`)
      })
      .finally(() => setSaving(false))
  }, [drafts, saving])

  const discard = useCallback(() => {
    if (baseline === null) return
    setDrafts(cloneTutorials(baseline))
    setErr(null)
    toasts.push('已放弃改动。')
  }, [baseline])

  usePageActions('tutorials', {
    dirtyLabel: '有改动没写进仓库',
    savedLabel: '已写进仓库',
    dirty,
    busy: saving,
    savingLabel: '写入中…',
    canSave: dirty && !saving && drafts !== null,
    canDiscard: dirty && !saving,
    dirtyTitle: dirty ? `教程还有改动没写进仓库（${path}）` : `与仓库里那份一致（${path}）`,
    saveTitle: '整份写回 presets/tutorials.toml。',
    discardTitle: '退回打开时的样子。',
    save,
    discard,
  })

  const addTutorial = (): void => {
    setDrafts((list) => {
      const arr = list === null ? [] : cloneTutorials(list)
      const used = new Set(arr.map((t) => t.id.toLowerCase()))
      let n = arr.length + 1
      let id = `tutorial-${n}`
      while (used.has(id)) {
        n += 1
        id = `tutorial-${n}`
      }
      arr.push({
        id,
        name: `新教程 ${n}`,
        title: `新教程 ${n}`,
        lead: '',
        steps: [{ text: '' }],
        pages: [],
      })
      setSel(arr.length - 1)
      return arr
    })
  }

  const move = <T,>(arr: T[], i: number, dir: -1 | 1): T[] => {
    const j = i + dir
    if (j < 0 || j >= arr.length) return arr
    const next = [...arr]
    ;[next[i], next[j]] = [next[j]!, next[i]!]
    return next
  }

  const stepOptionLabel = (t: Tutorial, idx: number): string => {
    const text = t.steps[idx]?.text ?? ''
    return `第 ${idx + 1} 步 · ${text.length > 16 ? `${text.slice(0, 16)}…` : text}`
  }

  return (
    <div className={s.page}>
      <div className={s.pageHead}>
        <p className={s.intro}>
          模态框图片教程：客户端 <b>TutorialModal</b> 的标题、步骤、补充与每页图都在
          <code> presets/tutorials.toml</code>。英 / 日 / 繁體三册留空时回落简体中文。
        </p>
        <button
          type="button"
          className={`${c.btn} ${c.btnSm}`}
          disabled={cur === null}
          onClick={() => setPreviewOpen(true)}
          title="看客户端 TutorialModal 最终长什么样（当前草稿 + 当前语言）"
        >
          预览
        </button>
      </div>
      {err !== null && (
        <p className={s.err} role="alert">
          {err}
        </p>
      )}
      {drafts === null ? (
        <p className={s.empty}>正在读 {path}…</p>
      ) : (
        <div className={s.cols}>
          <aside className={s.list} aria-label="教程列表">
            {drafts.map((t, i) => (
              <button
                key={t.id}
                type="button"
                className={s.item}
                data-on={i === sel ? 'yes' : 'no'}
                onClick={() => setSel(i)}
              >
                <span className={`${s.itemNo} ${c.tnum}`}>{i + 1}</span>
                <span className={s.itemText}>
                  <span className={s.itemName}>{t.name || t.id}</span>
                  <span className={s.itemMeta}>
                    {t.id} · {t.steps.length} 步 · {t.pages.length} 页
                    {(t.profiles?.length ?? 0) > 0 ? ` · ${t.profiles?.length} 方案` : ''}
                  </span>
                </span>
              </button>
            ))}
            <button type="button" className={`${s.addBtn} ${c.btn} ${c.btnSm}`} onClick={addTutorial}>
              ＋ 新建教程
            </button>
          </aside>

          <main className={s.editor}>
            {cur === null || drafts.length === 0 ? (
              <p className={s.empty}>还没有教程，点左边「新建教程」。</p>
            ) : (
              <>
                <section className={s.card}>
                  <header className={s.cardHead}>
                    <h2 className={s.cardTitle}>教程信息</h2>
                    <button
                      type="button"
                      className={`${s.dangerBtn} ${c.btn} ${c.btnSm}`}
                      onClick={() => setDelOpen(true)}
                    >
                      删除教程
                    </button>
                  </header>
                  <div className={s.grid2}>
                    <label className={s.field}>
                      <span className={s.label}>id（客户端按它取）</span>
                      <input
                        className={s.inp}
                        value={cur.id}
                        onChange={(e) =>
                          patchCur((t) => ({ ...t, id: e.currentTarget.value }))
                        }
                      />
                    </label>
                    <label className={s.field}>
                      <span className={s.label}>工作台显示名</span>
                      <input
                        className={s.inp}
                        value={cur.name}
                        onChange={(e) =>
                          patchCur((t) => ({ ...t, name: e.currentTarget.value }))
                        }
                      />
                    </label>
                    <div className={s.field}>
                      <span className={s.label}>平台（只在对应平台露图）</span>
                      <SelectField
                        label="平台"
                        value={cur.platform ?? ''}
                        options={PLATFORMS}
                        onChange={(v) =>
                          patchCur((t) => {
                            const next = { ...t }
                            if (v === '') delete next.platform
                            else next.platform = v
                            return next
                          })
                        }
                      />
                    </div>
                  </div>
                </section>

                <section className={s.card}>
                  <header className={s.cardHead}>
                    <h2 className={s.cardTitle}>文案</h2>
                    <div className={s.langTabs} role="tablist" aria-label="编辑语言">
                      {LANGS.map((l) => (
                        <button
                          key={l.id}
                          type="button"
                          role="tab"
                          aria-selected={lang === l.id}
                          className={s.langTab}
                          data-on={lang === l.id ? 'yes' : 'no'}
                          onClick={() => setLang(l.id)}
                        >
                          {l.label}
                        </button>
                      ))}
                    </div>
                  </header>
                  {lang !== 'zh' && (
                    <p className={s.langHint}>当前编辑 {LANGS.find((l) => l.id === lang)?.label}；留空则回落简体中文。</p>
                  )}
                  <label className={s.field}>
                    <span className={s.label}>弹窗标题</span>
                    <input
                      className={s.inp}
                      value={getText(cur, 'title', lang)}
                      placeholder={lang === 'zh' ? '弹窗标题' : '留空回落中文'}
                      onChange={(e) =>
                        patchCur((t) => withText(t, 'title', lang, e.currentTarget.value))
                      }
                    />
                  </label>
                  <label className={s.field}>
                    <span className={s.label}>开头一句</span>
                    <textarea
                      className={s.ta}
                      rows={2}
                      value={getText(cur, 'lead', lang)}
                      placeholder={lang === 'zh' ? '标题下面那一句说明' : '留空回落中文'}
                      onChange={(e) =>
                        patchCur((t) => withText(t, 'lead', lang, e.currentTarget.value))
                      }
                    />
                  </label>
                  <label className={s.field}>
                    <span className={s.label}>结尾补充 / 工艺页说明（可选，可换行）</span>
                    <textarea
                      className={s.ta}
                      rows={3}
                      value={getText(cur, 'note', lang)}
                      placeholder={lang === 'zh' ? '步骤之后的一句补充；工艺页可按回车分段' : '留空回落中文'}
                      onChange={(e) =>
                        patchCur((t) => withText(t, 'note', lang, e.currentTarget.value))
                      }
                    />
                  </label>
                </section>

                <section className={s.card}>
                  <header className={s.cardHead}>
                    <h2 className={s.cardTitle}>步骤</h2>
                    <span className={s.count}>{cur.steps.length} 步</span>
                  </header>
                  <div className={s.rows}>
                    {cur.steps.map((step, i) => (
                      <div key={i} className={s.stepRow}>
                        <span className={`${s.rowNo} ${c.tnum}`}>{i + 1}</span>
                        <div className={s.stepFields}>
                          <input
                            className={s.inp}
                            value={getText(step, 'text', lang)}
                            placeholder={lang === 'zh' ? '这一步说什么' : '留空回落中文'}
                            onChange={(e) =>
                              patchCur((t) => ({
                                ...t,
                                steps: t.steps.map((x, j) =>
                                  j === i ? withText(x, 'text', lang, e.currentTarget.value) : x,
                                ),
                              }))
                            }
                          />
                          <input
                            className={s.inpSm}
                            value={getText(step, 'note', lang)}
                            placeholder={lang === 'zh' ? '可选小字（普通模式看不到这一项）' : '留空回落中文'}
                            onChange={(e) =>
                              patchCur((t) => ({
                                ...t,
                                steps: t.steps.map((x, j) =>
                                  j === i ? withText(x, 'note', lang, e.currentTarget.value) : x,
                                ),
                              }))
                            }
                          />
                        </div>
                        <div className={s.rowOps}>
                          <button
                            type="button"
                            className={s.iconBtn}
                            title="上移"
                            disabled={i === 0}
                            onClick={() =>
                              patchCur((t) => ({ ...t, steps: move(t.steps, i, -1) }))
                            }
                          >
                            ↑
                          </button>
                          <button
                            type="button"
                            className={s.iconBtn}
                            title="下移"
                            disabled={i === cur.steps.length - 1}
                            onClick={() =>
                              patchCur((t) => ({ ...t, steps: move(t.steps, i, 1) }))
                            }
                          >
                            ↓
                          </button>
                          <button
                            type="button"
                            className={s.iconBtn}
                            title="删除这一步"
                            onClick={() =>
                              patchCur((t) => {
                                const steps = t.steps.filter((_, j) => j !== i)
                                return {
                                  ...t,
                                  steps,
                                  /* 页里绑定的步号跟着重排：删掉的那步清掉，后面那几步往前挪 */
                                  pages: t.pages.map((p) => {
                                    const n = p.step
                                    if (n === undefined) return p
                                    if (n === i + 1) return { ...p, step: undefined }
                                    return n > i + 1 ? { ...p, step: n - 1 } : p
                                  }),
                                }
                              })
                            }
                          >
                            ✕
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                  <button
                    type="button"
                    className={`${c.btn} ${c.btnSm}`}
                    onClick={() =>
                      patchCur((t) => ({ ...t, steps: [...t.steps, { text: '' }] }))
                    }
                  >
                    ＋ 添加步骤
                  </button>
                </section>

                <TutorialProfilesEditor key={cur.id} tutorial={cur} lang={lang} patch={patchCur} />

                <section className={s.card}>
                  <header className={s.cardHead}>
                    <h2 className={s.cardTitle}>图片页</h2>
                    <span className={s.count}>{cur.pages.length} 页</span>
                  </header>
                  <div className={s.rows}>
                    {cur.pages.map((page, i) => {
                      const asset = assetById.get(page.asset)
                      return (
                        <div key={`${page.asset}-${i}`} className={s.pageRow}>
                          <span className={`${s.rowNo} ${c.tnum}`}>{i + 1}</span>
                          <span className={s.thumb}>
                            {asset !== undefined ? (
                              <img src={assetUrl(asset.url)} alt="" loading="lazy" draggable={false} />
                            ) : (
                              <span className={s.thumbMiss}>缺图</span>
                            )}
                          </span>
                          <div className={s.pageFields}>
                            <div className={s.pageLine}>
                              <SelectField
                                label="图片资产"
                                size="sm"
                                value={page.asset}
                                options={[
                                  ...(!assetById.has(page.asset)
                                    ? [{ value: page.asset, label: `${page.asset}（台账里找不到）` }]
                                    : []),
                                  ...guideAssets.map((a) => ({
                                    value: a.id,
                                    label: `${a.display}（${a.id}）`,
                                  })),
                                ]}
                                onChange={(v) =>
                                  patchCur((t) => ({
                                    ...t,
                                    pages: t.pages.map((p, j) =>
                                      j === i ? { ...p, asset: v } : p,
                                    ),
                                  }))
                                }
                              />
                              <SelectField
                                label="对应步骤"
                                size="sm"
                                value={page.step === undefined ? '' : String(page.step)}
                                options={[
                                  { value: '', label: '无对应步骤' },
                                  ...cur.steps.map((_, si) => ({
                                    value: String(si + 1),
                                    label: stepOptionLabel(cur, si),
                                  })),
                                ]}
                                onChange={(v) =>
                                  patchCur((t) => ({
                                    ...t,
                                    pages: t.pages.map((p, j) =>
                                      j === i
                                        ? { ...p, ...(v === '' ? { step: undefined } : { step: Number(v) }) }
                                        : p,
                                    ),
                                  }))
                                }
                              />
                              <SelectField
                                label="图片平台"
                                size="sm"
                                value={page.platform ?? ''}
                                options={[
                                  { value: '', label: '跟随教程' },
                                  { value: 'macos', label: '仅 macOS' },
                                  { value: 'windows', label: '仅 Windows' },
                                ]}
                                onChange={(v) =>
                                  patchCur((t) => ({
                                    ...t,
                                    pages: t.pages.map((p, j) => {
                                      if (j !== i) return p
                                      if (v === '') {
                                        const next = { ...p }
                                        delete next.platform
                                        return next
                                      }
                                      return { ...p, platform: v }
                                    }),
                                  }))
                                }
                              />
                            </div>
                            <input
                              className={s.inp}
                              value={getText(page, 'caption', lang)}
                              placeholder={lang === 'zh' ? '这一页说明（也是放大图 alt）' : '留空回落中文'}
                              onChange={(e) =>
                                patchCur((t) => ({
                                  ...t,
                                  pages: t.pages.map((p, j) =>
                                    j === i ? withText(p, 'caption', lang, e.currentTarget.value) : p,
                                  ),
                                }))
                              }
                            />
                            <label
                              className={s.visWrap}
                              title="勾上=工艺页放在文字行内做小缩略图；不勾=右侧参考图"
                            >
                              <input
                                type="checkbox"
                                className={s.visChk}
                                checked={page.inline === true}
                                onChange={(e) => {
                                  const on = e.currentTarget.checked
                                  patchCur((t) => ({
                                    ...t,
                                    pages: t.pages.map((p, j) => {
                                      if (j !== i) return p
                                      if (on) return { ...p, inline: true }
                                      const next = { ...p }
                                      delete next.inline
                                      return next
                                    }),
                                  }))
                                }}
                              />
                              <span>行内小图</span>
                            </label>
                          </div>
                          <div className={s.rowOps}>
                            <button
                              type="button"
                              className={s.iconBtn}
                              title="上移"
                              disabled={i === 0}
                              onClick={() =>
                                patchCur((t) => ({ ...t, pages: move(t.pages, i, -1) }))
                              }
                            >
                              ↑
                            </button>
                            <button
                              type="button"
                              className={s.iconBtn}
                              title="下移"
                              disabled={i === cur.pages.length - 1}
                              onClick={() =>
                                patchCur((t) => ({ ...t, pages: move(t.pages, i, 1) }))
                              }
                            >
                              ↓
                            </button>
                            <button
                              type="button"
                              className={s.smallBtn}
                              title="到标注台给这张图画框"
                              onClick={() =>
                                onGoto('annotate', {
                                  machineId: null,
                                  uid: null,
                                  key: page.asset,
                                })
                              }
                            >
                              标注
                            </button>
                            <button
                              type="button"
                              className={s.iconBtn}
                              title="删除这一页"
                              onClick={() =>
                                patchCur((t) => ({
                                  ...t,
                                  pages: t.pages.filter((_, j) => j !== i),
                                }))
                              }
                            >
                              ✕
                            </button>
                          </div>
                        </div>
                      )
                    })}
                  </div>
                  <button
                    type="button"
                    className={`${c.btn} ${c.btnSm}`}
                    disabled={guideAssets.length === 0}
                    onClick={() =>
                      patchCur((t) => ({
                        ...t,
                        pages: [
                          ...t.pages,
                          {
                            asset: guideAssets[0]?.id ?? '',
                            caption: '',
                          },
                        ],
                      }))
                    }
                  >
                    ＋ 添加图片页
                  </button>
                  {guideAssets.length === 0 && (
                    <p className={s.hint}>资产台账里还没有 `type = 'guide'` 的图，先在资产库登记。</p>
                  )}
                </section>
              </>
            )}
          </main>
        </div>
      )}

      <TutorialPreviewModal
        open={previewOpen && cur !== null}
        tutorial={cur}
        lang={lang}
        assetsById={assetById}
        onClose={() => setPreviewOpen(false)}
      />

      <ModalC14
        open={delOpen && cur !== null}
        title="删除教程"
        onClose={() => setDelOpen(false)}
        footer={
          <>
            <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={() => setDelOpen(false)}>
              取消
            </button>
            <button
              type="button"
              className={`${c.btn} ${c.btnSm} ${c.btnPrimary}`}
              onClick={() => {
                if (cur === null) return
                setDrafts((list) => (list === null ? list : list.filter((_, i) => i !== sel)))
                setSel((i) => Math.max(0, i - 1))
                setDelOpen(false)
              }}
            >
              删除
            </button>
          </>
        }
      >
        <p className={s.confirmText}>
          从这份草稿里删掉教程「{cur?.name}」？点页头「保存改动」才会写进仓库。
        </p>
      </ModalC14>
    </div>
  )
}


