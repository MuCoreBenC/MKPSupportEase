/*
 * 三轴偏移的状态机：已保存的一份 + 草稿。
 *
 * 保存走 `api.savePresetCalibration` —— 写进**「本地预设」**那一份的 TOML
 * （2026-10-08 资源库改判：偏移随「我的预设」走，`index/offsets.json` 那个孤岛退役）。
 * 没有你的一份（还没在资源库里「另存为本地预设」）时保存被拦（按钮灰着 + 这里第二道）。
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { api } from '../../api'
/* 「保存后的重切引导」共用开关（与参数页同一个键，决定存完弹不弹那一屏） */
import { guidesEnabled } from '../guide/guidesPref'
/* 校准落盘 = 本机文件面变了 ⇒ 广播，别的页（参数弹窗的 fileValues 那层）按代次重读 */
import { deliveryMutated } from '../state/deliveryState'
import { LADDER } from './plateLadder'
import {
  matchRing,
  matchXY,
  matchZ,
  Z_SPOT,
  type Axes,
  type Axis,
  type AxisView,
} from './calibAxes'
import type { ActivePreset, AxisLimits } from '../../api/contract'
import type { PresetState } from './usePreset'
import type { CalibPattern } from './calibPatterns'
import { reduceMultiPick } from './multiPick'

/** 没取到预设时的范围：不设限（界面上输入框也就没有 min/max 可言） */
const NO_LIMITS: AxisLimits = { x: {}, y: {}, z: {} }

/** 没有基准时交出去的空预设（模块级常量：对象身份稳定，下面那条 effect 不会每帧重跑） */
const NO_BASIS: PresetState = { status: 'idle' }

/**
 * 校准状态机该吃哪一份预设 —— **没有真基准就一口都不给**（2026-10-30）。
 *
 * 两件事缺一不可：
 *
 * 1. `basis !== null`：底账（`run/app-state.json` 的 activePreset）正指着这一版，
 *    而且那一份是本机文件（判据唯一实现在 `home/activeSelection` 的
 *    [`localActiveForSelection`]）。只是"浏览到这一版"不算 —— 那正是作者截图里
 *    第三步凭空冒出数值的那条路。
 * 2. `preset.preset.local !== null`：`usePreset` 真读到了本机那一份。没有本机副本时
 *    它给出的三轴是注册表的**云端默认值**（出厂值），拿来当"已保存的偏移"是编的。
 *
 * `waiting` / `failed` 原样放行：那两档是"正在取 / 取不到"，读数位自己会显示骨架或
 * 横杠，比一律压成空态更诚实。
 */
export function presetForCalibration(preset: PresetState, basis: ActivePreset | null): PresetState {
  if (basis === null) return NO_BASIS
  if (preset.status === 'ready' && preset.preset.local === null) return NO_BASIS
  return preset
}

/**
 * 三轴偏移的那一套状态机：已保存的一份 + 板上点出来 / 手输出来的草稿。
 *
 * 从向导页里整块搬出来的。搬的理由是「校准」tab 要用同一套 ——
 * 两处各自 `useCalibration(preset)`，**状态互不相通**（各是一个实例）：
 * 向导里点了一格没保存，不该让另一个页面上的数也跟着变。
 */
