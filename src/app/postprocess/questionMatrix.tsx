import type { ReactNode } from 'react'

import type {
  CompactTowerRecord,
  MaterialFacts,
  PostProcessQuestion,
  SupportSettingsFacts,
  TowerTxnRecord,
} from '../../api/contract'
import type { StringKey, Tr } from '../../i18n'
import CompactTowerNote from './CompactTowerPanel'
import MaterialMismatchNote from './MaterialMismatchNote'
import { RelocateNote } from './RelocatePanel'
import SupportSettingsNote from './SupportSettingsNote'
import TowerStyleNoticeNote from './TowerStyleNoticeNote'

export type QuestionTone = 'ask' | 'warn' | 'danger'
export type QuestionLivePage = 'note' | 'materialNote' | 'supportNote' | 'towerStyleNote'

export interface QuestionMatrixContext {
  tr: Tr
  materialFacts: MaterialFacts | null
  supportSettings: SupportSettingsFacts | null
  towerStyle: 'cross' | 'slicer'
  towerValues: Record<string, string>
  towerDirty: boolean
  towerLocked?: boolean
  towerSavingKey: string | null
  towerErrorText: string | null
  towerEditable: boolean
  onTowerChange?: (key: string, next: string, label: string) => void
  txnRecord: TowerTxnRecord | null
  txnCompactRecord: CompactTowerRecord | null
}

export interface QuestionMatrixEntry {
  /** 与后端 `hook_ipc::QKIND_*` 逐字一致 */
  kind: string
  titleKey: StringKey
  /** 固定档位或按 facts 动态判（危险档自动 role=alert） */
  tone: QuestionTone | ((ctx: QuestionMatrixContext) => QuestionTone)
  /** `spark` = 四角星；`null` = 默认「!」圈 */
  glyph: 'spark' | null
  /** 正在问这一问时，左下角默认翻到哪一页 */
  livePage: QuestionLivePage
  /** 覆盖「保持/继续」的按钮文案键；缺省用普通「保持/继续」 */
  keepLabelKey?: StringKey
  /** 覆盖某个选项在提问记录里显示的选择文案 */
  answerLabel?: (
    ctx: QuestionMatrixContext,
    q: PostProcessQuestion,
    choiceId: string,
    foundLabel: string | undefined,
  ) => string | undefined
  /** 结果页回看该提问时，正文里除「你的选择」之外补的说明 */
  historyBody?: (ctx: QuestionMatrixContext, q: PostProcessQuestion) => ReactNode
}

/**
 * **提问矩阵**：每新增一种提问，只在表里加一行（或走通用兜底），
 * 提问 hero 的标题/色调/图标、默认说明页、作答记录文案、结果页「提问 N」
 * 的回看正文都会自动按这一行生效，不再在弹窗里到处加 `if/else`。
 */
