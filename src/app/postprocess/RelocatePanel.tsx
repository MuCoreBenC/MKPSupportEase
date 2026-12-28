/*
 * **挪塔那一问的那一屏**（2026-10-18，第三版）。
 *
 * 版式（作者 2026-10-18 定稿）：
 *   上 —— 两幅俯视图并排、**同高**（`MAP_H = 104` = 别的 hero 那口高），
 *        中间**一支箭头**指向「挪后」（不占高度、不做进画布里）；
 *        **不摆「现在 / 挪后」小标题**（作者：「上面的现在挪后不需要」）；
 *   下 —— 原来两栏事实的**位置**摆挪塔文案（左下角小钮翻页，两页同高）。
 *
 * 因为上下两块都是定高，整扇模态框与"结果"那一屏**一样大**（作者：「我很明显感觉
 * 模态框大小不一样」—— 上一版板子按宽度算，板高溢出 104，框就长高了）。
 *
 * ★ 报告页那支箭头说的是"建议挪**模型**多少"，**不能**拿到这里用；
 *   这一屏要表达的是"**塔**从这挪到那"—— 由两幅图和中间那支箭头说，画布里不画箭头。
 */
import { Fragment, useRef, useState, type CSSProperties } from 'react'
import { createPortal } from 'react-dom'
import type {
  CompactTowerCollisionFacts,
  CompactTowerRelocation,
  PostProcessQuestion,
  RelocationRecord,
  RelocateGeo,
  ReportCollision,
} from '../../api/contract'
import { useT } from '../../i18n'
import ZoomLayer from '../../components/zoom/ZoomLayer'
import { useInsideModal } from '../../components/modal/modalHeadSlot'
import CollisionMap from '../report/CollisionMap'
import CompactTowerTopView from '../report/CompactTowerTopView'
import { profileFamilyOf } from '../report/compactTower'
import { topViewFrameOf } from '../report/orthoView'
import { useMachinePlate } from '../report/plateWorld'
import ct from '../report/CompactTowerBoards.module.css'
import { HERO_H, MAP_CHROME } from './metrics'
import s from './PostProcessModal.module.css'

/** 板子的目标高度 —— 与其它 hero 同一口（见 `metrics.ts`，**不许在这儿写数字**）。
 *  减去画布自带那 2px，整条带子（含描边）才真的是 `HERO_H`。 */
const MAP_H = HERO_H - MAP_CHROME

/**
 * **压缩塔「已自动挪塔」的左右两张俯视图**（2026-12-22）：骨架与原版 `RelocateMaps` 相同
 * （左挪前 → 右挪后，中间虚线箭头），图内换成本次事务的压缩塔事实（工具头范围、X 轴横杆、
 * 塔与模型都按压缩塔净空轮廓画）；尺寸与 `MAP_H` 钉死，两幅同高。
 */
