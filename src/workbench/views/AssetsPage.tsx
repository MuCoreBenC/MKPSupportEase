/**
 * 「资产库」页 —— C14 版式移植（feat/b05-14b-c14-port，stock 视角落地）。
 *
 * 这一页的核心不是列表，是**引用可见**：一条资产被哪些套餐装着、被哪些机型
 * 当图 / 图标用，改身份 / 删除之前必须看得见。反查是命令（`wb.assetUsage`），
 * 不是前端现算的。
 *
 * # 这一页的正源是资产域定义（`presets/assets.toml`）
 *
 * 不是 `wb_stock` 那份上游交付镜像 —— 套餐 `assetRefs` 与这里同一 id 空间，
 * 预览、归属、三轴筛选也都在资产域。C14 的资产页把它与盘点混在一份数据里，
 * 产品侧两份各有各的命令。
 *
 * # 与原型的差别 —— 每一条都是真后端决定的
 *
 *  - **切片器三根轴在后端**（C14 第二十八轮：BBS/Orca · 喷嘴 · 层高）：
 *   `slicer` 是登记字段；喷嘴 / 层高由后端从路径与文件名派生（资产定义刻意
 *   不存它们 —— 不存第二份真相），筛选判据也在后端。
 *  - **删除走真反查**：没人引用才删得掉；有引用时那个框是**拦截页**，
 *    chips 指着谁在用、给出去哪解除的路（C05 的闭环）。
 *  - **「被这些版本当 MKP」不渲染**：产品模型里版本不直接引用资产
 *   （版本 → 套餐 → 资产是间接的，Task 9.4 的裁决），照实说，不画恒空的一行。
 *  - **导入没有接**：真后端这一步是把文件放进资源目录再登记，命令没有 ——
 *    按钮不渲染（待裁决项记在 C14-PORT-PLAN §4）。
 *  - **大小 / 修改时间不显示**：资产定义刻意不存它们（那是交付物的属性，
 *    发布时按真实字节算，Task 13.6）—— 原型里那格本来就标着「演示值」。
 *  - **改名改的是显示名**（2026-11-19）：切片器 = 文件名（草稿里换、保存才进仓库），
 *    其余 = 台账 `name`；MKP 预设的名字是版本名，这一页不给改（详情卡指路）。
 *    引用一律按 id 走 ⇒ 一处改完，套餐 / 机型 / 分组看到的都跟上。
 */
import { useCallback, useEffect, useRef, useState } from 'react'

import { assetUrl, isAppError, wb } from '../api'
import { onWindowFocusGained } from '../../api/windowFocus'
import { useScope } from '../scopeState'
import type {
  AssetImportItem,
  AssetInspectView,
  AssetList,
  AssetRenameInput,
  AssetView,
  PendingImage,
  Words,
} from '../api'
import { assetsBus } from '../assetsBus'
import AssetGroupAssignModal from './AssetGroupAssignModal'
import AssetRenameModal from './AssetRenameModal'
import AssetFamilyModal from './AssetFamilyModal'
import FrameModal from './FrameModal'
import { KIND_LABEL } from './assetKindLabel'
import GroupManagerModal from './GroupManagerModal'
import ImageZoom from '../components/ImageZoom'
import { ContextMenu } from '../components/menu'
import type { ContextMenuEntry } from '../components/menu/types'
import { useContextMenu } from '../components/menu/useContextMenu'
import ModalC14 from '../c14/ModalC14'
import SelectField from '../c14/field/SelectField'
import { locateAnchor } from '../c14/locate'
import { useSplitRail } from '../c14/SplitRail'
import { toasts } from '../c14/toast'
import type { GotoFocus } from '../c14/types'
import s from '../c14.module.css'
/* 左栏的卡片网格（2026-11-30）：一行一条放不下几张，改成带缩略图的网格 */
import v from './AssetsPage.module.css'

interface Props {
  words: Words
  /** 外壳的「后端状态变过了」计数：撤销 / 重做 / 保存之后 +1，页面据此重取 */
  tick: number
  /** 跨页跳转带来的预选（套餐页文件行的「在资产库里看…」） */
  initialSel?: string | null
  /** 身份筛选的预选（检查报告的「孤儿文件」跳过来就替人筛好「可选」，C14 第二十七轮） */
  initialAssign?: string | null
  onGoto: (view: string, focus?: GotoFocus) => void
  /** 写完一笔结构编辑就重取外壳的整本与事务状态（同套餐页那条） */
  onBookRefresh: () => void
  /**
   * 草稿写入口（改交付身份走它 —— 可见性是唯一进参数草稿的动作，带撤销）。
   *
   * `opts.quiet` = **值写入那一路**（见 `editQueue` 头注）：外壳不拨 `tick`。
   * 这一页写完自己就 `load(kind, …)`，再吃一次 `tick` 只是把同一份清单读两遍
   * —— 白多一遍扫盘。结构写（建 / 删 / 改版本）仍然走非 quiet 那条。
   */
  onApply: (
    label: string,
    patches: import('../api').Patch[],
    opts?: { quiet?: boolean },
  ) => Promise<void>
}

/** 字节数给人看的写法（检查面板「大小」那一格）：B / KB / MB 一位小数 */
function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`
  return `${(n / (1024 * 1024)).toFixed(1)} MB`
}

/**
 * 文件时间戳给人看的写法（`2026-10-19 19:48:41`，本机时区）。
 *
 * 后端给的是 RFC3339 / UTC（交换格式，不带时区猜测）；显示这一步交给 `Date` ——
 * 界面一定知道用户在哪个时区，后端不必去猜（猜不出来时那次回落会静默差几小时）。
 */
function formatStamp(iso: string | null): string | null {
  if (iso === null) return null
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`
}

/**
 * 「哈希核对」那一行的一句话（2026-10-19）。
 *
 * 报的是**当前数据空间目录** `catalog.json` 里登记的那份哈希与盘上字节的关系 ——
 * 不一致不是错误，是"文件改过了、目录还没重算"这个事实：修法是重新生成 / 发布，
 * 所以文案要把它说出来，别只给一个红点。
 */
function hashCheckNote(v: AssetInspectView): string {
  switch (v.hashCheck) {
    case 'match':
      return '与目录登记一致。'
    case 'mismatch':
      return '与目录登记不一致，重新生成后更新。'
    case 'notRegistered':
      return '还没登记，生成后才有。'
    case 'notInDelivery':
      return '随包或图片类，不登记哈希。'
    case 'missing':
      return '文件不在，无法比对。'
  }
}

/** 筛选轴的类型化包装 —— 全部走命令参数，本地不复算。
 *  `image`（整机图）**回到台账**：作者 2026-10-03 改判 —— 第三刀把它挪进客户端
 *  源码是错的（不会编程的用户改不了图）。它仍然**不进交付预设**，但必须
 *  在工作台看得见、选得着 */
type Kind = 'all' | 'image' | 'icon' | 'model' | 'slicerProfile' | 'mkPreset' | 'guide'
/** 交付身份四态（作者 2026-10-03 定的模型）：进套餐 / 可选 / 随包 / 仅归档 */
type Assign = 'all' | 'inBundle' | 'optional' | 'bundled' | 'archiveOnly'

/**
 * 分组轴里那个"只看没进组的"取值。
 *
 * ★ 用一个**不可能撞上真组 id** 的哨兵（组 id 得能当文件名 ⇒ 不可能含 `:`），
 * 而不是空串 —— 空串在别处是"不过滤"，一码两义最容易日后踩雷。
 */
const UNGROUPED = ':ungrouped:'

/** 四种校准身份（界面标签；值就是 3MF 里那个标准 id，与 `parse_mode_id` 同一套字） */
const CALIB_MODES: { id: string; label: string }[] = [
  { id: 'ZOffset', label: 'Z 偏移校准' },
  { id: 'Precise', label: 'XY 精度校准' },
  { id: 'Rough', label: 'XY 粗校准' },
  { id: 'Repetition', label: '重复性校准' },
]

const calibLegal = (v: string) => CALIB_MODES.some((m) => m.id === v)

/** 浏览器兜底：把 File 字节转成 base64（不带 data: 前缀），交给 `wb_asset_import_bytes` */
function bytesToBase64(bytes: Uint8Array): string {
  let bin = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(bin)
}

/** 写剪贴板统一走 Rust `copy_text`（webview 那套要看用户手势，先 await IPC 会被拒） */
async function copyText(text: string): Promise<boolean> {
  try {
    await wb.copyText(text)
    return true
  } catch {
    return false
  }
}

