/*
 * 一张参数卡。一个真 section = 一张卡。
 *
 * 标题读 `ParamSection.label`（中文名，'空间偏移' / '圆盘动作控制'），
 * 条数读 `ParamSection.count`。更早那一版的标题来自一份手抄的卡片切分表，
 * 这里换成注册表自带的分组名。
 *
 * # 受控参数树（A43 移植 · 装订子卡）：层级用**装订**画，状态用**折叠**画
 *
 * 层级 → 装订    分支不再用线画：孩子们装进一张 **1px 圆角子卡**，卡沿上骑一枚
 *                  **条件小签**（「外围结构 = 斜肋外墙」）—— 关系不用线说，签把
 *                  「谁挂在谁下面、什么条件下用」一句话说完。缩进由子卡的边距一层层
 *                  累加，轨与肘全部退场。
 * 状态 → 折叠    **条件不满足的支折成一条，满足的摊开成子卡**（判据统一成这一句）：
 *                  摊开 = 装订子卡，折叠 = 虚线灰卡（箭头 +「N 项参数」+ 各行名）。
 *                  点分段（或点折叠卡）切支时，旧支 240ms 收成一条、新支摊开
 *                  （grid-template-rows 0fr↔1fr 的既定动效曲线）。折叠条点了就是把
 *                  条件参数**改成那一支的值** —— 它是一条真的切换路径，不是摆设；
 *                  弃用支的切换被写值闸拦下（见 useParams 的 apply）。
 *
 * 「条件满不满足」由页面喂进来（`condOn`）—— 与 `useParams.findBlocked` 同一跳。
 *
 * # 交接动效：手风琴头
 *
 * **一张卡、一根签、一条常驻卡头** —— 折叠行升级成卡头（箭头 + N 项参数 · 行名…），
 * 参数行在头下面 0fr↔1fr 长出来；签与卡上缘钉死，摊 / 收只有卡身高度在变。
 *
 * 分支按「条件参数 + op + value」归组（`buildTree()`：条件参数在这张卡里出现过
 * 才挂进分支，组内顺序保证父在子前，一遍单扫）。搜索态（mode='search'）**全支摊开、
 * 不折叠** —— 「命中就该看见（哪怕此刻被关着）」是定下的规矩。整卡被关着仍整张收起
 * （只在浏览态）。
 *
 * 两个模式都走同一棵树的判据（谁挂在谁下面只有一套）。词沿用：**条件参数** /
 * **受控参数**。
 *
 * `gcode` 字段走 `renderBlock` —— 多行文本塞不进一行，由调用方给整块编辑器。
 */

import type { ReactNode } from 'react'
import type { ParamSyncEntry } from '../../api'
import Icon from '../shell/icons'
import ui from '../ui/ui.module.css'
import { useT } from '../../i18n'
import Highlight from './highlight'
import { normalizeRaw } from './paramRegistry'
import { valueText } from './useParams'
import type { BlockedBy, ParamDef } from './useParams'
import ParamRow from './ParamRow'
import s from './ParamCard.module.css'