export function CompactRelocateMaps({
  before,
  after,
  machineType,
}: {
  before: CompactTowerCollisionFacts
  after: CompactTowerCollisionFacts | null
  machineType: string | null
}) {
  const tr = useT()
  const plate = useMachinePlate(machineType)
  const insideModal = useInsideModal()
  const [zoomIndex, setZoomIndex] = useState<number | null>(null)
  const fromRef = useRef<DOMRect | null>(null)
  const btnRefs = useRef<(HTMLButtonElement | null)[]>([])
  const views: Array<{
    kind: 'before' | 'after'
    title: string
    facts: CompactTowerCollisionFacts
  }> = [
    { kind: 'before', title: tr('compact.relocate.before'), facts: before },
    ...(after !== null
      ? [{ kind: 'after' as const, title: tr('compact.relocate.after'), facts: after }]
      : []),
  ]
  /* 挪前/挪后两幅共用**同一个并集视口**：两幅严格等宽等高、箭头恒定居中。
     各自算视口时因塔位/净空轮廓不同，宽度会差几像素，箭头位置就跟着飘（作者点名的问题）。 */
  const frames = views.map((v) => topViewFrameOf(v.facts, plate))
  const shared = frames.reduce((a, b) => ({
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    w: Math.max(a.x + a.w, b.x + b.w) - Math.min(a.x, b.x),
    h: Math.max(a.y + a.h, b.y + b.h) - Math.min(a.y, b.y),
  }))
  /* 画布内那支「旧塔位 → 新塔位」的白色实线箭头（与普通挪塔左图一致）：
     从挪前事实的塔框推到挪后事实的塔框，只画在「挪前」这一幅上。 */
  const bBox = before.towerBbox
  const aBox = after?.towerBbox
  const moveRelocation: CompactTowerRelocation | null =
    bBox != null &&
    aBox != null &&
    bBox.xMin !== undefined &&
    bBox.yMin !== undefined &&
    aBox.xMin !== undefined &&
    aBox.yMin !== undefined
      ? {
          choice: 'auto',
          from: [bBox.xMin, bBox.yMin],
          to: [aBox.xMin, aBox.yMin],
          movedMm:
            after != null && bBox.yMin !== undefined && aBox.yMin !== undefined
              ? Math.hypot(aBox.xMin! - bBox.xMin, aBox.yMin - bBox.yMin)
              : 0,
        }
      : null
  const ratio = Math.max(0.2, shared.w / Math.max(1, shared.h))
  const boxStyle = (): CSSProperties => ({
    width: `calc(${MAP_H}px * ${ratio.toFixed(4)})`,
    height: MAP_H,
  })
  const zoomWidthOf = (): CSSProperties => {
    const r = (Math.max(1, shared.w) / Math.max(1, shared.h)).toFixed(4)
    return {
      width: `min(88vw, calc((100vh - var(--titlebar-h, 38px) - 180px) * ${r}), 1040px)`,
    }
  }
  const aspectOf = (): string => `${Math.max(1, shared.w)} / ${Math.max(1, shared.h)}`
  const measureAt = (i: number): DOMRect | null =>
    btnRefs.current[i]?.firstElementChild?.getBoundingClientRect() ?? null
  const openZoom = (i: number, rect: DOMRect | null): void => {
    fromRef.current = rect
    setZoomIndex(i)
  }
  const zoomView = zoomIndex === null ? undefined : views[zoomIndex]
  const zoomedLegend =
    zoomView === undefined ? null : (
      <ul className={ct.legend}>
        <li>
          <i className={`${ct.sw} ${ct.swTower}`} aria-hidden="true" />
          {tr('compact.top.tower')}
        </li>
        {profileFamilyOf(zoomView.facts) !== 'p' && (
          <li>
            <i className={`${ct.sw} ${ct.swRod}`} aria-hidden="true" />
            {tr('compact.top.legendBeam')}
          </li>
        )}
        <li>
          <i className={`${ct.sw} ${ct.swBodyRing}`} aria-hidden="true" />
          {tr('compact.top.legendHead')}
        </li>
        <li>
          <i className={`${ct.sw} ${ct.swModel}`} aria-hidden="true" />
          {tr('compact.top.model')}
        </li>
        <li>
          <i className={`${ct.sw} ${ct.swOffender}`} aria-hidden="true" />
          {tr('compact.top.offender')}
        </li>
      </ul>
    )
  return (
    <>
      <div className={s.relocateMaps} role="group" aria-label={tr('postproc.relocate.mapsAria')}>
        {views.map((v, i) => (
          <Fragment key={v.kind}>
            {i > 0 && (
              <span className={s.relocateArrow} aria-hidden="true">
                <svg viewBox="0 0 44 18" width="44" height="18" fill="none">
                  <path
                    d="M2 9h33"
                    stroke="currentColor"
                    strokeWidth="2"
                    strokeLinecap="round"
                    strokeDasharray="5 4"
                  />
                  <path
                    d="M32.5 3.4 41 9l-8.5 5.6"
                    stroke="currentColor"
                    strokeWidth="2"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
              </span>
            )}
            <div className={s.relocateFig}>
              <button
                ref={(el) => {
                  btnRefs.current[i] = el
                }}
                type="button"
                className={s.compactMapBtn}
                aria-label={tr('compact.view.zoomAria', { title: v.title })}
                title={v.title}
                onClick={(e) =>
                  openZoom(
                    i,
                    e.currentTarget.firstElementChild?.getBoundingClientRect() ?? null,
                  )
                }
              >
                <div className={s.compactMapBox} style={boxStyle()}>
                  <CompactTowerTopView
                    facts={v.facts}
                    plate={plate}
                    hideLabels
                    frame={shared}
                    relocation={v.kind === 'before' ? moveRelocation : null}
                  />
                </div>
              </button>
            </div>
          </Fragment>
        ))}
      </div>
      {zoomView !== undefined &&
        zoomIndex !== null &&
        createPortal(
          <ZoomLayer
            from={fromRef.current ?? new DOMRect(0, 0, 0, 0)}
            returnTo={() => measureAt(zoomIndex)}
            onGone={() => setZoomIndex(null)}
            label={tr('compact.zoom.close')}
            elevated={insideModal}
            itemCount={views.length}
            index={zoomIndex}
            onStep={(delta) => setZoomIndex(zoomIndex + delta)}
            navPrevLabel={tr('zoom.prevImage')}
            navNextLabel={tr('zoom.nextImage')}
          >
            <div className={`${ct.zoomed} ${ct.zoomedPanel}`} style={zoomWidthOf()}>
              <div className={ct.zoomedView} style={{ aspectRatio: aspectOf() }}>
                <CompactTowerTopView
                  facts={zoomView.facts}
                  plate={plate}
                  zoomed
                  frame={shared}
                  relocation={zoomView.kind === 'before' ? moveRelocation : null}
                />
              </div>
              <div className={ct.zoomedMeta}>
                <p className={ct.zoomedTitle}>{zoomView.title}</p>
                {zoomedLegend}
              </div>
            </div>
          </ZoomLayer>,
          document.body,
        )}
    </>
  )
}

