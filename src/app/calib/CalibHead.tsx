/*
 * 从 v029/components/CalibHead 整份搬来（预设那一行 + 三轴读数条，两页共用）。
 *
 * 改了两处：
 *   1. 名字与 import：AxisBar / PresetLine / CalibHead 加 A44 后缀，
 *      样式仍然借用首页那份 CSS Module（现在叫 `../home/PageHomeA44.module.css`）——
 *      理由见下面原注释：那里面有一批上下文选择器，抄成新文件会静悄悄失效。
 *   2. `useDevState().glideMs` 换成常量 GLIDE_MS（调试面板不属于产品）。
 *
 * T10：预设下拉的选项换成**真实文件**（`getPresetFiles()` 里 9 份 MKP，见 PresetLine），
 * 由页面传进来 —— 这一层不自己拉数据。
 */

import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { useT } from '../../i18n'
import { useDeckLayer } from '../home/DeckLayerContext'
import Skeleton from '../shared/Skeleton'
import { GLIDE_MS } from '../home/devDefaults'
import type { AxisLimits } from '../../api/contract'
import { AXIS_ROWS, type Axes, type Axis, type AxisView } from './calibAxes'
import { flipTo, layoutPos, type Pos } from './flip'
/*
 * 样式借用向导那一页的 CSS Module，不另抄一份。
 *
 * CSS Module 允许被多个文件 import —— 类名哈希只认"哪个 css 文件"，不认谁 import 它，
 * 所以这里拿到的 .axes / .axisInput 与向导页里的是**同一批类名**，两处长得一模一样。
 * 更要紧的是那一页里还有一批上下文选择器（`.calib[data-plate='xy'] > .axes` 那几段）——
 * 把这几段 CSS 搬到新文件会让它们哈希不上、
 * 在向导里静悄悄失效，而那些规则正是落位抖动那一轮调出来的，不能动。
 */
import p from '../home/PageHome.module.css'

/**
 * 最近一次横排的布局坐标。
 *
 * 往回折叠时，退出层是一个**新挂载**的节点（SlideDeck 故意不复用 DOM），
 * 它自己的 prev 是空的，量不到"从哪里来" —— 从这里取起点，读数才能沿原路退回竖排，
 * 而不是凭空淡掉。只有退出层读它（见 AxisBar 的 fromLastRow）。
 */
const LAST_ROW_POS: Pos[] = []

/**
 * 三轴读数条：两张校准卡的头部都渲染同一份，三轴一视同仁不做当前页高亮。
 * 读的是完整 draft —— 在 Z 页也能看见 X / Y 那边的未保存改动。
 * 旧值与圆点常驻占位（只切 visibility），改动不会让这一条变宽变高。
 *
 * 两种排布：`row` 是就位后的横排，`col` 是右侧露出卡那条缝里的竖排。
 * 切换时不淡入淡出，而是 FLIP 补间 —— 三个数从缝里的竖排原地展开成横排，往回也走同一条路。
 */