interface Props {
  /** 卡片标题：注册表 section 的中文名 */
  title: string
  /** 搜索结果里标出这张卡属于哪一类 */
  subtitle?: string
  fields: ParamDef[]
  mode?: 'normal' | 'search'
  valueOf: (key: string) => string
  savedValueOf: (key: string) => string
  /** 这一项「上一次保存之前的值」（2026-10-21）；不传就不画那一格 */
  prevSavedOf?: (key: string) => string | null
  dirtyOf: (key: string) => boolean
  blockedByOf: (key: string) => BlockedBy | null
  /**
   * 一个条件**现在满不满足** —— 分支白底 / 灰底（摊开 / 折叠）的判据。
   * 口径与 `useParams.findBlocked` 同一跳，由页面喂进来。
   */
  condOn: (cond: { key: string; op: 'eq' | 'neq' | 'gt'; value: string }) => boolean
  /**
   * **这几个条件分支永远摊开**，哪怕条件当前不成立（默认空）。
   *
   * 唯一的用户是「塔层高与擦嘴」：选快速档时那四个子参数照常摆出来（压暗只读），
   * 看不见的后果是用户以为这些参数根本不存在，然后去别处找。
   */
  alwaysOpenCondKeys?: ReadonlySet<string>
  /**
   * 某一行现在是**档位隐含值**（看得出、点一下就转档）。不传就是普通行。
   * 见 `ParamRow` 的 `modeLocked`。
   */
  modeLockedOf?: (key: string) => { hint: string; onUnlock: () => void } | undefined
  /** 某项需要更新客户端才能查看/编辑时，返回要求的版本号 */
  clientLockedOf?: (key: string) => string | undefined
  /** 发布里有值，但当前客户端不认识的旧版字段 */
  legacyFieldOf?: (key: string) => boolean
  /** 当前这一版发布的字段清单里没有这个字段 */
  notInReleaseOf?: (key: string) => boolean
  /** 字段定义存在但当前预设没有参数值 */
  valueMissingOf?: (key: string) => boolean
  /** patch 写草稿失败的字段 */
  failedKeysOf?: (key: string) => boolean
  expandedKey?: string | null
  onToggleExpand?: (key: string) => void
  /**
   * 强制展开包含这个参数的折叠分支 / 卡片（历史「还原」定位到了被条件折叠的行）：
   * 只借展开态把它露出来，**不改父级条件开关的值**；为空/null 时一切照旧。
   */
  forceOpenKey?: string | null
  onEdit: (key: string, next: string) => void
  onRevertToSaved: (key: string) => void
  /**
   * **只读**（2026-10-16 的「进入编辑模式」两态）：行里的控件替成纯文本值、
   * 分支卡头点不动、gcode 整块编辑器降成一行「N 行」—— 整张卡只是「看」。
   * 页面的编辑态才传 false（默认）。
   */
  readonly?: boolean
  /** 开发者 / 预留参数区域：整张卡用红色警示样式（具体只读/解锁由页面控制）。 */
  danger?: boolean
  /**
   * **云端更新账**（逐项）。不给就是"这一段没有云端更新这回事"（云端线 / 认不出是哪一版云端）——
   * 行上一律不画，页面的长相与以前完全一样。
   */
  syncOf?: (key: string) => ParamSyncEntry | undefined
  /**
   * 这一项在**草稿层**表过什么态（2026-10-20）：`adopt` / `hold` / `null`。
   * 与 `syncOf` 一起用 —— 「待选择 / 已采用 / 已保持」三态由它细分。
   */
  syncDraftOf?: (key: string) => 'adopt' | 'hold' | null
  onAdoptSync?: (key: string) => void
  onHoldSync?: (key: string) => void
  /** 详情右栏「用回我的值」：撤掉这一项的采用 / 保持 */
  onUseMyValue?: (key: string) => void
  syncBusy?: boolean
  /** G-code 这种整块的控件由调用方画 */
  renderBlock?: (def: ParamDef) => ReactNode
  /**
   * 塔地图槽位：这张卡里**同时**含 X/Y 两个坐标字段时（=「擦料塔位置与打印」），
   * 调用方给的画布替下这两行。两个条件缺一不生效：坐标字段不全走普通行；
   * 搜索态也走普通行 —— 画布是给「调位置」用的，不是给「查字段」用的。
   */
  tower?: TowerSlot
  /**
   * 搜索词：卡片标题、分类小字与每一行（含展开的行详情）里命中的字加底。
   * 不搜索时是空串。
   */
  query?: string
  /**
   * **只改"显示"，不改"值"**（2026-10-17）：`key → 显示用的原文`。
   *
   * 唯一的用户是擦料塔拖动 —— 塔在画布上走的时候，右侧 X/Y 两格要跟着走，
   * 但那时**草稿一个字都没改**（一次拖动只提交一次、只进一条撤销）。所以这一段
   * 不能走 `valueOf`（那是草稿的真值），只能另开一条显示通道。
   *
   * 不存在这里面的 key 一律走 `valueOf`；拖动一结束页面就把这一份清空。
   */
  valueOverrides?: Record<string, string>
}