/** 挪后那一幅：塔框整体平移，别的几何原样；冲突与建议清空（塔已经挪开了） */
function movedCollision(c: ReportCollision | null, geo: RelocateGeo): ReportCollision | null {
  const box = c?.towerBbox
  const candidate = geo.candidate
  if (c == null || box == null || candidate == null) return null
  const dx = candidate[0] - geo.current[0]
  const dy = candidate[1] - geo.current[1]
  /* 框上那几格在契约里是可选的（旧记录可能没有）⇒ 缺了按 0 算 —— 那时画布本来就是空的 */
  return {
    ...c,
    towerBbox: {
      xMin: (box.xMin ?? 0) + dx,
      xMax: (box.xMax ?? 0) + dx,
      yMin: (box.yMin ?? 0) + dy,
      yMax: (box.yMax ?? 0) + dy,
    },
    conflictPoints: [],
    conflictCount: 0,
    adviceText: '',
  }
}

/**
 * 从**一份几何**取那两幅图要的东西。
 *
 * ★ 入参只收 `{ geo }` 而不是整个问句：几何有三个来源（问句 / 挪塔记录 / 结算回执的
 *   `geo`），只要那一份 `RelocateGeo` 就够 —— 收窄成这个形状，第三种来源就不用
 *   硬编一个假问句出来。
 */
function parts(src: { geo?: RelocateGeo | null }) {
  const geo = src.geo ?? null
  const c = geo?.collision ?? null
  return {
    c,
    candidate: geo?.candidate ?? null,
    current: geo?.current ?? null,
    after: geo !== null ? movedCollision(c, geo) : null,
  }
}