export function AxisBar({
  saved,
  draft,
  orient,
  view,
  fromLastRow,
  limits = { x: {}, y: {}, z: {} },
  activeAxis,
  canType = false,
  onType,
  onRevert,
  onReset,
}: {
  saved: Axes | null
  draft: Axes | null
  orient: 'col' | 'row'
  view: AxisView
  /** 允许拿 LAST_ROW_POS 当起点。只有退出层给 true */
  fromLastRow: boolean
  /** 三轴的注册表范围（输入框 min/max 与滚轮步进夹取都按它；不吃 -50/50 硬编码） */
  limits?: AxisLimits
  /** 这一页正在校哪一轴。给了就把另外那两（一）轴压小；不给则三轴一样大 */
  activeAxis?: 'z' | 'xy'
  /**
   * 这一份读数能不能直接打字改。false 就是三轴全只读（缝里的露出卡、退出层、还没取到预设）。
   * 形态不跟着变 —— 只读与可写都是同一个输入框，只是只读的那个不亮边框、不进 Tab 序。
   *
   * 不分轴：三轴在平面层上都能改，「保存」也早就不分页了（见 useCalibration 的 commitAll）。
   */
  canType?: boolean
  onType?: (axis: Axis, raw: string) => void
  onRevert?: (axis: Axis) => void
  /** 点「原 x.xx」：这一轴整个退回已保存值（手输 + 板上点选一起清） */
  onReset?: (axis: Axis) => void
}) {
  const tr = useT()
  const ref = useRef<HTMLDListElement>(null)
  const prev = useRef<{ orient: 'col' | 'row'; pos: Pos[] } | null>(null)
  /*
   * 每个实例自己的 id 前缀：轴名 label（htmlFor）与值框都要指到**自己这一份**的输入框。
   * 向导里当前卡与露出卡 / 退出层会同时各挂一份 AxisBar，静态 id 会撞车 ——
   * label 点下去可能聚焦到缝里那份只读框上。
   */
  const uid = useId()
  /*
   * 正在打字的那一轴 + 它的原始输入串。
   *
   * 不能直接把 draft 格式化回输入框：打到 "0.5" 时受控值会被 toFixed(2) 改写成 "0.50"，
   * 光标跳到末尾、再按 5 就成了 "0.505"。所以聚焦期间显示这一份原文，失焦就交回 draft。
   */
  const [buf, setBuf] = useState<{ k: Axis; text: string } | null>(null)

  /*
   * 输入框里那份原文只在"它就是当前真相"时有效。
   *
   * 点板子会走 CalibPlate 的 onMouseDown preventDefault（它不想让 SVG 抢焦点）——
   * 副作用是输入框**不会失焦**，于是草稿已经被点选盖掉、框里却还显示着手输的那串数字。
   * 「放弃改动 / 保存」也一样：状态回退了，框里还留着旧原文。
   * 所以这里盯着 draft：一旦这一轴的真相与原文不再是同一个数，就把原文丢掉。
   * 只在原文能解析成数时判断 —— 打到中间态（`-`、`0.`）时别把人家正在敲的东西抢走。
   */
  useEffect(() => {
    if (!buf || !draft) return
    const n = Number(buf.text)
    if (buf.text.trim() === '' || !Number.isFinite(n)) return
    if (n.toFixed(2) !== draft[buf.k].toFixed(2)) setBuf(null)
  }, [buf, draft])

  /*
   * 滚轮步进 0.05。
   * React 的 onWheel 挂的是被动监听，preventDefault 压不住浏览器原生的滚轮步进 ——
   * 手动挂非被动监听拦掉原生那一发，自己按 0.05 加减。
   * ★ 2026-10-17：`step` 也从 0.01 改成 0.05 —— 原来「滚轮 0.05、箭头/键盘 0.01」
   *   是两条口径（作者：「箭头键盘的步进是 0.05，不是 0.01」）。现在三者同一档，
   *   这个手挂监听可以留着（它管的是"连滚不叠步"），只是不再和原生步长打架。
   * 挂在 dl 上做委托：三颗输入框共用一个监听，轴从 data-axis 读。
   */
  useEffect(() => {
    const root = ref.current
    if (!root || !canType || !onType) return
    const onWheel = (e: WheelEvent) => {
      const input = e.target instanceof HTMLInputElement ? e.target : null
      if (!input || input.readOnly || input.type !== 'number') return
      const k = input.dataset.axis
      if (k !== 'x' && k !== 'y' && k !== 'z') return
      e.preventDefault()
      const cur = Number(input.value)
      if (!Number.isFinite(cur)) return
      /* 夹取按注册表范围（原来硬编码 ±50，与注册表的 z ∈ [0,20] 打架） */
      const l = limits[k]
      const next = Math.min(l.max ?? Infinity, Math.max(l.min ?? -Infinity, cur + (e.deltaY < 0 ? 0.05 : -0.05)))
      onType(k, next.toFixed(2))
    }
    root.addEventListener('wheel', onWheel, { passive: false })
    return () => root.removeEventListener('wheel', onWheel)
  }, [canType, onType, limits])

  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return

    const items = Array.from(el.children) as HTMLElement[]
    const pos = items.map(layoutPos)

    // 自己有上一帧就用自己的；退出层没有，用全局记下的那份横排坐标
    const before =
      prev.current ??
      (fromLastRow && orient === 'col' && LAST_ROW_POS.length === items.length
        ? { orient: 'row' as const, pos: LAST_ROW_POS.slice() }
        : null)

    prev.current = { orient, pos }
    if (orient === 'row') {
      LAST_ROW_POS.length = 0
      LAST_ROW_POS.push(...pos)
    }

    if (!before || before.orient === orient) return
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return

    /*
     * 时间窗要跟卡片自己的动画对齐，否则会看出是两件事：
     *
     * - 展开（col → row）：卡片是「0~60% 滑入、60~100% 白底长大」，位移贴前一段
     * - 收起（row → col）：卡片是「0~45% 白底缩小、45~100% 滑走」，位移贴后一段
     *
     * 之前收起也从 0 开始，于是读数先自己跑到左边、卡片才滑走 ——「先移过去再收起来」。
     */
    const folding = before.orient === 'row' && orient === 'col'
    const dur = GLIDE_MS * (folding ? 0.55 : 0.6)
    const delay = folding ? GLIDE_MS * 0.45 : 0

    items.forEach((item, i) => {
      const from = before.pos[i]
      if (from) flipTo(item, from, pos[i], dur, delay)
    })
  }, [draft, fromLastRow, orient, saved, view])

  return (
    <dl className={p.axes} ref={ref} data-orient={orient}>
      {AXIS_ROWS.map(([label, k]) => {
        const changed = view === 'value' && saved !== null && draft !== null && draft[k] !== saved[k]
        const hasBase = view === 'value' && saved !== null
        /* 非当前轴压小：Z 页压 X / Y，XY 页压 Z。两页都还看得见三个数，
           但"这一页在校哪个"不用读眉标题也知道 */
        const minor = activeAxis ? (activeAxis === 'z' ? k !== 'z' : k === 'z') : false
        const id = `${uid}-${k}`
        const revertible = changed && canType
        return (
          <div className={p.axis} key={k} data-changed={changed} data-minor={minor}>
            <dt className={p.axisLabel}>
              {/* 轴名也是热区的一部分：点它一样聚焦（G06-8 的整列可点，作者 10-03 点名要带上首页） */}
              <label htmlFor={id}>{tr(label)}</label>
              {/*
                原始值跟在标签右侧，不再占值行。
                常驻占位、只切 visibility：标签行的宽高在"改没改过"之间一个像素都不动，
                值行也就不会因为多出「旧 →」那一段而变宽（实测原来一点就 +60px，
                窄窗里把「mm」挤出卡片）。

                10-03 起它同时是还原入口（作者：点了就变回原本的）：有基准就常显
                （只在改动后才冒出来等于没有），改过的那一轴可点 —— 整轴退回已保存值，
                手输的与板上点出来的一起清。没改动 / 只读时 disabled。

                ★ 2026-10-30（作者：「怎么也换行了……没必要这么长的文案吧」）：
                  这一条在窄窗里只有 ~100px 一列，`X offset`(50) + 旧值那一串 + 圆点(14)
                  放不下就折成两行，X 折 Y 不折，丑。现在：
                    · **圆点收掉**（值变绿加粗 + 这一颗转绿可点，已经够说明「改过」）；
                    · **横排那一档只说数字**（`was -25.90` → `-25.90`，`calib.originalShort`），
                      原话进 title/aria；竖排那几档（第四页 / 校准 tab）地方够，仍说 `was`；
                  于是最紧的一列也只要 ~99px，不再折行（`.axisFrom` 的 min-width 同步收到
                  4em，仍然是固定宽，值变长短不会让读数条抖动）。
              */}
              <button
                type="button"
                className={p.axisFrom}
                data-on={hasBase}
                data-act={changed ? 'revert' : undefined}
                disabled={!revertible}
                data-tip={
                  hasBase
                    ? tr('calib.originalTitle', { value: saved ? saved[k].toFixed(2) : '0.00' })
                    : undefined
                }
                aria-label={
                  hasBase
                    ? tr('calib.originalTitle', { value: saved ? saved[k].toFixed(2) : '0.00' })
                    : undefined
                }
                onClick={revertible ? () => onReset?.(k) : undefined}
              >
                {tr(orient === 'row' ? 'calib.originalShort' : 'calib.original', {
                  value: saved ? saved[k].toFixed(2) : '0.00',
                })}
              </button>
            </dt>
            <dd className={p.axisValue}>
              {view === 'value' && draft ? (
                <>
                  {/*
                    有值就只有这一种形态 —— 输入框，三层都一样。
                    原来这里有两条互斥分支：能改的渲染 input、不能改的渲染 `<b>` 粗体文本，
                    于是同一个数在卡片滑进来的那一段是紧凑的粗体（内容宽 33.6-43.7），
                    落位换成平面层又变成固定 3.6em 的输入框（50.4-61.2）——「mm」跟着右移十几像素，
                    看起来就是"到位之后换了一种题"。

                    不能改时用 readOnly 而不是 disabled：disabled 会压成半透明（原来那条
                    `.axisInput:disabled { opacity: .5 }`），那又是第三种长相。
                    tabIndex -1 是第二层保险 —— 露出卡与退出层本来就被 SlideDeck 标了 inert。

                    数字与 mm 住进同一颗 label（作者 10-03：「首页编辑范围有点小，做成校准页
                    那样的大热区」—— G06-8 的做法：整颗框、mm、轴名点下去都是聚焦，框平时
                    无边框，hover / 聚焦才显一颗宽松的框；padding 3px 10px + margin 0 -10px
                    把内衬撑到框外，数字仍贴轴名左缘不挪窝）。
                  */}
                  <label
                    className={p.axisField}
                    htmlFor={id}
                    data-readonly={!canType}
                   
                  >
                    <input
                      id={id}
                      className={p.axisInput}
                      type="number"
                      step="0.05"
                      min={limits[k].min}
                      max={limits[k].max}
                      inputMode="decimal"
                      aria-label={tr('calib.axisAria', { label })}
                      data-axis={k}
                      readOnly={!canType}
                      tabIndex={canType ? undefined : -1}
                      value={buf?.k === k ? buf.text : draft[k].toFixed(2)}
                      onChange={
                        canType
                          ? (e) => {
                              setBuf({ k, text: e.target.value })
                              onType?.(k, e.target.value)
                            }
                          : undefined
                      }
                      onBlur={canType ? () => setBuf(null) : undefined}
                      onKeyDown={
                        canType
                          ? (e) => {
                              if (e.key === 'Enter') e.currentTarget.blur()
                              if (e.key === 'Escape') {
                                setBuf(null)
                                onRevert?.(k)
                                e.currentTarget.blur()
                              }
                            }
                          : undefined
                      }
                    />
                    <span className={p.axisUnit}>mm</span>
                  </label>
                </>
              ) : view === 'loading' ? (
                /*
                 * 2026-10-13（作者：「它根本就不是最终的显示……当我选择了一个，它出现了
                 * 之后，它会变大」）：值 / 正在取 / 还没有**三态同壳同尺寸** ——
                 * 空态与取数中也住进读数壳（`axisField`），mm 留位不露脸（data-ghost），
                 * 占位条宽度与输入框同（3.6em）。于是选预设那一刻：读数不再变宽、
                 * 不再变高，下面的板子不会被顶开，X / Y 两列也不会挪位。
                 */
                <span className={p.axisField} data-readonly="true">
                  <Skeleton width="3.6em" label={tr('calib.loadingPreset')} />
                  <span className={p.axisUnit} data-ghost="true">
                    mm
                  </span>
                </span>
              ) : (
                <span className={p.axisField} data-readonly="true">
                  <span className={p.axisBlank}>—</span>
                  <span className={p.axisUnit} data-ghost="true">
                    mm
                  </span>
                </span>
              )}
            </dd>
          </div>
        )
      })}
    </dl>
  )
}

