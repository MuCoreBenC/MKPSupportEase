/*
 * 预设表（**列随类型变** + 常驻操作列）。本地表与云端表共用这一个件。
 *
 * ```
 * MKP 配置（5 列，没有喷嘴层高；「来源」列 2026-10-07 撤了 —— 来源在展开详情里说）
 * 名称                 机型      版本      时间    操作
 * A1.toml              A1       标准版    09-14   已应用
 * 副标题（备注）
 * A1MF_260628.toml     A1       快拆版…   09-14   [使用]
 *
 * 切片器配置（6 列，没有版本）
 * 名称                 机型      喷嘴  层高  时间    操作
 * MKPProcess A1 0.4…   A1       0.4   0.20  09-14   ● 已复制
 * ```
 *
 * # 副标题是备注，不是路径（2026-10-07 作者定；三轮收紧）
 *
 * 名称下面那行小字原来写「下载区 mkp · A1/FAST」这种盘上位置 —— 作者：「副标题不要
 * 这些，改用工作台的备注」。现在两张表两类来源、**互不干扰**：
 *
 *   本地表  备注覆盖账里用户改过的 → 那一版工作台写的 `remark` → 空着
 *   云端表  只读那一版工作台写的 `remark` → 空着（不读覆盖账、没有编辑格）
 *
 * 都没有备注就**空着**（空着**不占位** —— 没备注的行文件名自己垂直居中，有备注的行
 * 名字上移腾位置；位置文案不上副标题，路径永远在 `title` 里，不丢）。
 * 备注可以在展开详情里改（记进覆盖账：「更新不覆盖，删了重新下载才回到工作台那句」）。
 *
 * # MKP 和切片器是两种东西，列不一样
 *
 * 两种类型曾经硬塞进同一套列，于是 MKP 行的喷嘴 / 层高永远是「—」—— 占着两列说废话。
 * 作者原话：「MKP 没有喷嘴，没有层高就不要显示，不要占个位置在那里。那个版本的话呢，
 * 切片器没有版本的话就不要显示版本」。所以切分段控件时**表头列数真的跟着换**：
 *
 *   MKP 配置    名称 / 机型 / 版本 / 时间 / 操作（「来源」列 2026-10-07 撤了，详情里有）
 *   切片器配置  名称 / 机型 / 喷嘴 / 层高 / 时间 / 操作
 *
 * 不留空位、不画「—」占格。「类型」那一列也删了：分段控件已经把类型选定了，
 * 表里每一行都是同一种类型，再画一列写同一个词是重复。
 *
 * 「机型」是单独的一列 —— 机型下拉有「全部机型」一档，那一档下不写机型就分不出
 * 哪一行是哪台机器的。
 *
 * # 「版本」是一列，不是一个筛选器；而且**没有 `+N`**
 *
 * 筛选器的宽度随选项个数线性增长，列的宽度不随行数变 —— 版本再多也只是某一列多几个字。
 * 这一列**不可点、不排序、不分组**：做成可点的就等于把筛选器换个位置放回来。
 * 多个版本共用一个文件时用 `·` 把版本名**全写出来**，宽度不够由 CSS 截断（`title` 里是全的）——
 * `标准版 +2` 那种写法没了，作者看不懂它就是它的问题（见 `versionsText`）。
 *
 * # 「生效」按类型 / 按表各是各的
 *
 *   MKP 本地行   状态 已应用 / 未应用              操作 [使用] → 唯一底账（run/active-preset.json）
 *   MKP 云端行   状态 未获取 / 本地已有 / 有新版    操作 [下载] / [更新] / 灰字（本地已有不给）
 *                → `api.fetchCloudPreset()`（取回云端 + 落一份你的本地文件，**不改当前使用**）
 *   切片器本地行 状态 已放入 / 未放入              操作 [放入] → `api.copyToSlicer()`
 *   切片器云端行 状态 已下载 / 未下载              操作 [下载] → `api.downloadFiles()`（**照抛未实现**）
 *
 * 已生效 / 已下载 / 本地已有那一行的操作列是**灰字，不是按钮**：没有可点的动作。
 * 也**不做「取消应用」** —— 总得有一套在生效。
 *
 * # 操作列常驻，但右键菜单一个都没少
 *
 * `components/menu` 的文件头说「不做行尾的 ⋯ 按钮」，那一条针对的是**把整个菜单再开一个入口**。
 * 这里是作者选的另一件事：把**最常用的那一个动作**摆到明面上（`[应用]` / `[复制]` / `[下载]`），
 * 其余（置顶 / 复制 / 重命名 / 删除 / 在文件夹中显示 / 查看详情）仍然只在右键菜单里。
 *
 * # 表头 sticky 是硬要求
 *
 * 全局 CSS 把滚动条宽度置成 0（幽灵滚动条），滚起来没有任何位置参照 ——
 * 表头钉住是这个约定的配套，不是装饰。
 *
 * # 时间 / 大小：三种来源，title 分三句话
 *
 *   切片器云端行 `statFrom: 'file'` —— 真仓那份文件的字节数 + 上游 manifest 记的更新时间
 *   其余云端行   `PresetFileInfo.sizeText` / `.modifiedText` —— 按 path 的 FNV 哈希稳定推的演示值
 *   发布行       时间 = 发布 / 下载时刻（ISO）、大小 = TOML 字节数 —— 都不是编的
 *
 * **前端一行都不编**：拿不到就写「未知」并在 title 里说清为什么。
 * （用户自己那份的大小与时间**是真值**：后端扫盘拿的，`statFrom: 'file'` 那一档。）
 * 时间显示两种形态：行上只写 `MM-DD`、展开面板带年份 —— 见 `shortStatText` / `longStatText`。
 *
 * # 展开详情
 *
 * ```
 * ┌ [icon] 本地 A1 mini 涂胶…toml  在用 · 2.0 KB · 修改于 …   [收起] ┐  ← 卡头
 * ├ 左：版本 / 来源 / 来源地址 / 来源预设 / 后处理次数                │
 * ├ 右：更新信息 / 文件时间                                         │
 * ├ 文件位置（整行贯穿左右）                     [在访达中显示 ↗]    │
 * ├ 备注 / 归属                                         [编辑]      │
 * ├──────────────────────────────────────────────────────────────┤  ← 操作带 / 编辑带
 * │                          [归档…] [看正文] [修改参数]           │
 * │ 备注 […………………………]        [恢复默认] [取消] [保存]             │
 * └──────────────────────────────────────────────────────────────┘
 * ```
 *
 * 来源证据与 SHA 不在卡片里重复；完整路径在 title 里。
 *
 * 第五轮压高度、第六轮「文件详情」卡头、第七轮「名字回卡上」——都过了。第八轮照作者
 * 在 `lab/preset-edit-gallery.html` 第 11 条挑定的方案（原话：「现在你这个换的结构
 * 是没问题的，这次终于可以了」）把编辑这一块重排：
 *
 *   1. **展示行住进信息区**：「备注 / 归属」是两行（label 56px —— 与版本 / 来源 / 基于
 *      同一条刻度）+ 右端小胶囊「编辑」；不再是一块独立的「并排两格」（`.dEdits` 退役）。
 *   2. **编辑带折在卡底**：点「编辑」→ 卡底折开一条（高度 `grid-template-rows` 0↔1
 *      + 内容从上落下），备注一条、归属一条，**两条独立、可同开**；再点同一颗「编辑」
 *      收回。卡片自己 `overflow: hidden` 裁圆角（抽卡页 #11 那个关键改动 —— 条不再
 *      自己管圆角、不用任何负 margin）。
 *   3. **备注输入换成自增高 textarea**（原来是单行 input）：内容或**宽度**变了都重算
 *      高度（ResizeObserver 盯宽度 —— 抽卡页上「窗口拉窄高度不跟、打一个字才跳、
 *      拉回来不缩」那个坑，作者点名修过）。
 *   4. **保存成功自动回展示态**：靠「打开时的行数据指纹」—— 页面重读后指纹不匹配，
 *      带在渲染时自然合上（还是收起的动画）；失败指纹不变，留在带里把输入还给用户。
 *   5. 悬浮感照旧靠层次（无边框、轻影子）；卡头加一颗安静的「收起」（与点行同一件事）。
 */