/**
 * 同上的几何，**从挪塔记录里取**（2026-11-04）。
 *
 * ★ 为什么要有这一份：`auto`（"开"）档**不弹问句**，界面上没有 `question.geo`，
 *   但内核照样把塔挪了 —— 它把账记在 `RelocationRecord` 里：`before` 是挪之前那份
 *   碰撞事实（含塔框与冲突点），`from` / `to` 是塔左下角的前后。
 *   于是"现在 / 挪后"两幅图**完全可以从记录还原**，与问句那一屏用的是同一个组件、
 *   同一套画法（作者：做成统一的，大家都一样地显示）。
 *
 * ★ `to == null`（摆不下 / 用户自己挪模型 / 没答）⇒ 没有"挪后"这一幅，
 *   调用方据此只画"现在"那一张或者干脆不摆这一块。
 */
function partsOfRecord(record: RelocationRecord) {
  const c = record.before ?? null
  const current: [number, number] | null = record.from ?? null
  const candidate: [number, number] | null = record.to ?? null
  const geo: RelocateGeo | null =
    current === null ? null : { collision: c, candidate, current }
  return {
    c,
    candidate,
    current,
    after: geo !== null && candidate !== null ? movedCollision(c, geo) : null,
  }
}

/**
 * 上：两幅俯视图 + 中间一支箭头。**不带标题**，两块高度都由 `MAP_H` 钉死。
 */
export function RelocateMaps({
  question,
  record,
  geo: bareGeo,
  machineType,
}: {
  /** 问句那一档（`每次提问`）用它取几何 */
  question?: PostProcessQuestion | null
  /** 结账那一档（`自动挪塔` / 问完答了）用它取几何 —— 与 `question` 二选一 */
  record?: RelocationRecord | null
  /**
   * **裸几何**（2026-11-04）：碰撞失败那一趟没有问句、也不一定有挪塔记录，
   * 但结算回执带着 `geo` —— 说明页那两幅图就从这里取。
   *
   * 优先级：`record` > `geo` > `question`（记录最完整：它连"复检结果"都有）。
   */
  geo?: RelocateGeo | null
  machineType: string | null
}) {
  /*
   * 两个来源二选一：**这一次真的挪过塔**（记录）优先，其次才是问句那张卡。
   * 都没有几何 ⇒ 两块板全空（调用方本来就不该在这种情况下渲染它）。
   */
  const data =
    record != null
      ? partsOfRecord(record)
      : bareGeo != null
        ? parts({ geo: bareGeo })
        : question != null
          ? parts(question)
          : { c: null, candidate: null, current: null, after: null }
  const { c, after, candidate, current } = data
  const tr = useT()

  /*
   * **画布里那支白色箭头**（2026-10-18 作者：「我是说图片里面的塔的首尾指向的箭头，
   * 就是这个白色箭头呀」）—— 起点 = 塔框中心，终点 = 目标塔框中心，**如实一支**
   * （长度 = 真实位移，镞尖正落在目标虚框中心；两处同一个位移算出来的）。
   * ★ 上一轮误把它换成了"两块板之间的一支小箭头"，这里换回来。
   */
  let towerArrow: { from: [number, number]; vec: [number, number] } | null = null
  let ghost: { xMin: number; xMax: number; yMin: number; yMax: number } | null = null
  if (c?.towerBbox != null && candidate !== null && current !== null) {
    const box = c.towerBbox
    const center =
      box.xMin === undefined || box.xMax === undefined
        ? null
        : ([(box.xMin + box.xMax) / 2, ((box.yMin ?? 0) + (box.yMax ?? 0)) / 2] as [number, number])
    const dx = candidate[0] - current[0]
    const dy = candidate[1] - current[1]
    if (center !== null) towerArrow = { from: center, vec: [dx, dy] }
    ghost = {
      xMin: (box.xMin ?? 0) + dx,
      xMax: (box.xMax ?? 0) + dx,
      yMin: (box.yMin ?? 0) + dy,
      yMax: (box.yMax ?? 0) + dy,
    }
  }

  return (
    <div className={s.relocateMaps} role="img" aria-label={tr('postproc.relocate.mapsAria')}>
      {/*
       * ┌─ 两处箭头，说的是同一件事的两个尺度，**两个都要**（作者 2026-10-18 定）──────┐
       * │ ① **画布里那支白箭头**（在 `CollisionMap` 里，`arrow={towerArrow}`）：      │
       * │    塔的**首尾** —— 从现在的塔中心指到目标塔中心，长度 = 真实位移；         │
       * │    镞尖正落在 `ghost` 目标虚框中心（同一个位移算的，所以准）。              │
       * │ ② **两块板之间那支箭头**（下面的 `<span className={s.relocateArrow}>`）：  │
       * │    只表示"从这一幅看到下一幅"（现在 → 挪后），跨图阅读的方向感。            │
       * │ ★ 两个都画过又被删过，别再二选一：① 讲**塔挪了多远**，② 讲**看哪一幅**。   │
       * └──────────────────────────────────────────────────────────────────────────┘
       */}
      <div className={s.relocateFig}>
        {c !== null && (
          <CollisionMap
            collision={c}
            machineType={machineType}
            arrow={towerArrow}
            ghost={ghost}
            hideLegend
            height={MAP_H}
          />
        )}
      </div>

      {/*
       * ② **板间箭头**（现在 → 挪后）：**虚线**、绿色（`--accent`），与画布里那支
       *    实心白箭**一眼分得开** —— 作者 2026-10-18：「我之前的虚线箭头呢，或者换一种
       *    样式吧，两个箭头一样的感觉不好…就是点了按钮之后就下一步的就这样挪动的」。
       *    语义 = "下一步 / 接着看"，所以用虚线（过程）+ 主色（要你做的动作）。
       */}
      <span className={s.relocateArrow} aria-hidden="true">
        <svg viewBox="0 0 44 18" width="44" height="18" fill="none">
          <path
            d="M2 9h33"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeDasharray="5 4"
          />
          <path
            d="M32.5 3.4 41 9l-8.5 5.6"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </span>

      {after !== null && (
        <div className={s.relocateFig}>
          {/* 已经到位了 ⇒ 一支都不画（`arrow={null}` 会回落成报告页那支模型箭头） */}
          <CollisionMap
            collision={after}
            machineType={machineType}
            hideArrow
            hideLegend
            height={MAP_H}
          />
        </div>
      )}
    </div>
  )
}