/*
 * ★ 这里原来有一个 `PresetLine`（「预设文件」那一行 + 一个原生 `<select>`）——
 * 2026-10-14 作者：「那就把那个死代码去掉」，整块删了。
 *
 * 它死在哪：`CalibHead` 的 `showPreset` 两处调用（首页两张校准卡）都传 `false`
 * （预设入口早挪到卡片右上角那颗胶囊、内容列里是 `PresetStack` 那块），这条路径谁都没渲染过。
 *
 * 顺带一起删的：`CalibHead` 的 `preset` / `presetUid` / `presetOptions` / `onPickPreset` /
 * `showPreset` 五个 props，与 `PageHome.module.css` 里 `.calibPreset` / `.presetLine` /
 * `.presetLineLabel` / `.presetSelect` 四条样式。
 *
 * 它也是**客户端最后一个原生 `<select>`** —— 删完，"全仓库一个原生 `<select>` 都没有"
 * 这条口径在客户端侧第一次真正成立（工作台 `ParamDefModal` 那几处还在，那是内部工具面）。
 */

/**
 * 校准页的头部：三轴读数条。向导的两张校准卡与「校准」tab 都用这一个。
 *
 * 在向导里它同时被渲染在当前页和"下一页的露出卡 / 正在退回的卡"上，几处要长得不一样：
 *
 * - 当前页：横排读数条，居中，跟板子一起看
 * - 露出卡 / 退出卡：缝里只有版面 20% 宽，横排 470px 塞不进去 —— 只留竖排的三个数
 *
 * 推入一开始（phase === 'in'）就切回横排，位移交给 AxisBar 里的 FLIP 补 ——
 * 落位与当前页的静态版面完全重合，卡片层被换成平面层那一帧不会跳。
 * 往回折叠走的是同一条路径的反向：退出层拿 LAST_ROW_POS 当起点。
 *
 * 不在 deck 里时（「校准」tab 那一页）useDeckLayer 给的默认值是 plane/idle，
 * 于是直接走"当前页"那一支：横排、可打字，没有缝、没有退出层。
 */