export interface Calibration {
  /** 已保存的那一份。null = 还没有基准（没选齐 / 正在取 / 失败） */
  saved: Axes | null
  /** 三轴的注册表范围（`AxisLimits`；没取到预设时不设限） */
  limits: AxisLimits
  /** 叠上草稿之后的那一份。没有基准时是 null */
  draft: Axes | null
  /** 数值位怎么显示：有值 / 正在取 / 没有 */
  view: AxisView
  dirty: boolean
  /** 哪几轴脏了 —— 拦截弹窗要把它们列清楚 */
  dirtyAxes: Axis[]
  /** 刚保存过（2.2 秒后自己消） */
  savedNote: boolean
  /**
   * **保存成功之后要不要问一句"回切片器重切"**（2026-10-15）。
   *
   * 与参数页那一格同一条理由：切片器那份参数里没有 MKP 这些字段，它不会知道
   * XYZ 变了 —— 于是「切片」不给点。保存成功就问一次，关掉只是这一次的决定。
   */
  resliceAsk: boolean
  /** 关掉那一句提问 */
  dismissReslice: () => void
  /** 有基准才点得动板子 */
  canPick: boolean
  /**
   * 有「我那一份」才存得动（2026-10-08 资源库改判：校准值写进它，不落别处）。
   * `false` = 这个机型 / 版本还没有你的一份 —— 保存按钮灰着，
   * 先去资源库把这份**另存为本地预设**。
   */
  canSave: boolean
  /** Z 板上高亮的格子 */
  zSelected: string[]
  /** XY 板上高亮的格子 */
  xySelected: string[]
  /** 一次性板多选的高亮热区（单选模式下恒为空） */
  multiSelected: string[]
  pickZ: (id: string) => void
  pickXY: (id: string) => void
  /** 一次性板多选：点同一个再取消；单选模式下不生效 */
  pickMulti: (id: string) => void
  /** 一次性板拖选涂选：把拖过的热区统一设成指定状态（与 pickMulti 共用同一份多选） */
  paintMulti: (id: string, shouldSelect: boolean) => void
  typeAxis: (axis: Axis, raw: string) => void
  revertAxis: (axis: Axis) => void
  /** 点「原 x.xx」：这一轴整个退回已保存值 —— 手输的与板上点出来的一起清 */
  resetAxis: (axis: Axis) => void
  clearAll: () => void
  commitAll: () => void
}

/**
 * `pattern` 省略或为单选（新型）时，**完全走原来的单选路径**，读数与保存逐字等价；
 * 只有传入 `pickMode === 'multi'` 的一次性板时才启用多选与归约。
 */