import { Fragment, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { ContextMenuApi } from '../../components/menu'
/* 可输入 + 可选的组合框（机型 / 预设类型与「关联云端预设」同一件） */
import ComboField, { type ComboOption } from './ComboField'
/* 展开详情卡头那一枚文件图标（2026-10-10，参考稿的绿色文档图标 —— 本项目走描边风格） */
import Icon from '../../components/Icon'
/* 多选那一列的两颗框（表头全选 / 行勾选）走共用件 —— 全站勾与框的唯一出口 */
import Check from '../../components/check/Check'
import { useT, type StringKey } from '../../i18n'
/* 「在文件夹中打开」那颗的文案键（mac 说访达、Windows 说文件夹）与右键菜单同一条 */
import { REVEAL_LABEL_KEY } from '../../hooks/usePlatform'
import type { Machine } from '../../api'
/*
 * ★ 2026-10-14：原来这里 `import { machineToneKeyOf } from '../ui/machineTone'`，
 * 给机型胶囊落一个 `data-machine` 属性 —— a03「色彩收敛」之后**那个属性已经没有任何消费者**
 * （CSS 里没有 `[data-machine]` 选择器、探针也没读它），整条链（导入 + 变量 + 属性 +
 * `ui/machineTone.ts` 整个模块）一起删了。
 */
import { longStatText, shortStatText } from '../store/package'
/* 详情卡双列的中线自适应（量出来的，见那个文件的头注释） */
import { fitSplitWhenResized } from './splitFit'
/* 左列留白里的版本描述区（描述 + 蓝色模型地址 + 描述图片缩略图） */
import DescriptionBlock from './DescriptionBlock'
import { descriptionDataOf } from './descriptionData'
import { buildGuideIndex } from '../assets/guideAsset'
import { useCatalog } from '../home/useCatalog'
import {
  hasLocalCompatSituation,
  localVersionLabelOf,
  rangeText,
  requirementTextOf,
} from './presetDetailModel'
import { useClientIdentity } from '../shared/clientVersion'
import { clientBuildLabelOf, isPreviewClient } from '../shared/clientBuildLabel'
import {
  cloudBadgeOf,
  derivePresetStateOf,
  type PresetDerivedState,
} from './presetDerivedState'
/* a03：所有 WHY（悬停用）导入已随「去悬停提示」移除 */
import {
  ACTION_TEXT,
  archiveOpenText,
  ASSET_STATE_TEXT,
  ASSET_USE_TEXT,
  CLOUD_STATE_TEXT,
  DASH_,
  familyLayoutOf,
  LOCAL_DRAWER,
  LOCAL_UNREADABLE_TEXT,
  localUnreadableWhy,
  PARAMS_TEXT,
  PRESET_UNTRUSTED_NOTE,
  UPDATE_ACTION_TEXT,
  UPDATE_STATE_TEXT,
  KIND_AXIS_TEXT,
  LIVE_TEXT,
  USAGE_HINT,
  USAGE_KEY,
  usageCellText,
  identityRefOf,
  shortBranchOf,
  originCellOf,
  sourceLabelOf,
  UNKNOWN,
  versionsText,
} from './presetTree'
import type {
  FamilyMeta,
  LocateLink,
  LocateTarget,
  PresetCloudRow,
  PresetKindAxis,
  PresetLocalRow,
  PresetScopeAxis,
  PresetSort,
  PresetSortKey,
  PresetTableRow,
} from './presetTree'
import s from './PresetTable.module.css'

function blockedReasonI18nKey(
  reason: 'version-range' | 'schema' | 'capability' | 'field' | 'declaration' | 'invalid-content' | 'unknown',
): string {
  switch (reason) {
    case 'version-range':
      return 'versionRange'
    case 'invalid-content':
      return 'invalidContent'
    default:
      return reason
  }
}

/**
 * MKP 云端行操作列那一格（2026-10-09）：三态两种动作，**状态与动作用词都从一处出**
 * （[`CLOUD_LOCAL_TEXT`] / [`CLOUD_LOCAL_ACTION`] / [`CLOUD_LOCAL_WHY`]）。
 *
 * 「本地已有」那一档**不给按钮**：那颗按钮按下去没有意义（要改、要用都在本地表那一行上），
 * 而摆一个看起来能点的东西比不摆糟得多 —— 画一枚灰字，`title` 里说清该去哪儿。
 */
function CloudLocalAction({
  row,
  state,
  busy,
  onDownload,
}: {
  row: PresetCloudRow
  state: PresetDerivedState
  busy: boolean
  onDownload: (row: PresetTableRow) => void
}) {
  const tr = useT()
  /*
   * ★★ **这一格不再自己判**（2026-10-29 收口，2026-12-14 提升到统一派生事务）。
   *
   *   作者一天里连撞三次自相矛盾：徽章写「有新版」、详情头写「有新版」、按钮却是破折号；
   *   点完「更新」提示"已经是最新"，行上仍挂着「更新」。根因是同一件事有三套话术各算
   *   各的 —— 这一格只读 `derivePresetStateOf` 的结论，不直接问 row。
   */
  const st = state.status
  const model = state.updateModel
  if (model.state.kind === 'blocked') {
    const reason = tr(
      `presets.table.detail.blocked.reason.${blockedReasonI18nKey(model.state.reason)}` as StringKey,
    )
    return (
      <button
        type="button"
        className={s.updateBtn}
        data-debug-id="preset.list.update.blocked"
        disabled
        data-tip={reason}
      >
        {tr(UPDATE_ACTION_TEXT.update)}
      </button>
    )
  }
  if (st.action === 'none') {
    if (st.text === null) return null
    return (
      <>
        {st.warn && (
          <span className={s.actWarn} data-tip={tr('presets.table.inconsistent.title')}>
            {tr(st.text, st.params)}
          </span>
        )}
        {!st.warn && <span className={s.actNone}>{DASH_}</span>}
      </>
    )
  }
  /*
   * **「下载」与「更新」要分得开**（2026-10-20 作者：「我希望区分一下下载和更新啊，
   * 更新的话，就跟那本地的那个快捷操作里面的一样，用绿色背景吧」）。
   * `download` 是白底，`update` 是绿底（同一个 `.updateBtn`）。
   */
  const isUpdate = model.action.kind === 'update'
  const label = tr(
    isUpdate ? 'presets.tree.cloudLocalAction.stale' : 'presets.tree.cloudLocalAction.none',
  )
  /*
   * **进行中 = 一圈图标盖在字上，字只藏起来占位**（2026-10-29 作者两轮口径）：
   *   第一轮「不要因为我点了别的按钮就变回去」⇒ 状态改成按行的集合（在页面层）；
   *   第二轮「不希望它那个字变多了，因为它从两个字变成3个字，把按钮撑开了」+「用图标吧」
   *   ⇒ 不再换字，**字留在原地只 `visibility:hidden`**，图标绝对居中盖上去。
   *
   * 这样按钮宽度与空闲时**一模一样**：中文「下载」、英文 "Download"、将来的日文，
   * 都不会因为"进行中"那三个字更长而把操作列撑开（操作列是定宽 clamp，撑不开就顶破）。
   * "下载中 / Downloading" 仍然给屏幕阅读器与悬停看（`aria-label` / `title`），
   * 它在提示里，长度不再影响布局。
   *
   * `data-busy` 把 `:disabled` 那档浅灰收回实心 —— 它是在做事，不是不可点。
   */
  return (
    <button
      type="button"
      className={isUpdate ? s.updateBtn : s.actBtn}
      data-debug-id={isUpdate ? 'preset.list.update' : 'preset.list.download'}
      disabled={busy}
      data-busy={busy ? '' : undefined}
      aria-busy={busy || undefined}
      aria-label={
        busy
          ? tr(
              isUpdate
                ? 'presets.tree.cloudLocalAction.updating'
                : 'presets.tree.cloudLocalAction.downloading',
            )
          : undefined
      }
      data-tip={
        busy
          ? tr(
              isUpdate
                ? 'presets.tree.cloudLocalAction.updating'
                : 'presets.tree.cloudLocalAction.downloading',
            )
          : undefined
      }
      onClick={() => onDownload(row)}
    >
      <span className={s.actLabel}>{label}</span>
      {busy && <BusySpin />}
    </button>
  )
}

/**
 * 进行中那一圈。**盖在字上面**（绝对居中），字只藏不删 —— 按钮宽度一个字都不动。
 *
 * ★ 动效走 WAAPI：WKWebView 上 CSS animation 不播（同 `app/components/UpdateIndicator.tsx`）。
 * ★ `prefers-reduced-motion` 时不转：不转的辐条圈仍然读得出"在处理"，只是不晃。
 */
function BusySpin() {
  const ref = useRef<HTMLSpanElement | null>(null)

  useEffect(() => {
    const el = ref.current
    if (el === null) return
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const anim = el.animate([{ transform: 'rotate(0deg)' }, { transform: 'rotate(360deg)' }], {
      duration: 900,
      iterations: Infinity,
      easing: 'linear',
    })
    return () => anim.cancel()
  }, [])

  return (
    <span className={s.actSpin}>
      <span ref={ref}>
        <Icon name="progress" size={13} strokeWidth={2} />
      </span>
    </span>
  )
}

/**
 * **一枚能点着排序的表头**（2026-10-16 起；2026-11-15 作者：「带箭头的都没居中，
 * 我也希望加上箭头」）。
 *
 * # 布局
 *
 * - 居中列（机型 / 版本 / 时间）走**三格网格**：左 10px 空格、中间文字、右 10px 箭头。
 *   左右对称，文字真的落在列中线上；箭头锁在右缘，不再把文字挤偏。
 * - 名称列左对齐，走 flex，箭头仍跟在文字后面。
 * - `table-layout: fixed`：列宽由 th 的 clamp() 定死，箭头不撑列。
 *
 * # 什么时候显示
 *
 * 箭头**默认就露**（35%）；当前列实心；悬停提亮。六列都能排，得看得见。
 * 名称列默认「族优先」那一档没有方向，箭头整个藏起来（点一下才是 a-z）。
 *
 * 降序时 CSS 把箭头转 180°，不为"下"再造一枚图标：它是同一颗箭头换个向，
 * 不是两个相反的语义（`pin` / `pinOff` 那种才需要两枚）。
 */
function SortTh({
  label,
  colKey,
  cls,
  sort,
  onSort,
}: {
  label: string
  colKey: PresetSortKey
  cls: string
  sort: PresetSort
  onSort: (key: PresetSortKey) => void
}) {
  const on = sort.key === colKey
  const tr = useT()
  /*
   * 名称列**三循环**（2026-10-20），别的列两态 —— 提示要说清"点一下会变成什么"：
   * 默认档（族优先）没有方向，那一档不画箭头（CSS 按 `data-dir` 收起来）。
   */
  const next =
    !on
      ? tr('presets.table.sort.by', { label })
      : colKey === 'name'
        ? sort.dir === 'family'
          ? tr('presets.table.sort.az', { label })
          : sort.dir === 'asc'
            ? tr('presets.table.sort.desc', { label })
            : tr('presets.table.sort.default')
        : sort.dir === 'asc'
          ? tr('presets.table.sort.descCol', { label })
          : tr('presets.table.sort.asc', { label })
  return (
    <th
      className={cls}
      scope="col"
      aria-sort={
        !on
          ? 'none'
          : sort.dir === 'asc'
            ? 'ascending'
            : sort.dir === 'desc'
              ? 'descending'
              : 'other'
      }
    >
      <button
        type="button"
        className={s.sortBtn}
        data-on={on ? '1' : '0'}
        /* 降序时 CSS 把那颗箭头转 180°；默认（族优先）那一档没有方向，不画箭头 */
        data-dir={on ? sort.dir : undefined}
        onClick={() => onSort(colKey)}
        data-tip={next}
      >
        <span className={s.sortText}>{label}</span>
        {/* 常驻渲染、由 CSS 管显隐 —— 非当前列 hover 才淡淡露出（见上面那段） */}
        <Icon name="caret" className={s.caret} />
      </button>
    </th>
  )
}

interface Props {
  scope: PresetScopeAxis
  kind: PresetKindAxis
  rows: PresetTableRow[]
  /** 筛前条数 —— 空态要分清「被搜索词筛掉了」与「本来就没有」 */
  total: number
  /** 当前来源档下没有、但别的来源还有的行数：空态要指出它们在哪 */
  sourceElsewhere?: number
  query: string
  /**
   * 这张表自己的加载失败。
   *
   * 现在到不了这一支：整页三态（loading / error / ready）在 `PagePresets` 就拦住了。
   * 留着是因为**组件不该假设调用方一定先拦** —— 真后端上这两张表是两个不同的读，
   * 一个挂了另一个还能画，那时候这句话就有地方说了。
   */
  failure: string | null
  /** 摊在行上的右键菜单属性（自带 tabIndex） */
  triggerProps: ContextMenuApi<PresetTableRow>['triggerProps']
  /** 菜单正开在哪一行上。行要跟着高亮，否则弹出来之后看不出问的是谁 */
  activeKey: string | null
  /**
   * 展开详情的那一行（rowKey）。**状态放在页面层**：右键菜单里的「查看详情」
   * 也要能展开它，与行上那一下点击共享同一个状态（与参数页的 expandedKey 同构）。
   * null = 全部收起。同一时刻只开一行。
   */
  expandedKey: string | null
  onToggleExpand: (rowKey: string) => void
  /**
   * 行首那颗图钉：置顶 / 取消置顶。与右键菜单里那一项**同一个出口**（页面层
   * `togglePin`），表这边只管转发。
   */
  onPin: (row: PresetTableRow) => void
  /**
   * 这一行上某个动作是否正在跑。`动作:目标` 那套守卫的判断，按钮与右键菜单共用。
   * 按动作查而不是整行一个忙：同一行的「下载」与「使用」互不挡。
   */
  isBusy: (action: string, target: string) => boolean
  /**
   * 定位到来源那一行（「复制自 X」可点击那一格的落点）：切轴 + 展开 + 滚动 + 闪光
   * 全在页面层（与状态条「定位」同一个 overlay 机制），表这边只把点击交出去。
   */
  onLocate: (target: LocateTarget) => void
  /** 文件记录里点「定位」后的双行关联（原行 → 被定位行），表格上画箭头指向目标行 */
  locateLink?: LocateLink | null
  /** 表头那一列怎么排（页面层持有；落会话，切页回来不复位） */
  sort: PresetSort
  /** 点表头。同一列升 / 降互换，换列从升序起（时间列除外，见 `usePresetData`） */
  onSort: (key: PresetSortKey) => void
  /**
   * 这一份在归档区里有几个**旧版本**（按文件名对）。
   * `0` = 没有 → 展开详情里那一格**不显示**（没有 ≠ 未知，不必占一个"—"）
   */
  archiveCountOf: (fileName: string) => number
  /** 打开「旧版本」抽屉（归档的可视化在页面层的抽屉里，表这边只给入口） */
  onOpenArchive: (row: PresetTableRow) => void
  /**
   * 打开「本地这一份」抽屉（本地文件的正文：**只读**）。
   * ★ 2026-10-16 起只有**切片器档**的本地行用它 —— MKP 行的查看并进了「编辑」
   * 模态框的只读态（作者：「不需要什么看正文了，你就留一个编辑」）。
   */
  onOpenLocal: (row: PresetTableRow) => void
  /**
   * **「在文件夹中打开」**（第十六轮从右键菜单搬进详情卡：作者「『在文件夹中打开』放在
   * 路径右侧或同一行的合理位置」）。
   *
   * 与右键菜单那一颗**同一个动作、同一个词**（`REVEAL_LABEL_KEY`），不另起一套。
   * 省略 = 这一页不给这一颗（程序自己管理的区域打不开，见 `presets.page.why.reveal`）。
   */
  onReveal?: (row: PresetTableRow) => void
  /**
   * **「更新信息」右侧那颗「查看」**：看这一份**已经下载到本机**的正文（只读）。
   *
   * 切片器配置没有"跟云端哪一版"那套，行上却一样有「更新」——那一块原来整格是空的，
   * 用户看不到任何关于这次更新的字，也没有能点开看看的入口（2026-11-17 作者截图）。
   * 省略 = 这一页不给这一颗。
   */
  onView?: (row: PresetTableRow) => void
  /**
   * 开始改这一份（临时编辑那条链）。两边共一个入口：
   * 交付行只给"与目录一致"的那一份；我自己那份都能改（认不出是哪一类的不给）。
   */
  /**
   * **展开详情「快捷操作」里的「修改参数」**（2026-10-20 作者：「我希望是那个修改参数作为
   * 快捷操作……打开的是修改参数的模态框」）。
   *
   * 打开的是**参数表那一屏**（页面层 `openParams(row, false)`），与右键菜单里
   * 「修改参数」同一个动作 —— 「编辑」（改 TOML 正文）仍留在右键菜单里。
   * `locateUnsaved` 只从行上那枚「未保存」徽章传来：进去后自己滚到第一条改动项。
   */
  onParams: (row: PresetTableRow, locateUnsaved?: boolean) => void
  /** 本地表那一颗按钮：MKP 是「应用」，切片器是「复制」。两件事一个入口，由 `kind` 分 */
  onLive: (row: PresetLocalRow) => void
  /**
   * **MKP 本地行唯一的按钮：使用**（2026-10-09）。这一档只有 `presets-local/` 里那几行
   * （你自己那份本地文件）——「使用」= 把它设为当前生效。云端那一份的取用
   * （下载 / 更新 = 取回 + 落一份）在云端表，不走这里。
   */
  onUse: (row: PresetLocalRow) => void
  /** 云端表那一颗按钮。**真调 `downloadFiles`，照抛未实现** —— 不编假进度条 */
  onDownload: (row: PresetTableRow) => void
  /** 最新版不兼容当前客户端时，下载后端验证过的最后兼容版本 */
  onDownloadCompatible: (row: PresetTableRow, version: string) => void
  /** 打开这份预设的下载/更新记录弹窗（本地行与有本地认领者的云端行） */
  onOpenHistory: (row: PresetTableRow) => void
  /**
   * **本地行那颗「更新」**（2026-10-20 作者：「这个下面应该加一个更新按钮，就是说有新的时候
   * 就出现一个更新按钮。我点了之后，它就跟云端一样更新了，就不用跳转到云端那边去更新」）。
   *
   * 走的是**与云端行同一个入口**（`PagePresets.runUpdate`）—— 只是行从本地那一份来：
   * 「有新版」时给，点了就地消化（0 项直接落盘刷来源记录、有改动项顺势开「选择要更新的参数」）。
   */
  onUpdateLocal: (row: PresetLocalRow) => void
  /**
   * **机型目录**（`data.machines`）：详情面板「归属」编辑格的两个下拉的数据源
   * （机型 → 它的版本）。
   */
  machines: Machine[]
  /**
   * **备注覆盖账**（副标题的键 → 用户改过的备注）：详情面板「备注」格的当前值与
   * 「有没有覆盖」都从它读。**只有本地表的行有备注格** —— 云端行只读工作台那句
   * （`remarkKey === null`，见 `PresetRowBase.remarkKey`）。空对象 = 一个都没改过。
   */
  remarks: Record<string, string>
  /** 改备注（写覆盖账；写什么存什么，空也存；`null` = 恢复默认）。失败由页面说出来 */
  onSetRemark: (key: string, remark: string | null) => Promise<void>
  /** 改用户预设的归属（机型 / 版本，文件头那两行）。失败由页面说出来 */
  onSetAttribution: (
    row: PresetTableRow,
    machineId: string,
    versionId: string,
  ) => Promise<void>
  /** 当前结构规则对应的客户端适用范围（只读展示） */
  clientRangeText?: string | null
  /** 当前结构规则对应的测试版客户端范围（dev / 测试版展示） */
  clientPreviewRangeText?: string | null
  /**
   * 本机学习账（`run/usage.json`）：钥匙 → 后处理**成功**跑过的次数。
   *
   * 详情面板那一格「后处理 N 次」读它。空 Map = 一次都没跑过（换台设备从零学），
   * 不是错误 —— 所以那一格写「还没跑过」，不写「—」也不报错。
   * 钥匙在行上（`row.usageKey`），表这边不拿 `path` 现拼（口径两张表不同）。
   */
  usage: Map<string, number>
  /**
   * **通用多选**（2026-12-16：备份 / 移入回收站共用）。省略 = 平常那张表。
   *
   * 给了这一格，表就多出**最左一列复选框**，而且**点行 = 勾选**（不再展开）——
   * 两件事必须一起变：只加复选框、点行还展开的话，用户在选东西时每点一行就弹一张卡。
   *
   * 判据（谁能勾）不在表里：`whyNot` 由页面给（唯一实现 `removeWhyNotOf`），
   * 表只负责画与转发 —— 与这一页别处「结论只算一次」同一条规矩。
   */
  selection?: {
    /** 已经勾上的（`rowKey`） */
    keys: Set<string>
    /** 这一行为什么不能勾。`undefined` = 能勾 */
    whyNot: (row: PresetTableRow) => string | undefined
    /** 单行切换（复选框 / 键盘无障碍路径） */
    onToggle: (rowKey: string) => void
    /** 拖选涂选：整段统一设成 shouldSelect（起点那一下决定勾还是取消） */
    onPaint: (rowKey: string, shouldSelect: boolean) => void
    /** 表头那颗全选 / 取消全选（页面按「能勾的那几行」算） */
    onAll: () => void
    onNone: () => void
  }
  /**
   * 设置页那一格「复制出来的也跟着云端更新」（2026-10-20，出厂 = 关）。
   *
   * **关**时复制 / 导入出来的那几份是**独立的一份**：它们不认云端 —— 云端换版时
   * 本地行不许挂「有新版」（作者：「我设置里面没开，它就不应该把那些复制出来的也显示，
   * 它就只显示那一个」）。**开**时与原件同权，照挂。
   *
   * 判据只有这一格（后端 `presets.copiesFollowCloud`）：这里不按名字、不按来源记录自己猜。
   */
  copiesFollow: boolean
}

/**
 * 展开 / 收起详情卡时，临时给 `.dFoldIn` 挂合成层提示（`will-change: opacity, transform`）。
 *
 * ★ 只在动画期间挂，演完（含被打断 / 动画被取消）立刻撤：常驻会让 Chromium/WebView2
 *   把整张卡一直画在独立合成层里（文字失去次像素抗锯齿，复用旧栅格化），Windows 1×
 *   屏上就是「展开之后糊了」；macOS Retina 2× 看不出差别，所以只有 Windows 报。
 */
function armDetailLayer(el: HTMLElement | null): () => void {
  if (el === null) return () => {}
  el.style.willChange = 'opacity, transform'
  return () => {
    if (el.style.willChange === 'opacity, transform') el.style.willChange = ''
  }
}

export default function PresetTable({
  scope,
  kind,
  rows,
  total,
  sourceElsewhere,
  query,
  failure,
  triggerProps,
  activeKey,
  isBusy,
  /** 展开详情的那一行(rowKey)。状态在页面层(右键菜单也要能展开它) */
  expandedKey,
  onToggleExpand,
  onPin,
  onLocate,
  locateLink = null,
  sort,
  onSort,
  archiveCountOf,
  onOpenArchive,
  onOpenLocal,
  onReveal,
  onView,
  onParams,
  onLive,
  onUse,
  onDownload,
  onDownloadCompatible,
  onOpenHistory,
  onUpdateLocal,
  machines,
  remarks,
  onSetRemark,
  onSetAttribution,
  clientRangeText,
  clientPreviewRangeText,
  usage,
  copiesFollow,
  selection,
}: Props) {
  /* 这一个布尔决定表头有几列、每行画哪几格。两处都读它，不许各判一次 */
  const mkp = kind === 'mkp'
  const tr = useT()
  /* 描述图片的寻址索引（资产台账 + 目录文件 + LQIP），跨页缓存，一次建好 */
  const cat = useCatalog()
  const descIndex = useMemo(
    () => buildGuideIndex(cat.assets, cat.catalogFiles, cat.assetLqip),
    [cat.assets, cat.catalogFiles, cat.assetLqip],
  )
  /*
   * 多选那一路的量：`select === null` = 没在多选。表头那颗框的半选态与
   * 「全选 / 取消全选」都从这两份集合算 —— 只算一次，散在各行里各判一遍会算歪。
   */
  const select = selection ?? null
  const selectable = select === null ? [] : rows.filter((r) => select.whyNot(r) === undefined)
  const allChosen =
    select !== null && selectable.length > 0 && selectable.every((r) => select.keys.has(r.rowKey))
  const someChosen = select !== null && selectable.some((r) => select.keys.has(r.rowKey))

  /*
   * 拖选（2026-12-16）：按下第一行就切换它，并把这次的“勾 / 取消”记进 ref；
   * 拖过的行统一应用同一状态。用 ref 而非 state —— pointermove 每一格都重渲染没必要。
   * 不用 setPointerCapture：那会把事件钉在起点行，别的行就收不到 enter。
   */
  const paintRef = useRef<{ shouldSelect: boolean; seen: Set<string> } | null>(null)
  const inSelect = select !== null
  useEffect(() => {
    if (!inSelect) {
      paintRef.current = null
      return
    }
    const stop = () => {
      paintRef.current = null
    }
    window.addEventListener('pointerup', stop)
    window.addEventListener('pointercancel', stop)
    return () => {
      window.removeEventListener('pointerup', stop)
      window.removeEventListener('pointercancel', stop)
      paintRef.current = null
    }
  }, [inSelect])

  /*
   * **图钉**：多选模式不加（最左是复选框，再塞一颗图钉会把两套钩子挤在一起）；
   * 其余两张表都加 —— 置顶的底色已经撤了，不给图钉的话切片器那张表就看不见置顶了。
   *
   * **族视图（A）只在 MKP 本地表的「名称 / 族优先」那一档铺**：
   *   · 切片器那张表还是不分组（它还没有这套来路账的读法）；
   *   · 按机型 / 时间 / a-z 排的时候是平表（列排序说一列的事，族轨说另一件事）。
   * 布点用的是**来路账**（`originPath`），不是文件名里的 ` copy`。
   */
  /* 详情里的「当前客户端」用全站共享快照：一次 IPC，不在每行各问一次 */
  const clientIdentity = useClientIdentity()
  const appVersion = clientIdentity.version
  const showPins = select === null
  const familyView =
    showPins && mkp && scope === 'local' && sort.key === 'name' && sort.dir === 'family'
  const displayRows: { row: PresetTableRow; meta: FamilyMeta | null }[] = familyView
    ? familyLayoutOf(rows)
    : rows.map((row) => ({ row, meta: null }))

  /*
   * 置顶 / 排序 / 筛选会改变数据行的先后顺序：先量旧位置、再量新位置，用 FLIP 滑过去。
   * 展开 / 收起只插入详情行、不改数据行的顺序 —— 展开时下面的行由详情格撑高带着
   * 往下走。这里若照跑 FLIP，就会把它们先拉回旧位置再滑下来。只有顺序真变了才演。
   */
  const tbodyRef = useRef<HTMLTableSectionElement | null>(null)
  const wrapRef = useRef<HTMLDivElement | null>(null)
  const contentRef = useRef<HTMLDivElement | null>(null)
  const flipTops = useRef<Map<string, number>>(new Map())
  const flipOrder = useRef<string[]>([])
  useLayoutEffect(() => {
    const body = tbodyRef.current
    if (body === null) return
    const keys = displayRows.map((d) => d.row.rowKey)
    const reordered =
      keys.length !== flipOrder.current.length ||
      keys.some((key, i) => key !== flipOrder.current[i])
    flipOrder.current = keys

    const next = new Map<string, number>()
    const moved: { el: HTMLTableRowElement; delta: number }[] = []
    body
      .querySelectorAll<HTMLTableRowElement>('tr[data-rowkey], tr[data-detail-rowkey]')
      .forEach((el) => {
        const key = el.dataset.rowkey ?? `${el.dataset.detailRowkey ?? ''}::detail`
        /* offsetTop 量的是布局位置：上一轮 FLIP 还在播时也不会读到半途的 transform */
        const top = el.offsetTop
        next.set(key, top)
        const prev = flipTops.current.get(key)
        if (prev !== undefined && Math.abs(prev - top) > 0.5) moved.push({ el, delta: prev - top })
      })
    flipTops.current = next
    if (!reordered || moved.length === 0 || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    for (const { el, delta } of moved) {
      el.animate([{ transform: `translateY(${delta}px)` }, { transform: 'translateY(0)' }], {
        duration: 260,
        easing: 'cubic-bezier(.2,.8,.2,1)',
      })
    }
  }, [displayRows])

  /*
   * 展开：详情格从 0 高撑到自然高，下面的行顺着下移；内容层同拍落下 + 渐显。
   * 收起 / 换行：旧卡留住一程把格高收回 0 后再卸载，新卡同时展开 —— 不瞬间换卡。
   */
  const [closingKey, setClosingKey] = useState<string | null>(null)
  const expandedRef = useRef(expandedKey)
  const foldSeq = useRef(0)
  const switchingRef = useRef(false)
  const scrollTimer = useRef<number | null>(null)
  const detailKey = expandedKey ?? closingKey
  useLayoutEffect(() => {
    const prev = expandedRef.current
    switchingRef.current = prev !== null && prev !== expandedKey
    expandedRef.current = expandedKey
    setClosingKey(prev !== null && prev !== expandedKey ? prev : null)
  }, [expandedKey])

  /*
   * 自然高量内层：连点时格高可能正被上一轮动画压在 0，量它就等于量了个 0，
   * 动画会被跳过。每次起新动画前把这一格上残留的动画全取消，不叠着播。
   */
  useLayoutEffect(() => {
    foldSeq.current += 1
    if (expandedKey === null) return
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    const body = tbodyRef.current
    if (body === null) return
    const detail = Array.from(
      body.querySelectorAll<HTMLTableRowElement>('tr[data-detail-rowkey]'),
    ).find((el) => el.dataset.detailRowkey === expandedKey)
    if (detail === undefined) return
    const fold = detail.querySelector<HTMLElement>(`.${s.dFold}`)
    if (fold === null) return
    const inner = fold.querySelector<HTMLElement>(`.${s.dFoldIn}`)
    const natural = inner?.getBoundingClientRect().height ?? fold.getBoundingClientRect().height
    fold.getAnimations().forEach((a) => a.cancel())
    inner?.getAnimations().forEach((a) => a.cancel())
    /* 取消上一轮动画后顺手撤掉合成层提示（演到一半被打断时它不会自己走「演完」） */
    if (inner != null) inner.style.willChange = ''

    /*
     * 卡片底边越过滚动容器时补上刚够看全的一段。换行时旧卡还占着位置，
     * 先量会把新卡算到错误的位置 —— 等旧卡收完（200ms）再量终态。
     */
    if (scrollTimer.current !== null) window.clearTimeout(scrollTimer.current)
    const reveal = () => {
      const wrap = wrapRef.current
      if (wrap === null) return
      const below = detail.getBoundingClientRect().bottom - wrap.getBoundingClientRect().bottom
      if (below > 0) {
        wrap.scrollTo({
          top: wrap.scrollTop + below + 12,
          behavior: reduce ? 'auto' : 'smooth',
        })
      }
    }
    if (switchingRef.current) scrollTimer.current = window.setTimeout(reveal, 210)
    else reveal()
    if (reduce || natural <= 0) {
      return () => {
        if (scrollTimer.current !== null) window.clearTimeout(scrollTimer.current)
      }
    }
    const disarm = armDetailLayer(inner ?? null)
    const anim = fold.animate([{ height: '0px' }, { height: `${natural}px` }], {
      duration: 240,
      easing: 'cubic-bezier(0.4, 0, 0.2, 1)',
    })
    const innerAnim = inner?.animate(
      [
        { opacity: 0, transform: 'translateY(-10px)', offset: 0 },
        /* 内容先显出来，末行没有下方行可推时也看得见在展开 */
        { opacity: 1, offset: 0.58 },
        { opacity: 1, transform: 'translateY(0)', offset: 1 },
      ],
      { duration: 240, easing: 'cubic-bezier(0.4, 0, 0.2, 1)' },
    )
    void anim.finished.then(disarm, disarm)
    if (innerAnim !== undefined) void innerAnim.finished.then(disarm, disarm)
    return () => {
      disarm()
      if (scrollTimer.current !== null) window.clearTimeout(scrollTimer.current)
    }
  }, [expandedKey])

  useLayoutEffect(() => {
    const seq = ++foldSeq.current
    if (
      closingKey === null ||
      window.matchMedia('(prefers-reduced-motion: reduce)').matches
    ) {
      setClosingKey(null)
      return
    }
    const body = tbodyRef.current
    if (body === null) return
    const detail = Array.from(
      body.querySelectorAll<HTMLTableRowElement>('tr[data-detail-rowkey]'),
    ).find((el) => el.dataset.detailRowkey === closingKey)
    const fold = detail?.querySelector<HTMLElement>(`.${s.dFold}`)
    if (fold === undefined || fold === null) {
      setClosingKey(null)
      return
    }
    const inner = fold.querySelector<HTMLElement>(`.${s.dFoldIn}`)
    const natural = inner?.getBoundingClientRect().height ?? fold.getBoundingClientRect().height
    fold.getAnimations().forEach((a) => a.cancel())
    inner?.getAnimations().forEach((a) => a.cancel())
    if (inner != null) inner.style.willChange = ''
    if (natural <= 0) {
      setClosingKey(null)
      return
    }
    const disarm = armDetailLayer(inner)
    const anim = fold.animate([{ height: `${natural}px` }, { height: '0px' }], {
      duration: 200,
      easing: 'cubic-bezier(0.4, 0, 0.2, 1)',
      fill: 'forwards',
    })
    inner?.animate(
      [
        { opacity: 1, transform: 'translateY(0)' },
        { opacity: 0, transform: 'translateY(-8px)' },
      ],
      { duration: 160, easing: 'cubic-bezier(0.4, 0, 0.2, 1)', fill: 'forwards' },
    )
    void anim.finished.then(
      () => {
        disarm()
        if (foldSeq.current === seq) setClosingKey(null)
      },
      () => {
        disarm()
      },
    )
    return disarm
  }, [closingKey])

  /*
   * 展开卡底部那两条编辑带（备注 / 归属）的开关 —— 2026-10-10 第八轮。
   * 存的是**打开那一刻的行数据指纹**（见下面每行的 `remarkBand / attrBand`）：
   * 页面重读后（保存成功 / 恢复默认）指纹对不上，渲染时自然回到展示态 ——
   * 与原来「key 重挂载」同一件事，但现在带是常驻 DOM（收起动画要靠它），
   * 所以由指纹来判。失败时指纹不变，带留在原地把输入还给用户。
   * 同一时刻只有一行展开，所以一份状态就够；换行 / 收起行由下面的 effect 清掉。
   */
  const [bands, setBands] = useState<{ remark: string | null; attr: string | null }>({
    remark: null,
    attr: null,
  })
  useEffect(() => {
    setBands({ remark: null, attr: null })
  }, [detailKey])

  /*
   * 详情卡双列的**中线自适应**（2026-10-30，作者：「线再往左一点，右边那三行就能
   * 变两行」）。任何时刻最多一张卡（换行同帧换卡），所以一只 ref 就够。
   *
   * 为什么在 `useLayoutEffect` 里量：这一刻 DOM 已挂好、还没绘制 —— 量完立刻定列宽，
   * 用户第一眼看到的就是量过的那版。交给 `useEffect` 会先按 0.5 画一帧再挪线（能看见跳）。
   * 之后只在**宽度变了**时重量（窗口缩放 / 换页签），那一路由 rAF 合并。
   */
  const colsRef = useRef<HTMLDivElement | null>(null)
  useLayoutEffect(() => {
    const cols = colsRef.current
    if (cols === null) return
    return fitSplitWhenResized(cols)
  }, [detailKey])

  /*
   * **本地 / 云端各记一条滚动位置**（2026-10-30 作者：「我点了那个来源，如果它是云端，
   * 我希望本地的位置一点都不变……切回本地时跟离开时一模一样，不要又回最上面」）。
   *
   * 两张表共用这一个滚动容器（`.wrap`）：换 scope 时不重建 DOM，`scrollTop` 还是上一张表
   * 那个数字 —— 新内容一矮就被夹回去（看着像"回到了最上面"），高度相近时又停在一个
   * 跟这边内容无关的位置。所以按 scope 分开记，换回来按记录摆回去。
   *
   * 记的时机是**滚动时**（`onScroll`），不是换 scope 时现读：那时读到的已经是新内容
   * 夹过的数字了。
   */
  const scrollMemo = useRef<Record<string, number>>({})
  useLayoutEffect(() => {
    const el = wrapRef.current
    if (el === null) return
    el.scrollTop = scrollMemo.current[scope] ?? 0
  }, [scope])

  /*
   * 收起没有动画：`onToggleExpand` 直接换键，旧行同帧卸载 —— 任何时刻最多一张卡。
   * 若播淡出，内容还占着整行高度，看到的是「先淡 → 停一下 → 整行突然消失」；
   * 换行时还会两卡同开。展开才有动画（格高 + 内容同拍），见上面的 effect 与 CSS。
   */

  /** 空表三种话，说的是三件不同的事 —— 混成一句「没有数据」就查不出是哪一件 */
  const emptyText = (): string => {
    if (failure !== null) return tr('presets.table.empty.failed', { detail: failure })
    if (total === 0) {
      /* 当前来源为空、但别的来源还有：告诉用户去哪找，别让他以为文件没了 */
      if (scope === 'local' && (sourceElsewhere ?? 0) > 0) {
        return tr('presets.table.empty.sourceElsewhere', {
          count: String(sourceElsewhere),
        })
      }
      /* MKP 那一档是一对表（本地 / 云端），空表按表说 —— 本地是你自己那份，云端是云端 */
      if (mkp) {
        return scope === 'local'
          ? tr('presets.table.empty.mkpLocal')
          : tr('presets.table.empty.mkpCloud')
      }
      return scope === 'local'
        ? tr('presets.table.empty.slicerLocal', { kind: tr(KIND_AXIS_TEXT[kind]) })
        : tr('presets.table.empty.slicerCloud', { kind: tr(KIND_AXIS_TEXT[kind]) })
    }
    return tr('presets.table.empty.filtered', { total, query: query.trim() })
  }

  /** 两列时间各写月-日；悬停给完整 `YYYY-MM-DD HH:mm`，不拿 mtime 或发布时间顶 */
  const timeCell = (raw: string | undefined) => (
    <td className={s.stat}>
      <span data-tip={longStatText(raw) ?? tr(UNKNOWN)}>
        {shortStatText(raw) ?? tr(UNKNOWN)}
      </span>
    </td>
  )

  return (
    <div className={s.hold}>
      {/*
       * ============ 表头**不在滚动容器里**（2026-11-01 第六次改） ============
       *
       * 作者连着四张截图：「上沿偶尔露出一条背景」「整行那么高、还是被压扁的」。
       * 前三版都在给 **sticky** 打补丁（`top: -1px`、`thead` 加底色、负层级底色带），
       * 越补越糟 —— 因为问题不在那几像素：sticky 在 WKWebView 里会被单独合成，
       * 滚动时那张层缓存不失效就闪残影，遮罩层与表体重绘不同步就露出半张表。
       *
       * 现在**不用 sticky 了**：表头一张表、正文一张表，两张共用同一份 `<colgroup>`
       * （`table-layout: fixed` + 同一套列宽 ⇒ 列必然对齐）。表头是普通元素，永远
       * 待在滚动容器上方 —— 没有粘性层，也就没有残影可留。
       *
       * 附带好处：滚动容器里只剩一个孩子，`glideIntoView` 的「定位」动画又能用了
       * （有 sticky 时被 `hasSticky` 守卫挡掉，只能瞬跳）。
       */}
      <table
        className={`${s.table} ${s.headTable}`}
        data-selecting={select !== null}
        data-pins={showPins ? 'true' : 'false'}
      >
        <colgroup>
          {select !== null && <col className={s.thCheck} />}
          <col />
          <col className={s.thMachine} />
          {mkp ? (
            <col className={s.thVersion} />
          ) : (
            <>
              <col className={s.thNum} />
              <col className={s.thNum} />
            </>
          )}
          <col className={s.thTime} />
          <col className={s.thAct} />
        </colgroup>
          <thead className={s.head}>
            <tr>
              {/*
               * **多选那一列**（2026-10-29）：最左、固定 34px，只在多选模式下存在。
               * 表头那颗是**全选**（原生 checkbox，半选态由 `indeterminate` 画）；
               * 它只勾"能删的"那几行 —— 勾一个不能删的只会让下面的「删除选中」按下去没反应。
               */}
              {select !== null && (
                <th className={s.thCheck} scope="col">
                  <span data-tip={tr('presets.table.select.allTitle')}>
                    {/* 共用件 `Check`（全站勾与框的唯一出口，见 `components/check`）——
                        半选走它的 `indeterminate`，不自己画横杠 */}
                    <Check
                      checked={allChosen}
                      indeterminate={someChosen && !allChosen}
                      disabled={selectable.length === 0}
                      ariaLabel={tr('presets.table.select.allAria')}
                      onChange={(next) => (next ? select.onAll() : select.onNone())}
                    />
                  </span>
                </th>
              )}
              {/*
               * **每一列都能点着排序**（2026-10-16 作者：「表头加上排序吧……名称排序，
               * 机型排序，所有的都排序，时间也排序」）。
               *
               * ★「操作」那一列**不排** —— 它不是数据列，排它没有意义。
               * ★ 置顶**不参与**：置顶的那几份永远压在最上面（那是另一件事的判据），
               *   列排序只决定"同一堆里谁在前"。
               */}
              <SortTh label={tr('presets.table.col.name')} colKey="name" cls={s.thName} sort={sort} onSort={onSort} />
              <SortTh label={tr('presets.table.col.machine')} colKey="machine" cls={s.thMachine} sort={sort} onSort={onSort} />

              {/*
               * 这里就是「列数真的跟着换」那一下：MKP 只有版本，切片器只有喷嘴 + 层高。
               * 另一种类型的那几列**整个不渲染**，不是渲染成空的 —— 空格子照样占宽度。
               */}
              {mkp ? (
                <SortTh label={tr('presets.table.col.version')} colKey="version" cls={s.thVersion} sort={sort} onSort={onSort} />
              ) : (
                <>
                  <SortTh label={tr('presets.table.col.nozzle')} colKey="nozzle" cls={s.thNum} sort={sort} onSort={onSort} />
                  <SortTh label={tr('presets.table.col.layer')} colKey="layer" cls={s.thNum} sort={sort} onSort={onSort} />
                </>
              )}

              {/*
               * 两档同一个列宽、同一个排序键（换档不左右跳）：
               * 云端说“发布时间”，本地说“修改时间”，值也各读各的。
               */}
              <SortTh
                label={tr(
                  scope === 'cloud'
                    ? 'presets.table.col.publishedTime'
                    : 'presets.table.col.modifiedTime',
                )}
                colKey="displayTime"
                cls={s.thTime}
                sort={sort}
                onSort={onSort}
              />

              {/*
               * 「来源」列撤了（2026-10-07 作者：「来源不用显示在右侧」）——
               * 它还在展开详情的「来源」格里（那里还能点「复制自 X」定位）。
               */}
              <th className={s.thAct} scope="col">
                {tr('presets.table.col.act')}
              </th>
            </tr>
          </thead>
      </table>

      <div
        className={s.wrap}
        ref={wrapRef}
        /*
         * 一直在记"当前这一档停在哪儿"。不靠换 scope 那一刻去读：那一刻读到的
         * 已经是新内容夹过的数字了（见上面 `scrollMemo` 那段）。
         */
        onScroll={(e) => {
          scrollMemo.current[scope] = e.currentTarget.scrollTop
        }}
      >
        <div className={s.scrollContent} ref={contentRef}>
        <table className={s.table} data-selecting={select !== null} data-pins={showPins ? 'true' : 'false'}>
        <colgroup>
          {select !== null && <col className={s.thCheck} />}
          <col />
          <col className={s.thMachine} />
          {mkp ? (
            <col className={s.thVersion} />
          ) : (
            <>
              <col className={s.thNum} />
              <col className={s.thNum} />
            </>
          )}
          <col className={s.thTime} />
          <col className={s.thAct} />
        </colgroup>

          <tbody ref={tbodyRef}>
            {displayRows.map(({ row, meta }) => {
              const version = versionsText(tr, row.versions)
              /*
               * 机型识别色（2026-10-08 起、a03「色彩收敛」收掉）：`A1` 与 `A1 mini` 只差
               * 四个字母，作者曾在真机上把 A1 那行看成 A1 mini、点了下载才发现 —— 那一版
               * 给每个机型配了色、按 `data-machine` 上色。**色彩收敛后那套色表整链已删**
               * （CSS 无 `[data-machine]` 选择器、探针也不读），机型列现在只当文字看。
               */
              /*
               * 行左边那道绿竖线只标**「正在生效的那一份」**：本地表是 live（MKP 已应用 /
               * 切片器已复制），云端表是 applied（仓库里那一份就是你在用的那一份）。
               * 云端的「已下载」不画线 —— 下载不等于生效，九行里有八行带绿线那道线就没意思了。
               */
              const inUse = row.scope === 'local' ? row.live : row.applied
              /* 各动作各记各的忙：同一行的下载与使用互不挡 */
              const downloadBusy = isBusy('download', row.rowKey) || isBusy('update', row.rowKey)
              const useBusy = isBusy('use', row.rowKey)
              const liveBusy = isBusy('live', row.rowKey)
              const remarkBusy = isBusy('remark', row.rowKey)
              const attrBusy = isBusy('attribution', row.rowKey)
              /*
               * **一行只派生一次**（2026-12-14）：徽章、详情头、操作列、快捷操作、
               * 右键入口与 handler 都只读这一份结果。状态/动作/能不能点不再在视图里拼。
               */
              const derived = derivePresetStateOf(tr, row, copiesFollow, appVersion)
              const updateModel = derived.updateModel
              const blockedState = updateModel.state.kind === 'blocked' ? updateModel.state : null
              const compatibleDownload =
                updateModel.action.kind === 'download-compatible' ? updateModel.action.version : null
              const { status, updateState, detached, pausedNewVersion } = derived
              const statusText = status.text === null ? null : tr(status.text, status.params)
              /* 当前发布由表按来源资产键算好；详情不再拿行自身归属现拼 */
              const currentReleaseVersion = row.currentReleaseVersion ?? null
              const currentReleasePublishedAt = row.currentReleasePublishedAt ?? null
              /*
               * 「本地这一份」四格只读 `localSituation`（流水 + 文件尾的合并视图）：
               * 版本、下载客户端、下载时间、正文改过没。客户端升级不改前三格。
               * 旧后端没有 situation ⇒ 退回来源版本，devRev 不再截 7 位当版本号。
               */
              const situation = row.localSituation
              const localVersion =
                situation?.presetVersion ?? row.basedOnFacts?.sourceReleaseVersion ?? null
              const localVersionLabel = localVersionLabelOf(
                localVersion,
                row.basedOnFacts?.devRev ?? null,
                row.basedOnFacts?.identityKind ?? null,
              )
              const localVersionText =
                localVersion ??
                (localVersionLabel === null
                  ? tr(UNKNOWN)
                  : tr(localVersionLabel.key, localVersionLabel.params))
              /* 最近操作客户端与时间只认同一条最近成功记录；旧数据退回首次下载记录。 */
              const hasLastTx = situation?.lastTransactionAt != null
              const lastKind = hasLastTx
                ? (situation?.lastTransactionKind ?? null)
                : situation?.downloadedUnix != null
                  ? 'download'
                  : null
              const lastClientVersion = hasLastTx
                ? (situation?.lastClientVersion ?? null)
                : (situation?.clientVersion ?? null)
              const lastBuildKind = hasLastTx
                ? (situation?.lastClientBuildKind ?? null)
                : (situation?.clientBuildKind ?? null)
              const lastAt = hasLastTx
                ? (situation?.lastTransactionAt ?? null)
                : (situation?.downloadedUnix ?? null)
              const buildLabel = clientBuildLabelOf(lastBuildKind, lastClientVersion, tr)
              const lastKindPrefix =
                lastKind === 'update'
                  ? `${tr('presets.transactions.type.update')} · `
                  : lastKind === 'download'
                    ? `${tr('presets.transactions.type.download')} · `
                    : ''
              const snapshot = situation?.compatibility ?? null
              const verdict = situation?.compat ?? null
              /* 未下载的云端行没有本地判定事实，不画发布范围，避免无意义未知 */
              const rangeTone =
                verdict?.version.pass === true
                  ? s.compatOk
                  : verdict?.version.pass === false
                    ? s.compatBad
                    : undefined
              const releaseRangeText =
                (isPreviewClient(clientIdentity.buildKind, appVersion) && clientPreviewRangeText
                  ? clientPreviewRangeText
                  : null) ??
                rangeText(tr, snapshot) ??
                clientRangeText ??
                null
              const releaseRangeRow = !hasLocalCompatSituation(situation) ? null : (
                <div className={s.dRow} data-debug-id="preset.compatibility.contract">
                  <span className={s.dKey}>
                    {tr('presets.table.detail.compat.releaseRange')}
                  </span>
                  <span className={rangeTone === undefined ? s.dVal : `${s.dVal} ${rangeTone}`}>
                    {releaseRangeText ?? tr(UNKNOWN)}
                  </span>
                </div>
              )
              /*
               * 「最初下载时间」问的是这份字节第一次落地的时刻：流水首条优先。
               * 旧账没有流水时退回运行时索引（那一格会被同版重下刷新，语义不如流水准）。
               */
              const obtainedUnix = situation?.firstDownloadedUnix ?? row.obtainedUnix ?? null
              const localModifiedText =
                row.localModifiedText ?? (row.scope === 'local' ? row.modifiedText : null) ?? null
              const hasLocalFile =
                row.scope === 'local' || localVersion !== null || row.localModifiedText != null
              const localFileSection = !hasLocalFile ? null : (
                <section className={s.dSec}>
                  <div className={s.dSecHead}>
                    <Icon name="doc" size={13} className={s.dSecIcon} />
                    <span>{tr('presets.table.detail.localFileGroup')}</span>
                  </div>
                  <div className={s.dKvs}>
                    <div className={s.dRow}>
                      <span className={s.dKey}>
                        {tr('presets.table.detail.key.localVersion')}
                      </span>
                      <span className={s.dVal}>{localVersionText}</span>
                    </div>
                    <div className={s.dRow}>
                      <span className={s.dKey}>
                        {tr('presets.table.detail.more.modified')}
                      </span>
                      <span className={s.dVal}>
                        {localModifiedText === null
                          ? tr(UNKNOWN)
                          : (longStatText(localModifiedText) ?? tr(UNKNOWN))}
                      </span>
                    </div>
                  </div>
                </section>
              )
              const hasDownloadInfo =
                situation !== undefined ||
                lastClientVersion !== null ||
                lastAt !== null ||
                obtainedUnix !== null
              const downloadInfoSection = !hasDownloadInfo ? null : (
                <section className={s.dSec}>
                  <div className={s.dSecHead}>
                    <Icon name="clock" size={13} className={s.dSecIcon} />
                    <span>{tr('presets.table.detail.downloadInfo')}</span>
                  </div>
                  <div className={s.dKvs}>
                    <div className={s.dRow}>
                      <span className={s.dKey}>
                        {tr('presets.table.detail.key.lastTransactionClient')}
                      </span>
                      <span className={s.dVal}>
                        {lastClientVersion == null
                          ? tr('presets.table.detail.more.none')
                          : `${lastKindPrefix}${lastClientVersion}${
                              buildLabel === null ? '' : ` · ${buildLabel}`
                            }`}
                      </span>
                    </div>
                    <div className={s.dRow}>
                      <span className={s.dKey}>
                        {tr('presets.table.detail.key.lastTransactionTime')}
                      </span>
                      <span className={s.dVal}>
                        {lastAt == null
                          ? tr('presets.table.detail.more.none')
                          : (longStatText(new Date(lastAt * 1000).toISOString()) ??
                            tr(UNKNOWN))}
                      </span>
                    </div>
                    <div className={s.dRow}>
                      <span className={s.dKey}>
                        {tr('presets.table.detail.more.firstObtained')}
                      </span>
                      <span className={s.dVal}>
                        {obtainedUnix != null
                          ? (longStatText(new Date(obtainedUnix * 1000).toISOString()) ??
                            tr(UNKNOWN))
                          : tr('presets.table.detail.more.none')}
                      </span>
                    </div>
                  </div>
                </section>
              )
              const { needsUpdate, gotIt, untrusted } = derived
              const isRebuild =
                row.scope === 'local' &&
                (row.derivedState !== undefined
                  ? row.derivedState.primaryAction === 'rebuild'
                  : row.updateDecision === 'replaceLegacy')
              /*
               * 这一份在归档里有几个旧版本（换版本时被换下来的）。0 = 没有。
               * **本地文件那一份问都不问**：归档是云端版本生命周期的事，
               * 用户自己的文件不进归档，也不该因为同名就借到云端的旧版本。
               * **MKP 档整个不显示它**（2026-10-09：云端原件与归档都是内部数据，不进用户世界）
               * —— 归档抽屉只留切片器档。
               */
              const archiveCount = row.origin === 'local' || mkp ? 0 : archiveCountOf(row.fileName)
              /* 来源那一格（列 + 展开详情共用）：三种来源三种说法，可定位的带 `locate` */
              const origin = originCellOf(tr, row)
              /*
               * 缩窄到手：`origin.locate` 的判空进不了 JSX 回调（TS 对属性访问的收窄
               * 不跨函数边界），先落一个本地的量。
               */
              const locateTarget = origin.locate ?? null
              /* 云端行「已下载」那颗跳转按钮的落点（认领者可能叫 `…-2.toml`） */
              const localLocate = row.scope === 'cloud' ? (row.localLocate ?? null) : null
              /* 与参数页同一套交互：点行展开下方的内容，同一时刻只开一行 */
              const expanded = row.rowKey === expandedKey
              /*
               * 「这一行还热着」= 展开着，或正在收回（动画播完才卸载）——
               * 行白底与卡片同进同出，不会先退回普通行再让卡片自己缩。
               */
              const rowHot = expanded || closingKey === row.rowKey
              /*
               * 备注 / 归属这两块的身份（第八轮）：
               * `localAttr` = 这一行有没有归属可改（我自己那份、认得出的 MKP 预设，
               * 原来在 JSX 里判两次，现在提一个量）；`ownMachineId / ownVersionId`
               * 是那两个值，显式收窄落成局部量（TS 不认布尔常量的收窄，而展示行与
               * 编辑带都要用它们）；两个 `*Band` 是编辑带的**打开指纹** —— 打开时
               * 记下、渲染时对表，数据重读后对不上就自动合上（见上面 `bands` 那段）。
               */
              const localAttr =
                row.origin === 'local' && row.kind === 'mkp_preset' && row.localState !== 'unreadable'
              /*
               * 卡底那条操作带画不画 —— **一颗按钮都没有就别画那条线**：
               * 认不出的 MKP 文件（`unreadable`）不许「修改参数」，也没有「看正文」和归档，
               * 那时只剩一条空带子贴着卡片底边，像多出来的一条分隔线。
               */
              const hasActions =
                archiveCount > 0 || (row.origin === 'local' && row.kind !== 'mkp_preset') || localAttr
              const ownMachineId =
                row.origin === 'local' && row.kind === 'mkp_preset' ? (row.ownMachineId ?? null) : null
              const ownVersionId =
                row.origin === 'local' && row.kind === 'mkp_preset' ? (row.ownVersionId ?? null) : null
              const remarkBand = row.remarkKey === null ? null : `${row.rowKey}:${row.subtitle}`
              const attrBand = localAttr
                ? `${row.rowKey}:${ownMachineId ?? ''}:${ownVersionId ?? ''}`
                : null
              /* 多选那一路的两格：勾没勾、这一行为什么勾不了（`undefined` = 能勾） */
              const picked = select !== null && select.keys.has(row.rowKey)
              const whyNot = select === null ? undefined : select.whyNot(row)
              return (
                <Fragment key={row.rowKey}>
                <tr
                  className={rowHot ? `${s.row} ${s.rowOpen}` : s.row}
                  data-debug-id="preset.list.item"
                  data-live={inUse}
                  /* 置顶只用行首那颗图钉说（作者 2026-11-15：不要整行底色） */
                  data-pinned={row.pinned}
                  /* 族视图：缩进 / 族尾收口 / 块首分隔线（只有「名称 / 族优先」那一档有） */
                  data-family-child={meta !== null && meta.depth > 0 ? 'true' : undefined}
                  data-family-depth={
                    meta !== null && meta.depth > 0 ? String(Math.min(meta.depth, 8)) : undefined
                  }
                  data-family-last={meta !== null && meta.depth > 0 && meta.last ? 'true' : undefined}
                  data-family-start={meta !== null && meta.start ? 'true' : undefined}
                  data-active={row.rowKey === activeKey}
                  /* 多选：勾上的那一行整行落一层淡绿（`--accent-soft`），一眼数得清选了几份 */
                  data-selected={picked}
                  /* 定位滚动/闪光用（「复制自 X」点过来要滚到这一行）——选择器认它 */
                  data-rowkey={row.rowKey}
                  {...triggerProps(row)}
                  /*
                   * 多选拖选：按下第一行就切换它，并把这次的“勾 / 取消”记为整段的状态。
                   * 复选框那一路单独 onToggle，不走这里（td 上挡了 pointerdown 冒泡）。
                   */
                  onPointerDown={(e) => {
                    if (select === null || whyNot !== undefined) return
                    const el = e.target as HTMLElement
                    if (el.closest('button') !== null || el.closest('input') !== null) return
                    const shouldSelect = !picked
                    select.onToggle(row.rowKey)
                    paintRef.current = { shouldSelect, seen: new Set([row.rowKey]) }
                  }}
                  onPointerEnter={() => {
                    const paint = paintRef.current
                    if (select === null || paint === null || whyNot !== undefined) return
                    if (paint.seen.has(row.rowKey)) return
                    paint.seen.add(row.rowKey)
                    select.onPaint(row.rowKey, paint.shouldSelect)
                  }}
                  onClick={(e) => {
                    const el = e.target as HTMLElement
                    /* 点在按钮 / 复选框上不算「这一行的事」—— 它们各自有动作 */
                    if (el.closest('button') !== null || el.closest('input') !== null) return
                    /*
                     * 多选时勾选已在 pointerdown 里做完；这里只负责“不展开”。
                     * 普通模式仍是点行展开详情。
                     */
                    if (select !== null) return
                    onToggleExpand(row.rowKey)
                  }}
                >
                  {select !== null && (
                    <td
                      className={s.tdCheck}
                      onClick={(e) => e.stopPropagation()}
                      onPointerDown={(e) => e.stopPropagation()}
                    >
                      {/* 勾不了的那几行：灰勾 + 悬停说原因（禁用一定带原因） */}
                      <span data-tip={whyNot}>
                        <Check
                          checked={picked}
                          disabled={whyNot !== undefined}
                          ariaLabel={tr('presets.table.select.rowAria', { name: row.fileName })}
                          onChange={() => select.onToggle(row.rowKey)}
                        />
                      </span>
                    </td>
                  )}
                  <td className={s.name}>
                    {/*
                     * 名称这一格包一层：图钉、名字、备注都在这层里。图钉不占流
                     * （绝对定位在左槽），名字与备注由这一层的左内衬对齐；没有备注
                     * 就不渲染那一行，名字自己垂直居中 —— 不留空行。族视图的缩进
                     * 也落在这层（见 CSS `.nameWrap`）。
                     */}
                    <span className={s.nameWrap}>
                    {/*
                     * **置顶图钉**（2026-11-15，作者：「置顶是变背景颜色……还是要改成图标吧」）：
                     * 只在 MKP 档、不在多选时出现；点它走页面层同一个 `togglePin`。
                     * 钉住的副本会脱开母本当块首（见 `familyLayoutOf`），所以这枚钉子
                     * 不是纯装饰 —— 它决定族视图里这一行走不走。
                     */}
                    {showPins && (
                      <button
                        type="button"
                        className={s.pinBtn}
                        data-pinned={row.pinned}
                        data-tip={
                          tr(row.pinned ? 'presets.page.menu.unpin' : 'presets.page.menu.pin')
                        }
                        aria-label={tr(
                          row.pinned ? 'presets.page.menu.unpin' : 'presets.page.menu.pin',
                        )}
                        onClick={(e) => {
                          e.stopPropagation()
                          onPin(row)
                        }}
                      >
                        <Icon name="pin" size={14} />
                      </button>
                    )}
                    {/*
                     * 行里的文件名**常显**（第十轮撤回了第七轮那条「展开时隐去」——
                     * 作者：「我希望那个列表的那个文字不要消失」）。卡片头上那一份
                     * 照旧（他要卡片显示名字）：两边都读得到，不再隐来隐去。
                     */}
                    <span className={s.nameLine}>
                      <span className={s.nameText} data-tip={row.fileName}>
                        {row.fileName}
                      </span>
                      {/*
                       * **母本签**：只有「块首还带着母本」（副本被钉走 / 母本不在这一档）
                       * 或「副本的副本」才挂。名字改成什么都不影响 —— 这枚签认的是
                       * 来路账里的 `originName`，不是文件名里的 ` copy`。
                       */}
                      {meta?.tagName !== null && meta?.tagName !== undefined && (
                        <span
                          className={s.familyTag}
                          data-tip={row.origin === 'local' ? (row.originName ?? undefined) : undefined}
                        >
                          {`↳ ${meta.tagName}`}
                        </span>
                      )}
                      {/*
                        **参数改了还没保存**：琥珀徽章点一下直接进这份的参数表，
                        与卡底「修改参数」同一个动作，省掉先展开再找按钮那一步。
                        多选时点行是勾选，徽章退回纯标记。
                      */}
                      {row.unsaved &&
                        (select === null ? (
                          <button
                            type="button"
                            className={s.unsavedTag}
                            data-tip={tr('presets.table.unsaved.title')}
                            aria-label={tr('presets.table.unsaved.aria')}
                            onClick={(e) => {
                              e.stopPropagation()
                              onParams(row, true)
                            }}
                          >
                            {tr('presets.table.unsaved.label')}
                          </button>
                        ) : (
                          <span
                            className={s.unsavedTag}
                            data-tip={tr('presets.table.unsaved.title')}
                          >
                            {tr('presets.table.unsaved.label')}
                          </span>
                        ))}
                      {row.duplicateName === true && (
                        <span
                          className={s.sameNameTag}
                          data-tip={tr('presets.table.sameName.tip')}
                        >
                          {tr('presets.table.sameName.label')}
                        </span>
                      )}
                      {/*
                        云端表：**下过几代旧版**（2026-10-08）。
                        这一行现在只代表"云上这一个条目"（一个目录条目一行 —— 见
                        `presetTree.cloudRows` 那段：逐版各开一行时会长出三行同名）。
                        旧版本身以用户自己的名字在本地表里，这里只把那个数说出来。
                      */}
                      {row.scope === 'cloud' && (row.olderVersions ?? 0) > 0 && (
                        <span
                          className={s.olderVersions}
                         
                        >
                          {tr('presets.table.olderVersions', { count: row.olderVersions ?? 0 })}
                        </span>
                      )}
                      {/*
                        **本地行也有「有新版」**（2026-10-20 作者：「这种有新版的在本地也需要出现呀」）。
                        判据就是这一份的来源记录（`basedOn === 'outdated'` = 它基于的那一版云端已经换代）——
                        与云端行那枚徽章同一句话、同一个样式，紧跟文件名。

                        ★ **复制 / 导入出来的那几份不挂这一枚**（作者当天第二张图：
                          「我设置里面没开，它就不应该把那些复制出来的也显示……它就只显示那一个」）。
                          设置页「复制出来的也跟着云端更新」关着时，复制件是**独立的一份**：
                          它跟云端没关系，云端换版也不该在它身上报更新 —— 判据走后端那一格
                          （`copiesFollow === false` 且 `provenance` 是 copy / import），别处不许再写第二份。
                      */}
                      {row.scope === 'local' &&
                        (updateModel.state.kind === 'available' ||
                          updateModel.state.kind === 'blocked') &&
                        !detached && (
                        <span
                          className={s.localState}
                          data-state="stale"
                          data-tip={
                            updateModel.state.kind === 'blocked'
                              ? tr(
                                  `presets.table.detail.blocked.reason.${blockedReasonI18nKey(updateModel.state.reason)}` as StringKey,
                                )
                              : tr('presets.table.stale.title')
                          }
                        >
                          {status.text === null ? null : tr(status.text, status.params)}
                        </span>
                      )}
                      {/*
                        「旧版预设」「跟随更新 / 已暂停 / 已独立」「已改归属」都不再常驻列表（2026-12-16 第二轮）：
                        这些只是版本事实或管理状态，不该占着行的宽度；信息在展开详情与右键菜单里可查。
                      */}
                      {/*
                        **「云端较旧」在列表上不挂徽章**（2026-10-27 作者：「本地也不用显示了吧」）。
                        这条结论只在两处出现：云端行展开详情头部、本地行详情「基于」那一格。
                        列表上什么都不说 —— 没有新版就是没有新版，不拿"云端比我旧"占位置。
                      */}
                      {/*
                        **「另一个源」这枚标签撤了**（2026-10-27 作者：「不是同一个源也不要
                        显示另一个源吧，主要是不要显示更新呀」）：源不同本身不是用户要看的
                        信息 —— 内容不同、且**云端更旧**才挂「云端较旧」，其余情况什么都不挂、
                        也不给「更新」。判定只看内容与时间（见 `runtime::local::based_on`）。
                      */}
                      {/*
                        **我这边怎么样**（MKP 云端行，2026-10-09）：未获取 / 本地已有 / 有新版。
                        这一格回答的是用户点开"云端"时问的那件事 ——
                        "云端有这些，那我手上有没有、要不要拿"。判据在 `cloudRows` 里。
                      */}
                      {row.scope === 'cloud' &&
                        (() => {
                          const badge = cloudBadgeOf(derived)
                          return badge === null ? null : (
                            <span className={s.localState} data-state={badge.state}>
                              {tr(badge.text, badge.params)}
                            </span>
                          )
                        })()}
                      {/*
                        「云端模板已更新」那枚小字**退役了**（2026-10-09）：云端改过的项
                       现在按**参数逐项**处理（打开参数 → 行上的「用新值 / 保持本地」），
                       不再在列表上留一句
                        "云端那边有新的了"让人自己去猜是哪几项。
                      */}
                      {/*
                       * ★ **「未标机型」那枚角标退役了**（2026-10-10 作者：「这个未标机型
                       * 也没必要显示出来呀，就是说没必要显示这几个字占位置」）。
                       * 数据口径照旧（`untagged` 仍在：机型那格写 `—`、任何机型档下列出来、
                       * 展开详情里的「归属」还能改），只是名称列不再挂那四个字。
                       */}
                      {/*
                       * ★ **"基于旧版官方"（现称交付预设）那枚徽章退役了**（2026-10-08 作者裁决）：
                       * 用户那份不是"过时文件"，它是一份完整、可继续使用的预设；
                       * 系统既不自动更新它，也不在列表上暗示"你落后了"。
                       * 来源记录照旧写在文件头（展开详情「基于」那一格还答"从哪一版派生"），
                       * 只是不再据此给状态色。
                       */}
                      {/*
                       * 第九层：读不出来的那一份（编码 / TOML 语法 / 指向用户根之外）——
                       * 一眼看得见；为什么读不出来在 title 里。**照常列出来**，不藏。
                       */}
                      {row.scope === 'local' && row.localState === 'unreadable' && (
                        /*
                         * ★ 2026-10-29 修：这里原来直接把**键名**印出来了
                         * （`{LOCAL_UNREADABLE_TEXT}` = 一串 `presets.tree.localUnreadable`），
                         * 英文界面下一眼就能看见这串鬼东西；`title` 也被误删了。
                         * 键要过 `tr` 才是句子，为什么读不出来回 title（见上面那段注释）。
                         */
                        <span
                          className={s.unreadable}
                          data-tip={localUnreadableWhy(tr, row.localStateDetail)}
                        >
                          {tr(LOCAL_UNREADABLE_TEXT)}
                        </span>
                      )}
                    </span>
                    {/* 第二行等宽小字：**备注** —— 没有就**整行不渲染**（不是留一条空行）：
                        没备注时名字自己垂直居中；有备注时两行整块居中。
                        磁盘位置在 title 里，不丢。第十轮起展开时也常显。 */}
                    {row.subtitle !== '' && <span className={s.path}>{row.subtitle}</span>}
                    </span>
                  </td>

                  {/*
                    a03：机型格是**安静的中性小标签**，不再上彩色识别色；
                    没有机型（「—」）时**整枚不渲染**。`data-machine` 留着给探针取值。
                  */}
                  <td className={s.machine}>
                    {row.machineText !== DASH_ && (
                      <span className={s.machineChip} data-tip={row.machineText}>
                        {row.machineText}
                      </span>
                    )}
                  </td>

                  {mkp ? (
                    /* a03：版本列空着不渲染「—」 */
                    <td className={s.version}>
                      {row.versions.length > 0 && (
                        <span data-tip={version.text}>{version.text}</span>
                      )}
                    </td>
                  ) : (
                    <>
                      <td className={s.num}>{row.nozzle ?? ''}</td>
                      <td className={s.num}>{row.layerHeight ?? ''}</td>
                    </>
                  )}

                  {timeCell(
                    scope === 'cloud'
                      ? row.publishedText
                      : (row.localModifiedText ?? row.modifiedText),
                  )}

                  {/*
                   * 操作列常驻。三种画法，**已经生效 / 已经下载的那一种是灰字不是按钮**：
                   * 已经在用的东西没有可点的动作，给个按钮只会让人点一下看看会发生什么。
                   *
                   * 2026-10-10：这一格**自己吃掉点击**（`stopPropagation`）—— 操作列是
                   * 动作的地盘，点到格子里任何地方（按钮边上、按钮下面）都不该展开行。
                   * 作者的抱怨就是"很容易点击了就导致它展开"：按钮热区小、点偏一格就展开。
                   */}
                  <td className={s.act} onClick={(e) => e.stopPropagation()}>
                    {row.scope === 'cloud' && row.localState !== undefined ? (
                      /*
                       * **MKP 云端行的三个状态、两个动作**（2026-10-09）。
                       *
                       * 判据在 `cloudRows` 里算好了（`localState`）：问我这边有没有一份
                       * **基于它**的本地文件，以及云端换没换版 —— **不看下载区字节**。
                       *
                       *   未获取  → [下载]  取回云端 + 落一份你的（本地表立刻多一行）
                       *   有新版  → [更新]  把云端新版取回来；**你那份一个字节都不动**
                       *   本地已有 → 不给按钮，画一枚灰字（要改要用都在本地表那一行上）
                       *
                       * 三档的"为什么"都在 `title` 里（灰一个动作不说为什么，用户只会以为坏了）。
                       */
                      <CloudLocalAction
                        row={row}
                        state={derived}
                        busy={downloadBusy}
                        onDownload={onDownload}
                      />
                    ) : row.scope === 'local' && mkp ? (
                      /*
                       * **MKP 本地行唯一的动作：使用**（2026-10-09）。
                       *
                       * 这一档只有 `presets-local/` 里那几行（你自己那份本地文件）——
                       * 云端原件不进这张表。使用 = 把它设为当前生效的那一份。
                       * 两处不给按钮（不给点了必被拒的按钮）：认不出是 MKP 预设的（`.json`），
                       * 以及第九层读不出来的。
                       *
                       * ★★ **这一格只有「使用 / 在用」两态，永远不换词**（2026-10-20 作者：
                       *   「他云端有更新的时候，只在那个快捷操作里面显示更新，右侧的那个按钮
                       *   始终都是显示使用……本地的按钮就只有使用和在用两种状态，
                       *   没有下载、更新那些。那些是云端的按钮」）。
                       *   「有新版」是**展开详情「快捷操作」**里那颗绿色「更新」的事，
                       *   这里不许跟着变 —— 本地行与云端行复用的是同一套组件，
                       *   但两边的按钮语义必须分得干净：下载 / 更新是云端那一侧的词。
                       */
                      row.live ? (
                        /*
                         * 正在使用（2026-10-21 改）：与「使用」同一颗元素，**悬停 / 聚焦时文案换成
                         * 「编辑」并可直接点** —— 打开修改参数的模态框（与展开详情「修改参数」
                         * 同一个 `onParams`）。平时仍是那颗淡绿凹下的「在用」。
                         *
                         * 之前它 `disabled`（点它没反应、也不展开行）；现在可点，仍靠
                         * button 身份放过行点击（`closest('button')`），点不到行展开。
                         */
                        <button
                          type="button"
                          className={s.useBtn}
                          data-live="true"
                          data-debug-id="preset.list.edit"
                          aria-label={tr(PARAMS_TEXT.open)}
                          onClick={(e) => {
                            e.stopPropagation()
                            onParams(row)
                          }}
                        >
                          {/*
                            两个状态**同宽**（作者 2026-10-29：「use 和 in use 导致按钮宽度不一样，
                            我有强迫症」）：`In use` 比 `Use` 长，硬切就一宽一窄。
                            办法是全仓那条老规矩 —— **隐形副本撑宽**：三段字叠在同一个网格格里，
                            `在用` 那一份 `visibility: hidden` 只占宽度；悬停时「在用」换成「编辑」，
                            宽度由它撑住不跳（见 `.useEdit` 那几条）。
                          */}
                          <span className={s.useGhost} aria-hidden>
                            {tr(ASSET_USE_TEXT.on)}
                          </span>
                          <span className={s.useLive}>{tr(ASSET_USE_TEXT.on)}</span>
                          <span className={s.useEdit} aria-hidden>
                            {tr('presets.edit.open')}
                          </span>
                        </button>
                      ) : row.origin === 'local' && row.kind !== 'mkp_preset' ? (
                        <span className={s.actNone}>
                          {DASH_}
                        </span>
                      ) : row.origin === 'local' && row.localState === 'unreadable' ? (
                        <span className={s.actNone}>
                          {DASH_}
                        </span>
                      ) : (
                        /* 使用：定宽深色胶囊，用回中文（2026-10-10 作者：不要光秃秃的勾） */
                        <button
                          type="button"
                          className={s.useBtn}
                          data-debug-id="preset.list.use"
                          disabled={useBusy}
                          onClick={() => onUse(row)}
                        >
                          {/* 隐形的那一份是「在用」那一档：它更长，撑住了两档同宽 */}
                          <span className={s.useGhost} aria-hidden>
                            {tr(ASSET_USE_TEXT.on)}
                          </span>
                          <span>{tr(ASSET_USE_TEXT.off)}</span>
                        </button>
                      )
                    ) : row.scope === 'local' ? (
                      needsUpdate ? (
                        /*
                         * 盘上那一份与目录不符（旧版本 / 认不出）→ **不给「应用」**。应用会
                         * 拿它去对 SHA，必被拒（`applyActivePreset` 的第一道闸）。按钮统一
                         * 叫「更新」—— 换新版与修坏档是同一条管道、同一个动作；两档的差别
                         * 在 tooltip 里说清（旧版本：换当前版；认不出：我们也不认盘上那份）。
                         * **正在用的那一份也照给**：正在用的东西一样会有更新 —— 它已经在
                         * 名称列转绿、展开详情里写「· 正在用」，这里再画一个灰字反而把
                         * 修它的入口藏掉了（作者实测那份"正在用的旧版"就是这样没地方点）。
                         *
                         * ★ 这一档是**云端按钮**（切片器交付行的本地那份与目录不符），
                         *   所以绿底「更新」—— 与「下载」分得开（2026-10-20）。
                         */
                        <button
                          type="button"
                          className={s.updateBtn}
                          data-debug-id="preset.list.update"
                          disabled={downloadBusy}
                          onClick={() => onDownload(row)}
                        >
                          {tr(UPDATE_ACTION_TEXT.update)}
                        </button>
                      ) : row.live ? (
                        <span className={s.actDone}>
                          {tr(LIVE_TEXT[kind].on)}
                        </span>
                      ) : row.origin === 'local' ? (
                        /*
                         * **用户自己那份也能被应用**（第七层）：与云端那份同一个入口、
                         * 同一条底账 —— "只读"是文件归属的属性，不是"能不能被使用"的属性。
                         * 两档不给按钮（不给必报错的按钮）：认不出是 MKP 预设的（`.json`），
                         * 以及**第九层读不出来的**（后端 `read_preset_text` 的第一关就会拒）。
                         */
                        row.kind !== 'mkp_preset' ? (
                          <span className={s.actNone}>
                            {DASH_}
                          </span>
                        ) : row.localState === 'unreadable' ? (
                          <span className={s.actNone}>
                            {DASH_}
                          </span>
                        ) : (
                          /* 同一颗定宽胶囊：这一档的动作按类型叫（复制 / 应用） */
                          <button
                            type="button"
                            className={s.useBtn}
                            disabled={liveBusy}
                           
                            onClick={() => onLive(row)}
                          >
                            {tr(ACTION_TEXT[kind])}
                          </button>
                        )
                      ) : row.presetUid !== undefined && row.kind !== 'mkp_preset' ? (
                        /*
                         * 切片器那一类的交付行（catalog 登记、字节在盘上）：动作是**「复制」** ——
                         * 复制进切片器自己的用户配置目录它才生效（MKP 的「启用」是另一回事）。
                         * 2026-10-09 起这条路认**文件名**（与下载 / 应用 / 读正文同一个取用口径），
                         * 交付行接得上了 —— 原来它只认资产库 asset id，交付行只能画个灰杠。
                         */
                        <button
                          type="button"
                          className={s.actBtn}
                          disabled={liveBusy}
                         
                          onClick={() => onLive(row)}
                        >
                          {tr(ACTION_TEXT[kind])}
                        </button>
                      ) : row.presetUid === undefined && row.kind === 'mkp_preset' ? (
                        /*
                         * **云端 MKP 行没有交付身份（presetUid）就没有「应用」**（A2 修缝）——
                         * 应用只认目录登记的那一份。两种真实状态共用：用户自己放进
                         * `mkp/` 的来路不明文件；以及旧资产库形状的行（演示数据里有）。
                         * 原来这里放行到「应用」按钮、点了再被守卫拦下，报一串
                         * asset id / 契约的术语 —— 现在按钮根本不给，原因用人话说。
                         */
                        <span className={s.actNone}>
                          {DASH_}
                        </span>
                      ) : row.assetId === undefined && row.presetUid === undefined ? (
                        /* 什么身份都没有的行：复制 / 应用都无从谈起（不给点了没反应的按钮） */
                        <span className={s.actNone}>
                          {DASH_}
                        </span>
                      ) : (
                        <button
                          type="button"
                          className={s.actBtn}
                          disabled={liveBusy}
                         
                          onClick={() => onLive(row)}
                        >
                          {tr(ACTION_TEXT[kind])}
                        </button>
                      )
                    ) : gotIt ? (
                      <span className={s.actDone}>
                        {tr(CLOUD_STATE_TEXT.downloaded)}
                      </span>
                    ) : row.basedOn === 'newer' ? (
                      /* 云端比我这份还旧 ⇒ 这一格**不给动作**（「云端旧的就不用显示更新」） */
                      <span className={s.actNone}>{DASH_}</span>
                    ) : row.presetUid !== undefined ? (
                      /*
                       * 云端交付行：**未获取 →「下载」白底**，**有更新 →「更新」绿底**
                       * （2026-10-20 作者：「区分一下下载和更新啊……更新的话，
                       * 跟本地那个快捷操作里面的一样，用绿色背景」）。
                       */
                      <button
                        type="button"
                        className={needsUpdate ? s.updateBtn : s.actBtn}
                        data-debug-id={needsUpdate ? 'preset.list.update' : 'preset.list.download'}
                        disabled={downloadBusy}
                        onClick={() => onDownload(row)}
                      >
                        {needsUpdate
                          ? tr(UPDATE_ACTION_TEXT.update)
                          : tr(UPDATE_ACTION_TEXT.missing)}
                      </button>
                    ) : (
                      /*
                       * **云端仓库文件不给「下载」**（2026-10-09 用户裁断：残支连入口一起撤）——
                       * 下载只走两条真管道：MKP 的「取回」与登记过的交付下载。
                       */
                      <span className={s.actNone}>
                        {DASH_}
                      </span>
                    )}
                  </td>
                </tr>

                {rowHot && (
                  <tr className={s.expandRow} data-detail-rowkey={row.rowKey}>
                    {/*
                     * colSpan 必须**跟着上面的表头列数走**：MKP 5 列（名称 / 机型 / 版本 /
                     * 发布时间 / 操作）、切片器 6 列（再加喷嘴 / 层高）。
                     * 比表头多出的那一跨会撑出一个匿名列，吃掉表格右侧的全部余量 ——
                     * 改列数时这里要一起改。
                     */}
                    <td colSpan={(mkp ? 5 : 6) + (select !== null ? 1 : 0)}>
                      {/*
                       * 三段内衬：`.dFold`（格高由脚本撑开 / 收回）→ `.dFoldCut`（裁）→
                       * `.dFoldIn`（内容落下 + 渐显 + 内边距，同样由脚本驱动 ——
                       * 末行没有下方行可推时，这一层就是看得见的动画）。
                       * 卡片影子要的余地也在内边距里，贴着裁剪边影子会被切。
                       * 换行仍是同帧换卡，任何时刻最多一张。
                       */}
                      <div className={s.dFold}>
                        <div className={s.dFoldCut}>
                          <div className={s.dFoldIn}>
                      {/*
                       * a03：详情是一张**浮起的白卡**（白底 + 圆角 + 投影），
                       * 不再是全宽染色块；colSpan 仍跟表头：MKP 5、切片器 6。
                       */}
                      <div className={s.detailCard} data-debug-id="preset.detail.card">
                        {/*
                         * 内衬（第八轮）：卡自己只管外形（圆角 / 裁切 / 影子），
                         * 四周内边距落这一层 —— 卡底两条编辑带要**横向通铺**到卡的边，
                         * 不能被卡的 padding 挤进来（抽卡页 #11 的 `.p1` / `.p1-main` 做法）。
                         */}
                        <div className={s.dMain}>
                        {/*
                         * —— 卡头（2026-10-10 第七轮：名字回到卡上；第八轮加「收起」）——
                         * 作者看过第六轮后改判：「这个卡片，它显示名字，然后上面的名字
                         * 不显示」—— 卡头写回文件名（上面那一行的名称列在展开时隐去，
                         * 见 `.nameLine` / `.path` 的 `data-hidden`），右侧小事实照旧；
                         * 最右一颗安静的「收起」（与点这一行同一件事 —— 抽卡页 #11 有）。
                         */}
                        <div className={s.dHead}>
                          {/*
                            ★ 2026-10-30（作者：「这个名字有点长呢…要做到自动换行呀」）：
                            图标 + 名字单独包一格 —— 名字长了**自己折成两行**，右边那串
                            小事实与「收起」原地不动。早先是三个平级 flex 项 + `flex-wrap`：
                            名字用省略号顶满一行，于是「收起」被挤到第二行孤零零挂着。
                          */}
                          <span className={s.dHeadTitle}>
                            <Icon name="doc" size={15} className={s.dHeadIcon} />
                            <span className={s.dHeadName}>{row.fileName}</span>
                          </span>
                          <span className={s.dHeadMeta}>
                            <span>
                              {/*
                               * ★ 与行首徽章、操作列读**同一个结论**（`updateStatusOf`）。
                               *   早先这里直接取 `CLOUD_LOCAL_TEXT[localState]`，绕过了
                               *   徽章那层分档 ⇒ 行上写「版本关系未知」、卡头仍写「有新版」。
                               */}
                              {(() => {
                                const badge = cloudBadgeOf(derived)
                                if (badge !== null) return tr(badge.text, badge.params)
                                if (row.presetState !== undefined) {
                                  return tr(UPDATE_STATE_TEXT[updateState ?? 'latest'])
                                }
                                if (mkp && row.scope === 'local') {
                                  return tr(ASSET_STATE_TEXT[row.live ? 'on' : 'off'])
                                }
                                if (row.scope === 'local') {
                                  return tr(LIVE_TEXT[kind][row.live ? 'on' : 'off'])
                                }
                                return row.downloaded
                                  ? tr(CLOUD_STATE_TEXT.downloaded)
                                  : tr(CLOUD_STATE_TEXT.pending)
                              })()}
                              {/*
                               * 「正在用」只在状态主词没说这件事时补 —— 主词已经写着
                               * 「在用 / 已复制」的（本地行 live 那一档）不再追加，
                               * 否则就是「在用 · 正在用 · 2.0 KB」这种同一句话说两遍
                               * （作者截图点名）；云端行的主词说的是"我这边取到没有"，
                               * 与「正在用」是两件事，照旧都要说。
                               */}
                              {row.applied && row.scope !== 'local' && tr('presets.table.inUse')}
                            </span>
                            <i className={s.dDot} aria-hidden>·</i>
                            <span>{row.sizeText ?? tr(UNKNOWN)}</span>
                          </span>
                          {/*
                            收起：与点这一行（再点一次）同一件事 —— 安静的小按钮，不抢摘要。
                            收起没有动画（见上面那段），点它就是这一行消失。
                          */}
                          <button
                            type="button"
                            className={s.dHeadFold}
                            data-tip={tr('presets.table.collapse.title')}
                            onClick={() => onToggleExpand(row.rowKey)}
                          >
                            {tr('presets.table.collapse')}
                          </button>
                        </div>

                        {/*
                         * 主体：左列「这份是什么 / 从哪来」，右列「更新信息 / 文件时间」。
                         * 两列之间只有一条竖线；文件位置在两列下方单独占满整行。
                         */}
                        <div className={s.dBody}>
                         {/* 双列：左「这份是什么 / 从哪来 / 判成什么」，右「云端与文件的时间线」 */}
                         <div className={s.dCols} ref={colsRef}>
                          <div className={s.dCol}>
                          {/* ① 基本信息：最常看的那几格 */}
                          <section className={s.dSec}>
                            <div className={s.dSecHead}>
                              <Icon name="presets" size={13} className={s.dSecIcon} />
                              <span>{tr('presets.table.detail.basic')}</span>
                            </div>
                            <div className={s.dKvs}>
                              {/* 机型是这一份的基本属性；云端行补这一格，和版本并排 */}
                              {row.scope === 'cloud' && (
                                <div className={s.dRow}>
                                  <span className={s.dKey}>
                                    {tr('presets.table.detail.key.machine')}
                                  </span>
                                  <span className={s.dVal}>{row.machineText}</span>
                                </div>
                              )}
                              {mkp ? (
                                row.versions.length > 0 && (
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>{tr('presets.table.detail.key.version')}</span>
                                    <span className={s.dVal}>{version.text}</span>
                                  </div>
                                )
                              ) : (
                                <>
                                  {row.nozzle != null && (
                                    <div className={s.dRow}>
                                      <span className={s.dKey}>{tr('presets.table.detail.key.nozzle')}</span>
                                      <span className={s.dVal}>{row.nozzle}</span>
                                    </div>
                                  )}
                                  {row.layerHeight != null && (
                                    <div className={s.dRow}>
                                      <span className={s.dKey}>{tr('presets.table.detail.key.layer')}</span>
                                      <span className={s.dVal}>{row.layerHeight}</span>
                                    </div>
                                  )}
                                </>
                              )}

                              {/*
                                本机 / 云端行的「来源」都留在基本信息 —— 它答的是这份从哪来，
                                不是「云端有没有新版」。
                              */}
                              {row.scope === 'local' && (
                              <div className={s.dRow} data-debug-id="preset.detail.source">
                                {/*
                                  **来源**（2026-10-29 第二代）：只有一句话 ——
                                  云端下载（`云端 · main`）/ 用户自己另存（`本地 · 母本名`）/
                                  导入 / 未知。软件内部的 baseline、拷贝中间层**一个字都不出现**。
                                */}
                                <span className={s.dKey}>
                                  {tr('presets.table.detail.key.source')}
                                </span>
                                <span className={s.dVal}>
                                  {locateTarget !== null ? (
                                    <button
                                      type="button"
                                      className={s.dLink}
                                      onClick={() => onLocate(locateTarget)}
                                    >
                                      {origin.text}
                                    </button>
                                  ) : (
                                    <span>{origin.text}</span>
                                  )}
                                  {origin.why !== null && (
                                    <span className={s.dWhyInline}>{origin.why}</span>
                                  )}
                                </span>
                              </div>
                              )}

                              {/*
                                云端行的「已下载」：告诉用户这一版在他机器上实际叫什么
                                （撞名另存后是 `…-2.toml`，不是云端原名）；绿色按钮点一下
                                跳到本地表那一行，与「在访达中显示」同一套显眼样式。
                              */}
                              {row.scope === 'cloud' &&
                                row.localFileName != null &&
                                localLocate !== null && (
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.key.localFile')}
                                    </span>
                                    <span className={s.dVal}>
                                      <button
                                        type="button"
                                        className={s.dDownloaded}
                                        data-tip={tr('presets.table.detail.localFile.title')}
                                        onClick={() => onLocate(localLocate)}
                                      >
                                        {row.localFileName}
                                      </button>
                                    </span>
                                  </div>
                                )}

                              {/*
                                两格追溯：原始云端归属（首次认领时定格）与当前归属（卡底那两格）。
                                改回原值也不清 —— 只在改过归属的那一份上出现，不跟来源记录那几行抢位置。
                              */}
                              {row.scope === 'local' && row.ownAttribution === true && (
                                <>
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.key.sourceMachine')}
                                    </span>
                                    <span className={s.dVal}>
                                      {row.sourceMachineId ?? tr('presets.table.detail.versionUnknown')}
                                    </span>
                                  </div>
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.key.sourceVersion')}
                                    </span>
                                    <span className={s.dVal}>
                                      {row.sourceVersionId ?? tr('presets.table.detail.versionUnknown')}
                                    </span>
                                  </div>
                                </>
                              )}

                              {/*
                                来源拆两行：正文只说“怎么来的”，地址与分支各占一格。
                                自建源没有分支概念，照实写「无」，不编一个 main。
                              */}
                              {row.origin === 'local' &&
                                origin.full !== null &&
                                row.provenanceKind !== 'copy' &&
                                row.provenanceKind !== 'import' && (
                                  <>
                                   <div
                                     className={`${s.dRow}${row.duplicateName === true ? ` ${s.dRowSame}` : ''}`}
                                     data-same-name={row.duplicateName === true ? 'true' : undefined}
                                   >
                                     <span className={s.dKey}>
                                       {tr('presets.table.detail.key.sourceAddress')}
                                     </span>
                                     <span
                                       className={`${s.dVal} ${s.dMono}`}
                                       title={origin.full ?? undefined}
                                     >
                                       {sourceLabelOf(origin.full) ?? origin.full}
                                     </span>
                                   </div>
                                   <div
                                     className={`${s.dRow}${row.duplicateName === true ? ` ${s.dRowSame}` : ''}`}
                                     data-same-name={row.duplicateName === true ? 'true' : undefined}
                                   >
                                     <span className={s.dKey}>
                                       {tr('presets.table.detail.key.branch')}
                                     </span>
                                     <span
                                       className={s.dVal}
                                       title={identityRefOf(origin.full) ?? undefined}
                                     >
                                       {shortBranchOf(identityRefOf(origin.full)) ??
                                         tr('presets.table.detail.branch.none')}
                                     </span>
                                   </div>
                                  </>
                                )}

                              {/* 来源预设：来源记录指向的云端那一份（只在本机那份上有意义） */}
                              {row.origin === 'local' && origin.ref !== null && (
                                <div className={s.dRow}>
                                  <span className={s.dKey}>
                                    {tr('presets.table.detail.key.sourcePreset')}
                                  </span>
                                  <span className={s.dVal}>
                                    {origin.locate != null ? (
                                      <button
                                        type="button"
                                        className={s.dLink}
                                        onClick={() => onLocate(origin.locate!)}
                                      >
                                        {origin.ref}
                                      </button>
                                    ) : (
                                      origin.ref
                                    )}
                                  </span>
                                </div>
                              )}



                              {/*
                                后处理跑成过几次（2026-10-17 作者：「加一个显示的字段，
                                后处理使用次数……在展开的详细里面吧」）。

                                数据是本机学习账（`run/usage.json`），不在任何契约里；
                                钥匙在行上（`usageKey`，见 `PresetRowBase`）。只有 MKP 预设
                                才有这一格 —— 切片器配置不跑后处理，那几行连钥匙都没有。
                                0 次照常显示「还没跑过」：这是事实，不是缺数据。

                                ★ **云端行不显示**（2026-10-27 作者：「云端的不用显示后处理次数」）：
                                  那本账记的是**本机跑过几次**，而云端那一行是"云上这一版"，
                                  两者不是同一个东西 —— 在云端行写「还没跑过」会让人以为
                                  云上这一版从没被跑过，其实只是我这台没跑过它。

                                ★ **第十八轮（2026-10-30 作者圈图）：这一格挪到左列「基本信息」**，
                                  排在「判定」之后 —— 它是"这一份的来历与用度"，跟右列那组
                                  「云端有没有新版」不是同一件事。
                              */}
                              {row.scope === 'local' && row.usageKey !== undefined && (
                                <div className={s.dRow} data-tip={tr(USAGE_HINT)}>
                                  <span className={s.dKey}>{tr(USAGE_KEY)}</span>
                                  <span className={s.dVal}>
                                    {usageCellText(
                                      tr,
                                      usage.get(row.usageKey) ??
                                        (row.legacyKeys ?? [])
                                          .map((k) => usage.get(`local:${k}`))
                                          .find((v) => v !== undefined),
                                    )}
                                  </span>
                                </div>
                              )}
                            </div>
                          </section>

                            {/* 左列留白：工作台写的版本描述 / 模型地址 / 描述图片；三样都空则不渲染 */}
                            {/* 本地行的行上 `machineId` 是筛选档，不是这一份的归属：
                                描述要按文件自己的归属（ownMachineId / ownVersionId）查；
                                云端行与资产行照旧用行上的 machineId / versionIds。 */}
                            {mkp && (
                              <DescriptionBlock
                                data={descriptionDataOf(
                                  machines,
                                  row.scope === 'local' && row.origin === 'local'
                                    ? (row.ownMachineId ?? '')
                                    : row.machineId,
                                  row.scope === 'local' && row.origin === 'local'
                                    ? row.ownVersionId
                                      ? [row.ownVersionId]
                                      : undefined
                                    : row.versionIds,
                                )}
                                index={descIndex}
                              />
                            )}

                          </div>

                          {/* ---- 右列：更新信息（文件时间在云端行挪到左列） ---- */}
                          <div className={s.dColR}>
                          {/*
                            ③ 更新信息 —— 与左列「基本信息」同层，谈的是**时间与新旧**。

                            **更新状态**：判据一个字没动，与列表徽章、云端操作列同一个出口
                            （`updateStatusOf`：版本身份 + 内容，不比时间）。有新版 ⇒ 绿色「更新」；
                            其余档只说状态，不给假按钮。

                            **发布时间**（作者 2026-10-30 改名，原「云端发布时刻」）= 这一代目录
                            正式发布、确定发布身份的时刻（来路账 `publishedAt`，下载那一刻定格）。
                            它**只说明目录什么时候发布，不代表内容变过** —— 10-29 那次「只盖身份」
                            的发布一个字节都没改，写成「内容更新时间」就会编出假话。
                            缺记录写「未知」，不许拿 mtime 顶。

                            ★ 「生成时间」是文件头 `# generated_at`，只说明这份字节何时写出来，
                              与"云端有没有新版"无关 —— 它和发布时间并列在表格上，详情里不再
                              重复一遍。
                          */}
                          <section className={s.dSec}>
                            <div className={s.dSecHead}>
                              <Icon name="refresh" size={13} className={s.dSecIcon} />
                              <span>{tr('presets.table.detail.update')}</span>
                              {(row.scope === 'local' || row.localPath != null) && (
                                <button
                                  type="button"
                                  className={s.dReveal}
                                  data-debug-id="preset.detail.history.open"
                                  onClick={() => onOpenHistory(row)}
                                >
                                  {tr('presets.table.detail.history.open')}
                                </button>
                              )}
                              {/* 看本机这一份的正文（切片器配置那一档没有别的入口） */}
                              {onView !== undefined && row.presetState === 'ok' && (
                                <button
                                  type="button"
                                  className={s.dReveal}
                                  onClick={() => onView(row)}
                                >
                                  {tr('presets.table.detail.view')}
                                </button>
                              )}
                            </div>
                            <div className={s.dKvs}>
                              {/* 云端行的「来源」从基本信息搬来：它答的是从哪来、跟谁比 */}
                              {row.scope === 'cloud' && (
                                <div className={s.dRow} data-debug-id="preset.detail.source">
                                  <span className={s.dKey}>
                                    {tr('presets.table.detail.key.source')}
                                  </span>
                                  <span className={s.dVal}>
                                    {locateTarget !== null ? (
                                      <button
                                        type="button"
                                        className={s.dLink}
                                        onClick={() => onLocate(locateTarget)}
                                      >
                                        {origin.text}
                                      </button>
                                    ) : (
                                      <span>{origin.text}</span>
                                    )}
                                    {origin.why !== null && (
                                      <span className={s.dWhyInline}>{origin.why}</span>
                                    )}
                                  </span>
                                </div>
                              )}
                              {status.text !== null && (
                                <div className={s.dRow}>
                                  <span className={s.dKey}>
                                    {tr('presets.table.detail.key.updateState')}
                                  </span>
                                  <span className={s.dVal}>
                                    <span
                                      className={
                                        status.why === undefined
                                          ? status.warn
                                            ? s.dWarn
                                            : undefined
                                          : status.warn
                                            ? `${s.dWarn} ${s.dStatusTip}`
                                            : s.dStatusTip
                                      }
                                      data-tip={
                                        status.why === undefined
                                          ? undefined
                                          : tr(status.why.text, status.why.params)
                                      }
                                      data-tip-always={status.why === undefined ? undefined : ''}
                                      tabIndex={status.why === undefined ? undefined : 0}
                                    >
                                      {statusText}
                                      {pausedNewVersion && (
                                        <span className={s.dWhyInline}>
                                          {tr('presets.tree.cloudLocal.newVersionPaused')}
                                        </span>
                                      )}
                                      {status.why !== undefined && (
                                        <span className={s.dWhyHidden}>
                                          {tr(status.why.text, status.why.params)}
                                        </span>
                                      )}
                                    </span>
                                    {derived.needsUpdate &&
                                      !detached &&
                                      (row.localState !== 'unreadable' ||
                                        isRebuild) && (
                                        <button
                                          type="button"
                                          className={`${s.updateBtn} ${s.dInlineAction}`}
                                          data-debug-id="preset.detail.update"
                                          disabled={downloadBusy}
                                          data-tip={tr('presets.table.detail.update.title')}
                                          onClick={() =>
                                            row.origin === 'local'
                                              ? onUpdateLocal(row)
                                              : onDownload(row)
                                          }
                                        >
                                          {isRebuild
                                            ? tr('presets.table.detail.rebuild')
                                            : tr(UPDATE_ACTION_TEXT.update)}
                                        </button>
                                      )}
                                    {blockedState !== null && (
                                      <>
                                        <button
                                          type="button"
                                          className={`${s.updateBtn} ${s.dInlineAction}`}
                                          data-debug-id="preset.detail.update.blocked"
                                          disabled
                                          data-tip={tr(
                                            `presets.table.detail.blocked.reason.${blockedReasonI18nKey(blockedState.reason)}` as StringKey,
                                          )}
                                        >
                                          {tr(UPDATE_ACTION_TEXT.update)}
                                        </button>
                                        {compatibleDownload !== null && (
                                          <button
                                            type="button"
                                            className={`${s.actBtn} ${s.dInlineAction}`}
                                            data-debug-id="preset.detail.download.compatible"
                                            disabled={downloadBusy}
                                            onClick={() =>
                                              onDownloadCompatible(row, compatibleDownload)
                                            }
                                          >
                                            {tr('presets.tree.updateAction.downloadCompatible')}
                                          </button>
                                        )}
                                      </>
                                    )}
                                    {/*
                                      旧开发身份重绑只留在后端兼容路径，用户端不再暴露；
                                      来源版本统一显示为普通来源事实。
                                    */}
                                  </span>
                                </div>
                              )}

                              {currentReleaseVersion !== null && (
                                <div
                                  className={s.dRow}
                                  data-tip={tr('presets.table.detail.key.currentRelease.why')}
                                >
                                  <span className={s.dKey}>
                                    {tr('presets.table.detail.key.currentRelease')}
                                  </span>
                                  <span className={s.dVal}>
                                    {currentReleasePublishedAt === null
                                      ? currentReleaseVersion
                                      : `${currentReleaseVersion} · ${
                                          longStatText(currentReleasePublishedAt) ??
                                          currentReleasePublishedAt
                                        }`}
                                  </span>
                                </div>
                              )}
                              {blockedState !== null && (
                                <>
                                  <div
                                    className={s.dRow}
                                    data-debug-id="preset.compatibility.compatible"
                                  >
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.key.compatibleVersion')}
                                    </span>
                                    <span className={s.dVal}>
                                      {blockedState.lastCompatibleVersion ??
                                        tr('presets.table.detail.blocked.noCompatible')}
                                    </span>
                                  </div>
                                  {(() => {
                                    const reqText = requirementTextOf(blockedState.requirement)
                                    if (reqText === '') return null
                                    return (
                                      <div
                                        className={s.dRow}
                                        data-debug-id="preset.compatibility.requirement"
                                      >
                                        <span className={s.dKey}>
                                          {tr('presets.table.detail.compat.requirement')}
                                        </span>
                                        <span className={s.dVal}>{reqText}</span>
                                      </div>
                                    )
                                  })()}
                                  <div
                                    className={s.dRow}
                                    data-debug-id="preset.compatibility.blocked"
                                  >
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.blocked.label')}
                                    </span>
                                    <span className={s.dVal}>
                                      {tr(
                                        `presets.table.detail.blocked.reason.${blockedReasonI18nKey(blockedState.reason)}` as StringKey,
                                      )}
                                    </span>
                                  </div>
                                </>
                              )}
                              {releaseRangeRow}
                              {row.scope === 'local' &&
                                row.kind !== 'mkp_preset' &&
                                row.ownPublishedAt != null && (
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.key.belongs')}
                                    </span>
                                    <span className={s.dVal}>
                                      {longStatText(row.ownPublishedAt) ?? tr(UNKNOWN)}
                                    </span>
                                  </div>
                                )}

                            </div>
                          </section>

                          {localFileSection}
                          {downloadInfoSection}
                          </div>
                         </div>

                          {/* 文件位置：卡底整行，贯穿左右，完整路径放在 title 里 */}
                          {row.origin === 'local' && (
                            <div className={s.dPathFull}>
                              <Icon name="folder" size={13} className={s.dSecIcon} />
                              <span className={s.dKey}>
                                {tr('presets.table.detail.location')}
                              </span>
                              <span className={`${s.dMono} ${s.dPath}`} data-tip={row.path}>
                                {row.path}
                              </span>
                              {onReveal !== undefined && (
                                <button
                                  type="button"
                                  className={s.dReveal}
                                  onClick={() => onReveal(row)}
                                >
                                  {tr(REVEAL_LABEL_KEY)}
                                  <Icon name="external" size={11} />
                                </button>
                              )}
                            </div>
                          )}

                          {/* 诊断：Git SHA / revision / 流水 id 只在这里，不上主信息区 */}
                          {(situation !== undefined || row.basedOnFacts?.sourceRef != null) && (
                            <details className={s.dDiag}>
                              <summary className={s.dDiagSum}>
                                {tr('presets.table.detail.diagnostics')}
                              </summary>
                              <div className={s.dKvs}>
                                {row.basedOnFacts?.sourceRef != null && (
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.diag.source')}
                                    </span>
                                    <span className={s.dMono}>
                                      {row.basedOnFacts.sourceRef}
                                    </span>
                                  </div>
                                )}
                                {situation?.recordId != null && (
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.diag.record')}
                                    </span>
                                    <span className={s.dMono}>{situation.recordId}</span>
                                  </div>
                                )}
                                {snapshot?.declaredFrom != null && (
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.diag.declaredFrom')}
                                    </span>
                                    <span className={s.dMono}>
                                      {snapshot.declaredFrom === 'release'
                                        ? tr('presets.table.detail.diag.declaredFrom.release')
                                        : tr('presets.table.detail.diag.declaredFrom.catalogRule')}
                                    </span>
                                  </div>
                                )}
                                {snapshot?.contractHash != null && snapshot.contractHash !== '' && (
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.diag.contractHash')}
                                    </span>
                                    <span className={s.dMono}>{snapshot.contractHash}</span>
                                  </div>
                                )}
                                {row.localSha256 != null && (
                                  <div className={s.dRow}>
                                    <span className={s.dKey}>
                                      {tr('presets.table.detail.diag.sha')}
                                    </span>
                                    <span className={s.dMono}>
                                      {row.localSha256.slice(0, 8)}
                                    </span>
                                  </div>
                                )}
                              </div>
                            </details>
                          )}
                        </div>

                        {/*
                          卡底这一行（本机 / 云端 / 云端 revision）**整行退休**（2026-11-17 方案 A）：
                          那三个数在上面各有自己的一格 —— 「这一版属于」「云端当前版」「云端指纹」，
                          在同一张卡里说两遍，读者只会问"哪个是哪个"。
                        */}

                        {/* 认不出的注记：不顶在主词上，放成讲道理的一行 */}
                        {untrusted && (
                          <p className={s.dNote}>
                            {tr(PRESET_UNTRUSTED_NOTE)}
                          </p>
                        )}

                        </div>

                        {/*
                         * —— 卡底一条带（2026-10-30 第十六轮）——
                         *
                         * 作者：「备注和归属整合到底部信息区……不应分别占据大量纵向空间」
                         *      「『修改参数』作为主要操作，位置稳定」「不要为了填满空间而拉长
                         *       按钮或操作区域」。
                         *
                         * 所以这一条带 = **左半是次级信息（备注 / 归属，各占一格、带「编辑」小钮），
                         * 右半是动作**；只有一颗带底色（「修改参数」/ 云端行的「下载」），
                         * 其余是白底幽灵钮。顶线是它和信息主体的分界 —— 全卡第二条结构线
                         * （第一条是双列中缝）。
                         */}
                        {(hasActions || row.remarkKey !== null || localAttr) && (
                          <div className={s.dFoot}>
                            {row.remarkKey !== null && (
                              <span className={s.dFootItem}>
                                <span className={s.dFootKey}>
                                  {tr('presets.table.detail.key.remark')}
                                </span>
                                {/*
                                  ★ **空着就真空着**（第十八轮 2026-10-30 作者：「备注空着就
                                  显示空」）—— 原来那句「空着 = 副标题留空」是给"这儿本来能写字"
                                  作说明的，但它占着值的位子，看着像备注就叫这个；
                                  没写就是没写，位子留白，别替它说话。
                                  （输入框的 placeholder 还是那句，那里是"写了会怎样"的提示。）
                                */}
                                <span className={s.editValue} data-empty={row.subtitle.trim() === ''}>
                                  {row.subtitle}
                                </span>
                                <button
                                  type="button"
                                  className={s.editTrigger}
                                  data-tip={tr('presets.table.detail.editRemark.title')}
                                  onClick={() =>
                                    setBands((b) => ({
                                      ...b,
                                      remark: b.remark === remarkBand ? null : remarkBand,
                                    }))
                                  }
                                >
                                  {tr('presets.table.detail.edit')}
                                </button>
                              </span>
                            )}

                            {/*
                              ★ **「归属」这个总称不要了**（第十八轮 2026-10-30 作者圈图：
                              「归属也改名」→ 去掉标签）—— 里面已经是「机型 / 版本」两
                              个小键，前面再挂一个总称就是三层；两格自己说得清。
                            */}
                            {localAttr && (
                              <span className={s.dFootItem}>
                                <span className={s.editValue}>
                                  <span className={s.editKey}>
                                    {tr('presets.table.detail.key.machine')}
                                  </span>
                                  <span>{ownMachineId ?? DASH_}</span>
                                  <span className={s.editKey}>
                                    {tr('presets.table.detail.key.variant')}
                                  </span>
                                  <span>{ownVersionId ?? DASH_}</span>
                                </span>
                                <button
                                  type="button"
                                  className={s.editTrigger}
                                  data-tip={tr('presets.table.detail.editAttr.title')}
                                  onClick={() =>
                                    setBands((b) => ({
                                      ...b,
                                      attr: b.attr === attrBand ? null : attrBand,
                                    }))
                                  }
                                >
                                  {tr('presets.table.detail.edit')}
                                </button>
                              </span>
                            )}

                            <span className={s.dFootSpacer} />

                            <span className={s.dActs}>
                              {archiveCount > 0 && (
                                <button
                                  type="button"
                                  className={s.ghostBtn}
                                  onClick={() => onOpenArchive(row)}
                                >
                                  {archiveOpenText(tr, archiveCount)}
                                </button>
                              )}
                              {/*
                               * ★ 2026-10-16（作者：「不需要两个了，不需要什么看正文了，
                               *   你就留一个编辑的可能就足够了」）：
                               *   **MKP 行不看正文了** —— 「编辑」模态框打开就是只读的整份正文
                               *   （看和改是同一条路，进编辑模式才动得了）；原来两颗并排、
                               *   功能大半重叠。
                               *   切片器档的本地行**留着**：那条链没有「编辑」（编辑文件只认
                               *   MKP 预设），「看正文」是它唯一的查看入口。
                               */}
                              {row.origin === 'local' && row.kind !== 'mkp_preset' && (
                                <button
                                  type="button"
                                  className={s.ghostBtn}
                                  onClick={() => onOpenLocal(row)}
                                >
                                  {tr(LOCAL_DRAWER.open)}
                                </button>
                              )}
                              {/*
                               * **「快捷操作」里那颗从「编辑」换成「修改参数」**（2026-10-20 作者：
                               * 「我不希望它是编辑作为快捷操作，我希望是那个修改参数作为快捷操作。
                               * 你要把它改成修改的文案，然后打开的是修改参数的模态框」）。
                               *
                               * 第十六轮：它是这一条带上**唯一带底色**的按钮（作者：「主要操作清晰，
                               * 但不占据不必要的视觉空间」）—— 与抽卡台那版一致，位置恒在最右。
                               * 词与菜单里那一项同一个出处（`PARAMS_TEXT.open`），不各写一个。
                               */}
                              {localAttr && (
                                <button
                                  type="button"
                                  className={s.dPrimary}
                                  /* 未保存用琥珀、在用用淡绿、其余才是实心绿（与操作列同一套语义） */
                                  data-tone={
                                    row.unsaved ? 'unsaved' : inUse ? 'live' : 'idle'
                                  }
                                  data-tip={tr(PARAMS_TEXT.why)}
                                  onClick={() => onParams(row)}
                                >
                                  {tr(PARAMS_TEXT.open)}
                                </button>
                              )}
                            </span>
                          </div>
                        )}

                        {/*
                         * —— 卡底两条编辑带（第八轮）：备注 / 归属各一条、独立开合 ——
                         * 常驻 DOM（收起时高度归零，折动画见 CSS `.dBand`）；
                         * `open` = 「指纹对得上」—— 保存成功、页面重读后指纹变了，
                         * 这里自然合上（原来「key 重挂载回展示态」那件事的等价物）。
                         */}
                        {remarkBand !== null && (
                          <RemarkBand
                            open={bands.remark === remarkBand}
                            current={row.subtitle}
                            hasOverride={
                              row.hasRemarkOverride ??
                              (row.remarkKey !== null && remarks[row.remarkKey] !== undefined)
                            }
                            busy={remarkBusy}
                            onSave={(remark) => onSetRemark(row.remarkKey ?? '', remark)}
                            onClose={() => setBands((b) => ({ ...b, remark: null }))}
                          />
                        )}
                        {attrBand !== null && (
                          <AttrBand
                            open={bands.attr === attrBand}
                            busy={attrBusy}
                            machines={machines}
                            machineId={ownMachineId}
                            versionId={ownVersionId}
                            onSave={(m, v) => onSetAttribution(row, m, v)}
                            onClose={() => setBands((b) => ({ ...b, attr: null }))}
                          />
                        )}

                      </div>
                          </div>
                        </div>
                      </div>
                    </td>
                  </tr>
                )}
                </Fragment>
              )
            })}
          </tbody>

        </table>

        {rows.length === 0 && <p className={s.empty}>{emptyText()}</p>}
        {locateLink !== null && (
          <LocateLinkArrow contentRef={contentRef} link={locateLink} />
        )}
        </div>
      </div>
    </div>
  )
}

/**
 * 文件记录「定位」的双行箭头：原行左侧小圆点 → 原行与被定位行之间的连线 →
 * 指向目标行左侧的箭头。两层行高亮由调用方铺绿底，这里只画指针，不挡点击。
 *
 * ★ 它住在 `.scrollContent` 里、坐标以内容层为基准：和表格同一层一起滚动、
 *   一起被 glide 的 transform 带着走，所以拖动滚动时没有延迟、也不浮在表上。
 */
function LocateLinkArrow({
  contentRef,
  link,
}: {
  contentRef: { current: HTMLDivElement | null }
  link: LocateLink
}) {
  const [geo, setGeo] = useState<{
    width: number
    height: number
    path: string
    head: string
    dot: { x: number; y: number } | null
  } | null>(null)

  useEffect(() => {
    const measure = () => {
      const content = contentRef.current
      if (content === null || !content.isConnected) {
        setGeo(null)
        return
      }
      const contentRect = content.getBoundingClientRect()
      const find = (key: string) =>
        content.querySelector<HTMLElement>(`tr[data-rowkey="${CSS.escape(key)}"]`)
      const fromRow = find(link.fromKey)
      const toRow = find(link.toKey)
      if (fromRow === null || toRow === null || fromRow === toRow) {
        setGeo(null)
        return
      }
      const fromRect = fromRow.getBoundingClientRect()
      const toRect = toRow.getBoundingClientRect()
      const originY = fromRect.top + fromRect.height / 2 - contentRect.top
      const targetY = toRect.top + toRect.height / 2 - contentRect.top
      const x = 5
      const tipX = 15
      const dir = targetY >= originY ? 1 : -1
      const span = Math.abs(targetY - originY)
      const bend = Math.min(10, Math.max(3, span / 2))
      const elbowY = targetY - dir * bend
      const path =
        span < 1
          ? `M ${x} ${originY} L ${tipX} ${targetY}`
          : `M ${x} ${originY} L ${x} ${elbowY} Q ${x} ${targetY} ${x + bend} ${targetY} L ${tipX} ${targetY}`
      const head = `M ${tipX - 5} ${targetY - 4} L ${tipX} ${targetY} L ${tipX - 5} ${targetY + 4}`
      setGeo({
        width: contentRect.width,
        height: contentRect.height,
        path,
        head,
        dot: { x, y: originY },
      })
    }
    measure()
    const content = contentRef.current
    let observer: ResizeObserver | null = null
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(measure)
      if (content !== null) {
        observer.observe(content)
        const table = content.querySelector('table')
        if (table !== null) observer.observe(table)
      }
    }
    window.addEventListener('resize', measure)
    return () => {
      window.removeEventListener('resize', measure)
      observer?.disconnect()
    }
  }, [contentRef, link])

  if (geo === null) return null
  return (
    <svg
      className={s.locateArrow}
      style={{ width: geo.width, height: geo.height }}
      width={geo.width}
      height={geo.height}
      aria-hidden="true"
    >
      <path className={s.locateArrowLine} d={geo.path} />
      <path className={s.locateArrowLine} d={geo.head} />
      {geo.dot !== null && (
        <circle className={s.locateArrowDot} cx={geo.dot.x} cy={geo.dot.y} r={2.6} />
      )}
    </svg>
  )
}

/* ——————————————————————————————————————————————————————————————
 * 卡底的两条编辑带（备注 / 归属）—— 2026-10-10 第八轮，抽卡页 #11 落地。
 * 两条独立、可同开；常驻 DOM（收起时高度归零），折动画见 CSS `.dBand`。
 * 输入状态都在自己的小盒子里，保存交回页面层（错误由页面说出来）——
 * 「保存成功自动回展示态」由外层的**打开指纹**负责（数据重读 → 指纹不匹配 → 合上）。
 * —————————————————————————————————————————————————————————————— */

/**
 * **备注带**。`current` = 账上有覆盖时的那句（没有覆盖时是回落链的显示值）。
 * **用户写什么就是什么 —— 包括空串**（2026-10-07 作者改口：「可以空着，不要回退」：
 * 存空副标题就空着，不偷偷退回工作台那句）；「恢复默认」才是把覆盖拿掉、
 * 退回落入「工作台写的 → 空着」。恢复默认只在**真有覆盖**时出现。
 *
 * 第八轮三件事：输入从单行 `<input>` 换成**自增高 `<textarea>`**（备注可以很长）；
 * 高度在**内容或宽度**变化时都重算（抽卡页上「窗口拉窄折行变多、高度不跟，打一个字
 * 才跳高、拉回来不缩」那个坑，作者点名修 —— ResizeObserver 盯宽度，宽度没变就跳过，
 * 因为自己改高度也会触发回调、不跳过就打转）；打开时光标进输入框（原来靠 `autoFocus`，
 * 现在是常驻 DOM，`autoFocus` 只会在页面初次挂载时响、还可能把焦点抢到收着的带上）。
 *
 * Enter 保存、Shift+Enter 换行（备注可以是多行的）、Esc 取消 —— 与按钮同一件事。
 */
function RemarkBand(props: {
  open: boolean
  busy: boolean
  /** 当前显示值（有覆盖 = 用户的；没有 = 回落链的那句） */
  current: string
  hasOverride: boolean
  onSave: (remark: string | null) => Promise<void>
  /** 合上这条带（取消 / 再点同一颗「编辑」） */
  onClose: () => void
}) {
  /*
   * ★★ **这个输入框不受 React 控制**（第十八轮 2026-10-30，备注打字卡顿的正解）。
   *
   * 作者连着三轮报「写备注就卡」「第二行就开始卡」「松手了输入法还在往里加字」，
   * 前两刀（停掉带的高度过渡、把量高度挪进 rAF）都没见效 —— 因为真凶不在高度上：
   *
   *   受控输入 = 每敲一个字都要走一遍 **输入事件 → setState → 重渲染 → React 把
   *   `value` 写回 DOM**。中文输入法（合成期）尤其吃这一套：React 把值写回去的
   *   那一刻，合成串要重新同步一次；在真机 WKWebView（dev 版 React、StrictMode
   *   双渲染、全站页面常驻挂载、DOM 很大）上这一下就是几十毫秒，按键排起队来
   *   ⇒「松手了字还在往里蹦」「别的界面也跟着慢，一松手立刻好」。
   *
   * 改成**非受控**：DOM 里的值就是真值（`taRef.current.value`），React **一个字
   * 都不往回写**。键入路径上只剩「比一下跟原值一不一样」—— 而且只有那一次
   * 从「没改动」翻到「有改动」时才 setState（之后每敲一个字都不渲染）。
   * 存的时候从 ref 里读，复原默认值 / 取消照旧。
   */
  const [dirty, setDirty] = useState(false)
  const [saving, setSaving] = useState(false)
  const taRef = useRef<HTMLTextAreaElement>(null)
  const tr = useT()
  /*
   * 下面两件事（复位 / 初始值的依赖）都用局部量：`props.open` / `props.current`
   * 直接进依赖数组会被 react-hooks 的 lint 当成「可变成员」告警。
   */
  const open = props.open
  const current = props.current
  /**
   * 动过输入框才算有要存的 —— 初始值就是现在显示的那一句；存空也是存（空也是覆盖）。
   * ★ 只在**翻转那一瞬** setState：一旦已经是「有改动」，后面每敲一个字都不渲染。
   */
  const syncDirty = (el: HTMLTextAreaElement) => {
    const next = el.value !== current
    setDirty((prev) => (prev === next ? prev : next))
  }
  /*
   * ★ **自增高请回来了**（第十八轮 2026-10-30 第三次改）。
   *
   * 上一版改成固定四行，作者立刻报了个新毛病：「到一定字数就输入没反应，
   * 回车之后才能继续」—— 那是固定高 + 框内滚动的副作用：**合成中的文字一超过
   * 框高，WebKit 的光标不跟着滚**，字进去了看不见、合成也卡住，按回车（提交
   * 合成）才"解冻"。
   *
   * 而当初把自增高删掉的理由（每次排版太贵）已经不成立了 —— `content-visibility`
   * 那一刀把整树排版便宜了 13 倍，量这一次高不再是几十毫秒的事。所以：
   *
   *   · 自增高照旧（先归 auto 再量 scrollHeight），封顶 240px；
   *   · 量完如果已经顶到封顶，把 `scrollTop` 推到底 —— 封顶状态下光标永远看得见，
   *     不会再出现"字进去了看不见、要回车"；
   *   · 量高度放 rAF：合并进本帧本来就要做的那次排版，键入路径上不额外排队。
   */
  const fit = useCallback(() => {
    const el = taRef.current
    if (el === null) return
    el.style.height = 'auto'
    const h = Math.min(el.scrollHeight, 240)
    el.style.height = `${h}px`
    el.scrollTop = el.scrollHeight
  }, [])
  /*
   * 宽度变了（窗口拉宽拉窄 → 折行数变）也重算：ResizeObserver 盯**宽度**，
   * 宽度没变就跳过 —— 自己改高度也会触发回调，不跳过会打转。
   * 宽度从**回调参数**里拿（`contentBoxSize`），不再读 `el.clientWidth`
   * —— 那一下是次强制同步排版，能省则省。
   */
  useEffect(() => {
    const el = taRef.current
    if (el === null) return
    let w = el.clientWidth
    const ro = new ResizeObserver((entries) => {
      const box = entries[entries.length - 1]
      const next = box.contentBoxSize?.[0]?.inlineSize ?? box.contentRect.width
      if (next === w) return
      w = next
      fit()
    })
    ro.observe(el)
    return () => ro.disconnect()
  }, [fit])
  /*
   * 打开时从当前显示值重来（首开、重开、数据重读之后都算）——不带上次没存完的草稿。
   * 值直接写进 DOM（非受控），并复位「改动过」。
   */
  useEffect(() => {
    if (!open) return
    const el = taRef.current
    if (el !== null && el.value !== current) el.value = current
    setDirty(false)
    /*
     * 光标进输入框，但**不许它带滚动**（`preventScroll`）——默认的 focus 会把
     * 元素滚进视口，折动画刚起步就滚一下，看着像「停了一下」（第九轮）。
     */
    taRef.current?.focus({ preventScroll: true })
    requestAnimationFrame(fit)
  }, [open, current, fit])
  const save = async (remark: string | null) => {
    setSaving(true)
    try {
      await props.onSave(remark)
    } finally {
      setSaving(false)
    }
  }
  return (
    <div className={s.dBand} data-open={open}>
      <div className={s.dBandCut}>
        <div className={s.dBandIn}>
          <div className={s.dBandPane}>
            {/*
             * 一行式（与抽卡页 #11 同形）：label 在左、输入框居中、
             * 按钮贴右端 —— 按钮一律 `flex-shrink: 0`，窄了也先挤输入框（CSS）。
             *
             * ★ `defaultValue` + `onInput`（不写 `value`）：非受控，见上面那段注。
             *   自增高（封顶 240px）照旧 —— 上面那段注里有它去而复返的缘由。
             */}
            <div className={s.bandHead}>
              <span className={s.dKey}>{tr('presets.table.detail.key.remark')}</span>
              <textarea
                ref={taRef}
                className={s.remarkArea}
                rows={1}
                defaultValue={current}
                placeholder={tr('presets.table.detail.remarkEmpty')}
                disabled={props.busy}
                /*
                 * ★ **关掉系统拼写检查**（第十八轮 2026-10-30）。WKWebView 里
                 * `spellcheck` 默认跟着系统走：macOS 的拼写检查会在**每次编辑时**
                 * 把整段文本重新过一遍，中文长句尤其慢 —— 这正是「QQ / 微信的输入框
                 * 不卡、这个卡」的差别之一（它们不跑 WebKit 的拼写检查）。
                 * 备注是自由文本、不需要纠错，直接关掉。
                 */
                spellCheck={false}
                autoCorrect="off"
                autoCapitalize="off"
                onInput={(e) => {
                  syncDirty(e.currentTarget)
                  requestAnimationFrame(fit)
                }}
                onKeyDown={(e) => {
                  /* Enter 保存、Shift+Enter 换行；Esc = 取消（与按钮同一件事） */
                  if (e.key === 'Enter' && !e.shiftKey) {
                    e.preventDefault()
                    if (!saving && !props.busy && dirty) void save(e.currentTarget.value.trim())
                  }
                  if (e.key === 'Escape') props.onClose()
                }}
              />
              {props.hasOverride && (
                <button
                  type="button"
                  className={s.bandQuiet}
                  disabled={saving || props.busy}
                  data-tip={tr('presets.table.remark.restoreDefault.title')}
                  onClick={() => void save(null)}
                >
                  {tr('presets.table.remark.restoreDefault')}
                </button>
              )}
              <button
                type="button"
                className={s.ghostBtn}
                disabled={saving || props.busy}
                onClick={props.onClose}
              >
                {tr('presets.table.common.cancel')}
              </button>
              <button
                type="button"
                className={s.saveBtn}
                disabled={saving || props.busy || !dirty}
                onClick={() => void save(taRef.current?.value.trim() ?? '')}
              >
                {tr('presets.table.common.save')}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  )
}

/**
 * **归属带**（机型 / 预设类型）：两个**组合框**（都能自己输入、也能选候选）。
 * 写进文件头 `# machine:` / `# variant:` 两行（正文一字节不动）；
 * 两边都填上、且有改动时「保存」才可点。内部字段照旧叫 machineId / versionId。
 *
 * 第八轮与备注带同一条规矩：折在卡底、独立开合、常驻 DOM；label 与展示行
 * 同一条 56px 刻度，名字明标「机型 / 预设类型」（作者：「归属区域明确标出
 * 机型和预设类型」）；换机型清掉预设类型（候选跟着机型换）。
 * 「成功自动回展示态」同样靠外层的打开指纹（数据重读 → 指纹不匹配 → 合上）。
 */
function AttrBand(props: {
  open: boolean
  busy: boolean
  machines: Machine[]
  machineId: string | null
  versionId: string | null
  onSave: (machineId: string, versionId: string) => Promise<void>
  /** 合上这条带（取消 / 再点同一颗「编辑」） */
  onClose: () => void
}) {
  const [machineId, setMachineId] = useState(props.machineId ?? '')
  const [versionId, setVersionId] = useState(props.versionId ?? '')
  const [saving, setSaving] = useState(false)
  const tr = useT()
  /* 打开时从当前值重来（首开、重开、数据重读之后都算）——不带上次没存完的草稿 */
  useEffect(() => {
    if (!props.open) return
    setMachineId(props.machineId ?? '')
    setVersionId(props.versionId ?? '')
  }, [props.open, props.machineId, props.versionId])
  const versions = props.machines.find((m) => m.id === machineId.trim())?.versions ?? []
  const dirty = machineId !== (props.machineId ?? '') || versionId !== (props.versionId ?? '')
  const ready = machineId.trim() !== '' && versionId.trim() !== ''

  const machineOptions: ComboOption[] = props.machines.map((m) => ({
    value: m.id,
    title: m.display,
    right: m.id !== m.display ? m.id : undefined,
  }))
  const versionOptions: ComboOption[] = versions.map((v) => ({
    value: v.id,
    title: v.id,
    /*
     * `versions` 来自 `data.machines` —— 那一份**已经按语言摊开**（`localizeMachines`），
     * 所以这里直接读 `v.name` 就是当前语言的。2026-10-31 之前这里读的是**未摊开**的
     * 原始对象，导致首页显示日文、这个下拉仍是中文。
     */
    sub: v.name,
  }))

  return (
    <div className={s.dBand} data-open={props.open}>
      <div className={s.dBandCut}>
        <div className={s.dBandIn}>
          <div className={s.dBandPane}>
            {/* 一列两行：label 56px + 框占满剩余（与展示行、上面信息行同刻度） */}
            <div className={s.bandRow}>
              <span className={s.dKey}>{tr('presets.table.detail.key.machine')}</span>
              <ComboField
                value={machineId}
                onValue={(v) => {
                  setMachineId(v)
                  /* 换机型：版本候选跟着换，已填版本清空 */
                  setVersionId('')
                }}
                options={machineOptions}
                placeholder={tr('presets.table.combo.placeholder')}
              />
            </div>
            <div className={s.bandRow}>
              <span className={s.dKey}>{tr('presets.table.detail.key.variant')}</span>
              <ComboField
                value={versionId}
                onValue={setVersionId}
                options={versionOptions}
                placeholder={tr('presets.table.combo.placeholder')}
              />
            </div>
            <div className={s.bandFoot}>
              <button
                type="button"
                className={s.ghostBtn}
                disabled={saving || props.busy}
                onClick={props.onClose}
              >
                {tr('presets.table.common.cancel')}
              </button>
              <button
                type="button"
                className={s.saveBtn}
                disabled={saving || props.busy || !ready || !dirty}
                onClick={() =>
                  void (async () => {
                    setSaving(true)
                    try {
                      await props.onSave(machineId.trim(), versionId.trim())
                    } finally {
                      setSaving(false)
                    }
                  })()
                }
              >
                {tr('presets.table.common.save')}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  )
}
