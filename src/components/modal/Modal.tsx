/*
 * 居中模态框（A34）。任何稿都能用，和 `components/field`、`components/menu` 同级别。
 *
 * # 为什么单独做一个件
 *
 * 作者的原话：「还有很多模态框还没有居中」。散着写的话每处都要自己算居中，
 * 而这个项目的外壳有个陷阱（见下），算错一次就偏一次。一套实现就只有一种对错。
 *
 * # 三条硬约定
 *
 * 1. **居中用 flex，不用 `top:50%` + `translate(-50%,-50%)`。**
 *    后者在奇数像素上会把框摆在 0.5px 处，文字渲染发虚；而且外壳 `.window` 本来就带
 *    transform，再叠一层只会更难查。flex 居中是整数对齐的。
 *
 * 2. **`position: absolute`，绝不用 `fixed`。**
 *    `src/App.module.css` 的 `.window` 有一个永不为 none 的 transform，它是 fixed 的
 *    包含块 —— #33 那两个「点了没反应」的浮层就栽在这上面：量的是视口坐标、
 *    被当成局部坐标用，偏移一百多像素之后再被 overflow 裁掉。
 *
 * 3. **遮罩挂在调用方给的那一层（内容区），不是整页。**
 *    底栏与窗口右下角那个 resize 手柄还得点得着 —— #31 特意调过。
 *    所以这个组件只画 `absolute inset:0` 的遮罩，挂在哪由宿主的定位祖先决定。
 *    ★ 外壳那一层是 `App.module.css` 的 `.stage`（**从标题栏下沿开始**，2026-11-18）：
 *      `inset:0` 量到的是"标题栏以下"，居中不用减高度、也不分平台 —— 挂在 `.shell`
 *      上时量到的是整扇窗（含标题栏），框会整体偏下半个标题栏。
 *
 * # 什么时候用它，什么时候用抽屉
 *
 *   模态框    看完就关、或者要当场做个决定（查看详情 / 确认 / 三步向导）
 *   右抽屉    看一眼还想接着改（编辑历史那种，之前定过它要用右抽屉）
 *
 * 判据是「关掉之后还要不要回来」，不是「内容多不多」。
 */