export default function AssetsPage({
  words,
  tick,
  initialSel,
  initialAssign,
  onGoto,
  onApply,
  onBookRefresh,
}: Props) {
  const [list, setList] = useState<AssetList | null>(null)
  const [usage, setUsage] = useState<Awaited<ReturnType<typeof wb.assetUsage>> | null>(null)
  /** 检查面板（第四刀）：盘上那个文件的样子 —— 选中一条才问（重字段要读真实字节） */
  const [inspect, setInspect] = useState<AssetInspectView | null>(null)
  const [sel, setSel] = useState<string | null>(initialSel ?? null)
  /* 撤销作用域：资产那一页认 assets.toml（2026-11-14） */
  useScope(['assets'])
  /**
   * 「校准身份」选择框开着没（2026-11-30）。
   *
   * 四个身份是**一次决定**，不是四个并列开关 —— 摆进详情卡会把卡撑长一截，
   * 所以收进模态框：点「补标记 / 改写」进去选一个，选中就写、写完关。
   */
  const [calibOpen, setCalibOpen] = useState(false)
  const [kind, setKind] = useState<Kind>('all')
  const [assign, setAssign] = useState<Assign>((initialAssign as Assign) ?? 'all')
  /** 切片器的三根轴（C14 第二十八轮）：只在 kind = 切片器时生效，换走后留着不丢（粘性） */
  const [slicer, setSlicer] = useState<'' | 'bbs' | 'orca'>('')
  const [nozzle, setNozzle] = useState('')
  const [layer, setLayer] = useState('')
  const [q, setQ] = useState('')
  /** 资产库排序：默认（台账/分组顺序）/ 按时间（新→旧，用文件 mtime）/ 按名称 */
  const [sortBy, setSortBy] = useState<'default' | 'time' | 'name'>('default')
  /** 分区方式：按分组（台账分组）/ 按时间（按 modified 的本地日期分桶，新→旧） */
  const [groupBy, setGroupBy] = useState<'group' | 'time'>('group')
  /**
   * **分组轴**（2026-10-16）。三态挤在一个字符串里：`''` = 不过滤；
   * [`UNGROUPED`] = 只看没进组的（"一起拉进新建的组"那一步要用）；其它 = 组 id。
   */
  const [group, setGroup] = useState('')
  /** 分组管理器开着没 */
  const [mgrOpen, setMgrOpen] = useState(false)
  /**
   * 管理器挑成员要的那份清单 —— **不带任何筛选**（`list.assets` 是筛过的：按"机型图"筛过
   * 之后还拿它挑成员，就会"看不见别的种类"，那是个坑）。
   * 只在打开管理器那一刻取一次（静态数据，不必每渲染都问）。
   */
  const [mgrAssets, setMgrAssets] = useState<AssetView[]>([])
  const [confirm, setConfirm] = useState<'archive' | 'delete' | null>(null)
  /**
   * 改名框开没开（2026-11-19）。`ids` = 打开时勾上的那几条（单条那一档就是一条）；
   * 空数组 = 批量那一档，进去自己勾。落下去是一笔结构编辑（一条撤销，保存才落盘）。
   */
  const [rename, setRename] = useState<{ ids: string[]; single: boolean } | null>(null)
  /* 加投影：开着时是"当前要处理的那一条"（null = 关着） */
  const [frameOf, setFrameOf] = useState<AssetView | null>(null)
  /* 同族 · 压缩（已合并成一个弹窗） */
  const [familyOf, setFamilyOf] = useState<AssetView | null>(null)
  /* 「待使用」：拖进 `guides/source/` 的原图档案（暂不写台账），以及多选 / 拖入状态 */
  const [pending, setPending] = useState<PendingImage[]>([])
  const [selected, setSelected] = useState<Set<string>>(new Set())
  const [dragOver, setDragOver] = useState(false)
  const [assignOpen, setAssignOpen] = useState(false)
  const importRef = useRef<(paths?: string[], files?: File[]) => Promise<void>>(async () => undefined)

  /** 切换同族里当前选用的那张（只改台账那一格，文件一个都不动） */
  const switchVariant = useCallback(
    async (id: string, rel: string) => {
      try {
        setList(await wb.setAssetVariant(id, rel))
        toasts.push(`已切换到 ${rel}`)
      } catch (e) {
        toasts.push(isAppError(e) ? e.message : String(e))
      }
    },
    [],
  )
  const [pageErr, setPageErr] = useState<string | null>(null)
  /** 点开看大的那条（2026-10-16）：`null` = 没开。只看图，不动数据 */
  const [zoom, setZoom] = useState<AssetView | null>(null)
  const aMenu = useContextMenu<string>()
  /** 左栏宽度可拖（作者 2026-10-03，同参数台） */
  const bodyRef = useRef<HTMLDivElement | null>(null)
  const rail = useSplitRail('assets', bodyRef)

  const load = useCallback(
    (k: Kind, a: Assign, sl: string, nz: string, ly: string, query: string, g: string) => {
      void (async () => {
        try {
          const l = await wb.assets(
            k === 'all' ? null : k,
            k === 'slicerProfile' && sl ? sl : null,
            k === 'slicerProfile' && nz ? nz : null,
            k === 'slicerProfile' && ly ? ly : null,
            a === 'all' ? null : a,
            query || null,
            g === '' || g === UNGROUPED ? null : g,
            g === UNGROUPED ? true : null,
          )
          setList(l)
        } catch (e) {
          setPageErr(isAppError(e) ? e.message : String(e))
        }
      })()
    },
    [],
  )
  const reloadPending = useCallback(() => {
    wb.pendingImages()
      .then((rows) => setPending(rows))
      .catch(() => undefined)
  }, [])
  useEffect(() => {
    load(kind, assign, slicer, nozzle, layer, q, group)
    reloadPending()
  }, [load, reloadPending, kind, assign, slicer, nozzle, layer, q, group, tick])

  /* 清单重读后把已经不在屏上的选中项剔掉（删掉的资产 / 已设组的待使用图片） */
  useEffect(() => {
    if (!list) return
    setSelected((prev) => {
      if (prev.size === 0) return prev
      const pendingRels = new Set(pending.map((p) => `p:${p.rel}`))
      const assetIds = new Set(list.assets.map((a) => `a:${a.id}`))
      const next = new Set<string>()
      for (const k of prev) {
        if (pendingRels.has(k) || assetIds.has(k)) next.add(k)
      }
      return next.size === prev.size ? prev : next
    })
  }, [list, pending])

  /** 把拖进来的路径 / File 交给后端落原图档案，汇总成一条 toast */
  const importBusyRef = useRef(false)
  const runImport = useCallback(
    async (paths?: string[], files?: File[]) => {
      if (importBusyRef.current) return
      importBusyRef.current = true
      try {
        let items: AssetImportItem[] = []
        if (paths !== undefined && paths.length > 0) {
          items = await wb.assetImport(paths)
        } else if (files !== undefined && files.length > 0) {
          const payload: { name: string; data: string }[] = []
          for (const f of files) {
            const buf = await f.arrayBuffer()
            payload.push({ name: f.name, data: bytesToBase64(new Uint8Array(buf)) })
          }
          items = await wb.assetImportBytes(payload)
        }
        if (items.length === 0) return
        const n = (st: string) => items.filter((x) => x.status === st).length
        const parts: string[] = []
        if (n('imported') > 0) parts.push(`放入 ${n('imported')} 张`)
        if (n('duplicate') > 0) parts.push(`跳过重复 ${n('duplicate')} 张`)
        if (n('renamed') > 0) parts.push(`同名另存 ${n('renamed')} 张`)
        const rejected = items.filter((x) => x.status === 'rejected')
        if (rejected.length > 0) parts.push(`拒绝 ${rejected.length} 份`)
        const firstReject = rejected[0]
        const extra =
          firstReject === undefined
            ? ''
            : `（${firstReject.sourceName}：${firstReject.reason ?? '未知原因'}）`
        toasts.push(`拖入完成：${parts.join(' · ')}${extra}`)
        reloadPending()
      } catch (e) {
        toasts.push(isAppError(e) ? e.message : String(e))
      } finally {
        importBusyRef.current = false
      }
    },
    [reloadPending],
  )

  /* 拖拽监听：真机走 Tauri 原生拖事件（有本地绝对路径）；浏览器 / `?mock=1` 走 HTML5 drop 字节 */
  useEffect(() => {
    importRef.current = runImport
  }, [runImport])
  useEffect(() => {
    let alive = true
    let offNative: (() => void) | undefined
    void (async () => {
      try {
        const { getCurrentWebview } = await import('@tauri-apps/api/webview')
        const un = await getCurrentWebview().onDragDropEvent((event) => {
          if (!alive) return
          const p = event.payload
          if (p.type === 'enter' || p.type === 'over') setDragOver(true)
          else if (p.type === 'leave') setDragOver(false)
          else if (p.type === 'drop') {
            setDragOver(false)
            if (p.paths.length > 0) void importRef.current(p.paths)
          }
        })
        if (alive) offNative = un
        else un()
      } catch {
        /* 浏览器 / 测试桩：没有 Tauri 窗口拖拽事件，走下面的 HTML5 drop */
      }
    })()

    let depth = 0
    const hasFiles = (e: DragEvent) =>
      Array.from(e.dataTransfer?.types ?? []).includes('Files')
    const onEnter = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      depth += 1
      setDragOver(true)
    }
    const onOver = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'
    }
    const onLeave = (e: DragEvent) => {
      if (!hasFiles(e)) return
      depth = Math.max(0, depth - 1)
      if (depth === 0) setDragOver(false)
    }
    const onDrop = (e: DragEvent) => {
      if (!hasFiles(e)) return
      e.preventDefault()
      depth = 0
      setDragOver(false)
      const files = Array.from(e.dataTransfer?.files ?? [])
      if (files.length > 0) void importRef.current(undefined, files)
    }
    window.addEventListener('dragenter', onEnter)
    window.addEventListener('dragover', onOver)
    window.addEventListener('dragleave', onLeave)
    window.addEventListener('drop', onDrop)
    return () => {
      alive = false
      offNative?.()
      window.removeEventListener('dragenter', onEnter)
      window.removeEventListener('dragover', onOver)
      window.removeEventListener('dragleave', onLeave)
      window.removeEventListener('drop', onDrop)
    }
  }, [])

  /** 选中一条就问一次反查 —— 谁在用它必须看得见（详情卡与删除拦截页都读它） */
  useEffect(() => {
    if (!sel) {
      setUsage(null)
      return
    }
    let alive = true
    wb.assetUsage(sel)
      .then((u) => {
        if (alive) setUsage(u)
      })
      .catch(() => undefined)
    return () => {
      alive = false
    }
  }, [sel, list])

  /**
   * 检查面板读数（第四刀）。**只依赖选中** —— 搜索框逐键重取清单时不再重读字节
   * （重的是 SHA-256 / 3.2 MB 的模型）；换选中才重新问。
   *
   * 2026-10-19 起加两条「重读」的时机（作者改了 3MF 之后问"哈希变没变"）：
   * 窗口重新获得焦点时自动重读当前这一条（从编辑器保存完切回来就看得见新哈希），
   * 以及标题旁那颗「重读」按钮。**只重读选中的这一条**，不重扫清单。
   */
  useEffect(() => {
    if (!sel) {
      setInspect(null)
      return
    }
    let alive = true
    const read = (clear: boolean) => {
      if (clear) setInspect(null)
      wb.assetInspect(sel)
        .then((v) => {
          if (alive) setInspect(v)
        })
        .catch(() => undefined)
    }
    read(true)
    const off = onWindowFocusGained(() => read(false))
    return () => {
      alive = false
      off()
    }
  }, [sel])

  /** 手动重读当前选中（改了盘上文件之后点它）—— 失败保留上一次读数，不清成空白 */
  const rereadInspect = async () => {
    if (!sel) return
    try {
      setInspect(await wb.assetInspect(sel))
    } catch {
      /* 读失败（文件被占用等）保留旧读数：界面不闪成"正在读" */
    }
  }

  const cur: AssetView | undefined = list?.assets.find((a) => a.id === sel)
  /** 读数对着当前选中吗（换选中 / 读失败时那一块说「正在读……」，不摆旧数据） */
  const insp = inspect !== null && cur !== undefined && inspect.id === cur.id ? inspect : null

  /* 预选的条目可能刚被删了，或者没带预选 —— 回落到第一个（C14 同一条）。
     只在没选中时自动挑，别跟人手点的 selection 打架 */
  useEffect(() => {
    if (!list || sel) return
    setSel(list.assets[0]?.id ?? null)
  }, [list, sel])

  /*
   * 「去处理」跳过来时：等清单读过、那一行确实在，滚过去 + 闪一下（见 `c14/locate.ts`）。
   * 孤儿文件那一路带的是「替人筛好可选」而不是选中某条（`initialSel` 为空），不定位。
   */
  const locatedRef = useRef(false)
  useEffect(() => {
    if (locatedRef.current) return
    if (!initialSel || !list || !list.assets.some((a) => a.id === initialSel)) return
    locatedRef.current = true
    locateAnchor(`t-asset-${initialSel}`, { row: true })
  }, [initialSel, list])
  /** 反查结果对着当前选中吗 —— 右键「删除…」会先换选中再开框，旧结果不能拿来说话 */
  const usageReady = usage !== null && cur !== undefined && usage.id === cur.id
  const inUse =
    usageReady && (usage?.machines.length ?? 0) + (usage?.bundles.length ?? 0) > 0

  /** 写可见性（草稿入口 + 刷新）。入口闸在 setVis：有人引用的「仅归档」先过确认框 */
  const applyVis = async (id: string, v: 'menu' | 'archiveOnly') => {
    await onApply(
      `把 ${id} 设为${v === 'menu' ? '可选' : '仅归档'}`,
      [{ kind: 'setVisibility', fileId: id, visibility: v }],
      { quiet: true },
    )
    toasts.push(`已设为${v === 'menu' ? '可选' : '仅归档'}，保存后写入。`)
    /* 可见性连着四态与页脚计数 —— 重新读一遍（草稿态在会话里，重取就看得见） */
    load(kind, assign, slicer, nozzle, layer, q, group)
  }

  /**
   * **补标 / 改写 / 移除校准身份**（2026-10-19）。
   *
   * 写的是盘上那份真 3MF（后端走 `calibration_asset`，与 `check:calibration-assets`
   * 同一个实现）。写完**重新读盘**：清单与检查面板都重取 —— 显示的就是文件里的
   * 实测结果，不做乐观更新（作者：「修改后立即重新读取并验证实际文件内容」）。
   */
  const setCalib = async (id: string, value: string | null) => {
    try {
      setList(await wb.setCalibrationIdentity(id, value))
      assetsBus.bump()
      /* 详情卡那份读数也要重取：它显示的是字节、sha 与身份 */
      if (sel != null) {
        try {
          setInspect(await wb.assetInspect(sel))
        } catch {
          /* 详情卡重取失败不影响已经成功的那次写：清单会如实说结果 */
        }
      }
      setCalibOpen(false)
      toasts.push(
        value == null
          ? `已移除 ${id} 的校准身份标记`
          : `已把 ${id} 的校准身份写成 ${value}`,
      )
    } catch (e) {
      toasts.push(isAppError(e) ? e.message : String(e))
    }
  }

  /** 改交付档位（download ↔ bundled）。走草稿（保存后写入）（清单编辑，不走参数草稿） */
  const applyDelivery = async (id: string, v: 'download' | 'bundled') => {
    try {
      setList(await wb.setAssetDelivery(id, v))
      /* 清单动过了 ⇒ 敲一下信号：标注台那些常驻页要重取（见 `assetsBus.ts`） */
      assetsBus.bump()
      /* 这一笔是结构草稿：外壳那份「未保存 N」得当场跟上，不能等 800ms 轮询 */
      onBookRefresh()
      toasts.push(
        v === 'bundled'
          ? `已把 ${id} 设为随包，客户端不再下载。`
          : `已把 ${id} 改回按需下载。`,
      )
    } catch (e) {
      toasts.push(isAppError(e) ? e.message : String(e))
    }
  }

  /** 改交付身份。唯一走参数草稿的动作：进外壳那条撤销栈，「仅归档」有拦截确认 */
  const setVis = (id: string, v: 'menu' | 'archiveOnly') => {
    if (v === 'archiveOnly' && inUse) {
      setConfirm('archive')
      return
    }
    void applyVis(id, v)
  }

  /** 删除。反查在数据层；有引用的话后端整次拒绝 —— 界面先自己拦一道，把话说完 */
  const doDelete = async (id: string) => {
    try {
      const next = await wb.removeAsset(id)
      setList(next)
      assetsBus.bump()
      toasts.push(`已删除 ${id}，文件还在资产目录。`)
      setConfirm(null)
      setSel(null)
    } catch (e) {
      toasts.push(isAppError(e) ? e.message : String(e))
      setConfirm(null)
    }
  }

  /**
   * 改名（2026-11-19）：**一笔结构编辑** —— 一条撤销、保存才落盘、放弃等于没改。
   *
   * 路径与名字的换算全在后端（`renamed_path` / `plan_renames`），这里只交
   * "哪一条 → 新显示名"。回来的是**全量**清单（与其他结构命令同一条），
   * 所以要把这一页的筛选再套回去。
   */
  const doRename = async (items: AssetRenameInput[]) => {
    try {
      await wb.renameAssets(items)
      /* 清单动过了 ⇒ 敲一下信号：套餐页 / 标注台那些常驻页要重取 */
      assetsBus.bump()
      /* 这一笔进了结构事务：外壳那份「未保存 N」得当场跟上 */
      onBookRefresh()
      load(kind, assign, slicer, nozzle, layer, q, group)
      toasts.push(`已改名 ${items.length} 条，保存后写入。`)
    } catch (e) {
      toasts.push(isAppError(e) ? e.message : String(e))
      throw e
    }
  }

  /*
   * 资产行右键（C06）。不引入新动作：删除、改可见性详情卡上都已经有按钮，
   * 右键只是熟手的第二条路，文案也照抄按钮上的字。
   */
  const assetEntries: ContextMenuEntry[] = aMenu.target
    ? (() => {
        const id = aMenu.target
        const row = list?.assets.find((a) => a.id === id)
        return [
          {
            id: 'vis',
            label: row?.identity === 'archiveOnly' ? '改回可选' : '改成仅归档…',
            onSelect: () => {
              setSel(id)
              void setVis(id, row?.identity === 'archiveOnly' ? 'menu' : 'archiveOnly')
            },
          },
          { separator: true },
          {
            id: 'delete',
            label: '删除…',
            danger: true,
            /* 不灰掉、也不静默 —— 点下去弹的是拦截页或确认框，它会说清楚谁在用 */
            onSelect: () => {
              setSel(id)
              setConfirm('delete')
            },
          },
        ]
      })()
    : []

  if (!list) {
    if (pageErr) return <p className="wb-todo">{pageErr}</p>
    return <p className="wb-todo">正在读资产…</p>
  }

  const listeds = list.assets

  /*
   * **按分组分区摆**（2026-12-06 作者：「我以为是直接在外面就能看出来分组了」）。
   *
   * 分区的顺序 = 台账 `[[groups]]` 的数组位置（管理分组里排的 1、2、3），
   * 组名与序号都来自那里；没进组的收在最后一块「未分组」。
   * 卡片本身照旧（缩略图 / 名字 / 三个标签），一眼看得出这几张是一套。
   */
  const sections = (() => {
    const ordered = (arr: typeof listeds): typeof listeds => {
      if (sortBy === 'default') {
        if (groupBy !== 'time') return arr
        return [...arr].sort(
          (a, b) =>
            (b.modified ?? 0) - (a.modified ?? 0) ||
            a.display.localeCompare(b.display, 'zh-CN'),
        )
      }
      const copy = [...arr]
      if (sortBy === 'time') {
        copy.sort(
          (a, b) =>
            (b.modified ?? 0) - (a.modified ?? 0) ||
            a.display.localeCompare(b.display, 'zh-CN'),
        )
      } else {
        copy.sort((a, b) => a.display.localeCompare(b.display, 'zh-CN'))
      }
      return copy
    }
    const out: { key: string; name: string; no: number | null; items: typeof listeds }[] = []
    if (groupBy === 'time') {
      const byDate = new Map<string, typeof listeds>()
      const unknown: typeof listeds = []
      for (const a of listeds) {
        const ts = a.modified
        if (ts === null || ts === undefined || !Number.isFinite(ts)) {
          unknown.push(a)
          continue
        }
        const d = new Date(ts)
        if (Number.isNaN(d.getTime())) {
          unknown.push(a)
          continue
        }
        const key = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
        const at = byDate.get(key)
        if (at === undefined) byDate.set(key, [a])
        else at.push(a)
      }
      const keys = [...byDate.keys()].sort((a, b) => b.localeCompare(a))
      for (const key of keys) {
        const items = byDate.get(key)
        if (items !== undefined && items.length > 0) {
          out.push({ key: `t:${key}`, name: key, no: null, items: ordered(items) })
        }
      }
      if (unknown.length > 0) {
        out.push({ key: 't:unknown', name: '未知时间', no: null, items: ordered(unknown) })
      }
      return out
    }
    const byGroup = new Map<string, typeof listeds>()
    const loose: typeof listeds = []
    for (const a of listeds) {
      if (a.groupId === null) {
        loose.push(a)
        continue
      }
      const at = byGroup.get(a.groupId)
      if (at === undefined) byGroup.set(a.groupId, [a])
      else at.push(a)
    }
    list.groups.forEach((grp, i) => {
      const items = byGroup.get(grp.id)
      if (items !== undefined && items.length > 0) {
        out.push({
          key: grp.id,
          name: grp.name.trim() !== '' ? grp.name : grp.id,
          no: i + 1,
          items: ordered(items),
        })
      }
    })
    if (loose.length > 0) out.push({ key: '', name: '未分组', no: null, items: ordered(loose) })
    return out
  })()

  /** 分组管理器要的是**全量**清单（不受这一页的筛选影响），开框那一刻取一次 */
  const openManager = () => {
    setMgrOpen(true)
    void wb
      .assets(null, null, null, null, null, null, null, null)
      .then((l) => setMgrAssets(l.assets))
      .catch(() => undefined)
  }

  const clearFilters = () => {
    setQ('')
    setKind('all')
    setAssign('all')
    setSlicer('')
    setNozzle('')
    setLayer('')
    setGroup('')
  }

  /**
   * 有没有筛着什么 —— 只决定「清空筛选」露不露头；判据就是下拉的现值。
   * 切片器那三根细分轴不用单列：它们露头时 `kind` 已经不是 `all`。
   */
  const filtering = q !== '' || kind !== 'all' || assign !== 'all' || group !== ''

  /* ---------- 多选 / 设组 / 复制清单（待使用与正式资产共用一套选中集合） ---------- */

  const selectedPending = pending.filter((p) => selected.has(`p:${p.rel}`))
  const selectedAssets = (list?.assets ?? []).filter((a) => selected.has(`a:${a.id}`))
  const selectedCount = selectedPending.length + selectedAssets.length

  const toggleSelect = (key: string) => {
    setSelected((prev) => {
      const next = new Set(prev)
      if (next.has(key)) next.delete(key)
      else next.add(key)
      return next
    })
  }

  const copyPendingList = (rows: readonly PendingImage[]) => {
    if (rows.length === 0) return
    const lines = [`待使用（${rows.length} 张）`, '']
    rows.forEach((p, i) => {
      lines.push(`${i + 1}. ${p.name} | path: ${p.rel} | ${p.width}×${p.height}`)
    })
    void copyText(lines.join('\n')).then((ok) =>
      toasts.push(ok ? `已复制待使用清单（${rows.length} 张）` : '复制不了，手动抄一下文件名。'),
    )
  }

  const copySectionList = (name: string, items: readonly AssetView[]) => {
    const lines = [`分组：${name}（${items.length} 张）`, '']
    items.forEach((a, i) => {
      lines.push(`${i + 1}. ${a.display} | id: ${a.id} | path: ${a.path || '（生成产物）'}`)
    })
    void copyText(lines.join('\n')).then((ok) =>
      toasts.push(ok ? `已复制分组「${name}」清单（${items.length} 张）` : '复制不了，手动抄一下。'),
    )
  }

  const copySelectedList = () => {
    const lines: string[] = []
    if (selectedPending.length > 0) {
      lines.push(`待使用（${selectedPending.length} 张）`, '')
      selectedPending.forEach((p, i) => {
        lines.push(`${i + 1}. ${p.name} | path: ${p.rel} | ${p.width}×${p.height}`)
      })
    }
    if (selectedAssets.length > 0) {
      if (lines.length > 0) lines.push('')
      lines.push(`资产（${selectedAssets.length} 张）`, '')
      selectedAssets.forEach((a, i) => {
        lines.push(`${i + 1}. ${a.display} | id: ${a.id} | path: ${a.path || '（生成产物）'}`)
      })
    }
    if (lines.length === 0) return
    void copyText(lines.join('\n')).then((ok) =>
      toasts.push(ok ? `已复制选中清单（${selectedCount} 项）` : '复制不了，手动抄一下。'),
    )
  }

  const submitAssign = async (groupId: string | null, groupName: string): Promise<boolean> => {
    const pend = selectedPending
    const assets = selectedAssets
    if (pend.length === 0 && assets.length === 0) return false
    if (pend.length > 0 && assets.length > 0) {
      toasts.push('待使用图片和正式资产请分开设组：先只选其中一种。')
      return false
    }
    try {
      if (pend.length > 0) {
        const next = await wb.pendingAdoptGroup(
          pend.map((p) => p.rel),
          groupId,
          groupName,
        )
        setList(next)
        toasts.push(`已把 ${pend.length} 张待使用图片登记为引导图并设为一组`)
      } else {
        const groupsNow = list?.groups ?? []
        let targetId = groupId
        let targetName = groupName
        if (targetId === null) {
          const name = groupName.trim()
          if (name === '') return false
          const slug =
            name
              .toLowerCase()
              .replace(/[^a-z0-9]+/g, '-')
              .replace(/^-+|-+$/g, '') || 'group'
          let id = `group-${slug}`
          let n = 2
          while (groupsNow.some((g) => g.id.toLowerCase() === id.toLowerCase())) {
            id = `group-${slug}-${n}`
            n += 1
          }
          targetId = id
          targetName = name
        } else {
          const g = groupsNow.find((x) => x.id === targetId)
          if (g === undefined) {
            toasts.push('查无此分组，刷新后再试')
            return false
          }
          targetName = g.name
        }
        let latest: AssetList = list as AssetList
        const moved = new Set(assets.map((a) => a.id.toLowerCase()))
        for (const g of groupsNow) {
          if (g.id === targetId) continue
          if (!g.members.some((m) => moved.has(m.asset.toLowerCase()))) continue
          const remain = g.members
            .filter((m) => !moved.has(m.asset.toLowerCase()))
            .map((m) => ({ asset: m.asset, role: m.role }))
          latest = await wb.setGroup(g.id, g.name, remain, undefined)
        }
        const existing = latest.groups.find((g) => g.id === targetId)
        const base = existing ? existing.members.map((m) => ({ asset: m.asset, role: m.role })) : []
        const had = new Set(base.map((m) => m.asset.toLowerCase()))
        const members = [
          ...base,
          ...assets
            .filter((a) => !had.has(a.id.toLowerCase()))
            .map((a) => ({ asset: a.id, role: '' })),
        ]
        const next = await wb.setGroup(targetId, targetName, members, undefined)
        setList(next)
        toasts.push(`已把 ${assets.length} 个资产归进「${targetName}」`)
      }
      assetsBus.bump()
      onBookRefresh()
      reloadPending()
      setSelected(new Set())
      setAssignOpen(false)
      load(kind, assign, slicer, nozzle, layer, q, group)
      return true
    } catch (e) {
      toasts.push(isAppError(e) ? e.message : String(e))
      return false
    }
  }

  return (
    <div className={`${s.split} ${v.pageRoot}`} ref={bodyRef} style={rail.style}>
      <div>
        <div className={s.topRow}>
          <input
            className={s.inp}
            placeholder="搜名称或 id"
            value={q}
            onChange={(e) => setQ(e.target.value)}
          />
          {/* 批量改名：改的是**这一屏筛出来的那批**的名字（先筛好再进，比在一长串里勾快） */}
          <button
            type="button"
            className={`${s.btn} ${s.btnSm}`}
            onClick={() => setRename({ ids: [], single: false })}
            disabled={listeds.length === 0}
            data-tip="勾一批，按查找替换改显示名。"
          >
            批量改名…
          </button>
        </div>
        {/*
         * **筛选区（2026-11-30）** 作者：「不要再这样子展示了，你就用那种下拉菜单的」——
         * 类型 / 身份 / 分组是同一个问题的三个面，摆成一片两列的下拉；选中的值写在
         * 触发器上，所以不再另摆一排「当前筛选」。分组是真值（台账 `[[groups]]`），
         * 建组 / 拉成员在模态框里做，入口就在分组那一行。
         *
         * 切片器那三根细分轴只在选中「切片器」时补进来 —— 它们跟着类型走，
         * 换走后留着不丢（粘性，与原来一致）。
         */}
        <div className={v.filters}>
          <div className={v.field}>
            <span className={v.fieldLabel}>类型</span>
            <SelectField
              label="类型"
              size="sm"
              value={kind}
              onChange={(k) => setKind(k as Kind)}
              options={[
                { value: 'all', label: '全部类型' },
                { value: 'image', label: '机型图' },
                { value: 'icon', label: '图标' },
                { value: 'guide', label: '引导图' },
                { value: 'model', label: '模型' },
                { value: 'slicerProfile', label: '切片器' },
                { value: 'mkPreset', label: 'MKP 预设' },
              ]}
            />
          </div>
          <div className={v.field}>
            <span className={v.fieldLabel}>身份</span>
            <SelectField
              label="交付身份"
              size="sm"
              value={assign}
              onChange={(a) => setAssign(a as Assign)}
              options={[
                { value: 'all', label: '全部身份' },
                { value: 'inBundle', label: words.identity.inBundle.label },
                { value: 'optional', label: words.identity.optional.label },
                { value: 'bundled', label: words.identity.bundled.label },
                { value: 'archiveOnly', label: words.identity.archiveOnly.label },
              ]}
            />
          </div>
          <div className={v.field}>
            <span className={v.fieldLabel}>分组</span>
            <SelectField
              label="分组"
              size="sm"
              value={group}
              onChange={setGroup}
              options={[
                { value: '', label: '全部分组' },
                { value: UNGROUPED, label: '未分组' },
                ...list.groups.map((g) => ({
                  value: g.id,
                  label: g.name.trim() !== '' ? g.name : g.id,
                  note: `${g.members.length} 张`,
                })),
              ]}
            />
          </div>
          <div className={v.field}>
            <span className={v.fieldLabel}>排序</span>
            <SelectField
              label="排序"
              size="sm"
              value={sortBy}
              onChange={(x) => setSortBy(x as 'default' | 'time' | 'name')}
              options={[
                { value: 'default', label: '默认顺序' },
                { value: 'time', label: '按时间（新→旧）' },
                { value: 'name', label: '按名称' },
              ]}
            />
          </div>
          <div className={v.field}>
            <span className={v.fieldLabel}>分组方式</span>
            <SelectField
              label="分组方式"
              size="sm"
              value={groupBy}
              onChange={(x) => setGroupBy(x as 'group' | 'time')}
              options={[
                { value: 'group', label: '按分组' },
                { value: 'time', label: '按时间' },
              ]}
            />
          </div>
          <button
            type="button"
            className={`${s.btn} ${s.btnSm} ${v.manageBtn}`}
            onClick={openManager}
            title="建组、改名、拉图进出、删组。"
          >
            管理分组…
          </button>
          {kind === 'slicerProfile' && (
            <>
              <div className={v.field}>
                <span className={v.fieldLabel}>切片器</span>
                <SelectField
                  label="切片器"
                  size="sm"
                  value={slicer}
                  onChange={(x) => setSlicer(x as '' | 'bbs' | 'orca')}
                  options={[
                    { value: '', label: '全部' },
                    { value: 'bbs', label: 'BBS' },
                    { value: 'orca', label: 'Orca' },
                  ]}
                />
              </div>
              <div className={v.field}>
                <span className={v.fieldLabel}>喷嘴</span>
                <SelectField
                  label="喷嘴"
                  size="sm"
                  value={nozzle}
                  onChange={setNozzle}
                  options={[
                    { value: '', label: '全部' },
                    ...list.nozzles.map((x) => ({ value: x, label: x })),
                  ]}
                />
              </div>
              <div className={v.field}>
                <span className={v.fieldLabel}>层高</span>
                <SelectField
                  label="层高"
                  size="sm"
                  value={layer}
                  onChange={setLayer}
                  options={[
                    { value: '', label: '全部' },
                    ...list.layers.map((x) => ({ value: x, label: x })),
                  ]}
                />
              </div>
            </>
          )}
          {filtering && (
            <div className={v.clearRow}>
              <button type="button" className={v.clear} onClick={clearFilters}>
                清空筛选
              </button>
            </div>
          )}
        </div>
        {selectedCount > 0 && (
          <div className={v.selBar}>
            <span className={v.selCount}>已选 {selectedCount} 项</span>
            <button
              type="button"
              className={`${s.btn} ${s.btnSm} ${v.selPrimary}`}
              onClick={() => setAssignOpen(true)}
              title="把选中的图片归进一个分组；待使用图片会同时登记为正式引导图"
            >
              设置一组…
            </button>
            <button
              type="button"
              className={`${s.btn} ${s.btnSm}`}
              onClick={copySelectedList}
              title="复制选中项的清单（名字 / id / 路径），方便贴给 AI"
            >
              复制清单
            </button>
            <button
              type="button"
              className={`${s.btn} ${s.btnSm}`}
              onClick={() => setSelected(new Set())}
            >
              取消选择
            </button>
          </div>
        )}
        {/*
         * 卡片网格（2026-11-30 作者：「不能全都这种横向的放啊，后续很多根本就没有位置放」）。
         * 一行三四张、带缩略图；名字最多两行。标签只留**做决定要用的**三个
         * （类型 / 生成状态 / 交付身份）—— 机型号进 tooltip 与右侧详情。
         *
         * ★ 2026-12-06：**按分组分区**摆（作者：「我以为是直接在外面就能看出来分组了」）——
         *   分区头写台账里的组名与序号，一眼看得出哪几张是一套；未分组收在最后一块。
         * ★ 2026-12-31：「待使用」独立一块放最上面（原图档案但还没登记 / 未归组）。
         */}
        <div className={`${s.list} ${v.sections}`}>
          <section className={v.pendingSection}>
            <h3 className={v.sectionHead}>
              <span className={v.pendingTitle}>待使用</span>
              <span className={v.sectionCount}>{pending.length} 张</span>
              {pending.length > 0 && (
                <button
                  type="button"
                  className={v.copyBtn}
                  onClick={(e) => {
                    e.stopPropagation()
                    copyPendingList(pending)
                  }}
                  title="复制待使用清单（原文件名 / 路径），方便贴给 AI"
                >
                  复制
                </button>
              )}
            </h3>
            {pending.length === 0 ? (
              <p className={v.pendingEmpty}>
                把本地图片拖进资产库 → 先放这里（原样存进 guides/source/，保持原名，暂不登记）。
              </p>
            ) : (
              <>
                <p className={v.pendingNote}>
                  在 guides/source/ 的原图档案，还没登记 / 未归组；勾选后点「设置一组…」才成为正式资产。
                </p>
                <div className={v.gridInner}>
                  {pending.map((p) => {
                    const key = `p:${p.rel}`
                    const on = selected.has(key)
                    return (
                      <button
                        key={p.rel}
                        type="button"
                        className={v.card}
                        data-on={on ? 'yes' : 'no'}
                        title={p.rel}
                        onClick={() => toggleSelect(key)}
                      >
                        <span
                          className={v.selBox}
                          role="checkbox"
                          aria-checked={on}
                          aria-label={`选择 ${p.name}`}
                          onClick={(e) => {
                            e.stopPropagation()
                            toggleSelect(key)
                          }}
                        >
                          {on ? '✓' : ''}
                        </span>
                        <span className={v.thumb}>
                          <img
                            src={assetUrl(p.url)}
                            alt=""
                            loading="lazy"
                            draggable={false}
                          />
                        </span>
                        <span className={v.name}>{p.name}</span>
                        <span className={v.meta}>
                          <span className={s.tag}>待使用</span>
                          <span className={s.tag}>
                            {p.width}×{p.height}
                          </span>
                          <span className={s.tag}>{(p.bytes / 1024).toFixed(0)} KB</span>
                        </span>
                      </button>
                    )
                  })}
                </div>
              </>
            )}
          </section>
          {sections.map((sec) => (
            <section key={sec.key || 'none'} className={v.section}>
              <h3 className={v.sectionHead}>
                {sec.no !== null && (
                  <span className={`${v.sectionNo} ${s.tnum}`}>{sec.no}</span>
                )}
                {sec.name}
                <span className={v.sectionCount}>{sec.items.length} 张</span>
                <button
                  type="button"
                  className={v.copyBtn}
                  onClick={() => copySectionList(sec.name, sec.items)}
                  title="复制这一组清单（顺序 / 名字 / id / 路径），方便贴给 AI"
                >
                  复制
                </button>
              </h3>
              <div className={v.gridInner}>
                {sec.items.map((a) => {
                  /* 图片类才有缩略图；模型 / 切片器 / MKP 预设那几类给一块灰底写类型名 */
                  const thumb =
                    (a.kind === 'image' || a.kind === 'icon' || a.kind === 'guide') && a.present
                  const tip =
                    `分组 ${
                      a.groupName !== null && a.groupName.trim() !== ''
                        ? a.groupName
                        : a.groupId ?? '未分组'
                    }` +
                    (a.machineId === null ? '' : ` · ${a.machineId}`) +
                    (a.buildState === null
                      ? ''
                      : ` · ${words.build[a.buildState]?.label ?? a.buildState}`)
                  return (
                    <button
                      key={a.id}
                      type="button"
                      /* 「去处理」定位的锚点（locateAnchor 按它滚 + 闪） */
                      id={`t-asset-${a.id}`}
                      className={v.card}
                      data-on={sel === a.id || selected.has(`a:${a.id}`) ? 'yes' : 'no'}
                      data-tip={tip}
                      onClick={() => setSel(a.id)}
                      {...aMenu.triggerProps(a.id)}
                    >
                      <span
                        className={v.selBox}
                        role="checkbox"
                        aria-checked={selected.has(`a:${a.id}`)}
                        aria-label={`选择 ${a.display}`}
                        onClick={(e) => {
                          e.stopPropagation()
                          toggleSelect(`a:${a.id}`)
                        }}
                      >
                        {selected.has(`a:${a.id}`) ? '✓' : ''}
                      </span>
                      {/* 缩略图点一下就放大（作者 2026-12-06：「这些需要点击放大预览」） */}
                      <span
                        className={v.thumb}
                        title={thumb ? '点击放大' : undefined}
                        onClick={
                          thumb
                            ? (e) => {
                                e.stopPropagation()
                                setZoom(a)
                              }
                            : undefined
                        }
                      >
                        {thumb ? (
                          <img src={assetUrl(a.url)} alt="" loading="lazy" draggable={false} />
                        ) : (
                          <b className={v.glyph}>{KIND_LABEL[a.kind]}</b>
                        )}
                      </span>
                      <span className={v.name}>{a.display}</span>
                      <span className={v.meta}>
                        <span className={s.tag}>{KIND_LABEL[a.kind]}</span>
                        {a.buildState !== null && (
                          /* 生成状态：没生成过 = 待生成；参数改了没重新生成 = 待更新 */
                          <span className={s.tag}>
                            {words.build[a.buildState]?.label ?? a.buildState}
                          </span>
                        )}
                        <span className={s.tag}>{words.identity[a.identity].label}</span>
                      </span>
                    </button>
                  )
                })}
              </div>
            </section>
          ))}
        </div>
        <div className={s.sum}>
          {listeds.length} / {list.total} 个条目 · 可选 {list.optionalCount} · 仅归档{' '}
          {list.archiveCount}
        </div>
        {!listeds.length && (
          <div className={s.sum}>
            没有匹配的文件{' '}
            <button type="button" className={`${s.btn} ${s.btnSm}`} onClick={clearFilters}>
              清空筛选
            </button>
          </div>
        )}
      </div>

      <div className={s.detail}>
        {!cur ? (
          <div className={s.empty}>
            <h2>选一个文件</h2>
            <p>{words.empty.selectAsset}</p>
          </div>
        ) : (
          <div className={s.card}>
            <div className={s.cardHead}>
              <h2>{cur.display}</h2>
              <span className={s.cardNote}>
                {cur.kind === 'slicerProfile'
                  ? `切片器 · ${(cur.slicer ?? 'bbs') === 'orca' ? 'Orca' : 'BBS'}${cur.profile ? ` · ${cur.profile}` : ''}`
                  : KIND_LABEL[cur.kind]}
              </span>
            </div>
            {/* 六颗动作自己一条，窄栏里换行 —— 跟标题挤同一行时标题会被压成竖排 */}
            <div className={s.cardActions}>
              {/*
               * 「去标注台」（2026-11-30 作者：「加一条直通资产库和标注台的」）——
               * 只给图片类（标注台那份清单也按图片后缀收，判据同一条）；文件不在就去不了，
               * 这一颗干脆不摆（而不是摆一颗点了必失败的）。
               */}
              {cur.present && /\.(png|jpe?g|webp|gif|svg)$/i.test(cur.path) && (
                <button
                  type="button"
                  className={`${s.btn} ${s.btnSm}`}
                  onClick={() => onGoto('annotate', { machineId: null, uid: null, key: cur.id })}
                  data-tip="在原图上画框，保存后重烧成品图。"
                >
                  去标注台
                </button>
              )}
              {/* 加投影：只给图片类、且文件在的那条（没文件就没有像素可处理） */}
              {cur.present && /\.(png|jpe?g|webp|gif|svg)$/i.test(cur.path) && (
                <button
                  type="button"
                  className={`${s.btn} ${s.btnSm}`}
                  onClick={() => setFrameOf(cur)}
                  data-tip="缩进留白 + 圆角 + 柔和阴影，产出新图；原图不动。"
                >
                  加投影…
                </button>
              )}
              {cur.present && /\.(png|jpe?g|webp|gif|svg)$/i.test(cur.path) && (
                <>
                  <button
                    type="button"
                    className={`${s.btn} ${s.btnSm}`}
                    onClick={() => setFamilyOf(cur)}
                    data-tip="这一族的原图与各个派生件，点一张就切过去。"
                  >
                    同族 · 压缩
                  </button>
                </>
              )}
              {/*
               * 「在访达中显示」（第四刀）：**前端只传资产 id**，路径由后端算
               * （参照客户端 `reveal_in_folder` 的纪律：只读、只开窗口、不碰状态）。
               * 文件不在时不给一个必被拒的按钮 —— 灰掉并把原因写在 title 里
               */}
              <button
                type="button"
                className={`${s.btn} ${s.btnSm}`}
                disabled={insp === null || !insp.exists}
                data-tip={
                  insp === null
                    ? '正在读文件…'
                    : insp.exists
                      ? '在文件管理器里显示。'
                      : '文件不在，看下方「资产检查」。'
                }
                onClick={() => {
                  void (async () => {
                    try {
                      await wb.revealAsset(cur.id)
                    } catch (e) {
                      toasts.push(isAppError(e) ? e.message : String(e))
                    }
                  })()
                }}
              >
                在访达中显示
              </button>
              {/* 改名：MKP 预设不在这页改 —— 它的显示名是版本名（下面那一行已经指了路） */}
              {cur.kind !== 'mkPreset' && (
                <button
                  type="button"
                  className={`${s.btn} ${s.btnSm}`}
                  onClick={() => setRename({ ids: [cur.id], single: true })}
                >
                  改名
                </button>
              )}
              <button type="button" className={`${s.btn} ${s.btnSm}`} onClick={() => setConfirm('delete')}>
                删除
              </button>
            </div>
            <div className={s.cardBody}>
              <div className={s.kv}>
                <span className={s.kvKey}>id</span>
                <span className={`${s.kvVal} ${s.mono}`}>{cur.id}</span>
                {/* 名字的真源摆出来：MKP 预设 = 版本名（去版本页改）；切片器 = 文件名 */}
                {cur.kind === 'mkPreset' && (
                  <>
                    <span className={s.kvKey}>名字来自</span>
                    <span className={s.kvVal}>
                      版本名称
                      <button
                        type="button"
                        className={`${s.btn} ${s.btnSm}`}
                        onClick={() =>
                          onGoto('machines', {
                            machineId: cur.machineId,
                            uid: `${cur.machineId}/${cur.versionId ?? ''}`,
                            key: null,
                          })
                        }
                        title="名字在机型页改。"
                      >
                        在版本页改
                      </button>
                      {cur.name !== cur.display && (
                        <span className={s.cardNote}>台账登记名：{cur.name}</span>
                      )}
                    </span>
                  </>
                )}
                <span className={s.kvKey}>台账路径</span>
                <span className={`${s.kvVal} ${s.mono}`}>
                  {cur.path || <span className={s.kvDim}>（生成产物，看下面「产物路径」）</span>}
                </span>
                {/*
                 * 同族（2026-12-02）：加投影 / 标注派生出来的那几张都留着。
                 * 当前选用那张写「当前」，点别的就切过去 —— 只改台账，不搬文件。
                 */}
                <span className={s.kvKey}>适用机型</span>
                <span className={s.kvVal}>
                  {cur.machineId ? (
                    <span className={s.chip}>{cur.machineId}</span>
                  ) : (
                    <span className={s.kvDim}>未标机型</span>
                  )}
                </span>
                {cur.kind === 'slicerProfile' && (
                  <>
                    <span className={s.kvKey}>切片器轴</span>
                    <span className={s.kvVal}>
                      {(cur.slicer ?? 'bbs') === 'orca' ? 'Orca' : 'BBS'} · 喷嘴{' '}
                      {cur.nozzle ?? '—'} · 层高 {cur.layer ?? '—'}
                      <span className={s.cardNote}>从路径读出。</span>
                    </span>
                  </>
                )}
                <span className={s.kvKey}>文件</span>
                <span className={s.kvVal}>
                  {!cur.present ? (
                    <span className={s.kvDim}>已登记，文件未到。</span>
                  ) : cur.kind === 'image' || cur.kind === 'icon' || cur.kind === 'guide' ? (
                    /* 点一下放大看（作者 2026-10-16：「资产库的话，大部分图片的话，
                       我希望都可以点击把它放大之类的」）—— 缩略图 200×120 看不清细节 */
                    <button
                      type="button"
                      className={s.shotBtn}
                      title="点击放大"
                      onClick={() => setZoom(cur)}
                    >
                      <img
                        src={encodeURI(cur.url)}
                        alt={cur.display}
                        loading="lazy"
                        style={{ maxWidth: 200, maxHeight: 120, display: 'block', borderRadius: 4 }}
                      />
                    </button>
                  ) : (
                    <span className={`${s.kvVal} ${s.mono}`}>{cur.path.split('/').pop()}</span>
                  )}
                </span>
              </div>

              <div className={s.refs} style={{ marginTop: 12 }}>
                <div className={s.refRow}>
                  <b>被这些套餐装着</b>
                  <span className={s.chips}>
                    {usage && usage.bundles.length ? (
                      usage.bundles.map((b) => (
                        /* 反查要「走得到」，不只是「看得见」 */
                        <button
                          key={b}
                          type="button"
                          className={s.chip}
                          title="去套餐页看它"
                          onClick={() => onGoto('bundles', { machineId: null, uid: b, key: null })}
                        >
                          {b}
                        </button>
                      ))
                    ) : (
                      <span className={s.kvDim}>没有套餐装它</span>
                    )}
                  </span>
                </div>
                <div className={s.refRow}>
                  <b>被这些机型引用着</b>
                  <span className={s.chips}>
                    {usage && usage.machines.length ? (
                      usage.machines.map((m) => (
                        <button
                          key={m}
                          type="button"
                          className={s.chip}
                          title="去机型页看它"
                          onClick={() => onGoto('machines', { machineId: m, uid: null, key: null })}
                        >
                          {m}
                        </button>
                      ))
                    ) : (
                      <span className={s.kvDim}>没有机型用它</span>
                    )}
                  </span>
                </div>
                <p className={s.note} style={{ margin: 0 }}>
                  版本经套餐引用资产；「被谁当 MKP 用」在套餐页看。
                </p>
              </div>

              {/*
               * —— 资产检查（第四刀，作者锁定的字段清单）——
               * 详情卡从「登记表」变成「资产检查面板」：盘上那个文件到底是什么样，
               * 它自己说。这几格的读数单独一条命令、**选中才问**（SHA-256 与大小要读
               * 真实字节，模型 3.2 MB —— 并进列表就是每敲一个字读几 MB）。
               */}
              <div className={s.group}>
                <div className={s.groupHead}>
                  <span className={s.grow}>资产检查</span>
                  <button
                    type="button"
                    className={`${s.btn} ${s.btnSm}`}
                    onClick={() => void rereadInspect()}
                    disabled={sel === null}
                    title="重读这个文件，核对大小、时间与指纹。"
                  >
                    重读
                  </button>
                </div>
                {insp === null ? (
                  <p className={s.note} style={{ marginTop: 0 }}>
                    正在读盘上那个文件……
                  </p>
                ) : (
                  <div className={s.kv}>
                    <span className={s.kvKey}>真实文件名</span>
                    <span className={`${s.kvVal} ${s.mono}`}>
                      {insp.fileName}
                      {cur.kind === 'mkPreset' && (
                        <span className={s.cardNote}>（产物名，自动算出）</span>
                      )}
                    </span>
                    <span className={s.kvKey}>{insp.exists ? '源文件路径' : '期望路径'}</span>
                    <span className={`${s.kvVal} ${s.mono}`}>
                      {insp.absPath}
                      {!insp.exists && (
                        <span className={s.cardNote}>（文件不在，这是它该在的位置）</span>
                      )}
                    </span>
                    {insp.productPath !== null && (
                      <>
                        <span className={s.kvKey}>产物路径</span>
                        <span className={`${s.kvVal} ${s.mono}`}>
                          {insp.productPath}
                          <span className={s.cardNote}>（相对仓库根）</span>
                        </span>
                      </>
                    )}
                    <span className={s.kvKey}>格式</span>
                    <span className={`${s.kvVal} ${s.mono}`}>
                      {insp.format ?? <span className={s.kvDim}>没有扩展名</span>}
                    </span>
                    <span className={s.kvKey}>尺寸</span>
                    <span className={s.kvVal}>
                      {insp.width !== null && insp.height !== null ? (
                        <span className={s.mono}>
                          {insp.width} × {insp.height}
                        </span>
                      ) : (
                        <span className={s.kvDim}>不是图片 / 读不到</span>
                      )}
                    </span>
                    <span className={s.kvKey}>大小</span>
                    <span className={s.kvVal}>
                      {insp.bytes !== null ? formatBytes(insp.bytes) : <span className={s.kvDim}>—</span>}
                    </span>
                    <span className={s.kvKey}>SHA-256</span>
                    <span className={`${s.kvVal} ${s.mono}`}>
                      {insp.sha256 ?? <span className={s.kvDim}>—</span>}
                    </span>
                    <span className={s.kvKey}>修改时间</span>
                    <span className={`${s.kvVal} ${s.mono}`}>
                      {formatStamp(insp.modified) ?? <span className={s.kvDim}>读不到</span>}
                    </span>
                    <span className={s.kvKey}>创建时间</span>
                    <span className={`${s.kvVal} ${s.mono}`}>
                      {formatStamp(insp.created) ?? <span className={s.kvDim}>读不到</span>}
                    </span>
                    <span className={s.kvKey}>登记 SHA-256</span>
                    <span className={`${s.kvVal} ${s.mono}`}>
                      {insp.registeredSha256 ?? <span className={s.kvDim}>—</span>}
                    </span>
                    <span className={s.kvKey}>哈希核对</span>
                    <span className={s.kvVal}>
                      {insp.hashCheck === 'mismatch' ? (
                        <span className={s.tagDanger}>{hashCheckNote(insp)}</span>
                      ) : (
                        <span
                          className={insp.hashCheck === 'match' ? undefined : s.kvDim}
                        >
                          {hashCheckNote(insp)}
                        </span>
                      )}
                    </span>
                    <span className={s.kvKey}>状态</span>
                    <span className={s.kvVal}>
                      {cur.kind === 'mkPreset' && cur.buildState !== null
                        ? `${words.build[cur.buildState]?.label ?? cur.buildState} · 产物文件${insp.exists ? '在' : '不在'}`
                        : `台账登记着 · 文件${insp.exists ? '在' : '不在'}`}
                    </span>
                    {insp.sourceSnapshot !== null && (
                      <>
                        <span className={s.kvKey}>Git 来源</span>
                        <span className={`${s.kvVal} ${s.mono}`}>
                          {insp.sourceSnapshot.repository !== null ? (
                            <>
                              {insp.sourceSnapshot.platform ?? ''} · {insp.sourceSnapshot.repository}
                              {insp.sourceSnapshot.gitRef !== null ? ` · ${insp.sourceSnapshot.gitRef}` : ''}
                            </>
                          ) : (
                            <span className={s.kvDim}>未知</span>
                          )}
                        </span>
                        <span className={s.kvKey}>来源提交</span>
                        <span className={`${s.kvVal} ${s.mono}`}>
                          {insp.sourceSnapshot.commit !== null ? (
                            insp.sourceSnapshot.commit
                          ) : (
                            <span className={s.kvDim}>
                              {insp.sourceSnapshot.dirty ? '工作区有未提交修改，未知' : '未知'}
                            </span>
                          )}
                        </span>
                        <span className={s.kvKey}>仓库内路径</span>
                        <span className={`${s.kvVal} ${s.mono}`}>
                          {insp.sourceSnapshot.repoPath}
                        </span>
                      </>
                    )}
                    {/* 校准档表 ↔ 3MF 只读关联（2026-12-24）：3MF 列配套档表，档表列配套 3MF */}
                    {insp.calibrationTableLinks.length > 0 && (
                      <>
                        <span className={s.kvKey}>
                          {cur.kind === 'calibrationTable' ? '关联 3MF' : '关联校准档表'}
                        </span>
                        <span className={s.kvVal}>
                          {insp.calibrationTableLinks.map((link, i) => (
                            <span key={`${link.assetId}-${link.sha256 ?? i}`} className={s.kvBlock}>
                              <strong>{link.name}</strong>
                              <span className={s.kvDim}>
                                {' '}
                                · {link.via}
                                {link.isCurrent ? '' : '（历史）'}
                              </span>
                              {link.dateLabel != null && (
                                <span className={s.kvDim}> · {link.dateLabel}</span>
                              )}
                              {link.sha256 != null && (
                                <span className={`${s.mono} ${s.kvDim}`}>
                                  {' '}
                                  · {link.sha256.slice(0, 10)}
                                </span>
                              )}
                            </span>
                          ))}
                        </span>
                      </>
                    )}
                  </div>
                )}
                <p className={s.note}>
                  盘上读数；改了文件点「重读」或切回窗口重算。登记值来自当前数据空间的{' '}
                  <code>catalog.json</code>。
                </p>
              </div>

              {/*
                * **校准身份**（2026-10-19，作者：「工作台负责查看和管理」）。
                *
                * 只有模型类、且台账声明了预期或文件里真带标记时才摆 —— 普通拼盘
                * （`MKP_support_test_models.3mf`）不是校准件，不该在这里报"缺标记"。
                *
                * 三种形态：
                *   · 有标记且对得上 ⇒ 显示身份 + 「改写」「移除」
                *   · 没标记 / 值不对 ⇒ 显示现状 + 「补标记」/「改写」
                *   · 文件读不出来（坏包 / 不在）⇒ 只说不合格，不给补标按钮
                */}
              {cur.calibration != null && (
                <div className={s.group}>
                  <div className={s.groupHead}>
                    校准身份 ·{' '}
                    <span className={s.cardNote} style={{ display: 'inline' }}>
                      {cur.calibration.actual ?? '未标记'}
                    </span>
                  </div>
                  <div className={s.kv}>
                    <div className={s.kvKey}>文件里的标记</div>
                    <div className={s.kvVal}>
                      {cur.calibration.actual ?? '—'}
                      {cur.calibration.actual != null && !calibLegal(cur.calibration.actual) && (
                        <span className={s.kvDim}>（不是合法身份）</span>
                      )}
                    </div>
                    <div className={s.kvKey}>台账预期</div>
                    <div className={s.kvVal}>{cur.calibration.expected ?? '—'}</div>
                    <div className={s.kvKey}>校验</div>
                    <div className={s.kvVal}>
                      {cur.calibration.ok ? '合格' : '不合格'}
                      {cur.calibration.problem != null && (
                        <span className={s.kvDim}> {cur.calibration.problem}</span>
                      )}
                    </div>
                  </div>
                  <div className={s.bar}>
                    <button
                      type="button"
                      className={`${s.btn} ${s.btnSm}`}
                      onClick={() => setCalibOpen(true)}
                      disabled={!cur.present}
                      data-tip={cur.present ? undefined : '文件不在，先放回去。'}
                    >
                      {cur.calibration.actual == null ? '补标记' : '改写'}
                    </button>
                    {cur.calibration.actual != null && (
                      <button
                        type="button"
                        className={`${s.btn} ${s.btnSm}`}
                        onClick={() => void setCalib(cur.id, null)}
                        disabled={!cur.present}
                      >
                        移除
                      </button>
                    )}
                  </div>
                </div>
              )}
              <div className={s.group}>
                <div className={s.groupHead}>
                  交付身份 ·{' '}
                  <span className={s.cardNote} style={{ display: 'inline' }}>
                    {words.identity[cur.identity].label}
                  </span>
                </div>
                <p className={s.note} style={{ marginTop: 0 }}>
                  {words.identity[cur.identity].explain}
                </p>
                <div className={s.bar}>
                  {/*
                   * 三个动作**恒定给出、按当前态高亮/禁用**（作者 2026-10-03：
                   * 「怎么不同文件不同，我觉得这样也不应该限制」—— 按钮对每一类
                   * 都一样；能不能成由后端判（例如 MKP 预设的产物在交付根，构建期
                   * 没有复制路径 → 那一格点了会如实被拒，而不是界面上先不给）。
                   */}
                  {cur.identity === 'inBundle' && (
                    <button
                      type="button"
                      className={`${s.btn} ${s.btnSm}`}
                      onClick={() => onGoto('bundles', { machineId: null, uid: usage?.bundles[0] ?? null, key: null })}
                      disabled={!usage?.bundles.length}
                      data-tip={usage?.bundles.length ? undefined : '还没读到引用。'}
                    >
                      去套餐页看谁装着它
                    </button>
                  )}
                  <button
                    type="button"
                    className={`${s.btn} ${cur.identity === 'bundled' ? s.btnOn : ''}`}
                    disabled={cur.identity === 'bundled'}
                    onClick={() => void applyDelivery(cur.id, 'bundled')}
                  >
                    设为随包
                  </button>
                  <button
                    type="button"
                    className={`${s.btn} ${cur.identity === 'archiveOnly' ? s.btnOn : ''}`}
                    disabled={cur.identity === 'archiveOnly'}
                    onClick={() => void setVis(cur.id, 'archiveOnly')}
                  >
                    设为仅归档
                  </button>
                  <button
                    type="button"
                    className={`${s.btn} ${cur.identity === 'optional' || cur.identity === 'inBundle' ? s.btnOn : ''}`}
                    disabled={cur.identity !== 'archiveOnly'}
                    onClick={() => {
                      /* 随包 → 可选 = 改回按需下载（动交付档位）；仅归档 → 可选 = 解除归档 */
                      if (cur.delivery === 'bundled') void applyDelivery(cur.id, 'download')
                      else void setVis(cur.id, 'menu')
                    }}
                    data-tip={
                      cur.delivery === 'bundled'
                        ? '改回按需下载。'
                        : '解除归档。'
                    }
                  >
                    {cur.delivery === 'bundled' ? '改回按需下载' : '改回可选'}
                  </button>
                </div>
                <p className={s.note}>
                  「仅归档」客户端看不到；「随包」随安装包走、不下载；「进套餐」在套餐页管。
                </p>
              </div>
            </div>
          </div>
        )}
      </div>

      <ContextMenu at={aMenu.at} entries={assetEntries} onClose={aMenu.close} />

      {/* 点开看大的（2026-10-16）—— 只看图，不动数据 */}
      <ImageZoom
        open={zoom !== null}
        src={zoom === null ? '' : encodeURI(zoom.url)}
        alt={zoom?.display ?? ''}
        onClose={() => setZoom(null)}
      />

      {/* **分组管理器**（2026-10-16）：组是真值（台账 `[[groups]]`），不是按文件名算的。
          一次手势落一个文件；落完敲 `assetsBus`，标注台那些常驻页跟着重取 */}
      <GroupManagerModal
        open={mgrOpen}
        groups={list.groups}
        assets={mgrAssets.length > 0 ? mgrAssets : list.assets}
        onClose={() => setMgrOpen(false)}
        onPreview={(a) => setZoom(a)}
        onSave={async (id, name, members, order) => {
          try {
            const next = await wb.setGroup(id, name, members, order)
            setList(next)
            setMgrAssets(next.assets)
            assetsBus.bump()
            /* 落盘回的是**全量**清单 —— 把这一页自己的筛选条件再套回去（不然筛好的视图会被冲掉） */
            load(kind, assign, slicer, nozzle, layer, q, group)
            toasts.push(`分组「${name}」已记进草稿，保存后才写进仓库。`)
            return true
          } catch (e) {
            toasts.push(isAppError(e) ? e.message : String(e))
            return false
          }
        }}
        onRemove={async (id) => {
          try {
            const next = await wb.removeGroup(id)
            setList(next)
            setMgrAssets(next.assets)
            assetsBus.bump()
            load(kind, assign, slicer, nozzle, layer, q, group)
            toasts.push(`已删除分组 ${id}（成员变回未分组，图没动）`)
          } catch (e) {
            toasts.push(isAppError(e) ? e.message : String(e))
          }
        }}
      />

      {/* **改名**（2026-11-19）：单条 = 一个输入框；批量 = 这一屏筛出来的那批里勾选 +
          查找替换。判据（层高被改掉 / 重名 / 只差大小写 / MKP 预设）全在后端预览里 */}
      <AssetFamilyModal
        open={familyOf !== null}
        /*
         * ★ 按 id 从**当前清单**取，不把打开那一瞬的快照传下去 ——
         * 弹窗里点「用」之后不关框了（作者要接着删别的），台账回写后
         * 这里的 `path` 得跟着变，「当前」标签才挪得过去。
         */
        asset={
          familyOf === null
            ? null
            : (list?.assets.find((a) => a.id === familyOf.id) ?? familyOf)
        }
        onClose={() => setFamilyOf(null)}
        onChanged={(next) => {
          setList(next)
          /* 图上换的是同一路径的文件（生成并采用 = 写进 compressed 那一条），
             清单里的 URL 没变 ⇒ 让别处按 `assetsBus` 重取 */
          assetsBus.bump()
        }}
        onError={(t) => toasts.push(t)}
      />


      <FrameModal
        open={frameOf !== null}
        asset={frameOf}
        onClose={() => setFrameOf(null)}
        onApplied={() => {
          void load(kind, assign, slicer, nozzle, layer, q, group)
          toasts.push('已生成新图片并切换')
        }}
        onError={(t) => toasts.push(t)}
        assets={list.assets}
        onRevert={(rel) => {
          if (frameOf !== null) void switchVariant(frameOf.id, rel)
          setFrameOf(null)
        }}
      />

      <AssetRenameModal
        open={rename !== null}
        assets={list.assets}
        initial={rename?.ids ?? []}
        single={rename?.single ?? false}
        onClose={() => setRename(null)}
        onApply={doRename}
      />

      {/* **校准身份**（2026-11-30）：四个身份是一次决定，摆四个并列按钮会把详情卡撑长，
          收进模态框；点一个就写、写完关（写的是盘上 3MF，见 `setCalib`） */}
      <ModalC14
        open={calibOpen && cur !== undefined}
        title="校准身份"
        subtitle="写进盘上 3MF；后处理只认这份标记。"
        size="sm"
        onClose={() => setCalibOpen(false)}
        footer={
          <>
            <span className={s.grow} />
            <button type="button" className={s.btn} onClick={() => setCalibOpen(false)}>
              取消
            </button>
          </>
        }
      >
        <div className={v.modes}>
          {CALIB_MODES.map((m) => (
            <button
              key={m.id}
              type="button"
              className={v.mode}
              data-on={cur?.calibration?.actual === m.id ? 'yes' : 'no'}
              onClick={() => {
                if (cur) void setCalib(cur.id, m.id)
              }}
            >
              <span className={v.modeName}>{m.label}</span>
              <span className={v.modeId}>{m.id}</span>
            </button>
          ))}
        </div>
      </ModalC14>

      {/* 反查没回来之前不亮「删除」—— 旧结果不能拿来说话；回来之后：
          有引用时它是拦截页（说清楚谁在用、去哪解除），没引用才是确认框 */}
      <ModalC14
        open={confirm !== null}
        title={confirm === 'delete' ? '删除资产' : '设为仅归档'}
        subtitle={confirm === 'archive' ? '客户端从此完全看不到它' : undefined}
        size="md"
        onClose={() => setConfirm(null)}
        footer={
          confirm === 'delete' && !usageReady ? (
            <>
              <span className={s.grow} />
              <button type="button" className={s.btn} onClick={() => setConfirm(null)}>
                取消
              </button>
            </>
          ) : confirm === 'delete' && inUse ? (
            <>
              <span className={s.grow} />
              <button type="button" className={s.btn} onClick={() => setConfirm(null)}>
                知道了
              </button>
            </>
          ) : (
            <>
              <span className={s.grow} />
              <button type="button" className={s.btn} onClick={() => setConfirm(null)}>
                取消
              </button>
              <button
                type="button"
                className={`${s.btn} ${s.btnDanger}`}
                onClick={() => {
                  if (!confirm || !cur) return
                  /* 确认框里直走写路径 —— 这里的人已经看过「静默漏洞」那段话了，
                     再过一遍入口闸只会把弹窗打回给自己（循环） */
                  if (confirm === 'archive') {
                    void applyVis(cur.id, 'archiveOnly')
                  } else {
                    void doDelete(cur.id)
                  }
                  setConfirm(null)
                }}
              >
                {confirm === 'delete' ? '删除' : '设为仅归档'}
              </button>
            </>
          )
        }
      >
        {confirm === 'delete' && !usageReady ? (
          <p className={s.note} style={{ margin: 0 }}>
            正在反查谁在用它……
          </p>
        ) : confirm === 'delete' && inUse ? (
          <div className={s.warn}>
            <div className={s.warnTitle}>还有地方在用，不能删</div>
            <div className={s.warnDetail}>{words.disabled.deleteAssetInUse}</div>
            <div className={s.chips}>
              {usage?.bundles.map((b) => (
                <span key={b} className={s.chip}>
                  套餐 {b}
                </span>
              ))}
              {usage?.machines.map((m) => (
                <span key={m} className={s.chip}>
                  机型 {m}
                </span>
              ))}
            </div>
            {/* 闭环的最后一环：不光说「不能删」，还给出去哪解除的路 */}
            {usage && usage.bundles.length > 0 && (
              <div className={s.bar} style={{ marginBottom: 0 }}>
                <button
                  type="button"
                  className={s.btn}
                  onClick={() => {
                    setConfirm(null)
                    onGoto('bundles', { machineId: null, uid: usage.bundles[0], key: null })
                  }}
                >
                  去套餐页，把文件从 {usage.bundles[0]} 移出
                </button>
              </div>
            )}
            {usage && usage.machines.length > 0 && (
              <p className={s.note} style={{ margin: 0 }}>
                机型引用在机型文件的 image / icon 字段上 —— 去机型与版本页能改到它。
              </p>
            )}
          </div>
        ) : (
          <p className={s.note} style={{ margin: 0 }}>
            {confirm === 'archive'
              ? '归档后客户端看不到它，但套餐还在用它。'
              : '删除只去登记，文件还在资产目录，发布不再带上它。'}
          </p>
        )}
      </ModalC14>
      <AssetGroupAssignModal
        open={assignOpen}
        count={selectedCount}
        groups={list?.groups ?? []}
        onClose={() => setAssignOpen(false)}
        onSubmit={submitAssign}
      />
      {dragOver && (
        <div className={v.dropMask} aria-hidden>
          <div className={v.dropBox}>
            <strong>松手放进「待使用」</strong>
            <span>
              原样复制进 guides/source/，保持原文件名与原字节；只收 png / jpg / jpeg / webp
            </span>
          </div>
        </div>
      )}
      {rail.handle}
    </div>
  )
}