type ShowWhen = NonNullable<NonNullable<ParamDef['meta']>['showWhen']>

/** 树的一种行：受控参数自己，`branches` 是直接挂在它下面的分支 */
interface RowNode {
  kind: 'row'
  def: ParamDef
  branches: BranchNode[]
}

/** 树的一种分支：「条件行 cond 满足时这几个孩子才用得上」，挂在一个条件行下面 */
interface BranchNode {
  kind: 'branch'
  cond: ShowWhen
  /** 分支自己的条件此刻满不满足 —— 它就是「这一支摊不摊开」的唯一判据 */
  on: boolean
  items: TreeNode[]
}

type TreeNode = RowNode | BranchNode

/** 这棵（子）树里有没有目标参数：用来在不改条件值的前提下强制展开对应分支。 */
function treeHasKey(items: TreeNode[], key: string): boolean {
  return items.some((node) =>
    node.kind === 'row' ? node.def.key === key : treeHasKey(node.items, key),
  )
}

/**
 * 把一张卡的扁平字段表造成**树**。
 *
 * # 判据是「条件参数在我上面」，摆法用嵌套
 *
 * 挂进**它的条件行**下面。注册表的组内顺序保证父在子前、同支的孩子连着来，
 * 所以一遍单扫就够：
 *
 *   · 字段没带 showWhen、或条件参数还没在这张卡里出现过 → 顶层普通行，
 *     同时**敞开的分支作废**（回顶层 = 前面那支的孩子来完了）
 *   · 条件参数在卡里、且与**敞开的分支**同条件（key + op + value）→ 进这支
 *   · 条件参数在卡里、但敞开的是别的支 → 在条件行的**已开分支**里找同条件的
 *     复用；找不到就在条件行后面**开新分支**（插在它自己与它已有分支之后）
 *
 * `on` 在这里算一次（分支自己的条件），摊开 / 折叠直接读它。
 */
function buildTree(
  fields: ParamDef[],
  condOn: (cond: NonNullable<ShowWhen>) => boolean,
): TreeNode[] {
  const root: TreeNode[] = []
  /* 已造出来的行：条件行要挂分支时，得知道它在哪个容器、已经挂了哪几支 */
  const rowAt = new Map<string, { node: RowNode; list: TreeNode[] }>()
  /* 当前敞开的分支：同条件的孩子直接进它（免得每次都去条件行那里找） */
  let open: BranchNode | null = null

  const addRow = (def: ParamDef, list: TreeNode[]) => {
    const node: RowNode = { kind: 'row', def, branches: [] }
    list.push(node)
    rowAt.set(def.key, { node, list })
    return node
  }

  for (const def of fields) {
    const cond = def.meta?.showWhen
    const hook = cond !== undefined && cond.key !== def.key ? rowAt.get(cond.key) : undefined
    if (cond === undefined || hook === undefined) {
      open = null
      addRow(def, root)
      continue
    }
    const same = (b: BranchNode) =>
      b.cond.key === cond.key && b.cond.op === cond.op && b.cond.value === cond.value
    /* 显式标注：reuse 的初始化式里有 open、后面又有 open = reuse，让推导自己绕圈（TS7022） */
    const reuse: BranchNode | undefined =
      open !== null && same(open) ? open : hook.node.branches.find(same)
    if (reuse !== undefined) {
      addRow(def, reuse.items)
      open = reuse
      continue
    }
    const branch: BranchNode = { kind: 'branch', cond, on: condOn(cond), items: [] }
    /* 插在条件行后面、它已有分支的后面 —— indexOf 免得维护一套会失效的下标 */
    hook.list.splice(hook.list.indexOf(hook.node) + 1 + hook.node.branches.length, 0, branch)
    hook.node.branches.push(branch)
    addRow(def, branch.items)
    open = branch
  }

  return root
}

