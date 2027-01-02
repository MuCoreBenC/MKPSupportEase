/*
 * **通用文件导入入口**（第十二层）—— 住在 App 层，不属于任何一页。
 *
 * 作者定的形状：
 *
 *   App
 *   └── 通用导入入口
 *       ├── 文件选择器（`api.pickImportFiles`，系统原生对话框）
 *       └── 拖拽（真机走 Tauri 的原生拖拽事件；浏览器演示 / 探针走 HTML5 拖拽）
 *            ↓
 *        导入核心（`api.stageImport` / `api.commitImport` → `runtime::import`）
 *            ↓
 *        当前认领它的导入器（现在只有 Preset：`.toml` → `presets-local/`）
 *
 * # 为什么在 App 层
 *
 * 以后「设置 → 备份与恢复」的 ZIP / 备份包要复用同一套接收机制（拖拽、选择器、
 * 重名处理、边界检查）—— 它不属于预设页。预设页是**第一个消费者**：从这一层拿
 * `revision`（"该重读用户线了"的钥匙）。导入的界面入口是**拖拽**（把文件拖进窗口，
 * 任何页面都收）—— 预设页工具栏那颗「导入文件…」按钮已退役（作者 2026-10-04：
 * 几乎不需要导入，不给它常驻的位子）；选择器能力（`pickFiles`）照旧留在这一层，
 * 只是暂时没有界面触发点。
 *
 * # 重名不是失败，是改名流程
 *
 * 落点检查说 `collision` ⇒ 开「导入：有同名文件」那一格：每份一个输入框，
 * 名字的门槛与改名 / 另存为**同一套**（后端 `check_new_name`）；**不覆盖、不自动改名**。
 * 用户取消 = 这些重名的没进来；别的该进的照常进（一份错不拖累别人，与批量下载同一条规矩）。
 */