export default function CalibHead({
  saved,
  draft,
  view,
  limits,
  activeAxis,
  canEdit,
  onType,
  onRevert,
  onReset,
}: {
  saved: Axes | null
  draft: Axes | null
  view: AxisView
  /** 三轴的注册表范围（透传给 AxisBar；不吃 -50/50 硬编码） */
  limits?: AxisLimits
  activeAxis: 'z' | 'xy'
  /** 取到预设才有基准可改（与"点板子不产生读数"同一条规则） */
  canEdit: boolean
  onType: (axis: Axis, raw: string) => void
  onRevert: (axis: Axis) => void
  /** 点「原 x.xx」：这一轴整个退回已保存值 */
  onReset?: (axis: Axis) => void
}) {
  const { layer, phase } = useDeckLayer()
  const offPlane = layer !== 'plane'
  const peek = offPlane && phase !== 'in'

  /* 能不能打字只看"在不在当前平面层 + 有没有基准"，与轴无关：
     三轴随处可改，「保存」也不分页（见 useCalibration 的 commitAll）。
     缝里的露出卡与退出层是只读的同一个输入框 —— 焦点不该跑到那条 20% 宽的缝里的卡上，
     但形态不变，落位时不会"换一种题"。 */
  const canType = !offPlane && canEdit

  return (
    <>
      {/* 三层都渲染，显不显形交给 CSS：缝里直接藏（脱离文档流，不影响 FLIP 终点），
          退回时淡出（直接卸载会"啪"一下没了） */}
      <AxisBar
        saved={saved}
        draft={draft}
        view={view}
        orient={peek ? 'col' : 'row'}
        fromLastRow={layer === 'exit'}
        limits={limits}
        activeAxis={activeAxis}
        canType={canType}
        onType={onType}
        onRevert={onRevert}
        onReset={onReset}
      />
    </>
  )
}