import {
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react'
import type { ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { FocusScope } from '@radix-ui/react-focus-scope'
import { applyBackgroundInert } from '../a11y/focusBoundary'
import Icon from '../Icon'
import AutoHeight from '../motion/AutoHeight'
import { useT } from '../../i18n'
import { track } from '../../app/log/track'
import {
  MORPH_DEBUG,
  isMorphActive,
  runMorph,
  type MorphHandle,
  type MorphRect,
} from './morph'
import {
  ModalOwnerContext,
  useModalSession,
} from './modalSession'
import {
  InsideModalContext,
  ModalHeadNoteSlotContext,
  ModalHeadSlotContext,
} from './modalHeadSlot'
import s from './Modal.module.css'

/*
 * **打开着的模态框**（后开的在最后）。Esc 只关**最上面那一层**（2026-10-21）。
 *
 * 作者：「我按 ESC 的时候，好像把整个模态框都退了 —— 你应该先退这一个，
 * 然后把外面那个显示出来」。原来每个 Modal 各挂一个 document keydown，
 * 两层同时开着（编辑文件 + 与默认值对比）时同一个 Esc 两个都收到，于是两层一起关。
 *
 * 栈只有这一处，判据只有一条：**不是栈顶就不响应**。
 * 栈顶关掉之后自己出栈，下一次 Esc 才轮到下面那一层 —— 正是"先退这一个、再退外面"。
 */
const openLayers: symbol[] = []
/** 每层的可见性（owner 是否在前台）：切页只改这张表，不动 openLayers 的打开顺序 */
const layerActive = new Map<symbol, boolean>()
/** 层栈变更通知（切页 / 开关框）：让背景 inert 与焦点归属跟着最上层可见框重算 */
let layerVersion = 0
const layerListeners = new Set<() => void>()
function emitLayers(): void {
  layerVersion += 1
  for (const listener of layerListeners) listener()
}
function subscribeLayers(listener: () => void): () => void {
  layerListeners.add(listener)
  return () => layerListeners.delete(listener)
}
function getLayerVersion(): number {
  return layerVersion
}

/** 从栈顶往下找第一层可见的；切走的页面框不接 Esc，也不挡当前页 */
function topVisibleLayer(): symbol | undefined {
  for (let i = openLayers.length - 1; i >= 0; i -= 1) {
    const id = openLayers[i]
    if (id !== undefined && layerActive.get(id) === true) return id
  }
  return undefined
}

export interface ModalProps {
  open: boolean
  title: string
  /** 标题下面那行小字 */
  subtitle?: string
  /**
   * 副标题与标题同一行、落到右侧那块空位（后处理那一屏用：文件名不单独占一行）。
   * 标题右边的回执槽仍在，副标题排在它后面。
   */
  subtitleInline?: boolean
  /** 底部一条。没有就不画那一条边 */
  footer?: ReactNode
  /**
   * 框的宽度档。`sm` 看一眼就关的（详情）· `md` 要读的（确认 / 表单）· `lg` 向导 ·
   * `xl` **整块工作区**（参数编辑器那种"要占大半个窗口"的）·
   * `full` **撑满宿主整块**（遮罩不留内衬、框满、不圆角）—— 参数模态框要在顶栏页签以下
   * 整块内容区里铺开，就是这一档。
   * 不给自由数值 —— 五档已经够，给了数值各处就会长出十种宽度。
   */
  size?: 'sm' | 'md' | 'lg' | 'xl' | 'full'
  /**
   * 框身**不滚**、也不加内衬：交给里面那个自己管滚动的整体（`xl` 档的参数编辑器就是）。
   *
   * 默认那种（`overflow-y:auto` + 内衬）适合"一段内容"，不适合"一个自成一体的工作区"——
   * 后者有自己的头、可滚的中间、钉住的底栏，套进一个外层的滚动容器里会两头打架。
   */
  bodyFill?: boolean
  /**
   * 正文内容变高变矮时走高度过渡，不突然撑开 / 收起框身。
   * 适合同一扇框里条件块出现 / 消失的场景；自带滚动的工作区（`bodyFill`）不要开。
   */
  autoHeightBody?: boolean
  /**
   * 点遮罩关不关。**默认不关**（作者 2026-10-15：「所有页面的模态框都不应该点击背景就关掉，
   * 可以用 esc」）—— 遮罩是背景，不是取消键：手滑点一下就把框收了（有草稿的那种更糟）。
   * 关有两条明路：**Esc** 与页眉/页脚那颗关闭。传 `true` 才恢复"点背景关"。
   */
  closeOnScrim?: boolean
  /**
   * 遮罩挂在哪个 DOM 节点里（C13 交出 `.shellBody`：标题栏以下整层）。
   * 不给就**原地渲染** —— 遮罩盖住哪儿由最近的定位祖先决定（本组件原来的
   * 约定，A/B 轨都靠它）。给了就 `createPortal` 过去，遮罩与居中都跟着
   * 宿主走，与调用方写在哪一层无关。
   */
  host?: HTMLElement | null
  /**
   * 整窗遮罩：少数"这一扇就是当前唯一任务"的框（历史快照）要连标题栏一起压暗。
   * 仍是 absolute，但 portal 到 body 后由视口尺寸撑开；不改其它模态框的内容区约定。
   */
  fullWindow?: boolean
  /**
   * 额外挂在框上的类名（可选）：给"这一屏要比同尺寸档更高一点"的场合用
   * （例如「选择要更新的参数」要一个固定高度，不能跟着 1 项内容塌成一小条）。
   * 只管框身尺寸 —— 宽度档仍由 `size` 决定。
   */
  boxClass?: string
  /**
   * **连标题栏那颗 × 都不摆**（2026-10-11 加，只有跑着那一屏用）。
   *
   * 与 `closeOnScrim={false}` 是配套的一对：那一刻"把这一屏收起来"只有一条明路
   * （后处理那屏的「后台运行」）。摆一颗点了不动的 × 比没有更糟 —— 用户会以为
   * 自己能关，点下去却什么都没发生。
   */
  hideClose?: boolean
  /**
   * **Esc 关不关**（默认关）。
   *
   * 与 `closeOnScrim` 同一类：有草稿语义 / 正在跑的框要传 `false` ——
   * 那种场合"收起来"必须是一条明说的动作（按钮），不能是一记顺手的 Esc。
   */
  closeOnEsc?: boolean
  /** 页眉那枚「关闭」的悬停说明 —— 关闭不总是「放弃」，有草稿语义的稿要写清 */
  closeTitle?: string
  /**
   * **框上面那一层**（可选）。还挂在同一个遮罩里（于是几何 = 内容区、居中不用自己算，
   * z-index 也天然在框之上），但**不摆头尾、不进焦点锁** —— 就是一个盖在框上的层。
   *
   * 用来做"从框里浮起来看大的东西"：图片引导点小图放大就是它（2026-10-16 作者：
   * 「我不希望再弹一个窗出来。我希望就在这个模态框里面实现这个图片的那种放大的感觉，
   *   它就是那种感觉可以点就悬浮出来的感觉……但是没那么突兀，它就是悬浮了出来，居中」）。
   * 这一层里怎么摆由调用方定（背景、留白、点击收起）。
   */
  overlay?: ReactNode
  /** 底下已有可见页面框时，morph 幕从第一帧就满档 --scrim，与页面框幕无缝交接、不闪 */
  morphScrimSeamless?: boolean
  /**
   * 从标题栏那枚胶囊 morph 出来 / 收回去（只有后处理那一屏用）。
   * 只加几何过场：内容、焦点、Esc、Tab 锁全照旧；量不到胶囊就直接落位，不挡打开。
   */
  morph?: boolean
  /** morph 起点（视口坐标）：标题栏胶囊；不给就不播展开过场 */
  morphFrom?: MorphRect | null
  /** morph 末段浮出来的胶囊替身（只有后处理那一屏给） */
  morphCap?: ReactNode
  /** 框身的额外 class（后处理页内容会超高，单独给它内部滚动） */
  bodyClass?: string
  /** 给外层拿框的 DOM 用（收起过场要量它） */
  boxTestId?: string
  /** 遮罩背景 testid；默认通用名，后处理单独用自己的名字避免被全局查询抓错 */
  scrimTestId?: string
  /** 这一扇当前是否拥有遮罩；后处理收起起手会关掉，让下面的页面框立刻拿到幕 */
  scrimActive?: boolean
  /** 遮罩归属优先级；后处理层高于普通页面框 */
  modalPriority?: number
  /** 从另一扇模态框里打开的那一层：遮罩层级抬到后处理之上 */
  nested?: boolean
  onClose: () => void
  children: ReactNode
}

export default function Modal({
  open,
  title,
  subtitle,
  subtitleInline = false,
  footer,
  size = 'md',
  bodyFill = false,
  autoHeightBody = false,
  closeOnScrim = false,
  host = null,
  fullWindow = false,
  boxClass,
  bodyClass,
  closeTitle,
  scrimActive = true,
  modalPriority = 0,
  nested = false,
  hideClose = false,
  closeOnEsc = true,
  overlay,
  morph = false,
  morphScrimSeamless = false,
  morphFrom = null,
  morphCap,
  boxTestId,
  scrimTestId = 'modal-scrim-bg',
  onClose,
  children,
}: ModalProps) {
  const tr = useT()
  /** 这一扇框的唯一身份：与 `modalSession` 的记录对应，放大层据此认出触发来源 */
  const originLayerIdRef = useRef<symbol | null>(null)
  if (originLayerIdRef.current === null) originLayerIdRef.current = Symbol('modal-origin')
  const originLayerId = originLayerIdRef.current
  const boxRef = useRef<HTMLDivElement>(null)
  /** morph 那一套：外壳挂 body，遮罩背景留在宿主层 —— 两者互不遮挡 */
  const morphFrameRef = useRef<HTMLDivElement>(null)
  const scrimRef = useRef<HTMLDivElement>(null)
  const scrimBgRef = useRef<HTMLDivElement>(null)
  const capRef = useRef<HTMLDivElement>(null)
  const cardBgRef = useRef<HTMLDivElement>(null)
  const morphRef = useRef<MorphHandle | null>(null)

  /*
   * morph 外壳落位后 left/top/width/height 是 inline 固定值；窗口尺寸一变，
   * 遮罩已经重新居中，但 body portal 里的外壳还停在旧坐标。
   * 这里按当前遮罩 + 框的自然尺寸重排；过场进行中直接跳过，不抢 rAF。
   */
  const relayoutMorphFrame = useCallback(() => {
    if (!open || !morph) return
    const frame = morphFrameRef.current
    const box = boxRef.current
    const scrim = scrimRef.current
    if (frame === null || box === null || scrim === null) return
    if (isMorphActive(frame)) return

    const sr = scrim.getBoundingClientRect()
    /*
     * 落位后不再锁死外壳宽高：框的尺寸由它自己的 CSS 决定，调参改变量才跟得上。
     * 飞行中这一支已被 `isMorphActive` 挡掉，清宽高不会干扰动画。
     */
    frame.style.width = ''
    frame.style.height = ''
    const w = box.offsetWidth
    const h = box.offsetHeight
    frame.style.left = `${sr.left + (sr.width - w) / 2}px`
    frame.style.top = `${sr.top + (sr.height - h) / 2}px`
  }, [morph, open])

  useEffect(() => {
    if (!open || !morph) return
    const scrim = scrimRef.current
    const box = boxRef.current
    if (scrim === null || box === null) return

    relayoutMorphFrame()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(() => relayoutMorphFrame())
    observer.observe(scrim)
    observer.observe(box)
    return () => observer.disconnect()
  }, [morph, open, relayoutMorphFrame])

  /*
   * 展开那 380ms 里把内容冻成起手那一刻的快照：后处理屏每秒都在 setState，
   * 放任它重渲染会让 rAF 的几何写入和 React 的 DOM diff 抢同一帧。
   * 只在展开期间冻结，动画结束立刻解冻回到实时内容。
   */
  const [frozen, setFrozen] = useState<{ children: ReactNode; footer: ReactNode } | null>(null)
  const childrenRef = useRef(children)
  const footerRef = useRef(footer)
  childrenRef.current = children
  footerRef.current = footer
  /*
   * 标题栏那颗**动作槽**的落点（`<span>` 元素）。框里的内容可以 portal 到这儿 ——
   * 见 `modalHeadSlot.ts`（「修改历史」就是这么搬到 × 旁边的）。
   */
  const [headSlot, setHeadSlot] = useState<HTMLSpanElement | null>(null)
  /*
   * 标题栏那颗**回执槽**（副标题右边）。框里想往头上塞一句状态（「已写回 xxx.toml」）
   * 就往这儿 portal —— 见 `modalHeadSlot.ts` 的头注。
   */
  const [headNoteSlot, setHeadNoteSlot] = useState<HTMLSpanElement | null>(null)
  /* 关掉之后焦点要还回去，不然键盘用户会掉到文档开头 */
  const returnTo = useRef<HTMLElement | null>(null)

  const closeRef = useRef(onClose)
  closeRef.current = onClose
  const { owner, active: ownerActive } = useContext(ModalOwnerContext)

  /*
   * 关闭统一走这里：有 morph 时先播收起过场，播完（或动画不可用）才真的 onClose。
   * 用 ref 承接是为了不把 requestClose 塞进 Esc 的 effect 依赖里重复订阅。
   */
  const requestCloseRef = useRef<() => void>(() => {})
  /* 收起过场由调用方在 onClose 里统一播（页脚按钮、Esc、× 都得走同一条），这里只负责转交 */
  requestCloseRef.current = () => {
    closeRef.current()
  }

  /*
   * 只有最上面那一扇画遮罩。页面框各画一层不是问题，问题是后处理框收起时
   * 其 scrimBg 还在淡出，上面那层旧幕会把下面的页面框一起压暗 —— 收起起手
   * PostProcessModal 把 scrimActive 关掉，这一刻页面框就接手遮罩。
   */
  const ownsScrim = useModalSession({
    open,
    owner,
    active: ownerActive,
    close: () => requestCloseRef.current(),
    scrimActive,
    priority: modalPriority,
    id: originLayerId,
  })

  /*
   * 展开过场在 layout 阶段起手，免得先画一帧「凭空出现的框」再跳回胶囊。
   *
   * ★ StrictMode 会把这个 effect 跑两遍。早先的写法：第一遍 runMorph 起手，
   *   另一处 cleanup 把它 cancel，第二遍被 `morphedRef` 挡住不再起手 ——
   *   外壳就停在起点 from（胶囊），box opacity=0、胶囊替身 opacity=1，
   *   屏幕上只剩左上角一枚「已完成」，框永远出不来。
   *   现在改成：effect 自己返回 cleanup，cancel 时把 morphedRef 一起复位，
   *   第二遍能重新起手；真卸载时同样只 cancel 一次。
   */
  const morphedRef = useRef(false)
  /* getChipRect() 每次返回新对象；依赖四个数值，别让后处理每秒 tick 重启过场 */
  const fromX = morphFrom?.x ?? null
  const fromY = morphFrom?.y ?? null
  const fromW = morphFrom?.w ?? null
  const fromH = morphFrom?.h ?? null
  const morphFromRef = useRef(morphFrom)
  morphFromRef.current = morphFrom
  const morphScrimSeamlessRef = useRef(morphScrimSeamless)
  morphScrimSeamlessRef.current = morphScrimSeamless
  useLayoutEffect(() => {
    const from = morphFromRef.current
    if (!open || !morph || from === null || morphedRef.current) return
    const frame = morphFrameRef.current
    const box = boxRef.current
    const scrim = scrimRef.current
    if (frame === null || box === null || scrim === null) return
    morphedRef.current = true

    /*
     * 自然几何来自**真实框**（刚挂载、还没被变形），不是外壳 ——
     * 外壳是 flex 容器，拿它当卡片会把框撑满整屏。
     */
    const sr = scrim.getBoundingClientRect()
    /* 框的几何量真实框，但位置按遮罩居中算 —— 外壳此刻还在 body 的 portal 里，
       box.getBoundingClientRect() 给的是 portal 落点，不是最终卡片位置 */
    const natural: MorphRect = {
      x: sr.left + (sr.width - box.offsetWidth) / 2,
      y: sr.top + (sr.height - box.offsetHeight) / 2,
      w: box.offsetWidth,
      h: box.offsetHeight,
    }
    /* 先摆好终态：外壳固定在卡片自然矩形上，里面 box 贴左上、尺寸锁死 */
    frame.style.left = natural.x + 'px'
    frame.style.top = natural.y + 'px'
    frame.style.width = natural.w + 'px'
    frame.style.height = natural.h + 'px'
    frame.style.borderRadius = '14px'
    frame.style.visibility = 'visible'
    setFrozen({ children: childrenRef.current, footer: footerRef.current })

    if (MORPH_DEBUG) {
      console.debug('[morph] enter open',
        'from=', JSON.stringify(from),
        'natural=', JSON.stringify(natural))
    }

    const handle = runMorph({
      frame,
      box,
      cardBg: cardBgRef.current,
      scrimBg: scrimBgRef.current,
      cap: capRef.current,
      from,
      to: natural,
      dir: 'open',
      scrimFloor: morphScrimSeamlessRef.current ? 1 : 0,
      scrimColor: morphScrimSeamlessRef.current ? 'var(--scrim)' : undefined,
      onDone: () => {
        setFrozen(null)
        requestAnimationFrame(relayoutMorphFrame)
      },
    })
    morphRef.current = handle
    /*
     * 展开过场兜底：窗口被遮挡 / 未激活 / 抖动时 rAF 与定时器可能被节流，
     * morph 会停在起点的「胶囊位置」（右上角）且 box 透明 —— 看起来就是框没弹出来、
     * 只剩一枚胶囊。到点还没落位就直接摆成自然卡片终态，框必须能出现。
     */
    const watchdog = window.setTimeout(() => {
      if (!morphRef.current?.isActive()) return
      handle.cancel()
      frame.style.left = `${natural.x}px`
      frame.style.top = `${natural.y}px`
      frame.style.width = `${natural.w}px`
      frame.style.height = `${natural.h}px`
      frame.style.visibility = 'visible'
      frame.style.overflow = 'visible'
      frame.style.pointerEvents = 'none'
      frame.style.boxShadow = 'none'
      frame.dataset.morphPhase = 'settled'
      box.style.position = ''
      box.style.left = ''
      box.style.top = ''
      box.style.margin = ''
      box.style.maxWidth = ''
      box.style.maxHeight = ''
      box.style.width = ''
      box.style.height = ''
      box.style.pointerEvents = ''
      box.style.opacity = ''
      box.style.transform = ''
      box.style.background = ''
      box.style.borderRadius = ''
      box.style.boxShadow = ''
      if (cardBgRef.current !== null) cardBgRef.current.style.opacity = '0'
      if (capRef.current !== null) capRef.current.style.opacity = '0'
      if (scrimBgRef.current !== null) {
        scrimBgRef.current.style.opacity = '1'
        scrimBgRef.current.style.background = ''
      }
      setFrozen(null)
      requestAnimationFrame(relayoutMorphFrame)
    }, 900)

    /* cleanup 必须和起手绑在同一支 effect 上：StrictMode 第二遍才不会被挡住 */
    return () => {
      window.clearTimeout(watchdog)
      handle.cancel()
      if (morphRef.current === handle) morphRef.current = null
      morphedRef.current = false
      setFrozen(null)
    }
  }, [open, morph, fromX, fromY, fromW, fromH, relayoutMorphFrame])

  /* 这一层在 Esc 栈里的身份（见文件头 `openLayers`）：一个实例一个，重渲染不换 */
  const layerId = useRef(Symbol('modal-layer'))
  /* `closeOnEsc` 会随抽屉开合变，用 ref 读，免得 Esc 订阅反复重建 */
  const closeOnEscRef = useRef(closeOnEsc)
  closeOnEscRef.current = closeOnEsc

  /*
   * 弹框开关进交互日志（2026-11-12）：全站几扇框都过这一处，收口比每处埋点可靠。
   * 标题用 ref 读 —— 它不该让"开一次"因为文案变化被记成两次开。
   */
  const titleRef = useRef(title)
  titleRef.current = title
  useEffect(() => {
    if (!open) return
    track('modal.open', titleRef.current)
    return () => track('modal.close', titleRef.current)
  }, [open])

  /* 可见性原地记在表上（不重排 Esc 栈）；切走的页面框不接 Esc、不抢焦点 */
  useEffect(() => {
    const id = layerId.current
    layerActive.set(id, open && ownerActive)
    emitLayers()
    return () => {
      layerActive.delete(id)
      emitLayers()
    }
  }, [open, ownerActive])

  useEffect(() => {
    /* 出入栈只认 `open`：切页不重新入栈，打开顺序不会被 React「子先父后」翻过来 */
    if (!open) return
    const id = layerId.current
    openLayers.push(id)
    emitLayers()
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key !== 'Escape') return
      /* 让给最上面那一层可见框（它关掉之后自己出栈，下一次才轮到这里） */
      if (topVisibleLayer() !== id) return
      if (!closeOnEscRef.current) return
      requestCloseRef.current()
    }
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('keydown', onKey)
      const at = openLayers.indexOf(id)
      if (at >= 0) openLayers.splice(at, 1)
      emitLayers()
    }
  }, [open])

  useEffect(() => {
    if (!open) {
      const back = returnTo.current
      returnTo.current = null
      /* 元素可能已经不在了（列表重画过），所以要判一下 */
      if (back !== null && document.body.contains(back)) back.focus()
      return
    }
    /* 切走的页面框仍开着，但只是藏起来 —— 不许抢走当前页的焦点 */
    if (!ownerActive) return
    /* 只让最上面那一层可见框聚焦：切回页时别让外层页面框把内层提示框的焦点抢走 */
    if (topVisibleLayer() !== layerId.current) return
    const active = document.activeElement
    returnTo.current = active instanceof HTMLElement ? active : null
    /* 焦点进框里 —— 打开了却还停在外面，Esc 之外的键都打到背后去了 */
    boxRef.current?.focus()
  }, [open, ownerActive])

  /* 层栈一变就重算「谁是最上层可见框」：Esc 栈、焦点锁、背景 inert 共用同一份判据 */
  useSyncExternalStore(subscribeLayers, getLayerVersion, getLayerVersion)
  const isFocusOwner = open && ownerActive && topVisibleLayer() === layerId.current

  /*
   * 窗口到前台兜底：抬窗（Rust `run_on_main_thread`）与弹窗渲染是异步的两条线，
   * 上面那次 `boxRef.focus()` 可能抢在窗口真正成为前台之前落空（焦点留在 body）。
   * 窗口一收到 focus 事件，若本框是栈顶且焦点不在框里，就补一次 —— 否则
   * 窗口明明浮在最前、Tab 却仍打到背后的切片器。
   */
  useEffect(() => {
    if (!isFocusOwner) return
    const onWindowFocus = () => {
      const box = boxRef.current
      if (box === null || box.contains(document.activeElement)) return
      box.focus()
    }
    window.addEventListener('focus', onWindowFocus)
    return () => window.removeEventListener('focus', onWindowFocus)
  }, [isFocusOwner])

  /* 背景 inert：内容区里除这扇框所在分支外全部退出 Tab 与点击；顶栏页签留着 */
  useEffect(() => {
    if (!isFocusOwner) return
    applyBackgroundInert(scrimRef.current)
    return () => applyBackgroundInert(null)
  }, [isFocusOwner])

  if (!open) return null

  /* 真实对话框：morph 时挂 body 外壳，平时留在遮罩里 —— 只生成一次，不搬 DOM。
     FocusScope 接管焦点锁（focusin 兜底 + Tab 循环），替换手写的冒泡 Tab trap；
     进出框的自动聚焦 / 还焦仍由上面的 effect 精确控制，避免与嵌套框抢焦点。 */
  const box = (
    <FocusScope
      ref={boxRef}
      className={boxClass === undefined ? s.box : `${s.box} ${boxClass}`}
      data-size={size}
      data-testid={boxTestId}
      role="dialog"
      aria-modal="true"
      aria-label={title}
      tabIndex={-1}
      trapped={isFocusOwner}
      loop={isFocusOwner}
      onMountAutoFocus={(e) => e.preventDefault()}
      onUnmountAutoFocus={(e) => e.preventDefault()}
    >
      {/* `data-solo` = 这一扇标题栏只占一行（没有副标题，或副标题挪到那一行）：
          高度可以矮一档（作者 2026-10-30：「没有副标题的高度都可以低一点」） */}
      <header className={s.head} data-solo={subtitle === undefined || subtitleInline ? '' : undefined}>
        <span className={s.headText}>
          {/*
           * 标题那一行 = 标题 + **回执槽**（框里 portal 进来的那一句状态）。
           *
           * ★ 2026-10-17 晚：回执从「副标题右边」搬到**标题右边**（作者：
           *   「要不然利用起来标题旁边的空间」「文字长的话会导致换行」）。
           *   原因很实在：副标题那一行已经被文件名占着，回执一长就顶着文件名与
           *   右侧动作簇，窄窗里直接换行 / 压到按钮底下。标题右边那一整片本来是空的。
           *
           * 回执本身永远是**一行 + 省略号**（`white-space: nowrap` 在页面的 `.note` 上），
           * 这里只负责给它一块**能收缩**的地方：`flex: 1 1 auto` + `min-width: 0`。
           * `subtitleInline` 那一档：副标题排在回执后面，回执空着时它落到最右；
           * 两边都长时先收回执，文件名自己截省略号。
           */}
          <span className={s.titleRow}>
            <strong className={s.title}>{title}</strong>
            <span ref={setHeadNoteSlot} className={s.headNote} />
            {subtitleInline && subtitle !== undefined && (
              <span className={s.subInline} data-tip={subtitle}>
                {subtitle}
              </span>
            )}
          </span>
          {/* 副标题恒是「文件名 / 预览 · 文件名」这类可长可短的动态文本：省略号截了就
              悬停看全（2026-11-08 作者：「会被截断的长文本都用 data-tip」） */}
          {!subtitleInline && subtitle !== undefined && (
            <span className={s.sub} data-tip={subtitle}>
              {subtitle}
            </span>
          )}
        </span>
        {/* 标题栏右边：**动作槽**（框里想往头上塞按钮就往这儿 portal）+ 关闭 */}
        <span className={s.headActs}>
          <span ref={setHeadSlot} className={s.headSlot} />
          {/* `hideClose`：这一屏没有"关掉"这回事（要收起来走明路，见那个 prop） */}
          {!hideClose && (
            <button
              type="button"
              className={s.close}
              data-tip={closeTitle ?? tr('common.close')}
              aria-label={tr('common.close')}
              onClick={() => requestCloseRef.current()}
            >
              <Icon name="close" size={16} />
            </button>
          )}
        </span>
      </header>

      <div className={[s.body, bodyClass, bodyFill ? s.bodyFill : ''].filter(Boolean).join(' ')}>
        {autoHeightBody ? (
          <AutoHeight open>{frozen?.children ?? children}</AutoHeight>
        ) : (
          frozen?.children ?? children
        )}
      </div>

      {(frozen?.footer ?? footer) !== undefined && (
        <footer className={s.foot}>{frozen?.footer ?? footer}</footer>
      )}
    </FocusScope>
  )

  /*
   * morph 外壳挂 body（fixed），不和遮罩互相嵌套：
   * 遮罩 z-index 40 归内容区；外壳要盖到标题栏那枚胶囊的位置，z-index 单独给。
   * 外壳 pointer-events:none，点空白仍落在 scrim 上；框自己 pointer-events:auto。
   */
  const framePortal = morph
    ? createPortal(
        <div
          ref={morphFrameRef}
          className={s.morphFrame}
          data-testid="postprocess-morph-frame"
          data-modal-active={ownerActive ? 'true' : 'false'}
        >
          {/* 唯一的卡片底色层：和 box 分开，收起末段能单独化掉 */}
          <div ref={cardBgRef} className={s.morphCardBg} data-testid="postprocess-morph-bg" aria-hidden="true" />
          {box}
          {/* 收起末段浮出来的胶囊字：React 渲染的替身，控制器只改 opacity */}
          {morphCap !== undefined && (
            <div ref={capRef} className={s.morphCap} data-testid="postprocess-morph-cap" aria-hidden="true">
              <span className={s.morphCapInner}>{morphCap}</span>
            </div>
          )}
        </div>,
        document.body,
      )
    : null

  /** 遮罩那一块。`host` 给了就 portal 过去 —— 其余行为（焦点、Esc、Tab 锁）照旧 */
  const scrim = (
    <div
      ref={scrimRef}
      className={s.scrim}
      data-size={size}
      role="presentation"
      data-modal-active={ownerActive ? 'true' : 'false'}
      data-scrim-owner={ownsScrim ? 'true' : 'false'}
      data-nested={nested ? 'true' : undefined}
      data-full-window={fullWindow ? 'true' : undefined}
      onMouseDown={(e) => {
        /* 只认落在遮罩自己（或它的背景层）身上的那一下 —— 从框里开始拖到外面松手不算。
         * 背景层平常不吃事件；万一某平台把它当成了 target（例如 pointer-events 继承），
         * 也按点空白处理，否则用户点遮罩会完全没反应。 */
        if (!closeOnScrim || !ownsScrim) return
        if (e.target === e.currentTarget || e.target === scrimBgRef.current) {
          requestCloseRef.current()
        }
      }}
    >
      {/* 背景单独一层：控制器只淡它；scrim 本身永远撑着命中区。
          节点常驻（morph 起手要拿它），非归属层只靠 CSS 藏起来。 */}
      <div
        ref={scrimBgRef}
        className={s.scrimBg}
        data-testid={scrimTestId}
        data-active={ownsScrim ? 'true' : 'false'}
        data-owner={owner ?? 'global'}
        aria-hidden="true"
      />

      {!morph && box}

      {/* 框上面那一层（`overlay`）—— 见 props 里那段：同一个遮罩、压在框之上 */}
      {overlay !== undefined && <div className={s.overlayLayer}>{overlay}</div>}
    </div>
  )

  /* 两个槽的 context 要罩住**框里的内容**（`children` 就在 `box` 里），才找得到落点；
     `InsideModalContext` 一起罩住 —— 框里点开的放大层据此认出触发来源，自动定档 */
  const tree = (
    <InsideModalContext.Provider value={{ layerId: originLayerId, priority: modalPriority, nested }}>
      <ModalHeadSlotContext.Provider value={headSlot}>
        <ModalHeadNoteSlotContext.Provider value={headNoteSlot}>
          {scrim}
          {framePortal}
        </ModalHeadNoteSlotContext.Provider>
      </ModalHeadSlotContext.Provider>
    </InsideModalContext.Provider>
  )
  if (fullWindow) return createPortal(tree, document.body)
  return host !== null ? createPortal(tree, host) : tree
}