/**
 * 下：原来两栏事实的**位置**上摆的那段挪塔文案（2026-10-18 第七版，作者定稿）。
 *
 * 作者这一版的口径是「**横向关系 + 信息的轻重**」，不添装饰：
 *   ① 问句（主色、加粗、居中）；
 *   ② **一组**横向坐标：`当前塔位置  X … / Y …  →  自动摆放位置  X … / Y …`
 *      —— 中间那支箭头说的是"从这里挪到那里"，两栏因此是一个整体（不再是一道竖线分栏）；
 *   ③ **并排**的一句底：左边冲突点数（橙三角 + 数字 + 「个冲突点」）、右边倒计时
 *      —— 两件事同属"现在什么状况"，共用一段，不再用横线把内容切碎。
 *
 * 轻重的分配（作者原话）：冲突数量是"要不要处理"的关键事实 ⇒ **深色粗体** + 橙色图标；
 * 倒计时只是"不管会怎样"的兜底 ⇒ 灰字 + 绿时钟。**不用**大橙色数字（橙只留给警告）。
 *
 * 其余口径不变：数值不取整、等宽数字；问句里不塞数字；整页仍装进翻页槽，
 * 模态框不跟着变高（判据 `scripts/probes/pp-modal-height.mjs`）。
 */

/** 冲突点那枚三角叹号（**画成 SVG** —— 字形自带基线偏移，圈里/行里对不齐） */
function WarnTriangle() {
  return (
    <svg viewBox="0 0 16 16" fill="none" aria-hidden="true">
      <path
        d="M8 2 14.6 13.6H1.4L8 2Z"
        stroke="currentColor"
        strokeWidth="1.4"
        strokeLinejoin="round"
      />
      <path d="M8 6.2v3.3" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
      <circle cx="8" cy="11.4" r="0.72" fill="currentColor" />
    </svg>
  )
}