import { useCallback, useContext, useEffect, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import { getCurrentWebview } from '@tauri-apps/api/webview'

import { api, errorText } from '../../api'
import type { ImportItem, ImportOutcome, StagedImport } from '../../api'
import { msg, t, useT, useText, type Text } from '../../i18n'
import { Modal } from '../../components/modal'
import Drawer from '../shared/Drawer'
import { isOwnReportDragActive, isRecentlyDraggedReportPath } from '../shared/ownFileDrag'
import { useDevPreview } from '../dev/useDevPreview'
import { inTauri } from '../window'
import { ImportContext } from './useFileImport'
import type { ImportBannerState, ImportEntry } from './useFileImport'
import s from './FileImport.module.css'

/**
 * 导入的结果 —— 2026-10-13 起是一格**模态框**（作者：「上面这个什么横幅也是改成模态框」
 * —— 原来它挂在标签栏下面当一条 in-flow 的横幅，把内容整体压低一截；现在居中弹出，
 * 一个像素的布局都不占，「知道了」关掉）。
 */
export function ImportBanner() {
  const tr = useT()
  const say = useText()
  const entry = useContext(ImportContext)
  /* 开发台那一格（`import-result`）：预览时 `entry.banner` 是 Provider 摆出来的样本，
   * 关掉它要同时告诉 Provider 收工（见 `FileImportProvider` 里那两条 effect） */
  const devResult = useDevPreview('import-result')
  if (entry === null || entry.banner === null) return null
  const { text, bad, lines } = entry.banner
  const close = () => {
    if (devResult.on) devResult.close()
    entry.closeBanner()
  }
  return (
    <Modal
      open
      size="sm"
      title={bad ? tr('import.bad') : tr('import.done')}
      subtitle={say(text)}
      onClose={close}
      footer={
        <button type="button" className={s.primary} onClick={close}>
          {tr('import.ok')}
        </button>
      }
    >
      {lines.length > 0 && (
        <ul className={s.bannerLines}>
          {lines.map((line, i) => (
            <li key={i} className={s.bannerLine}>
              {say(line)}
            </li>
          ))}
        </ul>
      )}
    </Modal>
  )
}

/** 重名那一格里的一行 */
interface CollisionRow {
  source: string
  fileName: string
  name: string
  /** 这一行为什么没改成（存键；后端原话翻不了，就那样存着） */
  error: Text | null
}

export function FileImportProvider({ children }: { children: ReactNode }) {
  const tr = useT()
  const say = useText()
  const [revision, setRevision] = useState(0)
  const [dragging, setDragging] = useState(false)
  const [busy, setBusy] = useState(false)
  const [banner, setBanner] = useState<ImportBannerState | null>(null)
  const [modal, setModal] = useState<{ rows: CollisionRow[] } | null>(null)

  /* 一次只跑一批：拖第二次不会被上一批的半截状态缠住 */
  const busyRef = useRef(false)

  const note = useCallback((next: ImportBannerState) => setBanner(next), [])
  const closeBanner = useCallback(() => setBanner(null), [])

  /* ---------------- 开发台（只在开发构建里收得到事件；见 `../dev/preview`） ----------------
   * 认领两格：改名那一格 + 结果那一格。**只摆出来给看**，不动任何真业务
   * （下面的输入框 / 按钮照旧只走原来的 handler）。 */
  const devCollision = useDevPreview('import-collision')
  const devResult = useDevPreview('import-result')
  useEffect(() => {
    if (!devCollision.on) return
    setModal({
      rows: [
        {
          // eslint-disable-next-line no-restricted-syntax -- 开发台演示数据：路径是编出来的内容，不是文案
          source: '/（开发台）A1_MINI-fast.toml',
          fileName: 'A1_MINI-fast.toml',
          name: 'A1_MINI-fast.toml',
          error: null,
        },
      ],
    })
    return () => setModal(null)
  }, [devCollision.on])
  useEffect(() => {
    if (!devResult.on) return
    setBanner({
      text: msg('import.count', { count: 2 }),
      bad: false,
      lines: [
        msg('import.line.done', {
          name: 'A1_MINI-fast.toml',
          path: 'presets-local/A1_MINI-fast.toml',
        }),
        msg('import.line.done', {
          // eslint-disable-next-line no-restricted-syntax -- 开发台演示数据：文件名是编出来的内容，不是文案
          name: 'A1_涂胶.toml',
          // eslint-disable-next-line no-restricted-syntax -- 开发台演示数据：路径是编出来的内容，不是文案
          path: 'presets-local/A1_涂胶.toml',
        }),
      ],
    })
    return () => setBanner(null)
  }, [devResult.on])

  /** 把一批结局（+ 没收的 rejected）写进结果条 */
  const report = useCallback(
    (outcomes: ImportOutcome[], rejected: StagedImport[]) => {
      const done = outcomes.filter((o) => o.ok)
      const failed = outcomes.filter((o) => !o.ok)
      if (done.length > 0) setRevision((r) => r + 1)
      const lines = [
        ...outcomes.map((o) =>
          o.ok
            ? msg('import.line.done', { name: o.fileName, path: o.path })
            : msg('import.line.rejected', { name: o.fileName, reason: o.message }),
        ),
        ...rejected.map((r) =>
          msg('import.line.rejected', {
            name: r.fileName,
            reason: r.reason ?? t('import.rejectedReason'),
          }),
        ),
      ]
      const miss = failed.length + rejected.length
      if (done.length === 0 && failed.length === 0) {
        /* 纯粹是"收不了"（比如一个 ZIP）：不摆"0 份成了"那种读起来别扭的句子 */
        note({
          text: msg('import.allRejected', { count: rejected.length }),
          bad: true,
          lines,
        })
        return
      }
      note(
        miss === 0
          ? { text: msg('import.count', { count: done.length }), bad: false, lines }
          : {
              text: msg('import.partial', { done: done.length, miss }),
              bad: true,
              lines,
            },
      )
    },
    [note],
  )

  /**
   * 一批外部路径的完整流程：看落点 → 没重名的直接导 → 重名的开改名那一格。
   *
   * 先导没重名的那些（它们的结论当场就出）；重名的**等用户在格子里改完名字**再导 ——
   * 不自动改名、不覆盖。
   */
  const importPaths = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0 || busyRef.current) return
      busyRef.current = true
      setBusy(true)
      try {
        const staged = await api.stageImport(paths)
        const ready = staged.filter((s) => s.state === 'ready')
        const collisions = staged.filter((s) => s.state === 'collision')
        const rejected = staged.filter((s) => s.state === 'rejected')

        if (ready.length > 0) {
          const outcomes = await api.commitImport(
            ready.map((r): ImportItem => ({ source: r.source })),
          )
          report(outcomes, rejected)
        } else if (rejected.length > 0) {
          report([], rejected)
        }

        if (collisions.length > 0) {
          setModal({
            rows: collisions.map((c) => ({
              source: c.source,
              fileName: c.fileName,
              name: c.fileName,
              error: null,
            })),
          })
        }
      } catch (e) {
        note({ text: msg('import.failed', { detail: errorText(e) }), bad: true, lines: [] })
      } finally {
        busyRef.current = false
        setBusy(false)
      }
    },
    [note, report],
  )

  /** 「继续导入」：把重名的那些（名字已改）提交；没成的留在格子里让继续改 */
  const submitModal = useCallback(async () => {
    /* 开发台预览：这一格不是真的导入 —— 「继续导入」只把它关掉，不碰盘 */
    if (devCollision.on) {
      devCollision.close()
      setModal(null)
      return
    }
    if (modal === null || busyRef.current) return
    const rows = modal.rows.map((r) => ({ ...r, name: r.name.trim() }))
    if (rows.some((r) => r.name === '')) {
      setModal({
        rows: rows.map((r) =>
          r.name === '' ? { ...r, error: msg('import.emptyName') } : r,
        ),
      })
      return
    }
    busyRef.current = true
    setBusy(true)
    try {
      const outcomes = await api.commitImport(
        rows.map((r): ImportItem => ({ source: r.source, newName: r.name })),
      )
      const bySource = new Map(outcomes.map((o) => [o.source, o]))
      const done = outcomes.filter((o) => o.ok)
      if (done.length > 0) setRevision((r) => r + 1)

      const remaining: CollisionRow[] = []
      for (const row of rows) {
        const outcome = bySource.get(row.source)
        if (outcome !== undefined && outcome.ok) continue
        remaining.push({
          ...row,
          error: outcome?.message ?? msg('import.noOutcome'),
        })
      }

      if (remaining.length === 0) {
        setModal(null)
        note({
          text: msg('import.renamed', { count: done.length }),
          bad: false,
          lines: done.map((o) =>
            msg('import.line.done', { name: o.fileName, path: o.path }),
          ),
        })
      } else {
        setModal({ rows: remaining })
        note({
          text:
            done.length > 0
              ? msg('import.someDone', {
                  done: done.length,
                  rest: remaining.length,
                })
              : msg('import.noneDone', { count: remaining.length }),
          bad: true,
          lines: [],
        })
      }
    } catch (e) {
      note({ text: msg('import.failed', { detail: errorText(e) }), bad: true, lines: [] })
    } finally {
      busyRef.current = false
      setBusy(false)
    }
  }, [modal, note, devCollision])

  /** 取消 = 这些重名的没进来（别的该进的早进了 —— 一份错不拖累别人） */
  const cancelModal = useCallback(() => {
    /* 开发台预览：这一格是"摆出来看"的，取消就只是把它关掉（不写那句"已取消"——
    那不是真的发生过） */
    if (devCollision.on) {
      devCollision.close()
      setModal(null)
      return
    }
    if (modal === null) return
    const names = modal.rows.map((r) => r.fileName)
    setModal(null)
    note({
      text: msg('import.cancelled', { count: names.length }),
      bad: false,
      lines: names,
    })
  }, [modal, note, devCollision])

  const pickFiles = useCallback(() => {
    void api.pickImportFiles().then(
      (paths) => void importPaths(paths),
      (e: unknown) =>
        note({
          text: msg('import.pickerFailed', { detail: errorText(e) }),
          bad: true,
          lines: [],
        }),
    )
  }, [importPaths, note])

  /*
   * 拖拽两套适配器，落到同一段 `importPaths`：
   * · 真机：Tauri 的原生拖拽事件给的是**路径**（系统级，任何文件都行）；
   * · 浏览器演示 / 探针：HTML5 拖拽只有 File 对象（没有路径）—— 拼一条假路径
   *   （`/（拖入）/名字`）；假后端只认文件名，所以认得出来。
   */
  useEffect(() => {
    if (inTauri) {
      let dispose: (() => void) | undefined
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          const payload = event.payload
          /* 从报告页「切片文件」拖出去又落回自家窗口：这一步不弹遮罩、不导入 */
          const ownDrag = isOwnReportDragActive()
          if (payload.type === 'enter' || payload.type === 'over') {
            if (ownDrag) return
            setDragging(true)
            return
          }
          setDragging(false)
          if (payload.type === 'drop') {
            if (ownDrag || payload.paths.some(isRecentlyDraggedReportPath)) return
            void importPaths(payload.paths)
          }
        })
        .then((unlisten) => {
          dispose = unlisten
        })
      return () => dispose?.()
    }

    const onOver = (e: DragEvent) => {
      e.preventDefault()
      setDragging(true)
    }
    const onLeave = (e: DragEvent) => {
      /* 出了窗口才算离开：窗口内元素之间的 dragleave 不清提示 */
      if (e.relatedTarget === null) setDragging(false)
    }
    const onDrop = (e: DragEvent) => {
      e.preventDefault()
      setDragging(false)
      const files = [...(e.dataTransfer?.files ?? [])]
      if (files.length > 0)
        void importPaths(
          // eslint-disable-next-line no-restricted-syntax -- 假路径标记（/（拖入）/…）：浏览器演示认文件名用的前缀，不是文案
          files.map((f) => `/（拖入）/${f.name}`),
        )
    }
    window.addEventListener('dragover', onOver)
    window.addEventListener('dragleave', onLeave)
    window.addEventListener('drop', onDrop)
    return () => {
      window.removeEventListener('dragover', onOver)
      window.removeEventListener('dragleave', onLeave)
      window.removeEventListener('drop', onDrop)
    }
  }, [importPaths])

  const entry: ImportEntry = { pickFiles, revision, banner, closeBanner }

  return (
    <ImportContext.Provider value={entry}>
      {children}

      {/* 拖到这里松开就导入。遮罩不吃事件（pointer-events: none）—— drop 要落到窗口上 */}
      {dragging && modal === null && (
        <div className={s.veil} role="presentation">
          <p className={s.veilText}>{tr('import.dropHint')}</p>
        </div>
      )}

      {modal !== null && (
        <Drawer
          open
          title={tr('import.dupTitle')}
          subtitle={tr('import.dupSubtitle', { count: modal.rows.length })}
          footer={
            <>
              <button type="button" className={s.ghost} onClick={cancelModal}>
                {tr('import.cancel')}
              </button>
              <button
                type="button"
                className={s.primary}
                disabled={busy}
                onClick={() => void submitModal()}
              >
                {tr('import.continue')}
              </button>
            </>
          }
          onClose={cancelModal}
        >
          <div className={s.rows}>
            {modal.rows.map((row) => (
              <div key={row.source} className={s.rowCard}>
                <p className={s.rowHead}>
                  {tr('import.existsPre')}
                  <b>{row.fileName}</b>
                  {tr('import.existsPost')}
                </p>
                <input
                  className={s.rowInput}
                  value={row.name}
                  spellCheck={false}
                  aria-label={tr('import.newNameAria', { name: row.fileName })}
                  onChange={(e) =>
                    setModal((cur) =>
                      cur === null
                        ? cur
                        : {
                            rows: cur.rows.map((x) =>
                              x.source === row.source
                                ? { ...x, name: e.target.value, error: null }
                                : x,
                            ),
                          },
                    )
                  }
                />
                {row.error !== null && <p className={s.rowErr}>{say(row.error)}</p>}
              </div>
            ))}
            <p className={s.hint}>{tr('import.nameRule')}</p>
          </div>
        </Drawer>
      )}
    </ImportContext.Provider>
  )
}