/** 塔地图槽位的形状 —— 供数方（PageParams）按这个造 */
export interface TowerSlot {
  xKey: string
  yKey: string
  /** side = 这一卡的全部参数行（含 X/Y）—— 地图右侧那一列的本体 */
  render: (xDef: ParamDef, yDef: ParamDef, side: ReactNode) => ReactNode
}

export default function ParamCard({
  title,
  subtitle,
  fields,
  mode = 'normal',
  valueOf,
  savedValueOf,
  prevSavedOf,
  dirtyOf,
  blockedByOf,
  condOn,
  alwaysOpenCondKeys,
  modeLockedOf,
  clientLockedOf,
  legacyFieldOf,
  notInReleaseOf,
  valueMissingOf,
  failedKeysOf,
  expandedKey = null,
  onToggleExpand,
  forceOpenKey = null,
  onEdit,
  onRevertToSaved,
  readonly = false,
  danger = false,
  syncOf,
  syncDraftOf,
  onAdoptSync,
  onHoldSync,
  onUseMyValue,
  syncBusy = false,
  renderBlock,
  tower,
  query = '',
  valueOverrides,
}: Props) {
  const tr = useT()
  /** 行上的显示值：拖动中的临时值优先（见 Props.valueOverrides） */
  const shownValueOf = (key: string): string => valueOverrides?.[key] ?? valueOf(key)
  /*
   * 整张卡都不适用就整张收起来（**只在浏览态**）。
   *
   * 作者：「切换成圆盘，还是显示擦料塔的」——量下来是这样：擦料塔那些行的条件参数
   * （`wiping.have_wiping_components` = 擦料方式）住在**另一张卡**里，而早先的
   * 写法只在「条件参数在同一张卡」时才给 `blockedBy`，跨卡的行于是一点标记都没有 ——
   * 切到圆盘擦拭之后，它们看起来和普通行一模一样、还能改。
   *
   * 现在两件事一起：
   *   · 跨卡的条件也照常置灰 + 写「需先让『擦料方式』等于 擦料塔」（见下面 `blockedBy`）
   *   · 一张卡里**每一行**都被关着（= 整张卡属于另一支 / 另一种模式）→ 整张收起来。
   *     单行的关着仍然是「看得见、改不动」—— 藏起来的后果是用户以为这个参数不存在。
   *
   * 搜索态（mode='search'）永远不藏：那份列表是他自己搜出来的，
   * 「命中就该看见（哪怕此刻被关着）」是定下的规矩。
   */
  if (
    mode === 'normal' &&
    fields.length > 0 &&
    fields.every((d) => blockedByOf(d.key) !== null) &&
    !(forceOpenKey !== null && fields.some((d) => d.key === forceOpenKey))
  ) {
    return null
  }

  /*
   * 塔地图槽位：这一卡的**全部行**（含 X/Y 坐标）都进地图右侧的参数列，地图本体由
   * render(towerX, towerY, rows) 组装 —— 行就是普通的 ParamRow。
   * 搜索态不拆：X/Y 照旧当普通行走整卡流程。
   */
  const towerActive = tower !== undefined && mode === 'normal'
  const towerX = towerActive ? fields.find((d) => d.key === tower.xKey) : undefined
  const towerY = towerActive ? fields.find((d) => d.key === tower.yKey) : undefined
  const tree = towerX !== undefined && towerY !== undefined ? [] : buildTree(fields, condOn)

  /*
   * 整卡都是 G-code 编辑器且不止一块（「切换」分类那两张：装载 / 卸载胶箱）
   * —— 宽窗口下并排摆。宽窄交给容器查询（见 module.css 的 @container）。
   * 只读态不适用：那时它们降成普通行（没有整块编辑器）。
   */
  const gcodePair = !readonly && fields.length > 1 && fields.every((d) => d.field.control === 'gcode')

  /*
   * 条件小签的文字：「外围结构 = 斜肋外墙」。条件参数的 label + 符号 +
   * 值的中文说法（choice 翻成选项名、bool 翻成 开启/关闭 —— valueText 一套账）。
   * 条件参数不在卡里（理论漏网）就退回 key 原词，不编。
   */
  const defByKey = new Map(fields.map((d) => [d.key, d]))
  const TAG_OP: Record<'eq' | 'neq' | 'gt', string> = { eq: '=', neq: '≠', gt: '>' }
  /* 条件值先按被指向字段的类型归一（布尔：`on`/`true` → `true`），再走 valueText 那套账 */
  const condValueText = (def: ParamDef, raw: string): string =>
    valueText(def, normalizeRaw(String(raw ?? ''), def.meta?.valueType), tr)
  const condTagOf = (cond: NonNullable<ShowWhen>): string => {
    const def = defByKey.get(cond.key)
    if (def === undefined) return `${cond.key} ${TAG_OP[cond.op]} ${String(cond.value)}`
    return `${def.label} ${TAG_OP[cond.op]} ${condValueText(def, cond.value)}`
  }

  /*
   * 递归摆树。`sep` = 上面画不画分隔线：排在一个**先行内容**后面才有。
   *
   * 开关条件（`showWhen` 指向布尔开关、且条件已成立）的支不套条件卡：开关本身就在
   * 上面那一行，「开关 = 开启 · N 项参数」这张卡只是把开关又说一遍；孩子直接接在
   * 开关行后面（`leadSep` 把分隔线接上）。开关关闭时仍留虚线折叠卡（点它 = 打开）。
   */
  const renderList = (
    items: TreeNode[],
    suppressNote = false,
    leadSep = false,
  ): ReactNode[] => {
    const out: ReactNode[] = []
    let hasPrev = leadSep
    for (const node of items) {
      if (node.kind === 'row') {
        /*
         * 只读态 gcode 不走整块编辑器（`renderBlock`）：降成普通行 ——
         * 值文本「N 行」（`valueText`），与参数对比台的只读值同一口径。
         */
        out.push(
          node.def.field.control === 'gcode' && renderBlock !== undefined && !readonly ? (
            <div key={node.def.key} className={s.block}>
              {renderBlock(node.def)}
            </div>
          ) : (
            <ParamRow
              key={node.def.key}
              def={node.def}
              value={shownValueOf(node.def.key)}
              savedValue={savedValueOf(node.def.key)}
              prevSavedValue={prevSavedOf?.(node.def.key) ?? null}
              dirty={dirtyOf(node.def.key)}
              sync={syncOf?.(node.def.key)}
              syncDraft={syncDraftOf?.(node.def.key) ?? null}
              onAdoptSync={onAdoptSync}
              onHoldSync={onHoldSync}
              onUseMyValue={onUseMyValue}
              syncBusy={syncBusy}
              blockedBy={blockedByOf(node.def.key)}
              modeLocked={modeLockedOf?.(node.def.key)}
              clientLocked={clientLockedOf?.(node.def.key)}
              legacyField={legacyFieldOf?.(node.def.key) === true}
              notInRelease={notInReleaseOf?.(node.def.key) === true}
              valueMissing={valueMissingOf?.(node.def.key) === true}
              writeFailed={failedKeysOf?.(node.def.key) === true}
              suppressNote={suppressNote}
              sep={hasPrev}
              expanded={expandedKey === node.def.key}
              onToggleExpand={onToggleExpand}
              onEdit={onEdit}
              onRevertToSaved={onRevertToSaved}
              readonly={readonly}
              query={query}
              valueOf={shownValueOf}
            />
          ),
        )
        hasPrev = true
        continue
      }

      /*
       * 一支 = 一张手风琴卡：签 + 常驻卡头 + 卡头下面的参数行。
       *   .branch  支的定位架，**签挂在这里** —— 在卡外、在任何 overflow:hidden 之外，
       *            收拢摊开一像素不动；卡的上缘同样钉死，变的只有卡身高度。
       *   .grp     卡本体：收拢 = 虚线灰、只剩卡头；摊开 = 实线白、参数行在头下面。
       *   .fold    常驻卡头（箭头 + N 项参数 · 行名…），收拢时点了 = 把条件参数改成这一支的
       *            值（写值闸在后头：弃用支点了弹回来说一句人话）。
       *   .accBody grid-rows 壳：参数行在头下面 0fr ↔ 1fr，240ms 收旧摊新。
       * 搜索态全支摊开、卡头照画但点不动。
       */
      const open =
        mode === 'search' ||
        node.on ||
        alwaysOpenCondKeys?.has(node.cond.key) === true ||
        (forceOpenKey !== null && treeHasKey(node.items, forceOpenKey))
      const condDef = defByKey.get(node.cond.key)
      if (open && node.on && node.cond.op === 'eq' && condDef?.field.control === 'switch') {
        const children = renderList(node.items, false, hasPrev)
        out.push(...children)
        if (children.length > 0) hasPrev = true
        continue
      }
      const tagText = condTagOf(node.cond)
      const valueLabel =
        condDef !== undefined
          ? condValueText(condDef, node.cond.value)
          : String(node.cond.value)
      const directRows = node.items.filter((it): it is RowNode => it.kind === 'row')
      const switchable =
        node.cond.op === 'eq' &&
        condDef !== undefined &&
        condDef.meta?.deprecated !== true &&
        blockedByOf(node.cond.key) === null
      out.push(
        <div
          key={`branch-${node.cond.key}-${node.cond.op}-${node.cond.value}`}
          className={s.tree}
          data-seam={expandedKey === node.cond.key || undefined}
        >
          <div className={s.branch}>
            <span className={s.tag}>{tagText}</span>
            <div className={open ? s.grp : `${s.grp} ${s.grpOff}`}>
              <button
                type="button"
                className={s.fold}
                aria-expanded={open}
                /* 只读态点不动（它是一条真的写值路径：点了 = 把条件参数改成这一支的值） */
                disabled={!switchable || open || readonly}
                data-tip={
                  !open && switchable && !readonly
                    ? tr('params.card.switchTo', { value: valueLabel })
                    : undefined
                }
                onClick={() => onEdit(node.cond.key, node.cond.value)}
              >
                {/* 箭头是形状不是字符（同报告页 / 历史抽屉）：闭着朝右、摊开朝下，绕自己中心转 90° */}
                <Icon name="chevronDown" size={12} className={ui.disclosureCaret} data-on={open} />
                <b className={s.foldCount}>
                  {tr('params.card.rowsCount', { count: directRows.length })}
                </b>
                <span className={s.foldHint}>{directRows.map((r) => r.def.label).join(' / ')}</span>
              </button>
              <div className={open ? `${s.accBody} ${s.accBodyOpen}` : s.accBody}>
                <div className={s.accBodyIn}>{renderList(node.items, !open)}</div>
              </div>
            </div>
          </div>
        </div>,
      )
      hasPrev = true
    }
    return out
  }

  return (
    <section
      className={danger ? `${s.card} ${s.cardDanger}` : s.card}
      data-danger={danger || undefined}
      data-gcode-pair={gcodePair || undefined}
      aria-label={title}
    >
      <h3 className={s.title}>
        <Highlight text={title} query={query} />
        {subtitle !== undefined && (
          <span className={s.subtitle}>
            <Highlight text={subtitle} query={query} />
          </span>
        )}
      </h3>

      <div className={s.body}>
        {towerActive && towerX !== undefined && towerY !== undefined && (
          <div className={s.tower}>
            {tower.render(
              towerX,
              towerY,
              /*
               * 地图右侧那一列：全部行平铺（不造树）—— 画布是给「调位置」用的，
               * 行在这只当参数清单；sep 照给（前一个行后面画线）。
               */
              <>
                {renderList(
                  fields.map((d) => ({ kind: 'row' as const, def: d, branches: [] })),
                )}
              </>,
            )}
          </div>
        )}
        {renderList(tree)}
      </div>
    </section>
  )
}