/** 倒计时那一枚时钟（同上：几何坐标画，不摆文本符号） */
function ClockMark() {
  return (
    <svg viewBox="0 0 14 14" fill="none" aria-hidden="true">
      <circle cx="7" cy="7" r="5.5" stroke="currentColor" strokeWidth="1.3" />
      <path
        d="M7 3.9V7l2.1 1.4"
        stroke="currentColor"
        strokeWidth="1.3"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  )
}

/**
 * 两栏坐标之间那支箭头（作者 2026-10-18：「用箭头表达『当前位置 → 建议位置』，
 * 比单纯竖线分栏更有含义」）。
 *
 * ★ 与"两幅板之间那支"分工不同：那一支说的是"**塔**从这挪到那"（实心、主色）；
 *   这一支说的是"**这两组读数**是同一个东西的前后"（细、灰，只做关系提示）。
 */
function SwapArrow() {
  return (
    <svg viewBox="0 0 20 14" fill="none" aria-hidden="true">
      <path d="M1 7h14.6" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
      <path
        d="M11.8 2.9 16.6 7l-4.8 4.1"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  )
}

/** 一组坐标（`X 78.0 / Y 91.0`）—— 轴字母压小压暗，数字大一号等宽 */
function CoordPair({ pair }: { pair: [number, number] | null }) {
  /* 空格写实（`{' '}`）：JSX 里跨行的空白会被吃掉，斜杠两边不留空就成了 `78.0/Y` */
  return (
    <>
      <span className={s.relocateAxis}>X</span> {pair?.[0].toFixed(1) ?? '—'}{' '}
      <span className={s.relocateSep}>/</span>{' '}
      <span className={s.relocateAxis}>Y</span> {pair?.[1].toFixed(1) ?? '—'}
    </>
  )
}

export function RelocateNote({
  question,
  countdown,
}: {
  question: PostProcessQuestion
  /** 倒计时那句（由模态框给，那边每秒 tick 一次 —— 这里自己算不会走字） */
  countdown: string | null
}) {
  const { c, candidate, current } = parts(question)
  const tr = useT()
  return (
    <div className={s.relocateNote}>
      <p className={s.relocateAsk}>{question.text}</p>
      {/* ② 一组坐标：现在 → 建议（箭头只讲"这两组是同一个东西的前后"） */}
      <div className={s.relocateCols}>
        <div className={s.relocateCol}>
          <span className={s.relocateColLabel}>{tr('postproc.relocate.curLabel')}</span>
          <span className={s.relocateValue}>
            <CoordPair pair={current} />
          </span>
        </div>
        <span className={s.relocateSwap} aria-hidden="true">
          <SwapArrow />
        </span>
        <div className={`${s.relocateCol} ${s.relocateColNew}`}>
          <span className={s.relocateColLabel}>{tr('postproc.relocate.newLabel')}</span>
          <span className={s.relocateValue}>
            {candidate !== null ? <CoordPair pair={candidate} /> : tr('postproc.relocate.noRoom')}
          </span>
        </div>
      </div>
      {/* ③ 句底并排：左 = 冲突点数（关键事实，深色粗体），右 = 倒计时（兜底，灰字） */}
      <div className={s.relocateMeta}>
        <span className={s.relocateHit}>
          <span className={s.relocateIcon}>
            <WarnTriangle />
          </span>
          <span className={s.relocateHitValue}>{c !== null ? (c.conflictCount ?? 0) : '—'}</span>
          <span className={s.relocateHitUnit}>{tr('postproc.relocate.conflictUnit')}</span>
        </span>
        {countdown !== null && (
          <span className={s.relocateTimer}>
            <span className={`${s.relocateIcon} ${s.relocateIconCalm}`}>
              <ClockMark />
            </span>
            {countdown}
          </span>
        )}
      </div>
    </div>
  )
}