export function useCalibration(preset: PresetState, pattern?: CalibPattern): Calibration {
  const isMulti = pattern?.pickMode === 'multi'
  const [multiPick, setMultiPick] = useState<string[]>([])
  /* null = 还没有值。初值不能拿 mkpFull.offsets 顶 —— 那是上一台机器的数，
     一进来什么都没选就显示具体数字，看的人会以为已经替他读出来了。
     但**已就位**的预设（重挂时从跨页缓存里带来的那份 ready）就是当前真相，
     初值直接吃它 —— 不然首帧先画一次「—」、等 effect 来填，进场闪一下。 */
  const [saved, setSaved] = useState<Axes | null>(() =>
    preset.status === 'ready' ? preset.preset.axes : null,
  )
  const [zPick, setZPick] = useState<string | null>(null)
  const [xyPick, setXyPick] = useState<{ x: string | null; y: string | null }>({
    x: null,
    y: null,
  })
  /*
   * 手输的那一份草稿：绝对值，按轴记。
   *
   * 与"板上点出来的增量"是两条并行的来源，同一轴上**互斥、后来者赢**：手输就清掉该轴的
   * pick，点板子就清掉该轴的手输值。不这么定的话「点了格子又手输」会变成"delta 叠在手输值上"，
   * 屏幕上的数就说不清是从哪来的。
   */
  const [typed, setTyped] = useState<Partial<Record<Axis, number>>>({})
  const [savedNote, setSavedNote] = useState(false)
  /** 保存成功 ⇒ 问一句"要不要回切片器重切"（与参数页同一条理由） */
  const [resliceAsk, setResliceAsk] = useState(false)

  /* 预设就位即新的真相：偏移换成它带来的那一份，草稿一并作废
     —— 草稿是"相对上一份预设点出来的增量"，换了预设就没有意义了。
     没就位（没选齐 / 正在取 / 失败）就把值清掉：宁可显示「—」，不拿旧数字冒充。
     ★ 但"重读回来轴值没变"不算换基准（2026-10-20）：参数弹窗保存会触发这一支
       重读（delivery 代次，见 usePreset 的 effect 依赖），轴值相同就不清草稿 ——
       否则在参数页保存一次，这页没保存的校准草稿就被静默擦掉。 */
  const lastAxesRef = useRef<Axes | null>(null)
  useEffect(() => {
    if (preset.status !== 'ready') {
      lastAxesRef.current = null
      setSaved(null)
      setZPick(null)
      setXyPick({ x: null, y: null })
      setMultiPick([])
      setTyped({})
      return
    }
    const next = preset.preset.axes
    const cur = lastAxesRef.current
    const same = cur !== null && cur.x === next.x && cur.y === next.y && cur.z === next.z
    lastAxesRef.current = next
    setSaved(next)
    if (!same) {
      setZPick(null)
      setXyPick({ x: null, y: null })
      setMultiPick([])
      setTyped({})
    }
  }, [preset])

  /* 换图案 = 换一套热区口径，单选/多选一并作废（草稿是相对上一图的点选，跨图无意义） */
  useEffect(() => {
    setZPick(null)
    setXyPick({ x: null, y: null })
    setMultiPick([])
  }, [pattern])

  /** 数值位怎么显示：有值 / 正在取 / 没有。整页只认这一个判断 */
  const view: AxisView =
    preset.status === 'ready' && saved
      ? 'value'
      : preset.status === 'waiting' || preset.status === 'downloading'
        ? 'loading'
        : 'blank'

  /*
   * **注册表范围**（2026-10-20，作者：「校准的也要消费注册表的限制，z 就不能为负数」）：
   * 与参数页同一套 min/max（`Preset.axisLimits`，来自 getMachineParams 的配方行）。
   * 手输与板选的结果都按它夹 —— z 注册表是 [0, 20]，所以点了负刻度也落回 0。
   */
  const limits = preset.status === 'ready' ? preset.preset.axisLimits : NO_LIMITS
  const clampAxis = useCallback(
    (k: Axis, v: number): number => {
      const l = limits[k]
      let n = v
      if (l.min !== undefined) n = Math.max(l.min, n)
      if (l.max !== undefined) n = Math.min(l.max, n)
      return Number(n.toFixed(2))
    },
    [limits],
  )

  // 一次性板多选归约出的增量（单选模式下恒为空，不影响原路径）
  const multiDelta = useMemo(
    () =>
      isMulti && pattern
        ? reduceMultiPick(pattern.step, multiPick, {
            deltaOf: pattern.deltaOf,
            axisOf: pattern.axisOf,
            orderOf: pattern.orderOf,
          })
        : {},
    [isMulti, pattern, multiPick],
  )

  // 草稿有两条来源：板上点出来的增量、输入框里手输的绝对值（手输优先）
  const zDelta = zPick ? (Z_SPOT.get(zPick)?.value ?? 0) : 0
  const pickDelta = (id: string | null, axis: 'x' | 'y'): number => {
    if (!id) return 0
    const d2 = pattern?.delta2DOf?.(id)
    if (d2) return d2[axis]
    return LADDER[id]?.delta ?? 0
  }
  const xDelta = pickDelta(xyPick.x, 'x')
  const yDelta = pickDelta(xyPick.y, 'y')
  const draft: Axes | null = useMemo(
    () =>
      saved
        ? {
            x: clampAxis('x', typed.x ?? saved.x + xDelta + (multiDelta.x ?? 0)),
            y: clampAxis('y', typed.y ?? saved.y + yDelta + (multiDelta.y ?? 0)),
            z: clampAxis('z', typed.z ?? saved.z + zDelta + (multiDelta.z ?? 0)),
          }
        : null,
    [saved, typed.x, typed.y, typed.z, xDelta, yDelta, zDelta, multiDelta, clampAxis],
  )

  /*
   * 脏不脏不分页：三个轴在哪一页都能改，所以"这一页有没有草稿"这个问题没有意义。
   * 哪几轴脏了单独算一份，给拦截弹窗列清单用。
   */
  const dirtyAxes = useMemo<Axis[]>(() => {
    if (!saved || !draft) return []
    return (['x', 'y', 'z'] as Axis[]).filter((k) => draft[k] !== saved[k])
  }, [draft, saved])
  const dirty = dirtyAxes.length > 0

  /*
   * 板上的选中态：点出来的那一格优先，没有就拿"手输造成的改动量"去板上找对应刻度。
   * 于是打字改数之后板上那一格也会亮 —— 落在两格之间时一格都不亮（matchZ / matchXY 返回 null）。
   */
  const zSelected = useMemo(() => {
    if (zPick) return [zPick]
    if (!saved || !draft) return []
    const id = matchZ(Number((draft.z - saved.z).toFixed(2)))
    return id ? [id] : []
  }, [draft, saved, zPick])

  const xySelected = useMemo(() => {
    if (pattern?.delta2DOf) {
      if (!saved || !draft) return []
      const id = matchRing(
        Number((draft.x - saved.x).toFixed(2)),
        Number((draft.y - saved.y).toFixed(2)),
      )
      return id ? [id] : []
    }
    const out: string[] = []
    for (const axis of ['x', 'y'] as const) {
      const pickedId = xyPick[axis]
      if (pickedId) {
        out.push(pickedId)
        continue
      }
      if (!saved || !draft) continue
      const id = matchXY(axis, Number((draft[axis] - saved[axis]).toFixed(2)))
      if (id) out.push(id)
    }
    return out
  }, [draft, saved, xyPick, pattern])

  /** 清掉某几轴的手输值 */
  const dropTyped = useCallback((...axes: Axis[]) => {
    setTyped((t) => {
      if (axes.every((k) => t[k] === undefined)) return t
      const next = { ...t }
      axes.forEach((k) => delete next[k])
      return next
    })
  }, [])

  /** 放弃改动：板上点出来的与手输的一起清 —— 三轴随处可改，就不该只清本页那几轴 */
  const clearAll = useCallback(() => {
    setZPick(null)
    setXyPick({ x: null, y: null })
    setMultiPick([])
    setTyped({})
  }, [])

  /* 没有基准值就没有"加多少"可言：点板子不产生草稿，免得出现「— → +0.20」这种半截读数 */
  const canPick = saved !== null

  /* 有「本地那份」才存得动（见接口注释）—— 云端那份是模板，校准不落它 */
  const canSave = preset.status === 'ready' && preset.preset.local !== null

  const pickZ = useCallback(
    (id: string) => {
      if (!canPick) return
      setZPick((prev) => (prev === id ? null : id))
      dropTyped('z')
    },
    [canPick, dropTyped],
  )

  const pickXY = useCallback(
    (id: string) => {
      if (!canPick) return
      /* 2D 圆环：一环同时是 X 与 Y 的增量；再点取消，手输 X/Y 一并作废 */
      if (pattern?.delta2DOf?.(id)) {
        setXyPick((prev) =>
          prev.x === id && prev.y === id ? { x: null, y: null } : { x: id, y: id },
        )
        dropTyped('x', 'y')
        return
      }
      const it = LADDER[id]
      if (!it) return
      setXyPick((prev) => ({ ...prev, [it.axis]: prev[it.axis] === id ? null : id }))
      dropTyped(it.axis as Axis)
    },
    [canPick, dropTyped, pattern],
  )

  /** 一次性板多选：点同一个取消；手输对应的轴清掉（归约结果来自多选，不叠手输） */
  const pickMulti = useCallback(
    (id: string) => {
      if (!canPick || !isMulti || pattern === undefined) return
      setMultiPick((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]))
      dropTyped(pattern.axisOf(id))
    },
    [canPick, isMulti, pattern, dropTyped],
  )

  /** 拖选涂选：按下第一格决定「勾 / 取消」，拖过的格统一设成同一状态，不逐个翻转 */
  const paintMulti = useCallback(
    (id: string, shouldSelect: boolean) => {
      if (!canPick || !isMulti || pattern === undefined) return
      setMultiPick((prev) => {
        const has = prev.includes(id)
        if (has === shouldSelect) return prev
        return shouldSelect ? [...prev, id] : prev.filter((x) => x !== id)
      })
      dropTyped(pattern.axisOf(id))
    },
    [canPick, isMulti, pattern, dropTyped],
  )

  /**
   * 手输一轴。解析不出数（空串、只有一个负号、只有小数点）就什么都不做 ——
   * 输入框里的原文由读数条自己留着，不弹提示、不回跳。
   */
  const typeAxis = useCallback(
    (k: Axis, raw: string) => {
      if (!canPick) return
      const v = Number(raw)
      if (raw.trim() === '' || !Number.isFinite(v)) return
      /* 手输也按注册表夹（作者 2026-10-20：「用户点击了负数会自动变成 0」） */
      setTyped((t) => ({ ...t, [k]: clampAxis(k, v) }))
      if (k === 'z') setZPick(null)
      else setXyPick((prev) => ({ ...prev, [k]: null }))
    },
    [canPick, clampAxis],
  )

  /** Esc：把这一轴退回"板上点出来 / 已保存"的值 */
  const revertAxis = useCallback((k: Axis) => dropTyped(k), [dropTyped])

  /* 点「原 x.xx」（作者 10-03：点了就变回原本的）：还原比 Esc 更彻底 ——
     手输值与板上点出来的选中一起清，草稿回到 saved。Esc 只退手输、留着点选，
     是"我在打字，退回点的那格"的语义；点 chip 是"这一轴我不要改了"。 */
  const resetAxis = useCallback(
    (k: Axis) => {
      dropTyped(k)
      if (k === 'z') setZPick(null)
      else setXyPick((prev) => ({ ...prev, [k]: null }))
      if (isMulti && pattern !== undefined) {
        setMultiPick((prev) => prev.filter((id) => pattern.axisOf(id) !== k))
      }
    },
    [dropTyped, isMulti, pattern],
  )

  /**
   * 保存：把**全部草稿轴**写进已保存那一份，不分页，同时写回**「本地预设」**那一份。
   *
   * 没有你的一份（还没在资源库里另存过）时不写：保存按钮本来就灰着，这里是第二道
   * —— 云端那一份不可变，校准值不落别处。
   * 落盘的结果不等、不 catch：没接后端时 api 会抛 NotImplementedError 并在控制台点名，
   * 要的就是"哪个口子没接"看得见（见 src/api/index.ts）。
   */
  const commitAll = useCallback(() => {
    if (!draft) return
    const copy = preset.status === 'ready' ? preset.preset.local : null
    if (copy === null) return
    const before = lastAxesRef.current
    setSaved(draft)
    lastAxesRef.current = draft
    setZPick(null)
    setXyPick({ x: null, y: null })
    setMultiPick([])
    setTyped({})
    setSavedNote(true)
    void api.savePresetCalibration(copy.path, draft).then(
      /* 存下了 ⇒ 问一句"要不要回切片器重切"（切片器不会自己知道 XYZ 变了），
         理由与参数页那一处同一条，见 `app/guide/ResliceNotice.tsx` 模块头。
         ★ 只有共用开关开着（`guidesEnabled()`，与参数页同一个键）才问 —— 关过就不再打扰 */
      () => {
        /*
         * 落盘成功 ⇒ 广播一声"文件面变了"（2026-10-20）：参数页「我那份文件里真实
         * 写着的」那一层（`useParams` 的 fileValues）按代次重读 —— 不然校准存完，
         * 参数弹窗还显示它打开时的旧值（作者实测：校准 -0.1 → 参数页改成 0，
         * 校准页不知道；反向同样）。`deliveryState` 头注的规矩：写完就发。
         */
        deliveryMutated()
        if (guidesEnabled()) setResliceAsk(true)
      },
      () => {
        /* 盘上没写成：把乐观置上的"已保存"退回提交前那一份，不留下假象 */
        setSaved(before)
        lastAxesRef.current = before
        setSavedNote(false)
      },
    )
  }, [draft, preset])

  useEffect(() => {
    if (!savedNote) return
    const t = window.setTimeout(() => setSavedNote(false), 2200)
    return () => window.clearTimeout(t)
  }, [savedNote])

  return {
    saved,
    /** 三轴的注册表范围（输入框的 min/max 与滚轮步进夹取都按它） */
    limits,
    draft,
    view,
    dirty,
    dirtyAxes,
    savedNote,
    resliceAsk,
    dismissReslice: () => setResliceAsk(false),
    canPick,
    canSave,
    zSelected,
    xySelected,
    multiSelected: multiPick,
    pickZ,
    pickXY,
    pickMulti,
    paintMulti,
    typeAxis,
    revertAxis,
    resetAxis,
    clearAll,
    commitAll,
  }
}