export const QUESTION_MATRIX: readonly QuestionMatrixEntry[] = [
  {
    kind: 'machine-mismatch',
    titleKey: 'postproc.ask.machineTitle',
    tone: 'warn',
    glyph: null,
    livePage: 'note',
  },
  {
    kind: 'calibration-not-a-model',
    titleKey: 'postproc.ask.calibNotModelTitle',
    tone: 'warn',
    glyph: 'spark',
    livePage: 'note',
  },
  {
    kind: 'calibration-mode',
    titleKey: 'postproc.ask.calibTitle',
    tone: 'ask',
    glyph: 'spark',
    livePage: 'note',
  },
  {
    kind: 'v6-z-calibration',
    titleKey: 'postproc.ask.v6ZCalibTitle',
    tone: 'ask',
    glyph: 'spark',
    livePage: 'note',
  },
  {
    kind: 'debug-plan',
    titleKey: 'postproc.ask.debugTitle',
    tone: 'warn',
    glyph: 'spark',
    livePage: 'note',
    keepLabelKey: 'postproc.choice.debugKeep',
  },
  {
    kind: 'tower-relocation',
    titleKey: 'postproc.ask.towerTitle',
    tone: 'warn',
    glyph: 'spark',
    livePage: 'note',
    historyBody: (_ctx, q) => <RelocateNote question={q} countdown={null} />,
  },
  {
    kind: 'no-sparse-tower',
    titleKey: 'postproc.ask.towerTitle',
    tone: 'warn',
    glyph: 'spark',
    livePage: 'note',
    historyBody: (ctx, q) => (
      <CompactTowerNote question={q} txn={ctx.txnRecord} record={ctx.txnCompactRecord} />
    ),
  },
  {
    kind: 'material-notice',
    titleKey: 'postproc.ask.materialTitle',
    tone: (ctx) => (ctx.materialFacts?.notice === 'RaftMismatch' ? 'danger' : 'warn'),
    glyph: null,
    livePage: 'materialNote',
    historyBody: (ctx) =>
      ctx.materialFacts === null ? null : <MaterialMismatchNote facts={ctx.materialFacts} />,
  },
  {
    kind: 'support-notice',
    titleKey: 'postproc.ask.supportTitle',
    tone: (ctx) => (ctx.supportSettings?.notice === 'Danger' ? 'danger' : 'warn'),
    glyph: null,
    livePage: 'supportNote',
    historyBody: (ctx) =>
      ctx.supportSettings === null ? null : <SupportSettingsNote facts={ctx.supportSettings} />,
  },
  {
    kind: 'tower-style-notice',
    titleKey: 'postproc.ask.towerStyleTitle',
    tone: 'warn',
    glyph: null,
    livePage: 'towerStyleNote',
    answerLabel: (ctx, _q, choiceId, foundLabel) => {
      if (choiceId === 'force-print') {
        return ctx.towerStyle === 'slicer' ? ctx.tr('postproc.choice.continue') : foundLabel
      }
      return undefined
    },
    historyBody: (ctx) => (
      <TowerStyleNoticeNote
        values={ctx.towerValues}
        dirty={ctx.towerDirty}
        savingKey={ctx.towerEditable ? ctx.towerSavingKey : null}
        disabled={ctx.towerLocked === true}
        error={ctx.towerEditable ? ctx.towerErrorText : null}
        onChange={ctx.towerEditable ? ctx.onTowerChange : undefined}
      />
    ),
  },
]

export const QUESTION_MATRIX_KINDS: readonly string[] = QUESTION_MATRIX.map((entry) => entry.kind)

const GENERIC_QUESTION_ENTRY: QuestionMatrixEntry = {
  kind: '*',
  titleKey: 'postproc.ask.machineTitle',
  tone: 'warn',
  glyph: 'spark',
  livePage: 'note',
}

export function toneOf(entry: QuestionMatrixEntry, ctx: QuestionMatrixContext): QuestionTone {
  return typeof entry.tone === 'function' ? entry.tone(ctx) : entry.tone
}

export function buildQuestionMatrix(
  entries: readonly QuestionMatrixEntry[] = QUESTION_MATRIX,
): (kind: string) => QuestionMatrixEntry {
  const table = new Map(entries.map((entry) => [entry.kind, entry]))
  return (kind) => table.get(kind) ?? GENERIC_QUESTION_ENTRY
}

/** 查表入口：未登记的新提问自动落到通用条目，仍会进入提问记录与「提问 N」回看 */
export const questionMatrixEntry = buildQuestionMatrix()

export function answerLabelOf(
  entry: QuestionMatrixEntry,
  ctx: QuestionMatrixContext,
  q: PostProcessQuestion,
  choiceId: string,
): string {
  const found = q.choices?.find((c) => c.id === choiceId)
  const override = entry.answerLabel?.(ctx, q, choiceId, found?.label)
  if (override !== undefined) return override
  if (found !== undefined) return found.label
  if (choiceId === 'keep') return ctx.tr(entry.keepLabelKey ?? 'postproc.choice.keep')
  if (choiceId === 'stop') return ctx.tr('postproc.choice.stop')
  return choiceId
}
