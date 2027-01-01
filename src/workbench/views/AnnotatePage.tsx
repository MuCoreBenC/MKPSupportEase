/*
 * 标注台（2026-10-16，作者提的）—— 在图上**自己拖框**。
 *
 * # 为什么有这一页（作者的话）
 *
 * 「你要不做一个小工具吧，在工作台里面……然后让我可以去自己拖动框框。然后就是要有那种
 *   图层的感觉啊……就做成像你这样子，有一有二的，在左上角。」
 *
 * 图片引导那两张截图（`presets/assets/guides/`）上的框，此前是我拿网格量出来的一串
 * 百分比 —— 量偏一次就得再来一轮（实测就偏了：框落在了下拉下面那一行）。这一页把
 * 「量」变成「拖」：图按原尺寸摆上来、每 50px 一条网格、框直接拖/拉/改数，
 * 导出就是 `openWithGuide.ts` 里那两行 `marks`。
 *
 * # 三条与客户端对齐的规矩
 *
 * 1. **标注是百分比**（`GuideMark.at`，相对整张图）；这一页里存、算、导出都按它走，
 *    面板上另给一份 px 读数（整数，方便对着截图报数）。
 * 2. **浅 / 深两张共用一份**：框只跟"图上的位置"有关 —— 所以切图不切框；
 *    两张必须同尺寸同裁切（不同裁切的话换图就会飘，切过去时给一句提醒）。
 * 3. **画出来的样子就是客户端的样子**：2px 强调色 + 圆角 8 + 左上角编号圆点
 *    （与 `GuideImage.module.css` 的 `.mark` / `.badge` 同值）；「客户视角」按钮把图
 *    缩到客户端那个宽度（`.frame` = 314px）—— 所见即所得。
 *
 * # 存哪儿：**源稿进仓库**（2026-10-16 作者改的口径）
 *
 * > 「那个过程就是标注的那个过程，那个源文件吧，就像 PS 里面的那种源文件呢，可以再次编辑的
 * >   那一种……而且我希望它是**随着这个项目仓库**的，而不是说到我本地的。这样，我换了设备
 * >   也可以继续编辑生成新的图片」
 *
 * ⇒ **能再编辑的那一份住在图旁边**：`presets/assets/<同类目录>/<对>.anno.json`
 *   （见 Rust 侧 `workbench/app/annotation.rs` 的头注；发布时**排除**，客户端看不见它）。
 *   进页读、`写入仓库` 写（`wb_anno_read` / `wb_anno_write`）。
 *
 * localStorage（`mkp.wb.annotate`）**退成"没写进仓库的暂存"**：编辑时随手存一份（掉电不丢），
 * 保存成功后清掉。打开时若本机那份比仓库那份**新**（或仓库还没有），面板上会挑明
 * 「用本机那份 / 丢掉它」——两条路都不猜、不静默覆盖。
 *
 * ★ 这个文件只给**工作台**用；客户端读的是 `openWithGuide.ts` 里导出的 `marks`
 *   （点「复制 TS」贴回去，两边一起看）。
 *
 * # 可复用的那几样（都从 `ZoneEditorModal` 学的）
 *
 * 指针拖动 = `pointerdown` 记起点快照 + `setPointerCapture`，`pointermove` 只算增量；
 * 「第一次真动」才把起点压进撤销栈（防一次点击留一条空撤销）；键盘也能干（方向键挪、
 * Delete 删、⌘Z / ⇧⌘Z）。
 */

import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'
import type { CSSProperties } from 'react'

import {
  assetUrl,
  isAppError,
  wb,
  type AnnoDoc,
  type AnnoLabelPos,
  type AnnoStyle,
  type AnnoPoolEntry,
  type AssetView,
  type GroupView,
  type Tutorial,
} from '../api'
import { annotateBus } from '../annotateBus'
import { assetsBus } from '../assetsBus'
import { tutorialsBus } from '../tutorialsBus'
import { tierRank } from '../guideTier'
import { toasts } from '../c14/toast'
import c from '../c14.module.css'
import { usePageActions } from '../pageActions'
/* 箭头一律是客户端那一颗形状（`shell/icons` 的 chevronDown + `ui` 的两个转向类），
   工作台不再自己排「▸」字形 —— 字形转 90° 会被字体度量拉一下 */
import Icon from '../../app/shell/icons'
import ui from '../../app/ui/ui.module.css'
import ModalC14 from '../c14/ModalC14'
import SelectField from '../c14/field/SelectField'
import GroupManagerModal from './GroupManagerModal'
import AnnoPoolModal from './AnnoPoolModal'
import TutorialCopyModal, { type CopyTarget } from './TutorialCopyModal'
import ImageZoom from '../components/ImageZoom'
import s from './AnnotatePage.module.css'

/** 网格步长：作者量坐标时用的就是「每 50px 一条线」 */
const GRID = 50
/** 客户端里那张图的显示宽度（`GuideImage.module.css` 的 `.shot` 的 `max-width`）—— 下面那个参考比例按它算 */
const CLIENT_W = 314

/**
 * 成品图的**参考显示比例** = 客户端把这张图显示多大（`CLIENT_W / 图宽`）。
 *
 * 成品图上的框 / 编号就按**这个比例**定尺寸（图上 = `屏幕尺寸 / 参考比例` 像素）——
 * 客户端按 314px 显示它时，框正好是设计那 2px。见 `render.rs` 的 `render_webp`。
 *
 * ★★★ **与当前缩放无关**：同一份标注，不管在哪个视角按「保存」/「生成预览」，烧出来
 * 一模一样（旧写法把"当次缩放"传下去 ⇒ 42% 保存的成品图拿到 51% 看就粗一大截 —— 那正是
 * 作者 2026-10-16 点名的「客户视角明显和在看效果差很远」）。
 *
 * ★ 画布上那份框也按它对齐（见 `.board` 的 `--zoom-k`）：于是画布在任何缩放下看到的
 * 都是"成品图被放大后的像素"，两边零差别。
 */
const refScale = (imgW: number) => (imgW > 0 ? CLIENT_W / imgW : 1)
/** 框的最小边长（图的原生 px）：拖成 0 宽就再也抓不住了 */
const MIN_SIDE = 4
/** 撤销栈上限（与禁区编辑器同一档） */
const HIST_MAX = 49
const STORE_KEY = 'mkp.wb.annotate'
const CIRCLED = '①②③④⑤⑥⑦⑧⑨⑩⑪⑫⑬⑭⑮⑯⑰⑱⑲⑳'.split('')

type Zoom = 'fit' | number
/** 拖的是哪条边（'' = 整框平移）。`new` 那个阶段按 `se` 走 */
type Edge = '' | 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw'

/** 一个框。`at` 是**百分比**（与 `GuideMark.at` 同形）—— 存、算、导出都是它 */
interface Mark {
  /** 界面用的一次性 id（不进源稿 —— 源稿靠 `step` 认） */
  id: string
  /**
   * 框上那颗编号（1..99，同一份源稿里不许重）。
   *
   * 2026-11-30 起**不再按列表顺序推**：一页图上的框不一定从 1 开始（教程第三页的框
   * 就该写 3），同页也可能只圈第 2 步 ⇒ 序号是**填的**，不是数出来的。
   */
  step: number
  at: { left: number; top: number; width: number; height: number }
  /** 给自己看的名字：**只进导出的注释**，不进契约 */
  note: string
  /** 烧进成品图的框文字（贴在编号右边；空 = 只有编号） */
  label: string
  /** 图层里关掉的那一格：不画在图上，但留着 */
  off: boolean
  /** 画出来什么样（缺省 = 站点缺省：圆角 8 / 线宽 2 / 编号圆点 18）；**随源稿一起存** */
  style?: AnnoStyle
}

/** 图上独立的一段文字（不绑框；左上角百分比定位，可换行） */
interface TextMark {
  /** 界面用的一次性 id（不进源稿） */
  id: string
  text: string
  at: { left: number; top: number }
  /** 字号（屏幕 px）；缺省 16 */
  size?: number
}

/** 撤销栈 / commit 用的一张快照（框 + 独立文字） */
interface Snap {
  marks: Mark[]
  texts: TextMark[]
}

interface Source {
  /** 存 localStorage 的键（资产 id / `file:<名字>`） */
  key: string
  /**
   * 它归在哪个分组（**台账 `[[groups]]` 的组 id**，后端算好发过来）。
   * 只用于选图里怎么摆 —— 标注与草稿都按图自己算，与它无关
   */
  groupId: string | null
  /** 组名（界面显示"套装"用）；没进组 = null */
  groupName: string | null
  label: string
  /** 图相对**资产源根**的那一段（`presets/assets/<path>`），底下那行小字用它 */
  path: string
  url: string
  /**
   * **成品图**的地址（台账那条 `path`，框已烧进像素）。「客户视角」用它 ——
   * 平时标注台显示的是**原图**（`url`，见后端 `annotation::source_image_rel_of`），
   * 只有切到客户视角才看成品。`null` = 这条没有成品（还没渲过 / 不是引导图）。
   */
  renderedUrl: string | null
  /**
   * 这一条读的是哪份**原图**（`guides/source/x.png`，后端 `annoRead` 算的落点）。
   *
   * 面板顶上要把它写出来（2026-11-30 作者：「也知道哪个图的原图」）。
   * `undefined` = 还没读 / 本地文件（没有台账同伙）。
   */
  sourcePath?: string
  /** 原生尺寸；图还没 load 出来时是 0 */
  w: number
  h: number
}

interface Saved {
  marks: Mark[]
  /** 独立文字（旧草稿没有这一格 ⇒ 空） */
  texts?: TextMark[]
  zoom: Zoom
  grid: boolean
  snap: boolean
  /** 存这份草稿时那张图的原生尺寸 —— 换图进来对一下，不一样就提醒（框是百分比，会飘） */
  size?: { w: number; h: number }
  /** 这份暂存是什么时候落的（毫秒）—— 与仓库那份的 `updatedAt` 比"谁后"，见 `conflict` */
  savedAt: number
}

/** 读回来的仓库那份（`path` 是它在资产根里的落点，面板上要显示） */
interface RepoStamp {
  path: string
  doc: AnnoDoc | null
}

interface Drag {
  mode: 'move' | 'resize' | 'new'
  id: string
  edge: Edge
  /** 按下时的 client 坐标 */
  cx: number
  cy: number
  /** 按下前那一份（第一次真动时进撤销栈） */
  before: Snap
  /** 那一框按下时的样子 */
  orig: Mark
  pushed: boolean
  /**
   * 画新框专用：这一框**落笔了没**（进了 `marks` 没）。
   * 空白处按下时 `false` —— 拖过阈值才置 `true` 并把框塞进 `marks`；
   * 没动就抬手 = 一次点击（点空白收编辑区），**不留下 1×1 的小框**。
   */
  created?: boolean
}

/** 拖一条独立文字（只改它的左上角百分比位置） */
interface TextDrag {
  id: string
  cx: number
  cy: number
  before: Snap
  orig: TextMark
  pushed: boolean
}

/**
 * **一张图一份草稿** —— 2026-12-06 作者：「建了组也可以自己用自己的呀」。
 *
 * 所以这一页的一切按**这张图**走：`src.key` 是本机暂存的键、后端按它算源稿落点
 * （`<图所在目录>/<它自己的干名>.anno.json`）、渲成品图也只渲它自己。
 * 台账里的 `[[groups]]` 只决定选图里怎么摆、谁先谁后，不参与标注归属。
 */

/**
 * 旧口径的兜底：把 id 里 `light` / `dark`（或「浅色」「深色」）抹成通配。
 *
 * ★ 只有**没进任何组**的图才走它（`guide-open-with-*` 现在都在 `open-with` 组里，
 * 不走这条了）。留着是为了"没建组的图也能按老习惯配上对"。
 */
const pairOf = (key: string) => key.replace(/(light|dark|浅色|深色)/gi, '·')

/*
 * **档位**：一组里按深色 / 浅色分档，档内再数序号（2026-12-06 作者：
 * 「你要按照深色，浅色，序号分，这样就不会把深色浅色拍成 1234 这种」）。
 *
 * 判据在 `guideTier` 那一处 —— 管理分组里的分档走的是同一条（`role` 带平台后缀也认）。
 */

const uid = () => `m${Math.random().toString(36).slice(2, 8)}`

/** 成品图该叫什么（`guides/open-with-light.png` ⇒ `open-with-light.rendered.webp`）——
 *  用来在「生成预览」回的那几张里挑出"当前这张资产"对应的那张。 */
const renderedNameOf = (assetPath: string) =>
  `${(assetPath.split('/').pop() ?? '').replace(/\.[^.]+$/, '')}.rendered.webp`

/** base64 → Blob（预览那张 webp；IPC 只能传 JSON，所以字节走 base64 回来） */
function b64ToBlob(b64: string, type: string): Blob {
  const bin = atob(b64)
  const buf = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i += 1) buf[i] = bin.charCodeAt(i)
  return new Blob([buf], { type })
}
const round1 = (v: number) => Math.round(v * 10) / 10
const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi)

/** 百分比 → 图的原生 px */
const pxOf = (m: Mark, w: number, h: number) => ({
  x: (m.at.left / 100) * w,
  y: (m.at.top / 100) * h,
  w: (m.at.width / 100) * w,
  h: (m.at.height / 100) * h,
})

/** 图的原生 px → 百分比。**小数一位都不丢**（导出时才 round1，拖动全程不累积误差） */
const atOf = (x: number, y: number, w: number, h: number, imgW: number, imgH: number): Mark['at'] => ({
  left: (x / imgW) * 100,
  top: (y / imgH) * 100,
  width: (w / imgW) * 100,
  height: (h / imgH) * 100,
})

/* ---------- localStorage（与 `useSplitWidth` 同一条规矩：坏值当没有） ---------- */

function readStore(): Record<string, Saved> {
  try {
    const raw = localStorage.getItem(STORE_KEY)
    const o: unknown = raw ? JSON.parse(raw) : null
    return o !== null && typeof o === 'object' ? (o as Record<string, Saved>) : {}
  } catch {
    return {}
  }
}

function writeStore(key: string, v: Saved) {
  try {
    localStorage.setItem(STORE_KEY, JSON.stringify({ ...readStore(), [key]: v }))
  } catch {
    /* 隐私模式 / 配额满：记不住不算错误 */
  }
}

/** 这一份进仓库了 ⇒ 本机暂存就没用了（留着只会制造"谁跟谁"的疑问） */
function clearStore(key: string) {
  try {
    const all = readStore()
    delete all[key]
    localStorage.setItem(STORE_KEY, JSON.stringify(all))
  } catch {
    /* 同上 */
  }
}

/* ---------- 源稿 ⇄ 这一页的界面态 ---------- */

/** 源稿里的一条 → 界面上的一个框（补上界面用的一次性 id 与"显不显示"） */
const markOf = (m: AnnoDoc['marks'][number]): Mark => ({
  id: uid(),
  step: m.step,
  at: { ...m.at },
  note: m.note ?? '',
  label: m.label ?? '',
  off: false,
  ...(m.style === undefined ? {} : { style: { ...m.style } }),
})

/** 源稿里的一条独立文字 → 界面态 */
const textOf = (t: NonNullable<AnnoDoc['texts']>[number]): TextMark => ({
  id: uid(),
  text: t.text,
  at: { ...t.at },
  ...(t.size === undefined ? {} : { size: t.size }),
})

/** 1..99 里第一个没被占的序号（用满了就顶在 99 —— 后端也会拒） */
const nextStep = (marks: Mark[]): number => {
  const used = new Set(marks.map((m) => m.step))
  for (let s = 1; s <= 99; s++) if (!used.has(s)) return s
  return 99
}

/**
 * 老草稿补序号（2026-11-30 之前 `step` 是按列表顺序推的，暂存里没这一格）。
 * 缺的 / 越界的 / 重号的都换成第一个空位；合法的一个不碰。
 */
const withSteps = (marks: Mark[]): Mark[] => {
  const used = new Set<number>()
  const out: Mark[] = []
  for (const m of marks) {
    let step = Number.isFinite(m.step) ? Math.round(m.step) : 0
    if (step < 1 || step > 99 || used.has(step)) step = nextStep(out)
    used.add(step)
    out.push(step === m.step ? m : { ...m, step })
  }
  return out
}

/** 界面上的框 → 源稿的一条（`step` 就是框上那颗编号，不再按次序重排） */
const annoMarkOf = (m: Mark): AnnoDoc['marks'][number] => {
  const style = m.style
  const hasStyle =
    style !== undefined &&
    (style.radius !== undefined ||
      style.stroke !== undefined ||
      style.badge !== undefined ||
      style.labelSize !== undefined ||
      style.labelPos !== undefined)
  return {
    step: m.step,
    at: {
      left: round1(m.at.left),
      top: round1(m.at.top),
      width: round1(m.at.width),
      height: round1(m.at.height),
    },
    ...(m.note.trim() === '' ? {} : { note: m.note.trim() }),
    ...(m.label.trim() === '' ? {} : { label: m.label.trim() }),
    ...(hasStyle ? { style } : {}),
  }
}

/** 界面上的独立文字 → 源稿的一条 */
const annoTextOf = (t: TextMark): NonNullable<AnnoDoc['texts']>[number] => ({
  text: t.text,
  at: { left: round1(t.at.left), top: round1(t.at.top) },
  ...(t.size === undefined ? {} : { size: t.size }),
})

/** 台账的一条图 → 这一页认的那份 `Source`（换图的两条入口共用：首屏 / 选择框） */
const sourceOf = (a: AssetView): Source => ({
  key: a.id,
  groupId: a.groupId,
  groupName: a.groupName,
  label: a.display,
  path: a.path,
  url: assetUrl(a.url),
  renderedUrl: assetUrl(a.url),
  w: 0,
  h: 0,
})

/**
 * 界面态 → 一份标注（`updatedAt` 留空：真值由后端盖章，前端不造时间）。
 *
 * `assetIds` **只有这一张**：保存永远只挂当前这张图；被多张共用的那份由后端
 * **另存一份新的**（改动即新份），原来那份不动。`id` / `name` 交给后端裁决
 * （有当前那份就跟它、没有就开一份新的）。
 */
const docOf = (
  marks: Mark[],
  texts: TextMark[],
  src: Source,
  cur: AnnoDoc | null,
): AnnoDoc => ({
  annoSchema: 2,
  id: cur?.id ?? '',
  name: cur?.name ?? '',
  assetIds: [src.key],
  size: { w: src.w, h: src.h },
  marks: marks.map(annoMarkOf),
  ...(texts.length === 0 ? {} : { texts: texts.map(annoTextOf) }),
  updatedAt: '',
})

/** 只在"框/文字变了没"这个意义上做比较（尺寸/路径随换图变，那些不算改动） */
const contentSig = (marks: Mark[], texts: TextMark[]) =>
  JSON.stringify([marks.map(annoMarkOf), texts.map(annoTextOf)])

/* ---------- 导出 / 导入 ---------- */

const jsonOf = (marks: Mark[], texts: TextMark[]) =>
  JSON.stringify(
    { marks: marks.map(annoMarkOf), texts: texts.map(annoTextOf) },
    null,
    2,
  )

/** 贴回 `openWithGuide.ts` 的那一段（`style` 只在真的设过时才写出来） */
const tsOf = (marks: Mark[]) =>
  [
    'marks: [',
    ...marks.map((m) => {
      const row = annoMarkOf(m)
      const note = row.note === undefined ? '' : ` ${row.note}`
      const style =
        row.style === undefined
          ? ''
          : `, style: { ${Object.entries(row.style)
              .map(([k, v]) => `${k}: ${String(v)}`)
              .join(', ')} }`
      return (
        `  /* ${CIRCLED[row.step - 1] ?? `#${row.step}`}${note} */\n` +
        `  { step: ${row.step}, at: { left: ${row.at.left}, top: ${row.at.top}, ` +
        `width: ${row.at.width}, height: ${row.at.height} }${style} },`
      )
    }),
    '],',
  ].join('\n')

/**
 * 解析导出的 JSON。
 * - 新形状：`{ marks: [...], texts: [...] }`
 * - 老形状（仍认）：只给框数组 `[...]`，也认"只有 at 四个数"的写法 `[{left,top,width,height}]`
 */
function parseContent(text: string): { marks: Mark[]; texts: TextMark[] } {
  const raw: unknown = JSON.parse(text)
  const obj =
    raw !== null && typeof raw === 'object' && !Array.isArray(raw)
      ? (raw as Record<string, unknown>)
      : null
  const rawMarks = obj !== null ? (obj.marks ?? []) : raw
  if (!Array.isArray(rawMarks)) throw new Error('要一个数组或 { marks, texts }（导出的那份 JSON 就行）')
  const numOf = (what: string, i: number) => (v: unknown): number => {
    const n = typeof v === 'string' ? Number(v) : v
    if (typeof n !== 'number' || !Number.isFinite(n)) throw new Error(`第 ${i + 1} ${what}的坐标读不出来`)
    return n
  }
  const masks = rawMarks.map((row, i) => {
    const o = (row ?? {}) as Record<string, unknown>
    const at = (typeof o.at === 'object' && o.at !== null ? o.at : o) as Record<string, unknown>
    const num = numOf('个框', i)
    /* 备注 / 标签与样式认多少算多少（导出的那一份带着它们，贴回来要能接着编） */
    const style: AnnoStyle = {}
    const rawStyle = (typeof o.style === 'object' && o.style !== null ? o.style : {}) as Record<
      string,
      unknown
    >
    for (const k of ['radius', 'stroke', 'badge', 'labelSize'] as const) {
      const v = rawStyle[k]
      if (typeof v === 'number' && Number.isFinite(v)) style[k] = v
    }
    if (
      rawStyle.labelPos === 'top' ||
      rawStyle.labelPos === 'right' ||
      rawStyle.labelPos === 'bottom' ||
      rawStyle.labelPos === 'left'
    ) {
      style.labelPos = rawStyle.labelPos
    }
    /* 序号照贴进来的那份；没有这一格（老 JSON / 手写数组）就按次序补 */
    const step =
      typeof o.step === 'number' && Number.isFinite(o.step) ? Math.round(o.step) : i + 1
    return {
      id: uid(),
      step,
      at: { left: num(at.left), top: num(at.top), width: num(at.width), height: num(at.height) },
      note: typeof o.note === 'string' ? o.note : '',
      label: typeof o.label === 'string' ? o.label : '',
      off: false,
      ...(Object.keys(style).length === 0 ? {} : { style }),
    }
  })
  const rawTexts = obj !== null ? obj.texts ?? [] : []
  if (!Array.isArray(rawTexts)) throw new Error('texts 要是一个数组')
  const texts = rawTexts.map((row, i) => {
    const o = (row ?? {}) as Record<string, unknown>
    const atObj = (typeof o.at === 'object' && o.at !== null ? o.at : {}) as Record<string, unknown>
    const num = numOf('条文字', i)
    const size = typeof o.size === 'number' && Number.isFinite(o.size) ? o.size : undefined
    return {
      id: uid(),
      text: typeof o.text === 'string' ? o.text : '',
      at: { left: num(atObj.left), top: num(atObj.top) },
      ...(size === undefined ? {} : { size }),
    }
  })
  return { marks: withSteps(masks), texts }
}

/** 写剪贴板走 Rust（`wb.copyText` → `ipc::copy_text`）：webview 那套要看用户手势 */
async function copyText(text: string): Promise<boolean> {
  try {
    await wb.copyText(text)
    return true
  } catch {
    return false
  }
}

const errText = (e: unknown) => (isAppError(e) ? `${e.message}${e.detail ? ` —— ${e.detail}` : ''}` : String(e))

const K_LABEL: Record<'left' | 'top' | 'width' | 'height', string> = {
  left: 'X',
  top: 'Y',
  width: '宽',
  height: '高',
}
const K_KEYS = ['left', 'top', 'width', 'height'] as const

/** 「框的样子」那四格：变量名与缺省值**与客户端逐字一致**（见 `.module.css` 头注） */
const STYLE_KEYS = [
  { key: 'radius', label: '圆角', def: 8 },
  { key: 'stroke', label: '线宽', def: 2 },
  { key: 'badge', label: '编号大小', def: 18 },
  { key: 'labelSize', label: '框文字大小', def: 8.5 },
] as const

type StyleKey = (typeof STYLE_KEYS)[number]['key']

/** 一套完整的框样式（缺省的项也补齐）：样式配置按它存、比、套用 */
type FullStyle = { [K in StyleKey]: number } & { labelPos: AnnoLabelPos }

/** 框旁文字位置的缺省（与源稿 `labelPos` 缺省一致） */
const STYLE_DEFAULT_LABEL_POS: AnnoLabelPos = 'top'
/** 样式值上限（px，与后端校验同一条边界） */
const STYLE_MAX = 400

/** 框的生效样式：没设的项补上站点缺省 */
function fullStyleOf(style: AnnoStyle | undefined): FullStyle {
  const out = { labelPos: style?.labelPos ?? STYLE_DEFAULT_LABEL_POS } as FullStyle
  for (const { key, def } of STYLE_KEYS) out[key] = style?.[key] ?? def
  return out
}

const DEFAULT_FULL_STYLE = fullStyleOf(undefined)

/** 完整样式 → 源稿里的 `style`（只写与缺省不同的项；全都缺省 = 不带 style） */
function compactStyle(full: FullStyle): AnnoStyle | undefined {
  const out: AnnoStyle = {}
  for (const { key, def } of STYLE_KEYS) {
    if (full[key] !== def) out[key] = full[key]
  }
  if (full.labelPos !== STYLE_DEFAULT_LABEL_POS) out.labelPos = full.labelPos
  return Object.keys(out).length === 0 ? undefined : out
}

const sameFullStyle = (a: FullStyle, b: FullStyle) =>
  a.radius === b.radius &&
  a.stroke === b.stroke &&
  a.badge === b.badge &&
  a.labelSize === b.labelSize &&
  a.labelPos === b.labelPos

/** 配置下拉里那行摘要：圆角 / 线宽 / 编号大小 / 框文字大小 */
const styleNote = (s: FullStyle) => `${s.radius} / ${s.stroke} / ${s.badge} / ${s.labelSize}`

/* ---------- 样式配置（本机存几套；选中即套给当前框，新框也沿用） ---------- */

const STYLE_STORE_KEY = 'mkp.wb.annotateStyles'
/** 配置名的长度上限 */
const STYLE_NAME_MAX = 24

interface StylePreset {
  id: string
  name: string
  style: FullStyle
}

interface StyleBook {
  presets: StylePreset[]
  /** 新画的框默认用哪一份；`null` = 站点缺省 */
  activeId: string | null
}

const isStyleNum = (v: unknown): v is number =>
  typeof v === 'number' && Number.isFinite(v) && v > 0 && v <= STYLE_MAX

const isLabelPos = (v: unknown): v is AnnoLabelPos =>
  v === 'top' || v === 'right' || v === 'bottom' || v === 'left'

/** 读本机那几套样式配置（坏值当没有，与 `readStore` 同一条规矩） */
function readStyleBook(): StyleBook {
  try {
    const raw = localStorage.getItem(STYLE_STORE_KEY)
    const o: unknown = raw ? JSON.parse(raw) : null
    if (o === null || typeof o !== 'object') return { presets: [], activeId: null }
    const rec = o as Record<string, unknown>
    const presets: StylePreset[] = []
    const used = new Set<string>()
    if (Array.isArray(rec.presets)) {
      for (const row of rec.presets) {
        if (row === null || typeof row !== 'object') continue
        const p = row as Record<string, unknown>
        const id = typeof p.id === 'string' ? p.id.trim() : ''
        const name = typeof p.name === 'string' ? p.name.trim() : ''
        if (id === '' || name === '' || used.has(id)) continue
        const rawStyle = (p.style !== null && typeof p.style === 'object' ? p.style : {}) as Record<
          string,
          unknown
        >
        const style = {} as FullStyle
        let ok = true
        for (const { key } of STYLE_KEYS) {
          const v = rawStyle[key]
          if (!isStyleNum(v)) {
            ok = false
            break
          }
          style[key] = v
        }
        if (!ok || !isLabelPos(rawStyle.labelPos)) continue
        style.labelPos = rawStyle.labelPos
        used.add(id)
        presets.push({ id, name, style })
      }
    }
    const activeId =
      typeof rec.activeId === 'string' && presets.some((p) => p.id === rec.activeId)
        ? rec.activeId
        : null
    return { presets, activeId }
  } catch {
    return { presets: [], activeId: null }
  }
}

function writeStyleBook(book: StyleBook) {
  try {
    localStorage.setItem(STYLE_STORE_KEY, JSON.stringify(book))
  } catch {
    /* 隐私模式 / 配额满：记不住不算错误 */
  }
}

/** 一个框的样式 → CSS 变量（缺省的就不写，交给 CSS 里的 `var(…, 默认)`） */
function styleVars(style: AnnoStyle | undefined): CSSProperties {
  if (style === undefined) return {}
  const v: Record<string, string> = {}
  if (style.radius !== undefined) v['--mark-radius'] = `${style.radius}px`
  if (style.stroke !== undefined) v['--mark-stroke'] = `${style.stroke}px`
  if (style.badge !== undefined) v['--badge-size'] = `${style.badge}px`
  if (style.labelSize !== undefined) v['--label-size'] = `${style.labelSize}px`
  return v as CSSProperties
}

/*
 * 数字格的两条共用件（2026-10-16 作者：「我希望这个数字在左侧，我的那个光标也是在那个数字的
 * 右侧，这样方便我去删除呀、更改呀」）——
 *
 * 1. `onNumKeyDown`：**Enter 提交**（模糊 = 触发 onBlur 那条提交），并把按键**止在这里** ——
 *    这是第二道闸：即便页根那道来路判定哪天被绕开，数字格里的退格 / 删除也绝不会冒上去删框。
 * 2. `onNumFocus`：点进来就把光标**送到末尾**（数字靠左、光标在数字右侧）——
 *    `type=number` 在部分 WebView 上不支持 `setSelectionRange`，所以失败就退化成"全选"，
 *    效果一样是"进来直接能改"。
 */
const onNumKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
  e.stopPropagation()
  if (e.key === 'Enter') e.currentTarget.blur()
}
const onNumFocus = (e: React.FocusEvent<HTMLInputElement>) => {
  const el = e.currentTarget
  const n = el.value.length
  try {
    el.setSelectionRange(n, n)
  } catch {
    el.select()
  }
}

export default function AnnotatePage() {
  /**
   * 资产库「去标注台」那一跳（2026-11-30）。
   *
   * ★ 走总线而不是 props：外壳把每页节点**缓存住**，切回来的常驻页拿的还是第一次
   *   那副 props（实测：点了没换图）。`nonce` 变了才重新落地 —— 同一条连点两次也要
   *   能切回来；页面**不重挂**（手里的框、缩放都还在）。
   */
  const jump = useSyncExternalStore(annotateBus.subscribe, annotateBus.get)
  const [assets, setAssets] = useState<AssetView[] | null>(null)
  /** 台账里的分组登记（顺序就是序号 —— 选图按这个顺序摆） */
  const [groupList, setGroupList] = useState<GroupView[]>([])
  const [src, setSrc] = useState<Source | null>(null)
  const [marks, setMarks] = useState<Mark[]>([])
  const [texts, setTexts] = useState<TextMark[]>([])
  const [sel, setSel] = useState<string | null>(null)
  const [selText, setSelText] = useState<string | null>(null)
  /** 序号填重了 / 越界时把它 +1 —— 输入框的 key 跟着变，打回去显示真值（见 `setStep`） */
  const [stepBump, setStepBump] = useState(0)
  const [zoom, setZoom] = useState<Zoom>('fit')
  const [grid, setGrid] = useState(true)
  const [snap, setSnap] = useState(false)
  /**
   * **视图档位**（2026-10-16 第二版）：`编辑 | 看效果 | 客户视角` —— **互斥的三档**，
   * 由工具栏那个切换器切（作者：「把在看效果和客户视角加一个切换器，我加切换器这个
   * 它的其他的都不变了」）。
   *
   * ★★★ 切档**只换显示内容**，绝不动 `zoom` / 位置 / 尺寸 —— 两档之间来回切时画面几何
   * 完全不变，才比得出"我画的框"与"烧进去的框"差在哪。旧写法是两颗**独立**的开关，
   * 而且进客户视角会强行 `setZoom(CLIENT_W / src.w)` ⇒ 一切大小就跳（作者点名的病）。
   *
   * - `edit`    = 原图 + 前端画的框（可拖）+ 网格 + 手柄
   * - `preview` = 原图 + 前端画的框（藏网格与手柄，只看画上去什么效果）
   * - `client`  = **成品图**（框已烧进像素，前端**不再叠画**）
   * - `none`    = **什么都不叠**：只看那张原图（作者 2026-10-17：「我可以再一次点击，
   *   就是那种反选的效果，就是什么都没有选、什么效果都没有，看原本的图片」）——
   *   拿它跟上面两档对着看，一眼比出"框画上去 / 烧进去 / 不画"三种样子。
   *
   * ★ **再点一次当前那一档 = 反选到 `none`**（切换器里那三颗的 onClick 就是这条）。
   */
  const [view, setView] = useState<'edit' | 'preview' | 'client' | 'none'>('edit')
  /* 下面那一大段老逻辑照旧读这几个布尔 —— 它们只是这一个档位的切片 */
  const preview = view === 'preview'
  const clientView = view === 'client'
  /** 画不画前端那些框（`none` = 一个都不画；`client` 也别画，成品图里已经烧进去了） */
  const showMarks = view === 'edit' || view === 'preview'
  /**
   * 成品图的**破缓存戳**（2026-10-16 作者：「按了保存之后，看客户视角，结果发现还是两个框框」）。
   *
   * 成品图地址是固定的（`guides/x.rendered.webp`），每次保存都**覆盖同一个文件** ——
   * 浏览器 / webview 会拿**上一次**缓存的那张 ⇒ 看着像"保存没生效"。保存成功后 +1，
   * 拼成 `?v=<n>` 强制重取。
   */
  const [renderStamp, setRenderStamp] = useState(0)
  /** 「生成预览」烘图中的指示 */
  const [rendering, setRendering] = useState(false)
  /** 预览那张的 `blob:` URL（**临时的**：只在内存里，保存/换图就作废） */
  const [previewUrl, setPreviewUrl] = useState<string | null>(null)
  const previewUrlRef = useRef<string | null>(null)
  /*
   * ★★★ **看图缩放 / 平移 —— 四个档位共用这一套**（2026-10-17 作者：「我发现客户视图正常
   * 拖动缩放，其他的就不行……我希望三个用的同一套的，切换不改变位置，缩放」）。
   *
   * 所以它**不是**客户视角的东西，是画布自己的：transform 挂在**整块 `.board`** 上
   * （图 + 框 + 编号 + 网格 + 手柄全在里面 ⇒ 一起缩放/平移，跟 PS 里缩放画布一个意思），
   * 切档只换"叠什么"、**绝不复位**；只有**换图**才回到 100%。
   *
   * 手法**照搬 `components/ImageZoom.tsx`**（那套是修过"抖 / 闪 / 捏合不跟手"三个病之后
   * 的第二版）：`rAF` 每帧把内联 `transform` 写一次（CSS transition 期间每条滚轮都从头播
   * 一遍 ⇒ 抖，所以**不准有 transition**）；**以指针为不动点**。
   *
   * ★★★ **缩放全程不惊动 React**（2026-10-17 作者：「现在缩放很不流畅」）——
   *   病根有两条，都在"每帧 setState"上：
   *   ① 每帧 `setViewK/setViewOff` ⇒ 整页（几百个框 + 面板）重渲染一次；
   *   ② 那条挂监听的 effect 依赖里带着 `viewK/viewOff` ⇒ **每一帧都在摘挂一遍监听器**。
   *   ⇒ 真值只住 `viewRef`（**唯一源**），事件改它、`rAF` 直接写 DOM（`transform` 与
   *     `--view-k`）；**缩放进不了 React 状态**，一次重渲染都没有。
   */
  /** 看图缩放 / 平移的**唯一源**：`k` = 倍率、`x/y` = 平移（client px）。不进 React 状态 */
  const viewRef = useRef({ k: 1, x: 0, y: 0 })
  const viewRaf = useRef(0)
  /** 中键按压拖动那一趟（起点 + 起点那一刻的平移量）；`null` = 没在拖 */
  const viewPanRef = useRef<{ id: number; x: number; y: number; ox: number; oy: number } | null>(null)
  /** 同上，只为把光标换成"抓着"那一只（拖的过程中才变） */
  const [viewPan, setViewPan] = useState(false)
  const [cursor, setCursor] = useState<{ x: number; y: number } | null>(null)
  const [stageSize, setStageSize] = useState({ w: 0, h: 0 })
  const [past, setPast] = useState<Snap[]>([])
  const [future, setFuture] = useState<Snap[]>([])
  const [importOpen, setImportOpen] = useState(false)
  const [importText, setImportText] = useState('')
  /** 选图那一扇（带缩略图，按组摆） */
  const [pickerOpen, setPickerOpen] = useState(false)
  /** 从选图里直接开「管理分组」—— 一页里就能建组 / 拉图 / 排序号，不必先去资产库 */
  const [mgrOpen, setMgrOpen] = useState(false)
  /** 「管理分组」里点缩略图放大看的那一层 */
  const [zoomShot, setZoomShot] = useState<AssetView | null>(null)
  /** 标注池（2026-12-06）：一份标注可以给多张图用，改了这张就另存一份 */
  const [poolOpen, setPoolOpen] = useState(false)
  const [pool, setPool] = useState<AnnoPoolEntry[]>([])
  const [poolBusy, setPoolBusy] = useState(false)
  /** 图片教程（选图卡片上显示每页说明 + 对应步骤，并可就地编辑中文底稿） */
  const [tutorials, setTutorials] = useState<Tutorial[]>([])
  const [copyTarget, setCopyTarget] = useState<CopyTarget | null>(null)
  /** 「导出／导入（给开发用）」那一行展不展开（默认收起 —— 作者「我不理解，我不知道怎么用」） */
  const [ioOpen, setIoOpen] = useState(false)
  /** 样式配置：本机存几套，选中即套给当前框，新框也沿用（`activeId` = 新框默认） */
  const [styleBook, setStyleBook] = useState<StyleBook>(() => readStyleBook())
  /** 「存为配置」那一行展开着没 */
  const [styleSaveOpen, setStyleSaveOpen] = useState(false)
  const [styleName, setStyleName] = useState('')
  /** 删除配置要再点一次（防误删） */
  const [styleDelArmed, setStyleDelArmed] = useState(false)

  const [stageEl, setStageEl] = useState<HTMLDivElement | null>(null)
  const wrapRef = useRef<HTMLDivElement | null>(null)
  const boardRef = useRef<HTMLDivElement | null>(null)
  const fileRef = useRef<HTMLInputElement | null>(null)
  const objectUrlRef = useRef<string | null>(null)
  const dragRef = useRef<Drag | null>(null)
  const textDragRef = useRef<TextDrag | null>(null)
  const scaleRef = useRef(1)
  const snapRef = useRef(false)
  const sizeRef = useRef<{ w: number; h: number }>({ w: 0, h: 0 })
  /* 备注框：聚焦那一刻的框数组 —— 第一次真改前后各压一格，别让一个字一格（与拖动同一条"第一次真动才入栈"） */
  const noteBaseRef = useRef<Snap | null>(null)
  /* 框文字 / 独立文字输入框：与备注同一条"第一次真改才进撤销栈" */
  const labelBaseRef = useRef<Snap | null>(null)
  const textBaseRef = useRef<Snap | null>(null)
  /* "有改动没写进仓库"的最新快照 —— `pick`（换图）里要读它，但不想把它塞进 `pick` 的依赖里 */
  const dirtyRef = useRef(false)
  /* 当前这张图的最新快照 —— 同上（`pick` 要拿"上一张"跟"下一张"比是不是同一组） */
  const srcRef = useRef<Source | null>(null)

  /* ---- 看图缩放 / 平移：rAF 落笔 / 滚轮记账 / 换图才复位（手法同 ImageZoom.tsx） ---- */

  const viewApply = useCallback(() => {
    viewRaf.current = 0
    const v = viewRef.current
    const board = boardRef.current
    /*
     * ★ transform 挂在**整块画布**上（不是只挂图）：框 / 编号 / 网格 / 手柄都是它的孩子，
     *   一起缩放平移，才谈得上"四个档位同一套"。
     * ★ 连 `--view-k` 也一并写到 DOM 上（手柄 / 网格线要拿它除回去）—— 它要是在 React 的
     *   style 里，就得靠重渲染才更新，等于又把卡顿请回来。
     */
    if (board !== null) {
      board.style.transform = `translate(${v.x}px, ${v.y}px) scale(${v.k})`
      board.style.setProperty('--view-k', String(v.k))
    }
  }, [])

  const viewSchedule = useCallback(() => {
    if (viewRaf.current === 0) viewRaf.current = requestAnimationFrame(viewApply)
  }, [viewApply])

  /**
   * **把画面拉回中间**（2026-12-06 作者：「不小心把它拖出去了，就回不来了」）。
   *
   * 平移是独立的 `x/y`，缩放档（适应 / 100%）只管**布局尺寸**，两者互不相干 ——
   * 所以只改缩放档不会把人从画布外救回来。这颗按钮要两件事一起做：
   * 平移清零 + 清掉拖到一半的那一趟，再按 rAF 落笔（与滚轮 / 中键同一条账）。
   */
  const viewReset = useCallback(() => {
    viewRef.current = { k: 1, x: 0, y: 0 }
    viewPanRef.current = null
    setViewPan(false)
    viewSchedule()
  }, [viewSchedule])

  useEffect(() => () => cancelAnimationFrame(viewRaf.current), [])

  /*
   * **只有换图**才复位 100%（含抹掉上一轮的内联 transform）。
   * ★★★ **切档（编辑 ⇄ 看效果 ⇄ 客户视角 ⇄ 全不叠）不复位** —— 作者要的就是
   * 「切换不改变位置、缩放」：四档比的是"叠了什么"，几何必须一动不动才比得出来。
   */
  useEffect(() => {
    viewRef.current = { k: 1, x: 0, y: 0 }
    viewPanRef.current = null
    setViewPan(false)
    const board = boardRef.current
    if (board !== null) {
      board.style.transform = 'translate(0px, 0px) scale(1)'
      board.style.setProperty('--view-k', '1')
    }
  }, [src?.key])

  /* 滚轮 / 触控板捏合 / 双指滑 —— 挂整块画布（**四个档位通用**：指针在画布任何地方滚都缩放或平移） */
  useEffect(() => {
    const board = boardRef.current
    if (board === null) return
    /*
     * ★★★ **入口分流**（2026-10-17 作者：「触摸板还需要可以双指拖动，触摸板可以捏合缩放，
     *   鼠标可以中键按压拖动？」；同日又报「触摸板的缩放没了」）：
     *
     * - **捏合**：**WebKit（本仓库）走的是 `gesturestart / gesturechange / gestureend`**，
     *   `event.scale` 直接给手势倍率 —— 那条 `wheel + ctrlKey` 是 **Chrome 的话**！
     *   第一版"没带 ctrlKey 的 wheel 全拿去缩放"碰巧把捏合也盖住了；按 delta 分流之后
     *   捏合被当成两指滑 ⇒ 缩放失效（作者实锤）。⇒ 捏合**单独走 gesture 通道**，两条都接。
     * - **鼠标滚轮** ⇒ **缩放**：整档的整数大 delta（`|deltaY| ≥ 100`、`deltaX` 恒 0），
     *   或 `deltaMode !== 0`（按行滚的鼠标，如 Firefox）。
     * - **其余** = 触控板**两指滑** ⇒ **平移**：delta 小、常带小数、还常伴 `deltaX`。
     *   （浏览器没有"这是触控板还是鼠标"的字段，只能看 delta 形状 —— Figma 同款判据。）
     */
    /** 捏合那一趟：起点那一刻的 k / 平移 / 起始 scale，`gesturechange` 按比例折算 */
    let gesture: { k: number; scale: number } | null = null
    const clampK = (v: number) => Math.min(8, Math.max(0.5, v))
    /*
     * 以**指针为不动点**：`o' = d - r·(d - o)`，`d` = 指针相对**画布布局中心**的偏移。
     *
     * ★★ 这里的 `d` 必须用**没被 transform 影响过的那个中心**：transform 现在挂在 `.board`
     *    自己身上，`getBoundingClientRect()` 量回来的是**变换后**的盒子（中心 = 布局中心 + 平移、
     *    宽高 = 布局 × k）⇒ 先把平移减回去才是布局中心（`c = 视觉中心 - off`）。
     *    漏这一步 = 缩放时画面自己飘走（越缩越偏）。
     */
    const zoomAt = (next: number, cx: number, cy: number) => {
      const cur = viewRef.current
      const rect = board.getBoundingClientRect()
      const dx = cx - (rect.left + rect.width / 2 - cur.x)
      const dy = cy - (rect.top + rect.height / 2 - cur.y)
      const r = next / cur.k
      viewRef.current = { k: next, x: dx - r * (dx - cur.x), y: dy - r * (dy - cur.y) }
      viewSchedule()
    }
    /* ---- WebKit 捏合（gesture 通道）---- */
    const onGestureStart = (ev: Event) => {
      ev.preventDefault()
      const g = ev as unknown as { scale: number; clientX: number; clientY: number }
      gesture = { k: viewRef.current.k, scale: g.scale || 1 }
      zoomAt(viewRef.current.k, g.clientX, g.clientY)
    }
    const onGestureChange = (ev: Event) => {
      ev.preventDefault()
      if (gesture === null) return
      const g = ev as unknown as { scale: number; clientX: number; clientY: number }
      zoomAt(clampK((gesture.k * g.scale) / gesture.scale), g.clientX, g.clientY)
    }
    const onGestureEnd = () => {
      gesture = null
    }
    /* ---- wheel：鼠标滚轮缩放、触控板两指滑平移 ---- */
    const onWheel = (e: WheelEvent) => {
      e.preventDefault()
      const cur = viewRef.current
      const zoom =
        e.ctrlKey || (e.deltaX === 0 && Number.isInteger(e.deltaY) && Math.abs(e.deltaY) >= 100)
      if (!zoom) {
        /* 双指滑 = 平移（跟着手指走：`delta` 是"内容该往哪个方向退"） */
        viewRef.current = { k: cur.k, x: cur.x - e.deltaX, y: cur.y - e.deltaY }
        viewSchedule()
        return
      }
      /* 指数步长：与客户端放大层同一组数 */
      zoomAt(clampK(cur.k * Math.exp(-e.deltaY * 0.0028)), e.clientX, e.clientY)
    }
    board.addEventListener('wheel', onWheel, { passive: false })
    board.addEventListener('gesturestart', onGestureStart as EventListener)
    board.addEventListener('gesturechange', onGestureChange as EventListener)
    board.addEventListener('gestureend', onGestureEnd)
    return () => {
      board.removeEventListener('wheel', onWheel)
      board.removeEventListener('gesturestart', onGestureStart as EventListener)
      board.removeEventListener('gesturechange', onGestureChange as EventListener)
      board.removeEventListener('gestureend', onGestureEnd)
    }
    /*
     * ★ 依赖里**不允许**出现 `k` / 平移（它们每帧都变 ⇒ 每帧摘挂一遍监听器 = 卡）。
     *   缩放真值住在 `viewRef` 里，回调读它拿到的永远是最新的。
     * ★ `src?.key` 必进依赖：换图时画布是**新挂**的（换图那一帧 `boardRef` 还是 null，
     *   不重挂监听就整块画布没了手势）。
     */
  }, [viewSchedule, src?.key])

  /* 资产清单（只留能看的图：按后缀认）—— 与资产库同一个读口。
     ★ `assetsRev` 是资产库页敲的那个信号（改了分组 / 档位就重取一遍）：这一页被外壳
       缓存住、切回来不重渲染，不靠它就会一直揣着旧分组。见 `assetsBus.ts` */
  const assetsRev = useSyncExternalStore(assetsBus.subscribe, assetsBus.get)
  useEffect(() => {
    void wb
      .assets(null, null, null, null, null, null, null, null)
      .then((l) => {
        setAssets(l.assets)
        setGroupList(l.groups)
      })
      .catch((e: unknown) => toasts.push(`资产清单没读出来：${errText(e)}`))
  }, [assetsRev])

  /* 图片教程：读一份中文底稿（与资产无关的独立命令；教程页 / 就地编辑改完通过教程总线重取） */
  const tutorialsRev = useSyncExternalStore(tutorialsBus.subscribe, tutorialsBus.get)
  useEffect(() => {
    void wb
      .tutorialsRead()
      .then((v) => setTutorials(v.tutorials))
      .catch((e: unknown) => toasts.push(`图片教程没读出来：${errText(e)}`))
  }, [tutorialsRev])

  /** 资产 id → 它在教程里的那一页（序号 / 说明 / 对应步骤），选图卡片照它显示 */
  const pageCopy = useMemo(() => {
    const map = new Map<
      string,
      {
        tutorial: Tutorial
        pageIndex: number
        pageNo: number
        caption: string
        stepNo: number | null
        stepText: string | null
      }
    >()
    for (const t of tutorials) {
      t.pages.forEach((p, idx) => {
        const key = p.asset.toLowerCase()
        if (map.has(key)) return
        const stepNo = p.step ?? null
        const step = stepNo !== null ? t.steps[stepNo - 1] : undefined
        map.set(key, {
          tutorial: t,
          pageIndex: idx,
          pageNo: idx + 1,
          caption: p.caption,
          stepNo: step !== undefined ? stepNo : null,
          stepText: step !== undefined ? step.text : null,
        })
      })
    }
    return map
  }, [tutorials])

  const imgAssets = useMemo(
    () => (assets ?? []).filter((a) => /\.(png|jpe?g|webp|gif|svg)$/i.test(a.path)),
    [assets],
  )

  /**
   * 图按**组**摆（2026-10-16 作者）：
   *
   * > 「它们本质上是同一套图的两个，那我就希望它不是这种分开的，他需要是**套装的感觉**，
   * >   这样他的框选的才能说是对应两个的……用同样的框的就是**一组**」
   *
   * 一组的判据**读台账**（`AssetView.groupId`）—— 也就是**一份源稿的落点**：
   * 同一组 = 同一份 `.anno.json` = 同一套框。所以"在哪一组里"与"框会画到哪几张上"永远是同一件事。
   * ★ 组名也**来自台账**（`groupName`）。没进组的仍按老规矩把名字尾巴上那截
   *   「（浅色）/（深色）」抹掉当组名 —— 那条只是显示用的兜底。
   */
  const groups = useMemo(() => {
    /** 一张卡：它是哪张图、哪一档、这一档里第几号（深浅各数各的，混不成 1、2、3、4） */
    type Card = { a: AssetView; role: string; no: number }
    const byId = new Map(imgAssets.map((a) => [a.id, a]))
    const used = new Set<string>()
    const out: { key: string; name: string; items: Card[] }[] = []

    /* ① 台账里的分组：**顺序就是序号**（管理分组里排的 1、2、3），成员按深浅分档 */
    for (const g of groupList) {
      const members = g.members
        .map((m, i) => ({ a: byId.get(m.asset), role: m.role, i }))
        .filter((x): x is { a: AssetView; role: string; i: number } => x.a !== undefined)
        .sort((x, y) => tierRank(x.role) - tierRank(y.role) || x.i - y.i)
      if (members.length === 0) continue
      const seen = new Map<number, number>()
      const items = members.map((x) => {
        const rank = tierRank(x.role)
        const no = (seen.get(rank) ?? 0) + 1
        seen.set(rank, no)
        used.add(x.a.id)
        return { a: x.a, role: x.role, no }
      })
      out.push({ key: g.id, name: g.name.trim() !== '' ? g.name : g.id, items })
    }

    /* ② 剩下的没进组：仍按老口径把浅 / 深配上对，接在台账那几组后面 */
    const rest = new Map<string, AssetView[]>()
    for (const a of imgAssets) {
      if (used.has(a.id)) continue
      const k = pairOf(a.id)
      rest.set(k, [...(rest.get(k) ?? []), a])
    }
    for (const [key, items] of rest) {
      const name =
        items.find((a) => a.groupName !== null && a.groupName.trim() !== '')?.groupName ??
        items.find((a) => a.groupId !== null)?.groupId ??
        (items[0]?.display ?? key).replace(/[（(]\s*(浅色|深色)\s*[）)]\s*$/, '').trim()
      out.push({
        key,
        name,
        items: items.map((a, i) => ({ a, role: a.role ?? '', no: i + 1 })),
      })
    }
    return out
  }, [imgAssets, groupList])

  /** 重新读一遍标注池（改名 / 删除之后要看到盘上的结果，不猜） */
  const reloadPool = useCallback(async (): Promise<AnnoPoolEntry[] | null> => {
    try {
      return await wb.annoPool()
    } catch (e) {
      toasts.push(`标注池没读出来：${errText(e)}`)
      return null
    }
  }, [])

  const openPool = () => {
    void reloadPool().then((list) => {
      if (list === null) return
      setPool(list)
      setPoolOpen(true)
    })
  }

  /** 这张图**换一份标注**：框换成新那份的；成品图后端同趟重烘 */
  const useAnno = (entry: AnnoPoolEntry) => {
    if (src === null || src.key.startsWith('file:') || src.w === 0) return
    if (dirtyRef.current) {
      toasts.push('这一张还有改动没保存，先保存或放弃。')
      return
    }
    /* 复用的前提是"大小一样"（位置 / 序号由人判断）：尺寸不同就是框会飘 */
    if (entry.size.w !== src.w || entry.size.h !== src.h) {
      toasts.push(`「${entry.name}」量在 ${entry.size.w}×${entry.size.h}，这张是 ${src.w}×${src.h}，框会飘。`)
      return
    }
    setPoolBusy(true)
    void wb
      .annoUse(src.key, entry.id, refScale(src.w))
      .then((v) => {
        setRepo({ path: v.path, doc: v.doc })
        setMarks(withSteps(v.doc?.marks.map(markOf) ?? []))
        setTexts(v.doc?.texts?.map(textOf) ?? [])
        setSel(null)
        setSelText(null)
        setPast([])
        setFuture([])
        setConflict(null)
        clearStore(src.key)
        setRenderStamp((n) => n + 1)
        setPoolOpen(false)
        toasts.push(`已换成「${entry.name}」`)
      })
      .catch((e: unknown) => toasts.push(`换不了：${errText(e)}`))
      .finally(() => setPoolBusy(false))
  }

  const renameAnno = (entry: AnnoPoolEntry, name: string) => {
    const next = name.trim()
    if (next === '' || next === entry.name) return
    setPoolBusy(true)
    void wb
      .annoRename(entry.id, next)
      .then(async () => {
        setRepo((cur) =>
          cur.doc !== null && cur.doc.id === entry.id
            ? { path: cur.path, doc: { ...cur.doc, name: next } }
            : cur,
        )
        const list = await reloadPool()
        if (list !== null) setPool(list)
      })
      .catch((e: unknown) => toasts.push(`改不了名：${errText(e)}`))
      .finally(() => setPoolBusy(false))
  }

  const removeAnno = (entry: AnnoPoolEntry) => {
    setPoolBusy(true)
    void wb
      .annoRemove(entry.id)
      .then(async () => {
        const list = await reloadPool()
        if (list !== null) setPool(list)
        toasts.push(`已删掉「${entry.name}」`)
      })
      .catch((e: unknown) => toasts.push(`删不掉：${errText(e)}`))
      .finally(() => setPoolBusy(false))
  }

  /**
   * 选图这一扇里直接管分组：写的还是同一个命令（`wb_set_group`），落盘后回的是
   * **全量清单** —— 拿它换掉手里的这一份，选图与"当前这张属于哪组"立刻跟着变。
   */
  const saveGroup = async (
    id: string,
    name: string,
    members: { asset: string; role: string }[],
    order?: number,
  ) => {
    try {
      const next = await wb.setGroup(id, name, members, order)
      setAssets(next.assets)
      setGroupList(next.groups)
      assetsBus.bump()
      toasts.push(`分组「${name}」已记进草稿，保存后才写进仓库。`)
      return true
    } catch (e) {
      toasts.push(isAppError(e) ? e.message : String(e))
      return false
    }
  }

  const removeGroup = async (id: string) => {
    try {
      const next = await wb.removeGroup(id)
      setAssets(next.assets)
      setGroupList(next.groups)
      assetsBus.bump()
      toasts.push(`已删除分组 ${id}，成员变回未分组`)
    } catch (e) {
      toasts.push(isAppError(e) ? e.message : String(e))
    }
  }

  const [repo, setRepo] = useState<RepoStamp>({ path: '', doc: null })
  /** 本机那份暂存比仓库那份新（或仓库还没有）时挂着它，面板上挑明让作者选 */
  const [conflict, setConflict] = useState<Saved | null>(null)
  const [saving, setSaving] = useState(false)
  /** 冲突时是否摊开"两份差在哪"的对比层（在图上把两版框并排画出来） */
  const [diffOpen, setDiffOpen] = useState(false)

  /** 把一份暂存铺进这一页（本机那份 / 冲突时点"用本机那份"都走它） */
  const applySaved = useCallback((saved: Saved | null) => {
    /* 老草稿没有 `step`：补一遍序号再铺进来（见 `withSteps`） */
    setMarks(withSteps(saved?.marks ?? []))
    setTexts(saved?.texts?.map((t) => ({ ...t, at: { ...t.at } })) ?? [])
    setZoom(saved?.zoom ?? 'fit')
    setGrid(saved?.grid ?? true)
    setSnap(saved?.snap ?? false)
  }, [])

  /**
   * 换一张图 = 换一处工作台：
   *
   * 1. **先问仓库**（`wb_anno_read`）—— 源稿在图旁边，那是能跨设备接着编的那一份；
   * 2. 本机暂存只当"没写进仓库的草稿"：仓库还没有它、或它比仓库那份**新**时，
   *    挂出 `conflict` 让作者自己选（不猜、不静默覆盖）；
   * 3. 本地文件（`file:` 开头）仓库管不着 —— 只用本机暂存。
   */
  const pick = useCallback(
    (next: Source) => {
      /*
       * 换到**别的组**、而当前这组还有改动没写进仓库 ⇒ 说一声（作者：「这个有改动没写进仓库，
       * 这一些，我觉得这个完全没做好」）。**每张图各一份标注**，所以只要换了图就算。
       * ★ 只提醒、不拦 —— 本机暂存已经把改动留住了（`writeStore`），切回来还在。
       */
      if (
        dirtyRef.current &&
        srcRef.current !== null &&
        next.key !== srcRef.current.key
      ) {
        toasts.push('上一组还有改动没保存。')
      }
      /* 换图 ⇒ 上一张的**临时预览**作废（它是"上一张 + 上一版框"的照片） */
      if (previewUrlRef.current !== null) {
        URL.revokeObjectURL(previewUrlRef.current)
        previewUrlRef.current = null
      }
      setPreviewUrl(null)
      srcRef.current = next
      setSrc(next)
      setSel(null)
      setSelText(null)
      setPast([])
      setFuture([])
      setRepo({ path: '', doc: null })
      setConflict(null)

      const local = readStore()[next.key] ?? null
      /* 视图态（缩放 / 网格 / 吸附）是本机的，与源稿无关 */
      setZoom(local?.zoom ?? 'fit')
      setGrid(local?.grid ?? true)
      setSnap(local?.snap ?? false)

      if (next.key.startsWith('file:')) {
        setMarks(local?.marks ?? [])
        setTexts(local?.texts?.map((t) => ({ ...t, at: { ...t.at } })) ?? [])
        return
      }

      void wb
        .annoRead(next.key)
        .then((v) => {
          setRepo({ path: v.path, doc: v.doc })
          /*
           * ★★★ 显示**原图**，不是台账那条成品图（2026-10-16 方案 A）：
           * 台账 `path` 指针的是 `.rendered.webp`（框已烧进像素）—— 在它上面再画框
           * 就是"框上叠框"。后端算了原图的落点（`sourceImage`），这里换掉 URL。
           * 只在**同一条资产**上换（`key` 对得上），免得把别的图顶掉。
           */
          setSrc((cur) =>
            cur !== null && cur.key === next.key
              ? {
                  ...cur,
                  url: assetUrl(`/assets/${v.sourceImage}`),
                  /* 面板顶上要写出来：这一条读的是哪份原图 */
                  sourcePath: v.sourceImage,
                  /* ★ 客户视角看**这份标注的成品**，不看台账那条 ——
                     台账可能指着原图（同族里切到了原图），那条客户端拿到的是没框的图 */
                  renderedUrl: assetUrl(`/assets/${v.renderedImage}`),
                }
              : cur,
          )
          if (v.doc !== null) {
            const fromRepo = v.doc.marks.map(markOf)
            const fromTexts = v.doc.texts?.map(textOf) ?? []
            setMarks(fromRepo)
            setTexts(fromTexts)
            /*
             * 本机那份**比仓库那份新、而且内容真的不一样**才问作者。
             * ★ 只比时间会误报：编辑时随手存的那份总比仓库那份新（哪怕内容一模一样，
             *   比如刚保存完又切了一次图）—— 那种"假冲突"弹出来只会烦人。
             */
            if (
              local !== null &&
              local.savedAt > Date.parse(v.doc.updatedAt) &&
              contentSig(local.marks, local.texts ?? []) !== contentSig(fromRepo, fromTexts)
            ) {
              setConflict(local)
            }
            return
          }
          /* 仓库还没有这份源稿：本机有暂存就先摆上来（并挑明"它还没进仓库"） */
          applySaved(local)
          setConflict(
            local !== null && (local.marks.length > 0 || (local.texts?.length ?? 0) > 0)
              ? local
              : null,
          )
        })
        .catch((e: unknown) => {
          toasts.push(`读不到源稿：${errText(e)}`)
          applySaved(local)
        })
    },
    [applySaved],
  )

  /** 已经落地过的跳转（nonce）—— 目录重取不该把作者手里那张换掉 */
  const jumped = useRef(0)

  /**
   * 资产库「去标注台」：把那一条打开（2026-11-30）。
   *
   * 等资产清单读过再落地；**同一条再点一次**带着新 nonce 来，照样能切回去。
   * 那条不在清单里（刚删掉 / 目录还没换新）就先不动，免得把人手里的图顶掉。
   */
  useEffect(() => {
    if (jump === null || jump.nonce === jumped.current || imgAssets.length === 0) return
    const hit = imgAssets.find((a) => a.id === jump.id)
    if (hit === undefined) return
    jumped.current = jump.nonce
    pick(sourceOf(hit))
  }, [jump, imgAssets, pick])

  /*
   * 首屏落在引导图（浅色那张）—— 这一页就是为它做的。
   *
   * ★ 跳转消费过就**不再插手**：两个 effect 在同一次提交里跑，跳转那一条先把
   *   `jumped` 记下并 `pick` 了（state 还没落地），这一条若只看 `src === null`
   *   会把刚选好的那张又顶回默认引导图（实测：从资产库点进来还是老图）。
   */
  useEffect(() => {
    if (src !== null || imgAssets.length === 0 || jumped.current !== 0) return
    const first =
      imgAssets.find((a) => a.kind === 'guide' && /light/i.test(a.id)) ??
      imgAssets.find((a) => a.kind === 'guide') ??
      imgAssets[0]
    pick(sourceOf(first))
  }, [imgAssets, pick, src])

  /* 编辑时随手存一份**本机暂存**（掉电不丢）—— 进仓库靠「写入仓库」那一颗 */
  useEffect(() => {
    if (src === null) return
    writeStore(src.key, {
      marks,
      texts,
      zoom,
      grid,
      snap,
      savedAt: Date.now(),
      ...(src.w > 0 ? { size: { w: src.w, h: src.h } } : {}),
    })
  }, [src, marks, texts, zoom, grid, snap])

  /** 与仓库那份比"框/文字变了没"（订阅它来标"有改动没写进仓库"） */
  const sig = contentSig(marks, texts)
  const repoMarks = useMemo(() => (repo.doc === null ? null : repo.doc.marks.map(markOf)), [repo.doc])
  const repoTexts = useMemo(
    () => (repo.doc === null ? null : repo.doc.texts?.map(textOf) ?? []),
    [repo.doc],
  )
  const dirty = repoMarks === null || repoTexts === null || sig !== contentSig(repoMarks, repoTexts)
  /* 换图时那道"还有改动没保存"的提醒要读它（见 `pick`）—— 每次渲染后刷新，抓得到最新一份 */
  useEffect(() => {
    dirtyRef.current = dirty && src !== null && !src.key.startsWith('file:')
  })
  /*
   * 写进仓库这一条路对本地文件不适用（仓库里没有它）。
   * ★★ **有没保存的预览也算"要保存"**（2026-10-17 作者：「可是我生成了预览，你不让我
   *   保存怎么办？」）—— 预览是"拍照没存相册"：框可能和仓库一模一样，但**成品图**
   *   （框烧进去的那张 webp）还没落盘 —— 比如换了编号字体之后，框没动也得重烧一张。
   */
  const canSave =
    src !== null && !src.key.startsWith('file:') && src.w > 0 && !saving && (dirty || previewUrl !== null)

  const save = useCallback(() => {
    if (src === null || src.key.startsWith('file:') || src.w === 0) return
    /*
     * 保存 / 放弃那两颗现在在**页头**（本页之外）—— 点完焦点落在按钮上，
     * 这一页自己的键盘（⌘Z / Delete / 方向键）就收不到了。所以：**点完把焦点收回来**
     * （作者要"保存后还能 ⌘Z"）。见 `usePageActions` 的 `save`/`discard`。
     */
    wrapRef.current?.focus()
    setSaving(true)
    void wb
      /*
       * ★★★ **按参考显示比例烧，不按当前缩放**（见 `refScale` 的头注）：成品图从此**固定** ——
       * 换视角、换窗口大小都不再影响它。想改框的粗细就改「框的样子」里那三格。
       */
      .annoWrite(src.key, docOf(marks, texts, src, repo.doc), refScale(src.w))
      .then((v) => {
        const wasId = repo.doc?.id ?? null
        setRepo({ path: v.path, doc: v.doc })
        /*
         * ★ 客户视角立刻指向**刚写出去的那张成品图**：保存前它可能还指着台账那条
         * （同族里切到过原图，或清单是进页时读的旧一份），那条没有框。
         */
        setSrc((cur) =>
          cur !== null && cur.key === src.key
            ? { ...cur, renderedUrl: assetUrl(`/assets/${v.renderedImage}`) }
            : cur,
        )
        setConflict(null)
        clearStore(src.key)
        /*
         * ★★★ **保存不清撤销栈**（作者：「甚至保存了也能撤销」）——
         * 这里只换 `repo`/清暂存，`past`/`future` 原样留着；保存之后 ⌘Z / 撤销键照样能
         * 退回保存前那一版。※ 这一句是这条口径的落点，别在别处加 `setPast([])`。
         */
        /*
         * ★ 保存 = 后端同趟重渲了成品图 ⇒ 换掉破缓存戳，客户视角立刻看到新的（不然是缓存的旧图）；
         * 那张**临时预览**到此作废（它已经"存进相册"了）。
         */
        setRenderStamp((n) => n + 1)
        if (previewUrlRef.current !== null) {
          URL.revokeObjectURL(previewUrlRef.current)
          previewUrlRef.current = null
        }
        setPreviewUrl(null)
        /* 被多张共用的那份：后端已经另存了一份新的（只挂这张图）—— 得让作者知道 */
        if (wasId !== null && v.doc !== null && v.doc.id !== wasId) {
          toasts.push(`改动即新份：另存了「${v.doc.name}」`)
        } else {
          toasts.push(`已写进仓库：${v.path}`)
        }
      })
      .catch((e: unknown) => toasts.push(`写不进仓库：${errText(e)}`))
      .finally(() => setSaving(false))
  }, [marks, texts, repo.doc, src])

  /**
   * **生成预览**（"拍一张照、不存相册"）：按**参考显示比例**（[`refScale`]，与当前缩放无关）
   * 烘一张成品图，只回字节不落盘，转成 `blob:` URL 塞给「客户视角」看效果。
   * 不满意就接着拖框再拍，满意了才点保存。
   */
  const makePreview = useCallback(() => {
    if (src === null || src.key.startsWith('file:') || src.w === 0) return
    setRendering(true)
    void wb
      .annoRender(src.key, docOf(marks, texts, src, repo.doc), refScale(src.w))
      .then((shots) => {
        const mine = shots.find((s) => s.out.endsWith(renderedNameOf(src.path))) ?? shots[0]
        if (mine === undefined) {
          toasts.push('预览没生成，原图可能不在。')
          return
        }
        /* 上一次那张 blob 先撤掉（不然一直攒着） */
        if (previewUrlRef.current !== null) URL.revokeObjectURL(previewUrlRef.current)
        const url = URL.createObjectURL(b64ToBlob(mine.bytesB64, 'image/webp'))
        previewUrlRef.current = url
        setPreviewUrl(url)
        setView('client')
        toasts.push('预览是临时的，满意就保存。')
      })
      .catch((e: unknown) => toasts.push(`预览没生成：${errText(e)}`))
      .finally(() => setRendering(false))
  }, [marks, texts, repo.doc, src])

  /* 离开这一页时把 blob URL 撤掉（不然这一趟攒的图一直占着内存） */
  useEffect(
    () => () => {
      if (previewUrlRef.current !== null) URL.revokeObjectURL(previewUrlRef.current)
    },
    [],
  )

  /* 图的尺寸和源稿那份对不上 = 这一对不是同裁切：框会飘，说一句（每次打开只说一次） */
  const sizeWarned = useRef(new Set<string>())
  useEffect(() => {
    if (src === null || src.w === 0) return
    const saved = readStore()[src.key]?.size ?? repo.doc?.size
    if (saved === undefined || (saved.w === src.w && saved.h === src.h)) return
    if (sizeWarned.current.has(src.key)) return
    sizeWarned.current.add(src.key)
    toasts.push('尺寸与原图不同，框会偏，需要重新量。')
  }, [src, repo.doc])

  /* ---------- 尺寸与缩放 ---------- */

  useEffect(() => {
    if (stageEl === null) return
    const read = () => setStageSize({ w: stageEl.clientWidth, h: stageEl.clientHeight })
    read()
    const ro = new ResizeObserver(read)
    ro.observe(stageEl)
    return () => ro.disconnect()
  }, [stageEl])

  const scale = useMemo(() => {
    if (src === null || src.w === 0) return 1
    if (typeof zoom === 'number') return zoom
    if (stageSize.w === 0 || stageSize.h === 0) return 1
    return Math.min(1, (stageSize.w - 28) / src.w, (stageSize.h - 28) / src.h)
  }, [zoom, src, stageSize])

  useEffect(() => {
    scaleRef.current = scale
  }, [scale])
  useEffect(() => {
    snapRef.current = snap
  }, [snap])
  useEffect(() => {
    sizeRef.current = { w: src?.w ?? 0, h: src?.h ?? 0 }
  }, [src])

  /* ---------- 撤销栈 ----------
   *
   * 栈里存的就是"框数组"本身（`Mark[]` 小对象，`HIST_MAX` 49 格内存可忽略）。
   * ★★★ **保存不进栈、也不清栈**（2026-10-16 作者：「甚至保存了也能撤销」）——
   * `save()` 只换 `repo` / 清本机暂存，`past`/`future` 原样留着，所以保存之后 ⌘Z
   * 照样能退回保存前那一版。
   * ★ 每一次真正改变 `marks` 的动作都走 `commit(改之前那一份)`：拖动（第一次真动才压）、
   * 拉边、加框、删框、挪次序、显隐、方向键微调、改数、改样式、改备注、导入、"放弃"。
   */

  const commit = useCallback((before: Snap) => {
    setPast((p) => [...p, before].slice(-HIST_MAX))
    setFuture([])
  }, [])

  /* 撤销 / 重做之后把选中**收拾干净**：那个框/文字还在就接着选它，被撤没了就落回"点一个框" */
  const keepSel = (list: Snap) => {
    setSel((s) => (s !== null && list.marks.some((m) => m.id === s) ? s : null))
    setSelText((s) => (s !== null && list.texts.some((t) => t.id === s) ? s : null))
  }

  const undo = useCallback(() => {
    if (past.length === 0) return
    const prev = past[past.length - 1]
    setPast(past.slice(0, -1))
    setFuture([...future, { marks, texts }])
    setMarks(prev.marks)
    setTexts(prev.texts)
    keepSel(prev)
  }, [past, future, marks, texts])

  const redo = useCallback(() => {
    if (future.length === 0) return
    const next = future[future.length - 1]
    setFuture(future.slice(0, -1))
    setPast([...past, { marks, texts }])
    setMarks(next.marks)
    setTexts(next.texts)
    keepSel(next)
  }, [past, future, marks, texts])

  /* 撤销 / 重做**不摆按钮**（作者 2026-10-16：「撤销重做也不用显示出来，用快捷键就可以了」）
     —— 能力还在，走 ⌘Z / ⇧⌘Z（见 `onKey`）。 */

  /**
   * 「放弃」= 把改动退回到**打开时的基线**（那次读到的仓库那份；仓库还没有就是空的）。
   *
   * ★ 它是**一次真动作、且本身可撤销**（作者：「保存了也能撤销」+「我删了之后我没办法点放弃」）：
   * 走 `commit(marks)` 把当前这一份压进栈，再铺回基线 —— 点错了 ⌘Z 就回来。
   * ★ 基线判据 = `repo.doc`（打开时那一份），**不是**"本机暂存" —— 暂存是编辑过程随手落的，
   *   不代表"打开时的样子"。本机暂存跟着清掉（放弃之后它就是上一段历史了）。
   */
  const discard = useCallback(() => {
    if (src === null || src.key.startsWith('file:') || !dirty) return
    /* 页头那颗点完同样把焦点收回本页（不然"放弃之后再 ⌘Z 撤回"就按不出来） */
    wrapRef.current?.focus()
    const base = repo.doc === null ? [] : repo.doc.marks.map(markOf)
    const baseTexts = repo.doc === null ? [] : repo.doc.texts?.map(textOf) ?? []
    commit({ marks, texts })
    setMarks(base)
    setTexts(baseTexts)
    setSel(null)
    setSelText(null)
    clearStore(src.key)
    toasts.push('已放弃，⌘Z 可撤回。')
  }, [commit, dirty, marks, texts, repo.doc, src])

  /** 「放弃」这颗按钮的可用性：有改动、且这一份归仓库管（本地文件没有"退回基线"这回事） */
  const canDiscard = src !== null && !src.key.startsWith('file:') && dirty

  /*
   * 「保存 / 放弃」**只在页头那一处**（作者 2026-10-16：「就用上面那一个啊，这个没必要
   * 自己再写」）—— 这一页把自己的那一槽登记给外壳：页头那三件就变成"这一份源稿"的
   * 已保存 / 放弃 / 保存。面板里那套重复按钮一并撤掉。
   *
   * ★ 本地文件（`file:`）没有"写进仓库"这回事 ⇒ 只报"不归仓库管"，但那两颗仍然摆着
   *   （禁用态），免得页头忽然少一截；`repoBar` 里也照旧说明。
   */
  usePageActions('annotate', {
    dirtyLabel: '有改动没写进仓库',
    savedLabel: '已写进仓库',
    dirty,
    busy: saving,
    savingLabel: '写入中…',
    canSave,
    canDiscard,
    dirtyTitle:
      src !== null && src.key.startsWith('file:')
        ? '本地文件不进仓库，用「复制 TS」带走。'
        : dirty
          ? `这一份源稿还有改动没写进仓库${repo.path === '' ? '' : `（${repo.path}）`}`
          : previewUrl !== null
            ? '框已一致，预览是临时的，保存后写入成品图。'
            : repo.path === ''
              ? '正在读源稿…'
              : `与仓库里那份一致（${repo.path}）`,
    saveTitle: '写进仓库。',
    discardTitle: '退回打开时的样子，可撤销。',
    save,
    discard,
  })

  /* ---------- 样式配置：选一套套给当前框，新框也沿用 ---------- */

  const activeStyle = styleBook.presets.find((p) => p.id === styleBook.activeId)?.style ?? null

  const putStyleBook = (next: StyleBook) => {
    setStyleBook(next)
    writeStyleBook(next)
  }

  /** 新画的框带哪份样式：跟着当前配置走；站点缺省就不写 `style` */
  const newMarkStyle = (): Pick<Mark, 'style'> => {
    if (activeStyle === null) return {}
    const compact = compactStyle(activeStyle)
    return compact === undefined ? {} : { style: { ...compact } }
  }

  /** 把一份完整样式套给选中的框（入撤销栈；本来就一致就不动） */
  const applyStyleToSelected = (full: FullStyle): boolean => {
    const m = marks.find((b) => b.id === sel)
    if (m === undefined || sameFullStyle(fullStyleOf(m.style), full)) return false
    const compact = compactStyle(full)
    commit({ marks, texts })
    setMarks(
      marks.map((b) => {
        if (b.id !== m.id) return b
        const next: Mark = { ...b }
        if (compact === undefined) delete next.style
        else next.style = { ...compact }
        return next
      }),
    )
    return true
  }

  /** 下拉里选一套配置：套给当前框，并记成新框默认 */
  const pickStylePreset = (id: string) => {
    if (id === 'custom') return
    setStyleDelArmed(false)
    if (id === 'default') {
      putStyleBook({ ...styleBook, activeId: null })
      if (applyStyleToSelected(DEFAULT_FULL_STYLE)) toasts.push('已套用默认样式。')
      return
    }
    const p = styleBook.presets.find((x) => x.id === id)
    if (p === undefined) return
    putStyleBook({ ...styleBook, activeId: p.id })
    if (applyStyleToSelected(p.style)) toasts.push(`已套用样式「${p.name}」。`)
  }

  /** 把当前框的样式套给图里每个框（隐藏的框也套） */
  const applyStyleToAll = () => {
    const cur = marks.find((b) => b.id === sel)
    if (cur === undefined) return
    const full = fullStyleOf(cur.style)
    const compact = compactStyle(full)
    let changed = false
    const next = marks.map((m) => {
      if (sameFullStyle(fullStyleOf(m.style), full)) return m
      changed = true
      const row: Mark = { ...m }
      if (compact === undefined) delete row.style
      else row.style = { ...compact }
      return row
    })
    if (!changed) {
      toasts.push('每个框都已经是这份样式。')
      return
    }
    commit({ marks, texts })
    setMarks(next)
    toasts.push(`已套给全部框（${marks.length} 个）。`)
  }

  /** 打开「存为配置」：默认给一个不重名的「样式 N」 */
  const openStyleSave = () => {
    if (sel === null) return
    const names = new Set(styleBook.presets.map((p) => p.name))
    let n = styleBook.presets.length + 1
    while (names.has(`样式 ${n}`)) n += 1
    setStyleName(`样式 ${n}`)
    setStyleSaveOpen(true)
    setStyleDelArmed(false)
  }

  /** 把当前框的生效样式存成配置；同名就覆盖那一份 */
  const confirmStyleSave = () => {
    const cur = marks.find((b) => b.id === sel)
    if (cur === undefined) return
    const name = styleName.trim().slice(0, STYLE_NAME_MAX)
    if (name === '') {
      toasts.push('配置名不能为空。')
      return
    }
    const full = fullStyleOf(cur.style)
    const same = styleBook.presets.find((p) => p.name === name)
    const preset: StylePreset =
      same === undefined
        ? {
            id: `st${Date.now().toString(36)}${Math.random().toString(36).slice(2, 5)}`,
            name,
            style: full,
          }
        : { ...same, name, style: full }
    const presets =
      same === undefined
        ? [...styleBook.presets, preset]
        : styleBook.presets.map((p) => (p.id === same.id ? preset : p))
    putStyleBook({ presets, activeId: preset.id })
    setStyleSaveOpen(false)
    toasts.push(same === undefined ? `已存样式「${name}」。` : `已更新样式「${name}」。`)
  }

  /** 删掉当前配置（两步确认）；已经套出去的框保留原样 */
  const removeStylePreset = () => {
    const active = styleBook.presets.find((p) => p.id === styleBook.activeId)
    if (active === undefined) return
    if (!styleDelArmed) {
      setStyleDelArmed(true)
      return
    }
    putStyleBook({
      presets: styleBook.presets.filter((p) => p.id !== active.id),
      activeId: null,
    })
    setStyleDelArmed(false)
    toasts.push(`已删掉样式「${active.name}」。`)
  }

  /* ---------- 拖动 ---------- */

  const snapPx = useCallback((v: number) => (snapRef.current ? Math.round(v / GRID) * GRID : Math.round(v)), [])

  /*
   * client 坐标 → 图的原生 px（唯一一处换算）。
   *
   * ★★★ **必须把"看图缩放"那一层反解掉**（2026-10-17）：transform 现在挂在 `.board` 上，
   * `getBoundingClientRect()` 量的是**变换后**的盒子。反解顺序与上面 `zoomAt` 严格互逆：
   *   ① 视觉中心 = `rect.left + rect.width / 2`，布局中心 = 视觉中心 − 平移；
   *   ② 布局坐标 = 布局中心 + (指针 − 布局中心 − 平移) / k；
   *   ③ 再除以画布比例 `scale` 才是图的原生 px。
   * 漏了 ①② 的话，缩放之后拖框就会"跟手对不上"（拖动量与指针位移差一个 k）。
   */
  const toImg = useCallback((e: { clientX: number; clientY: number }) => {
    const el = boardRef.current
    if (el === null) return null
    const r = el.getBoundingClientRect()
    /* ★ 读 `viewRef`（唯一源）—— 缩放不进 React 状态，这里拿到的才是"这一帧"的几何 */
    const cur = viewRef.current
    const cx = r.left + r.width / 2 - cur.x
    const cy = r.top + r.height / 2 - cur.y
    const k = cur.k || 1
    /* 布局坐标（client）反解：`L = 布局中心 + (指针 − 布局中心 − 平移) / k` */
    const lx = cx + (e.clientX - cur.x - cx) / k
    const ly = cy + (e.clientY - cur.y - cy) / k
    /* ★ 盒子左上角也要用**布局**那只（`rect` 是变换后的）：布局半宽 = 视觉半宽 ÷ k */
    const left = cx - r.width / 2 / k
    const top = cy - r.height / 2 / k
    return { x: (lx - left) / scaleRef.current, y: (ly - top) / scaleRef.current }
  }, [])

  const startDrag = (e: React.PointerEvent, m: Mark, mode: 'move' | 'resize', edge: Edge = '') => {
    /* 只有在「编辑」那一档才动得了框（看效果 / 客户视角 / 全不叠都是"只看"） */
    if (view !== 'edit') return
    e.preventDefault()
    e.stopPropagation()
    e.currentTarget.setPointerCapture(e.pointerId)
    /* 键盘那一套挂在这一页的根上（React onKeyDown）—— 鼠标点过之后得有人拿着焦点，
       否则方向键 / Delete / ⌘Z 全落在 body 上、一个都不响应（实测） */
    wrapRef.current?.focus()
    setSel(m.id)
    setSelText(null)
    dragRef.current = {
      mode,
      id: m.id,
      edge,
      cx: e.clientX,
      cy: e.clientY,
      before: { marks, texts },
      orig: m,
      pushed: false,
    }
  }

  /** 拖一条独立文字：按百分比挪左上角；点它就选中它、取消框的选中 */
  const startTextDrag = (e: React.PointerEvent, t: TextMark) => {
    if (view !== 'edit') return
    e.preventDefault()
    e.stopPropagation()
    e.currentTarget.setPointerCapture(e.pointerId)
    wrapRef.current?.focus()
    setSelText(t.id)
    setSel(null)
    textDragRef.current = {
      id: t.id,
      cx: e.clientX,
      cy: e.clientY,
      before: { marks, texts },
      orig: t,
      pushed: false,
    }
  }

  /**
   * 空白处按下：**先当它是一次点击** —— 立刻收起编辑区（作者 2026-10-16：「我点击空白的地方，
   * 它就把下面那一个编辑的收起来」）。真**拖过 4px** 才算"画一个新框"（第一次真动才落笔，
   * 见 `onMove`）—— 这样"点一下空白"与"拖一个框"分得开，不会一点就冒出个 1×1 的小框。
   */
  const onBoardDown = (e: React.PointerEvent) => {
    if (view !== 'edit' || e.button !== 0 || src === null || src.w === 0) return
    const p = toImg(e)
    if (p === null) return
    e.currentTarget.setPointerCapture(e.pointerId)
    wrapRef.current?.focus()
    /* 点空白 = 不选中任何框/文字 ⇒ 右下面那块编辑区收起 */
    setSel(null)
    setSelText(null)
    const x = clamp(snapPx(p.x), 0, src.w - MIN_SIDE)
    const y = clamp(snapPx(p.y), 0, src.h - MIN_SIDE)
    const fresh: Mark = {
      id: uid(),
      step: nextStep(marks),
      at: atOf(x, y, 1, 1, src.w, src.h),
      note: '',
      label: '',
      off: false,
      ...newMarkStyle(),
    }
    /* ★ `created: false` ⇒ 这会儿还**没进 `marks`**；拖过阈值才落笔 */
    dragRef.current = {
      mode: 'new',
      id: fresh.id,
      edge: 'se',
      cx: e.clientX,
      cy: e.clientY,
      before: { marks, texts },
      orig: fresh,
      pushed: false,
      created: false,
    }
  }

  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      const d = dragRef.current
      const td = textDragRef.current
      const size = sizeRef.current
      if ((d === null && td === null) || size.w === 0) return
      if (td !== null) {
        const dxImg = (e.clientX - td.cx) / scaleRef.current
        const dyImg = (e.clientY - td.cy) / scaleRef.current
        if (dxImg === 0 && dyImg === 0) return
        if (!td.pushed) {
          td.pushed = true
          commit(td.before)
        }
        const x = clamp(td.orig.at.left + (dxImg / size.w) * 100, 0, 100)
        const y = clamp(td.orig.at.top + (dyImg / size.h) * 100, 0, 100)
        setTexts((ts) =>
          ts.map((t) => (t.id === td.id ? { ...t, at: { left: round1(x), top: round1(y) } } : t)),
        )
        return
      }
      if (d === null) return
      const dx = (e.clientX - d.cx) / scaleRef.current
      const dy = (e.clientY - d.cy) / scaleRef.current
      if (dx === 0 && dy === 0) return
      /*
       * 画新框那一支：**拖过 4px 才落笔**。
       * 没落笔时"点一下空白"= 一次点击（`onBoardDown` 里已经收起编辑区），不留小框；
       * 一落笔就把框塞进 `marks` 并选中它 —— 之后跟普通拖动走同一条路。
       */
      if (d.mode === 'new' && d.created !== true) {
        if (Math.hypot(e.clientX - d.cx, e.clientY - d.cy) < 4) return
        /* 落笔：先把"按下前那一份"压进栈（`pushed` 一同置位，免得下面再压一次） */
        d.created = true
        d.pushed = true
        commit(d.before)
        setMarks((bs) => [...bs, d.orig])
        setSel(d.orig.id)
      }
      const o = pxOf(d.orig, size.w, size.h)
      let next: Mark['at']
      if (d.mode === 'move') {
        const x = clamp(snapPx(o.x + dx), 0, size.w - o.w)
        const y = clamp(snapPx(o.y + dy), 0, size.h - o.h)
        next = atOf(x, y, o.w, o.h, size.w, size.h)
      } else {
        const edge = d.mode === 'new' ? 'se' : d.edge
        let l = o.x
        let t = o.y
        let r = o.x + o.w
        let b = o.y + o.h
        if (edge.includes('w')) l = clamp(snapPx(o.x + dx), 0, r - MIN_SIDE)
        if (edge.includes('e')) r = clamp(snapPx(o.x + o.w + dx), l + MIN_SIDE, size.w)
        if (edge.includes('n')) t = clamp(snapPx(o.y + dy), 0, b - MIN_SIDE)
        if (edge.includes('s')) b = clamp(snapPx(o.y + o.h + dy), t + MIN_SIDE, size.h)
        next = atOf(l, t, r - l, b - t, size.w, size.h)
      }
      if (!d.pushed) {
        d.pushed = true
        commit(d.before)
      }
      setMarks((bs) => bs.map((m) => (m.id === d.id ? { ...m, at: next } : m)))
    }
    const onUp = () => {
      dragRef.current = null
      textDragRef.current = null
    }
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onUp)
    window.addEventListener('pointercancel', onUp)
    return () => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onUp)
      window.removeEventListener('pointercancel', onUp)
    }
  }, [commit, snapPx])

  /* ---------- 那几个动作 ---------- */

  const addBox = () => {
    if (src === null) return
    const n = marks.length
    const fresh: Mark = {
      id: uid(),
      /* 新框取第一个空号（删掉的号会先补上）—— 不是"第几个" */
      step: nextStep(marks),
      at: { left: 30 + (n % 5) * 4, top: 45 + (n % 5) * 6, width: 40, height: 8 },
      note: '',
      label: '',
      off: false,
      ...newMarkStyle(),
    }
    commit({ marks, texts })
    setMarks([...marks, fresh])
    setSel(fresh.id)
    setSelText(null)
  }

  /** 加一条独立文字（默认放在画布中上部，立刻可改字/拖位置） */
  const addText = () => {
    if (src === null) return
    const n = texts.length
    const fresh: TextMark = {
      id: uid(),
      text: '文字说明',
      at: { left: 20 + (n % 5) * 6, top: 18 + (n % 5) * 7 },
      size: 10,
    }
    commit({ marks, texts })
    setTexts([...texts, fresh])
    setSelText(fresh.id)
    setSel(null)
  }

  const removeText = (id: string) => {
    commit({ marks, texts })
    setTexts(texts.filter((t) => t.id !== id))
    if (selText === id) setSelText(null)
  }

  const moveText = (i: number, d: number) => {
    const j = i + d
    if (j < 0 || j >= texts.length) return
    commit({ marks, texts })
    const next = [...texts]
    const [row] = next.splice(i, 1)
    next.splice(j, 0, row)
    setTexts(next)
  }

  const nudgeText = (dx: number, dy: number) => {
    const t = texts.find((x) => x.id === selText)
    if (t === undefined || src === null) return
    commit({ marks, texts })
    setTexts(
      texts.map((x) =>
        x.id === t.id
          ? {
              ...x,
              at: {
                left: round1(clamp(x.at.left + (dx / src.w) * 100, 0, 100)),
                top: round1(clamp(x.at.top + (dy / src.h) * 100, 0, 100)),
              },
            }
          : x,
      ),
    )
  }

  const removeBox = (id: string) => {
    commit({ marks, texts })
    setMarks(marks.filter((m) => m.id !== id))
    if (sel === id) setSel(null)
  }

  const moveRow = (i: number, d: number) => {
    const j = i + d
    if (j < 0 || j >= marks.length) return
    commit({ marks, texts })
    const next = [...marks]
    const [row] = next.splice(i, 1)
    next.splice(j, 0, row)
    setMarks(next)
  }

  const toggleOff = (id: string) => {
    commit({ marks, texts })
    setMarks(marks.map((m) => (m.id === id ? { ...m, off: !m.off } : m)))
  }

  const nudge = (dx: number, dy: number) => {
    const m = marks.find((b) => b.id === sel)
    if (m === undefined || src === null) return
    const o = pxOf(m, src.w, src.h)
    const x = clamp(o.x + dx, 0, src.w - o.w)
    const y = clamp(o.y + dy, 0, src.h - o.h)
    commit({ marks, texts })
    setMarks(marks.map((b) => (b.id === m.id ? { ...b, at: atOf(x, y, o.w, o.h, src.w, src.h) } : b)))
  }

  /** 面板上改一个数（px）：宽的高的按最小边兜底，整体夹在图里 */
  const setField = (k: (typeof K_KEYS)[number], v: number) => {
    const m = marks.find((b) => b.id === sel)
    if (m === undefined || src === null) return
    const o = pxOf(m, src.w, src.h)
    const w = k === 'width' ? Math.max(MIN_SIDE, v) : o.w
    const h = k === 'height' ? Math.max(MIN_SIDE, v) : o.h
    const x = k === 'left' ? v : o.x
    const y = k === 'top' ? v : o.y
    commit({ marks, texts })
    setMarks(
      marks.map((b) =>
        b.id === m.id
          ? { ...b, at: atOf(clamp(x, 0, src.w - w), clamp(y, 0, src.h - h), w, h, src.w, src.h) }
          : b,
      ),
    )
  }

  /** 改选中框的"样子"（留空 = 撤掉这一项，回到站点缺省；空着就不写进源稿） */
  const setStyle = (
    id: string,
    key: 'radius' | 'stroke' | 'badge' | 'labelSize',
    raw: string,
  ) => {
    const v = raw.trim() === '' ? undefined : Number(raw)
    if (v !== undefined && (!Number.isFinite(v) || v <= 0)) return
    commit({ marks, texts })
    setMarks(
      marks.map((m) => {
        if (m.id !== id) return m
        const style: AnnoStyle = { ...(m.style ?? {}) }
        if (v === undefined) delete style[key]
        else style[key] = v
        const next: Mark = { ...m }
        if (
          style.radius === undefined &&
          style.stroke === undefined &&
          style.badge === undefined &&
          style.labelSize === undefined &&
          style.labelPos === undefined
        ) {
          delete next.style
        } else {
          next.style = style
        }
        return next
      }),
    )
  }

  /** 改选中框的框旁文字位置（上 / 右 / 下 / 左） */
  const setLabelPos = (id: string, pos: AnnoLabelPos) => {
    commit({ marks, texts })
    setMarks(
      marks.map((m) => {
        if (m.id !== id) return m
        return { ...m, style: { ...(m.style ?? {}), labelPos: pos } }
      }),
    )
  }

  /** 改选中独立文字的位置（百分比 0..100） */
  const setTextAt = (id: string, key: 'left' | 'top', raw: string) => {
    const text = raw.trim()
    const v = Number(text)
    if (text === '' || !Number.isFinite(v) || v < 0 || v > 100) {
      toasts.push('位置要填 0 到 100。')
      return
    }
    commit({ marks, texts })
    setTexts(
      texts.map((t) => (t.id === id ? { ...t, at: { ...t.at, [key]: round1(v) } } : t)),
    )
  }

  /** 改选中独立文字的字号（8..200，与后端校验同一条边界） */
  const setTextSize = (id: string, raw: string) => {
    const v = raw.trim() === '' ? undefined : Number(raw)
    if (v !== undefined && (!Number.isFinite(v) || v < 8 || v > 200)) {
      toasts.push('字号要填 8 到 200。')
      return
    }
    commit({ marks, texts })
    setTexts(
      texts.map((t) => {
        if (t.id !== id) return t
        const next: TextMark = { ...t }
        if (v === undefined) delete next.size
        else next.size = v
        return next
      }),
    )
  }

  /**
   * 改选中框的序号（2026-11-30 作者：「不一定是 1 开头，有可能是 2，有可能是任意的」）。
   *
   * 1..99 与"同一份源稿里不重号"是后端 `check` 的硬规矩；这里先拦一道，
   * 填重了 / 越界就把输入框打回原值（不静默改数，也不让保存时才红）。
   */
  const setStep = (id: string, raw: string) => {
    const text = raw.trim()
    const v = Number(text)
    const filled = text !== '' && Number.isFinite(v)
    const step = filled ? Math.min(99, Math.max(1, Math.round(v))) : 0
    const dup = step > 0 && marks.some((m) => m.id !== id && m.step === step)
    if (step === 0 || dup) {
      toasts.push(step === 0 ? '序号要填 1 到 99。' : `序号 ${step} 已经被别的框用了。`)
      setStepBump((x) => x + 1)
      return
    }
    if (marks.find((m) => m.id === id)?.step === step) return
    commit({ marks, texts })
    setMarks(marks.map((m) => (m.id === id ? { ...m, step } : m)))
  }

  const onKey = (e: React.KeyboardEvent) => {
    /*
     * ★★★ **第一道闸：来路判定**（2026-10-16 作者报的最严重那条）——
     * 「我想删数字的时候，他把这整一条都删了，整个框框这一项都删了」。
     *
     * 根因：这一整套快捷键挂在**页根**（React `onKeyDown` 冒泡到这里），数字格 / 备注格里
     * 敲退格、删除、⌘Z 都会冒上来被当成"删整个框 / 撤销框"。判据看的是 **事件从哪儿来**
     * （`e.target` 是不是可编辑的），不是"焦点在哪一个变量"—— 与项目「判据不许两个源」同一条。
     *
     * 在输入控件里，键盘**完全交还给那个控件**：退格只删那个数字、⌘Z 走浏览器自己的
     * 文本撤销（改完按 Enter 或点开别处即提交，见各输入的 onBlur）。
     */
    const el = e.target as HTMLElement | null
    if (el !== null) {
      const tag = el.tagName
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable) return
    }

    const mod = e.metaKey || e.ctrlKey
    if (mod && e.key.toLowerCase() === 'z') {
      e.preventDefault()
      e.stopPropagation()
      if (e.shiftKey) redo()
      else undo()
      return
    }
    if ((e.key === 'Delete' || e.key === 'Backspace') && (sel !== null || selText !== null)) {
      e.preventDefault()
      e.stopPropagation()
      if (selText !== null) removeText(selText)
      else if (sel !== null) removeBox(sel)
      return
    }
    if (e.key === 'Escape') {
      setSel(null)
      setSelText(null)
      return
    }
    const step = e.shiftKey ? 10 : 1
    const arrows: Record<string, [number, number]> = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, -step],
      ArrowDown: [0, step],
    }
    const d = arrows[e.key]
    if (d !== undefined && (sel !== null || selText !== null)) {
      e.preventDefault()
      e.stopPropagation()
      if (selText !== null) nudgeText(d[0], d[1])
      else nudge(d[0], d[1])
    }
  }

  const onFile = (e: React.ChangeEvent<HTMLInputElement>) => {
    const f = e.target.files?.[0]
    e.target.value = ''
    if (f === undefined) return
    if (objectUrlRef.current !== null) URL.revokeObjectURL(objectUrlRef.current)
    const url = URL.createObjectURL(f)
    objectUrlRef.current = url
    /* 本地文件不在台账里 ⇒ 不进任何组（它自己一份源稿） */
    pick({
      key: `file:${f.name}`,
      groupId: null,
      groupName: null,
      label: f.name,
      path: f.name,
      url,
      /* 本地文件没有台账那条成品图 ⇒ 客户视角对它退化成原图 */
      renderedUrl: null,
      w: 0,
      h: 0,
    })
    toasts.push(`打开本地图片：${f.name}，仅本次有效。`)
  }

  const doCopy = (text: string, what: string) => {
    void copyText(text).then((ok) => toasts.push(ok ? `已复制${what}` : '复制不了，用「导入…」手选。'))
  }

  const doImport = () => {
    try {
      const parsed = parseContent(importText)
      commit({ marks, texts })
      setMarks(parsed.marks)
      setTexts(parsed.texts)
      setSel(null)
      setSelText(null)
      setImportOpen(false)
      setImportText('')
      toasts.push(`读进来 ${parsed.marks.length} 个框、${parsed.texts.length} 条文字`)
    } catch (err) {
      toasts.push(`不是导出的 JSON：${String(err instanceof Error ? err.message : err)}`)
    }
  }

  /* ---------- 渲染 ---------- */

  const selMark = marks.find((m) => m.id === sel) ?? null
  const selTextMark = texts.find((t) => t.id === selText) ?? null
  /*
   * 样式配置下拉显示什么：跟着**当前选中框的生效样式**走 —— 对上哪一份配置就显示哪份，
   * 对不上任何一份显示「自定义」；缺省的显示「默认」。
   */
  const activePreset = styleBook.presets.find((p) => p.id === styleBook.activeId) ?? null
  const selFull = selMark === null ? null : fullStyleOf(selMark.style)
  let presetValue = 'default'
  if (selFull !== null) {
    const hit =
      activePreset !== null && sameFullStyle(activePreset.style, selFull)
        ? activePreset
        : styleBook.presets.find((p) => sameFullStyle(p.style, selFull))
    presetValue =
      hit !== undefined
        ? hit.id
        : sameFullStyle(selFull, DEFAULT_FULL_STYLE)
          ? 'default'
          : 'custom'
  }
  const styleChoices = [
    { value: 'default', label: '默认', note: styleNote(DEFAULT_FULL_STYLE) },
    ...styleBook.presets.map((p) => ({
      value: p.id,
      label: p.name,
      note: styleNote(p.style),
    })),
    ...(presetValue === 'custom' ? [{ value: 'custom', label: '自定义' }] : []),
  ]
  const selPx = selMark !== null && src !== null ? pxOf(selMark, src.w, src.h) : null
  /* 面板那四个格按 left/top/width/height 排，`pxOf` 给的是 x/y/w/h —— 这里对一次名 */
  const selVal = selPx === null ? null : { left: selPx.x, top: selPx.y, width: selPx.w, height: selPx.h }
  const pct = (v: number, dim: number) => (dim === 0 ? '—' : `${round1((v / dim) * 100)}%`)

  return (
    <div className={s.wrap} tabIndex={-1} ref={wrapRef} onKeyDown={onKey}>
      <div className={s.bar}>
        {/*
         * 选图（2026-11-30 作者：「这个图我都点不开，而且这个名字也太长了，都覆盖到后面的了
         * ……我希望这个图点开不只是名字，还可以预览，你甚至可以用模态框去选择，而不是下拉菜单」）。
         *
         * ⇒ 下拉整个退场，换成一颗**定宽**的按钮：名字单行省略（不会再顶到后面的按钮上），
         *   点开是带缩略图的模态框 —— 一组几张、各自一份标注，在那里一眼看得出。
         */}
        <button
          type="button"
          className={`${c.btn} ${c.btnSm} ${s.pickBtn}`}
          onClick={() => setPickerOpen(true)}
          title="换一张图。每张各有一份标注。"
        >
          <span className={s.pickName}>{src === null ? '选一张图' : src.label}</span>
          <Icon name="chevronDown" size={12} />
        </button>
        <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={() => fileRef.current?.click()}>
          本地文件…
        </button>
        <input ref={fileRef} type="file" accept="image/*" className={s.file} onChange={onFile} />

        <span className={s.sep} />
        {/* 这张图当前用哪份标注 —— 点开是池子：换一份、改名、清理没人用的 */}
        <button
          type="button"
          className={`${c.btn} ${c.btnSm} ${s.pickBtn}`}
          disabled={src === null || src.key.startsWith('file:')}
          onClick={openPool}
          title="这一张用的标注；点开可以换一份、改名、清理没人用的。"
        >
          <span className={s.pickName}>
            {repo.doc === null ? '标注 · 未命名' : `标注 · ${repo.doc.name}`}
            {repo.doc !== null && repo.doc.assetIds.length > 1 && ` · ${repo.doc.assetIds.length} 张共用`}
          </span>
          <Icon name="chevronDown" size={12} />
        </button>

        <span className={s.sep} />
        <button
          type="button"
          className={`${c.btn} ${c.btnSm} ${grid ? c.btnOn : ''}`}
          onClick={() => setGrid((v) => !v)}
          title="每 50px 一条网格线。"
        >
          网格 50
        </button>
        <button
          type="button"
          className={`${c.btn} ${c.btnSm} ${snap ? c.btnOn : ''}`}
          onClick={() => setSnap((v) => !v)}
          title="拖动吸附到 50 的倍数；关掉按 1px。"
        >
          吸附 50
        </button>
        {/*
          * ★★ **视图切换器**（2026-10-16 第二版）：三段**互斥**，切档只换显示内容 ——
          * 缩放 / 位置 / 尺寸一律不动，两档之间来回切才比得出差别（作者：
          * 「把在看效果和客户视角加一个切换器，我加切换器这个它的其他的都不变了」）。
          */}
        <div className={s.viewSeg} role="group" aria-label="视图">
          {(
            [
              ['edit', '编辑', '拖框、改数，显示网格与手柄。'],
              ['preview', '看效果', '藏起网格与手柄，只看效果。'],
              [
                'client',
                '客户视角',
                '客户端里的成品图，框已画进像素。',
              ],
            ] as const
          ).map(([k, label, tip]) => (
            <button
              key={k}
              type="button"
              className={`${c.btn} ${c.btnSm} ${view === k ? c.btnOn : ''}`}
              /* ★ 再点一次当前这一档 = **反选**：三颗都不亮，只看那张原图（作者 2026-10-17 要的） */
              onClick={() => setView(view === k ? 'none' : k)}
              data-tip={tip}
            >
              {label}
            </button>
          ))}
        </div>

        {/* 撑开：下面的"适应 / 100% / 生成预览 / 比例"靠右排，坐标那一条压在**这一行的行尾** */}
        <span className={c.grow} />
        <span className={s.sep} />
        {/*
          * ★★ 「适应」也要有**选中态**（2026-10-16 作者：「给那个适应加一个选中的那个背景呀，
          * 这样你就知道我有没有点适应了」）—— 判据是 `zoom === 'fit'`（它本身就是这一页的默认档）。
          * ★ 这两颗都顺带 `viewReset()`：图上被拖出去之后，只改缩放档是回不来的（平移是另一本账）。
          */}
        <button
          type="button"
          className={`${c.btn} ${c.btnSm} ${zoom === 'fit' ? c.btnOn : ''}`}
          onClick={() => {
            setZoom('fit')
            viewReset()
          }}
          title="缩放到适应窗口，回到画布中间。"
        >
          适应
        </button>
        <button
          type="button"
          className={`${c.btn} ${c.btnSm} ${zoom === 1 ? c.btnOn : ''}`}
          onClick={() => {
            setZoom(1)
            viewReset()
          }}
          title="按原始像素显示，回到画布中间。"
        >
          100%
        </button>

        {/* 「生成预览」= 拍一张照、不存相册（作者 2026-10-16）：烘一张成品图先看一眼，满意再点保存 */}
        <button
          type="button"
          className={`${c.btn} ${c.btnSm}`}
          disabled={src === null || src.w === 0 || src.key.startsWith('file:') || rendering}
          data-tip={
            src?.key.startsWith('file:')
              ? '本地图片不能生成成品图。'
              : '生成临时成品图，满意再保存。'
          }
          onClick={makePreview}
        >
          {rendering ? '生成中…' : '生成预览'}
        </button>
        <span className={`${s.zoom} ${c.tnum}`}>{Math.round(scale * 100)}%</span>
        {/*
         * ★ 坐标读数**不在工具栏里**（作者：「它一出现就把这一行顶高，图跟着一缩一缩」）——
         *   它挂在画布左下角（见下面 `.readoutFloat`），悬不悬停都不动别处的排版。
         */}
      </div>

      <div className={s.body}>
        {/* 看效果 / 客户视角 / 全不叠 这三档都算"在看"（底换成客户端模态框那个面） */}
        <div className={s.stage} data-preview={view === 'edit' ? 'off' : 'on'} ref={setStageEl}>
          {src === null ? (
            <p className={s.hint}>正在读资产清单…</p>
          ) : (
            <div className={s.pad}>
              <div
                className={s.board}
                ref={boardRef}
                style={
                  {
                    width: src.w * scale,
                    height: src.h * scale,
                    /*
                     * ★★★ **画布上的框与编号按"成品图像素 × 当前缩放"画**（2026-10-16 第二版，
                     * 作者要的是 PS 那条：画布上怎么样显示，最终效果就怎么样、零差别）。
                     *
                     * `--zoom-k` 是现成的机制：`.mark` / `.badge` 都把屏幕尺寸**除以它**
                     * （客户端拿它做"放大看图时视觉大小恒定"）。这里喂的值是
                     * `参考比例 ÷ 当前缩放` ⇒ 除下来正好是 `当前缩放 ÷ 参考比例` 那一档：
                     * 框线 = `2 × z / ref`、编号 = `18 × z / ref` 屏幕像素。
                     *
                     * 而成品图正是按 `ref` 烧的（框线在图上占 `2 / ref` 个像素）——
                     * 它被放大到 `z` 看时也正好是 `2 × z / ref`。**两边逐像素一致。**
                     *
                     * ★ 只有框与编号跟着它走（`.mark` / `.badge`）；手柄、网格、对比层都是
                     *   **工具自己的东西**，不进成品图，所以照旧恒定大小。
                     */
                    /*
                     * ★ `--zoom-k` = 画布比例（适应 / 100%）那一层；**看图缩放那一层的
                     *   `--view-k` 不写在这儿** —— 它由 `rAF` 直接写 DOM（见 `viewApply`），
                     *   写进 React 的 style 就得靠重渲染更新，等于把卡顿请回来。
                     */
                    '--zoom-k': `${refScale(src.w) / (scale || 1)}`,
                    /* 拖的过程中光标说清"抓着"；客户视角常显"可抓"（CSS `.board` 默认画框十字） */
                    cursor: viewPan ? 'grabbing' : clientView ? 'grab' : undefined,
                  } as CSSProperties
                }
                /*
                 * ★ 中键按压拖动 = **平移**（2026-10-17 作者：「鼠标可以中键按压拖动？」）。
                 *   **四个档位通用**（这套缩放/平移是画布的，不是某一档的）；左键仍是画框。
                 *   `preventDefault` 挡掉浏览器 / WebKit 的**中键自动滚动**（不然一边拖一边自己飞）。
                 *   与触控板两指滑同一条账：都只改 `viewPending` 的 `x`/`y`，由 rAF 落笔。
                 */
                onPointerDown={(e) => {
                  if (e.button === 1) {
                    e.preventDefault()
                    const cur = viewRef.current
                    viewPanRef.current = {
                      id: e.pointerId,
                      x: e.clientX,
                      y: e.clientY,
                      ox: cur.x,
                      oy: cur.y,
                    }
                    e.currentTarget.setPointerCapture(e.pointerId)
                    setViewPan(true)
                    return
                  }
                  onBoardDown(e)
                }}
                onPointerMove={(e) => {
                  const pan = viewPanRef.current
                  if (pan !== null && pan.id === e.pointerId) {
                    viewRef.current = {
                      k: viewRef.current.k,
                      x: pan.ox + (e.clientX - pan.x),
                      y: pan.oy + (e.clientY - pan.y),
                    }
                    viewSchedule()
                    return
                  }
                  const p = toImg(e)
                  if (p !== null) setCursor(p)
                }}
                onPointerUp={(e) => {
                  if (viewPanRef.current?.id === e.pointerId) {
                    viewPanRef.current = null
                    setViewPan(false)
                  }
                }}
                onPointerCancel={() => {
                  viewPanRef.current = null
                  setViewPan(false)
                }}
                onPointerLeave={() => setCursor(null)}
                /* 双击 = 复位（缩放与位置都回到 100%）—— 四个档位同一条 */
                onDoubleClick={() => {
                  viewRef.current = { k: 1, x: 0, y: 0 }
                  viewSchedule()
                }}
              >
                <img
                  className={s.img}
                  /* ★ 客户视角 = **成品图**：刚拍过的**预览**优先；没有预览就取仓库那份
                     （＋破缓存戳）；否则 = 原图（框由下面那些 div 画） */
                  src={
                    clientView && previewUrl !== null
                      ? previewUrl
                      : clientView && src.renderedUrl !== null
                        ? `${src.renderedUrl}${src.renderedUrl.includes('?') ? '&' : '?'}v=${renderStamp}`
                        : src.url
                  }
                  alt={src.label}
                  draggable={false}
                  onLoad={(e) => {
                    const el = e.currentTarget
                    setSrc((prev) =>
                      prev === null || (prev.w === el.naturalWidth && prev.h === el.naturalHeight)
                        ? prev
                        : { ...prev, w: el.naturalWidth, h: el.naturalHeight },
                    )
                  }}
                />
                {grid && view === 'edit' && (
                  <span className={s.grid} style={{ backgroundSize: `${GRID * scale}px ${GRID * scale}px` }} />
                )}
                {/*
                 * ★ 客户视角**不叠画**（成品图里已经有框了）—— 再画一层就是双份。
                 * ★ 「全不叠」那一档也一个都不画 —— 就是拿来看"原本的图片"的。
                 */}
                {showMarks &&
                  src.w > 0 &&
                  marks.map((m) => {
                    if (m.off) return null
                    const p = pxOf(m, src.w, src.h)
                    const on = m.id === sel
                    return (
                      <div
                        key={m.id}
                        className={s.mark}
                        data-on={on ? 'yes' : 'no'}
                        style={{
                          left: p.x * scale,
                          top: p.y * scale,
                          width: p.w * scale,
                          height: p.h * scale,
                          /* 框的样子随这一条走（缺省 = CSS 里的 `var(…, 默认)`，与客户端同值） */
                          ...styleVars(m.style),
                        }}
                        onPointerDown={(e) => startDrag(e, m, 'move')}
                      >
                        <span className={s.badge}>{m.step}</span>
                        {m.label.trim() !== '' && (
                          <span
                            className={s.markLabel}
                            data-pos={m.style?.labelPos ?? 'top'}
                          >
                            {m.label}
                          </span>
                        )}
                        {/* 手柄只在「编辑」档露出来（看效果/客户视角/全不叠都是"只看"） */}
                        {view === 'edit' &&
                          (['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'] as const).map((edge) => (
                            <span
                              key={edge}
                              className={s.handle}
                              data-edge={edge}
                              onPointerDown={(e) => startDrag(e, m, 'resize', edge)}
                            />
                          ))}
                      </div>
                    )
                  })}
                {showMarks &&
                  src.w > 0 &&
                  texts.map((t) => (
                    <div
                      key={t.id}
                      className={s.textMark}
                      data-on={t.id === selText ? 'yes' : 'no'}
                      style={
                      {
                      left: `${t.at.left}%`,
                      top: `${t.at.top}%`,
                      '--text-size': `${t.size ?? 10}px`,
                      } as CSSProperties
                      }
                      onPointerDown={(e) => startTextDrag(e, t)}
                    >
                      {t.text}
                    </div>
                  ))}
                {/*
                 * 冲突对比层（作者：「我能不能预览一下这两个呢……看看到底是新不新」）——
                  * 图上再叠两层只读框：**仓库那份**（灰蓝、虚线）与**本机那份**（琥珀、虚线），
                  * 与正在编辑的实框并排看，一眼看出差在哪。不改任何数据，纯展示。
                */}
                {showMarks && diffOpen && conflict !== null && src.w > 0 && (
                  <>
                    {repoMarks !== null &&
                      repoMarks.map((m, i) => {
                        const p = pxOf(m, src.w, src.h)
                        return (
                          <div
                            key={`repo-${i}`}
                            className={s.diffMark}
                            data-which="repo"
                            style={{
                              left: p.x * scale,
                              top: p.y * scale,
                              width: p.w * scale,
                              height: p.h * scale,
                            }}
                          >
                            <span className={s.diffTag}>仓库</span>
                          </div>
                        )
                      })}
                    {conflict.marks.map((m, i) => {
                      const p = pxOf(m, src.w, src.h)
                      return (
                        <div
                          key={`local-${i}`}
                          className={s.diffMark}
                          data-which="local"
                          style={{
                            left: p.x * scale,
                            top: p.y * scale,
                            width: p.w * scale,
                            height: p.h * scale,
                          }}
                        >
                          <span className={s.diffTag}>本机</span>
                        </div>
                      )
                    })}
                  </>
                )}
              </div>
            </div>
          )}
        </div>

        {/* 坐标读数：画布左下角浮着（不占工具栏那一行，悬停不再把画布顶得忽大忽小） */}
        {src !== null && (
          <span className={`${s.readoutFloat} ${c.tnum}`}>
            {cursor === null
              ? '悬停看坐标。'
              : `x ${Math.round(cursor.x)} · y ${Math.round(cursor.y)} (${pct(cursor.x, src.w)}, ${pct(cursor.y, src.h)})`}
          </span>
        )}

        <aside
          className={s.panel}
          /* 点面板**空白** = 收起编辑区（与点画布空白、点列表空白同一条手感） */
          onClick={(e) => {
            if (e.target === e.currentTarget) {
              setSel(null)
              setSelText(null)
            }
          }}
        >
          {/*
            * 这张图 / 这次预览那一条说明 —— **从画布底下搬到面板顶上**（2026-10-16 作者：
            * 「改变位置呀，放到别的地方」）。
            *
            * 它原来是画布下面那行 `.foot`：跟着图一起滚、图一缩放就换地方，读不出"到底变没变"。
            * 面板这一栏与画布并排、位置恒定，读起来才稳。
            * ★ 顺手去掉原文里**字面上露出来的那对 `**`**（markdown 的写法，当普通文字输出时会
            *   把星号原样显示出来），也去掉了时间戳（每次生成预览都跳 —— 正是"变来变去"那份）。
            */}
          <div className={s.info}>
            {src === null ? (
              '正在读资产清单…'
            ) : (
              <>
                {src.path}
                {src.w > 0 && ` · ${src.w} × ${src.h}`}
                {src.sourcePath !== undefined && ` · 原图 ${src.sourcePath}`}

                {clientView
                  ? previewUrl !== null
                    ? ' · 客户视角 · 临时预览；捏合缩放、双击复位。'
                    : ' · 客户视角 · 成品图；捏合缩放、双击复位。'
                  : preview
                    ? ' · 看效果（网格与手柄都藏起来了）'
                    : view === 'none' && ' · 原图，没有任何叠加。'}
              </>
            )}
          </div>

          {/*
            * 源稿那一行：**这一页的正事**（作者 2026-10-16）
            * 「那一个源文件……我希望它是随着这个项目仓库的」—— 存哪儿必须一直摆在眼前。
            *
            * ★ 这里**只说"住在哪儿"**（脏不脏、保存/放弃都在页头那一槽，别两处重复）：
            *   那个小圆点还留着，它按 `data-dirty` 换色，一眼看出这一份动过没有。
            */}
          <div className={s.repoBar} data-dirty={dirty ? 'yes' : 'no'}>
            <span className={s.repoDot} />
            <span className={s.repoText}>
              {src !== null && src.key.startsWith('file:') ? (
                '本地文件：仓库不管它（只能「复制 TS」）'
              ) : repo.path === '' ? (
                '正在读源稿…'
              ) : (
                <span className={s.dim}>{repo.path}</span>
              )}
            </span>
          </div>

          {conflict !== null && (
            <div className={s.conflict}>
              <span>
                {repo.doc === null
                  ? '本机还留着一份草稿，还没进仓库'
                  : '本机草稿比仓库新。'}
                （{new Date(conflict.savedAt).toLocaleString()}）
              </span>
              <span className={s.conflictOps}>
                <button
                  type="button"
                  className={`${c.btn} ${c.btnSm} ${diffOpen ? c.btnOn : ''}`}
                  onClick={() => setDiffOpen((v) => !v)}
                  title="把两版框并排画出来比较。"
                >
                  {diffOpen ? '收起对比' : '看看两份差在哪'}
                </button>
                <button
                  type="button"
                  className={`${c.btn} ${c.btnSm}`}
                  onClick={() => {
                    applySaved(conflict)
                    setConflict(null)
                    setDiffOpen(false)
                    toasts.push('已换成本机那份，记得保存。')
                  }}
                >
                  用本机那份
                </button>
                <button
                  type="button"
                  className={`${c.btn} ${c.btnSm}`}
                  onClick={() => {
                    if (src !== null) clearStore(src.key)
                    setConflict(null)
                    setDiffOpen(false)
                    toasts.push('本机那份已丢掉')
                  }}
                >
                  丢掉它
                </button>
              </span>
            </div>
          )}

          <div className={s.pHead}>
            <span>图层</span>
            <span className={s.dim}>
              {marks.length} 个框{texts.length > 0 ? ` · ${texts.length} 条文字` : ''}
            </span>
            <span className={c.grow} />
            <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={addText} disabled={src === null}>
              ＋ 文字
            </button>
            <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={addBox} disabled={src === null}>
              ＋ 新框
            </button>
          </div>

          <div
            className={s.list}
            /* 点列表**空白**（没落在某一行上）= 收起下面那块编辑区（作者点名的那个手感） */
            onClick={(e) => {
              if (e.target === e.currentTarget) {
                setSel(null)
                setSelText(null)
              }
            }}
          >
            {marks.length === 0 && texts.length === 0 ? (
              <p className={s.empty}>
                还没有内容 —— <b>在图上拖一个框</b>就画出来了（框里拖 = 挪，边上的方点 = 拉，
                方向键 = 微调，⌘Z = 撤销）；也可以点「＋ 文字」加一条说明。
              </p>
            ) : (
              <>
                {marks.map((m, i) => {
                  const p = src === null ? null : pxOf(m, src.w, src.h)
                  return (
                    <div
                      key={m.id}
                      className={s.row}
                      data-on={m.id === sel ? 'yes' : 'no'}
                      onClick={() => {
                        setSel(m.id)
                        setSelText(null)
                      }}
                      role="button"
                      tabIndex={0}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault()
                          setSel(m.id)
                          setSelText(null)
                        }
                      }}
                    >
                      <span className={s.rowBadge}>{m.step}</span>
                      <span className={s.rowName} data-tip={m.note || m.label}>
                        {m.note.trim() === '' ? (
                          m.label.trim() === '' ? (
                            <em className={s.dim}>未命名</em>
                          ) : (
                            m.label
                          )
                        ) : (
                          m.note
                        )}
                      </span>
                      <span className={`${s.rowSize} ${c.tnum}`}>
                        {p === null ? '—' : `${Math.round(p.w)}×${Math.round(p.h)}`}
                      </span>
                      <button
                        type="button"
                        className={s.iconBtn}
                        aria-label="上移一位"
                        title="上移一位。"
                        disabled={i === 0}
                        onClick={(e) => {
                          e.stopPropagation()
                          moveRow(i, -1)
                        }}
                      >
                        <Icon name="chevronDown" size={12} className={ui.caretUp} />
                      </button>
                      <button
                        type="button"
                        className={s.iconBtn}
                        aria-label="下移一位"
                        title="下移一位。"
                        disabled={i === marks.length - 1}
                        onClick={(e) => {
                          e.stopPropagation()
                          moveRow(i, 1)
                        }}
                      >
                        <Icon name="chevronDown" size={12} />
                      </button>
                      <button
                        type="button"
                        className={s.iconBtn}
                        aria-label={m.off ? '显示这个框' : '先藏起来（还留着）'}
                        data-tip={m.off ? '显示这个框' : '先藏起来（还留着）'}
                        onClick={(e) => {
                          e.stopPropagation()
                          toggleOff(m.id)
                        }}
                      >
                        {m.off ? '◌' : '◉'}
                      </button>
                      <button
                        type="button"
                        className={s.iconBtn}
                        aria-label="删掉这个框"
                        title="删掉这个框"
                        onClick={(e) => {
                          e.stopPropagation()
                          removeBox(m.id)
                        }}
                      >
                        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true"><path d="M3 3l6 6M9 3l-6 6" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round"/></svg>
                      </button>
                    </div>
                  )
                })}
                {texts.map((t, i) => (
                  <div
                    key={t.id}
                    className={s.row}
                    data-on={t.id === selText ? 'yes' : 'no'}
                    onClick={() => {
                      setSelText(t.id)
                      setSel(null)
                    }}
                    role="button"
                    tabIndex={0}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault()
                        setSelText(t.id)
                        setSel(null)
                      }
                    }}
                  >
                    <span className={`${s.rowBadge} ${s.rowTextBadge}`}>T</span>
                    <span className={s.rowName} data-tip={t.text}>
                      {t.text.trim() === '' ? <em className={s.dim}>空文字</em> : t.text}
                    </span>
                    <span className={`${s.rowSize} ${c.tnum}`}>{t.size ?? 16}px</span>
                    <button
                      type="button"
                      className={s.iconBtn}
                      aria-label="上移一位"
                      title="上移一位。"
                      disabled={i === 0}
                      onClick={(e) => {
                        e.stopPropagation()
                        moveText(i, -1)
                      }}
                    >
                      <Icon name="chevronDown" size={12} className={ui.caretUp} />
                    </button>
                    <button
                      type="button"
                      className={s.iconBtn}
                      aria-label="下移一位"
                      title="下移一位。"
                      disabled={i === texts.length - 1}
                      onClick={(e) => {
                        e.stopPropagation()
                        moveText(i, 1)
                      }}
                    >
                      <Icon name="chevronDown" size={12} />
                    </button>
                    <button
                      type="button"
                      className={s.iconBtn}
                      aria-label="删掉这条文字"
                      title="删掉这条文字"
                      onClick={(e) => {
                        e.stopPropagation()
                        removeText(t.id)
                      }}
                    >
                      <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true"><path d="M3 3l6 6M9 3l-6 6" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round"/></svg>
                    </button>
                  </div>
                ))}
              </>
            )}
          </div>

          <div className={s.edit}>
            {selTextMark !== null ? (
              <>
                <div className={s.editHead}>
                  <span>文字</span>
                  <span className={s.dim}>
                    {round1(selTextMark.at.left)}, {round1(selTextMark.at.top)} %
                  </span>
                </div>
                <label className={s.noteRow}>
                  <span className={s.numLbl}>内容</span>
                  <textarea
                    className={s.ta}
                    rows={2}
                    value={selTextMark.text}
                    placeholder="写进图里的文字，可换行。"
                    onKeyDown={(e) => e.stopPropagation()}
                    onFocus={() => {
                      textBaseRef.current = { marks, texts }
                    }}
                    onChange={(e) => {
                      if (textBaseRef.current !== null) {
                        commit(textBaseRef.current)
                        textBaseRef.current = null
                      }
                      setTexts(
                        texts.map((t) =>
                          t.id === selTextMark.id ? { ...t, text: e.target.value } : t,
                        ),
                      )
                    }}
                    onBlur={() => {
                      textBaseRef.current = null
                    }}
                  />
                </label>
                <label className={s.noteRow}>
                  <span className={s.numLbl}>字号</span>
                  <input
                    key={`${selTextMark.id}-size-${selTextMark.size ?? 10}`}
                    className={`${c.inp} ${c.tnum} ${s.numInp}`}
                    type="number"
                    min={8}
                    max={200}
                    defaultValue={selTextMark.size ?? 10}
                    data-tip="单位 px，留空用 10。"
                    onKeyDown={onNumKeyDown}
                    onFocus={onNumFocus}
                    onBlur={(e) => setTextSize(selTextMark.id, e.target.value)}
                  />
                </label>
                <div className={s.nums}>
                  <label className={s.num}>
                    <span className={s.numLbl}>X %</span>
                    <input
                      key={`${selTextMark.id}-x-${round1(selTextMark.at.left)}`}
                      className={`${c.inp} ${c.tnum} ${s.numInp}`}
                      type="number"
                      min={0}
                      max={100}
                      step={0.1}
                      defaultValue={round1(selTextMark.at.left)}
                      title="文字左上角的横向百分比位置。"
                      onKeyDown={onNumKeyDown}
                      onFocus={onNumFocus}
                      onBlur={(e) => setTextAt(selTextMark.id, 'left', e.target.value)}
                    />
                  </label>
                  <label className={s.num}>
                    <span className={s.numLbl}>Y %</span>
                    <input
                      key={`${selTextMark.id}-y-${round1(selTextMark.at.top)}`}
                      className={`${c.inp} ${c.tnum} ${s.numInp}`}
                      type="number"
                      min={0}
                      max={100}
                      step={0.1}
                      defaultValue={round1(selTextMark.at.top)}
                      title="文字左上角的纵向百分比位置。"
                      onKeyDown={onNumKeyDown}
                      onFocus={onNumFocus}
                      onBlur={(e) => setTextAt(selTextMark.id, 'top', e.target.value)}
                    />
                  </label>
                </div>
              </>
            ) : selMark === null || selVal === null || src === null ? (
              <p className={s.empty}>点一个框或一条文字查看/编辑</p>
            ) : (
              <>
                <div className={s.editHead}>
                  <span>框 {selMark.step}</span>
                  <span className={s.dim}>
                    {round1(selMark.at.left)}, {round1(selMark.at.top)} · {round1(selMark.at.width)} ×{' '}
                    {round1(selMark.at.height)} %
                  </span>
                </div>
                <div className={s.nums}>
                  {K_KEYS.map((k) => (
                    <label key={k} className={s.num}>
                      <span className={s.numLbl}>{K_LABEL[k]}</span>
                      <input
                        /* 非受控 + key 跟着真值走：拖的时候数字跟着变，打字的时候不被重排打回来 */
                        key={`${selMark.id}-${k}-${Math.round(selVal[k])}`}
                        className={`${c.inp} ${c.tnum} ${s.numInp}`}
                        type="number"
                        defaultValue={Math.round(selVal[k])}
                        title="单位是原图像素。"
                        onKeyDown={onNumKeyDown}
                        onFocus={onNumFocus}
                        onBlur={(e) => {
                          const v = Number(e.target.value)
                          if (Number.isFinite(v)) setField(k, v)
                        }}
                      />
                    </label>
                  ))}
                </div>
                {/* 序号：框上那颗编号，自己填（不必从 1 起，也不必连续） */}
                <label className={s.noteRow}>
                  <span className={s.numLbl}>序号</span>
                  <input
                    /* 打回原值时 key 变一次 —— 受控会把打字打回去，这里与数字格同一套写法 */
                    key={`${selMark.id}-step-${stepBump}`}
                    className={`${c.inp} ${c.tnum} ${s.stepInp}`}
                    type="number"
                    min={1}
                    max={99}
                    defaultValue={selMark.step}
                    title="框上那颗编号，1 到 99；同一份源稿里不许重号。"
                    onKeyDown={onNumKeyDown}
                    onFocus={onNumFocus}
                    onBlur={(e) => setStep(selMark.id, e.target.value)}
                  />
                </label>
                <label className={s.noteRow}>
                  <span className={s.numLbl}>备注</span>
                  <input
                    className={c.inp}
                    value={selMark.note}
                    placeholder="给这一步起名，只写进导出注释。"
                    /* 备注也是可编辑区：止住按键、别冒到页根；改动同样进撤销栈（第一次改前先压一格） */
                    onKeyDown={(e) => e.stopPropagation()}
                    onFocus={() => {
                      noteBaseRef.current = { marks, texts }
                    }}
                    onChange={(e) => {
                      if (noteBaseRef.current !== null) {
                        commit(noteBaseRef.current)
                        noteBaseRef.current = null
                      }
                      setMarks(marks.map((m) => (m.id === selMark.id ? { ...m, note: e.target.value } : m)))
                    }}
                    onBlur={() => {
                      noteBaseRef.current = null
                    }}
                  />
                </label>
                <label className={s.noteRow}>
                  <span className={s.numLbl}>框文字</span>
                  <input
                    className={c.inp}
                    value={selMark.label}
                    placeholder="贴在编号旁，直接烧进图里；留空只显示编号。"
                    onKeyDown={(e) => e.stopPropagation()}
                    onFocus={() => {
                      labelBaseRef.current = { marks, texts }
                    }}
                    onChange={(e) => {
                      if (labelBaseRef.current !== null) {
                        commit(labelBaseRef.current)
                        labelBaseRef.current = null
                      }
                      setMarks(
                        marks.map((m) =>
                          m.id === selMark.id ? { ...m, label: e.target.value } : m,
                        ),
                      )
                    }}
                    onBlur={() => {
                      labelBaseRef.current = null
                    }}
                  />
                </label>
                <div
                  className={s.noteRow}
                  title="框文字贴在框的哪一侧；放不下会被夹回图内。"
                >
                  <span className={s.numLbl}>文字位置</span>
                  <SelectField
                    label="文字位置"
                    size="sm"
                    value={selMark.style?.labelPos ?? 'top'}
                    options={[
                      { value: 'top', label: '上方' },
                      { value: 'right', label: '右侧' },
                      { value: 'bottom', label: '下方' },
                      { value: 'left', label: '左侧' },
                    ]}
                    onChange={(v) => setLabelPos(selMark.id, v as AnnoLabelPos)}
                  />
                </div>
                {/*
                  * 「框的样子」（作者：「有没有图层啊？我可以编辑之类的，比如说改这个框框的圆角这一些」）
                  * ⇒ 圆角 / 线宽 / 编号直径三个数。留空 = 用站点缺省（8 / 2 / 18），
                  *    填了才写进源稿（并随「复制 TS」带给客户端）。
                  * ★ 这三个变量名与客户端 `GuideImage.module.css` **同名同缺省** —— 工作台
                  *   import 不到客户端 CSS，靠这条守口径；改一边就得改另一边。
                  */}
                <div className={s.nums}>
                  {STYLE_KEYS.map(({ key, label, def }) => (
                    <label key={key} className={s.num}>
                      <span className={s.numLbl}>{label}</span>
                      <input
                        key={`${selMark.id}-${key}-${selMark.style?.[key] ?? def}`}
                        className={`${c.inp} ${c.tnum} ${s.numInp}`}
                        type="number"
                        min={1}
                        defaultValue={selMark.style?.[key] ?? def}
                        data-tip={`单位 px，留空用 ${def}。`}
                        onKeyDown={onNumKeyDown}
                        onFocus={onNumFocus}
                        onBlur={(e) => setStyle(selMark.id, key, e.target.value)}
                      />
                    </label>
                  ))}
                </div>
                <div className={s.styleBox}>
                  <div
                    className={s.styleLine}
                    title="选一套配置就套给这个框，新画的框也沿用。"
                  >
                    <span className={s.numLbl}>样式配置</span>
                    <SelectField
                      label="样式配置"
                      size="sm"
                      value={presetValue}
                      options={styleChoices}
                      onChange={pickStylePreset}
                    />
                    <span className={c.grow} />
                    <button
                      type="button"
                      className={`${c.btn} ${c.btnSm}`}
                      onClick={openStyleSave}
                      title="把当前框的样式存成一份配置。"
                    >
                      存为…
                    </button>
                  </div>
                  {styleSaveOpen && (
                    <div className={s.styleLine}>
                      <input
                        className={`${c.inp} ${s.styleName}`}
                        autoFocus
                        maxLength={STYLE_NAME_MAX}
                        value={styleName}
                        placeholder="配置名"
                        onChange={(e) => setStyleName(e.target.value)}
                        onKeyDown={(e) => {
                          e.stopPropagation()
                          if (e.key === 'Enter') confirmStyleSave()
                          if (e.key === 'Escape') setStyleSaveOpen(false)
                        }}
                      />
                      <button
                        type="button"
                        className={`${c.btn} ${c.btnSm} ${c.btnPrimary}`}
                        onClick={confirmStyleSave}
                      >
                        保存
                      </button>
                      <button
                        type="button"
                        className={`${c.btn} ${c.btnSm}`}
                        onClick={() => setStyleSaveOpen(false)}
                      >
                        取消
                      </button>
                    </div>
                  )}
                  <div className={s.styleLine}>
                    <button
                      type="button"
                      className={`${c.btn} ${c.btnSm}`}
                      disabled={marks.length === 0}
                      onClick={applyStyleToAll}
                      title="把这个框的样式套给图里每个框。"
                    >
                      套给全部
                    </button>
                    {activePreset !== null && (
                      <button
                        type="button"
                        className={`${c.btn} ${c.btnSm}`}
                        onClick={removeStylePreset}
                        title={
                          styleDelArmed
                            ? `再点一次删掉「${activePreset.name}」。`
                            : `删掉「${activePreset.name}」，已套用的框不变。`
                        }
                      >
                        {styleDelArmed ? '确认删除' : '删除'}
                      </button>
                    )}
                    <span className={c.grow} />
                    <span className={s.dim}>
                      {activePreset === null ? '新框用默认' : '新框沿用配置'}
                    </span>
                  </div>
                </div>
              </>
            )}
          </div>

          {/*
            * 导出／导入（2026-10-16 作者：「还有这个复制这些，嗯，我不理解，我不知道怎么用」）
            * ⇒ **默认收成一行**，点开才见那三颗 + 一句人话说明。平时不占地方。
            */}
          <div className={s.io}>
            <button
              type="button"
              className={s.ioHead}
              aria-expanded={ioOpen}
              onClick={() => setIoOpen((v) => !v)}
              title="导出坐标，或从 JSON 贴回来。"
            >
              <Icon
                name="chevronDown"
                size={12}
                className={ui.disclosureCaret}
                data-on={ioOpen}
              />
              <span>导出／导入</span>
              <span className={s.dim}>给开发用</span>
            </button>
            {ioOpen && (
              <>
                <div className={s.ioRow}>
                  <button
                    type="button"
                    className={`${c.btn} ${c.btnSm}`}
                    disabled={marks.length === 0 && texts.length === 0}
                    onClick={() => doCopy(jsonOf(marks, texts), ' JSON')}
                  >
                    复制 JSON
                  </button>
                  <button
                    type="button"
                    className={`${c.btn} ${c.btnSm} ${c.btnPrimary}`}
                    disabled={marks.length === 0}
                    onClick={() => doCopy(tsOf(marks), ' TS（marks 那两行）')}
                    title="直接贴回 src/app/guide/openWithGuide.ts 的 marks"
                  >
                    复制 TS
                  </button>
                  <button
                    type="button"
                    className={`${c.btn} ${c.btnSm}`}
                    onClick={() => setImportOpen((v) => !v)}
                  >
                    导入…
                  </button>
                </div>
                {importOpen && (
                  <div className={s.importBox}>
                    <textarea
                      className={s.ta}
                      value={importText}
                      placeholder="把「复制 JSON」那份贴回来（按百分比读）"
                      onChange={(e) => setImportText(e.target.value)}
                    />
                    <div className={s.importOps}>
                      <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={doImport}>
                        读进去
                      </button>
                      <span className={s.dim}>导入会替换现有框，可撤销。</span>
                    </div>
                  </div>
                )}
                <div className={s.tips}>
                  <b>复制 TS</b> = 把这份标注贴回客户端源码 <code>openWithGuide.ts</code> 里的{' '}
                  <code>marks</code>；<b>复制 JSON</b> 是它的原始数据、
                  <b>导入…</b> 把 JSON 贴回来接着编。坐标是<b>百分比</b>，换尺寸才会飘；
                  换图或重裁之后要重量（框跟的是图上的位置，图变了就飘）。
                </div>
              </>
            )}
          </div>
        </aside>
      </div>

      {/*
       * 选图模态框：**带缩略图**（作者 2026-11-30：「不只是名字，还可以预览」），按台账的
       * 分组摆 —— 一组就是一套图，同一份标注会画到这几张上。点一张就切过去。
       */}
      <ModalC14
        open={pickerOpen}
        title="选一张图"
        subtitle="同一组的图按深色 / 浅色分档排，每张各有一份标注；卡片上的序号与教程页序一致，并列出该页说明与对应步骤。"
        size="lg"
        onClose={() => setPickerOpen(false)}
        headerExtra={
          <button
            type="button"
            className={`${c.btn} ${c.btnSm}`}
            onClick={() => {
              setPickerOpen(false)
              setMgrOpen(true)
            }}
          >
            管理分组…
          </button>
        }
      >
        <div className={s.picker}>
          {src !== null && src.key.startsWith('file:') && (
            <p className={s.pickerNote}>当前看的是本地文件：{src.label}（仅本次有效）</p>
          )}
          {groups.map((g, gi) => (
            <section key={g.key} className={s.pickGroup}>
              <h3 className={s.pickGroupName}>
                <span className={`${s.pickGroupNo} ${c.tnum}`}>{gi + 1}</span>
                {g.name}
                <span className={s.pickGroupCount}>
                  {g.items.length} 张 · 各自一份标注
                </span>
              </h3>
              <div className={s.pickGrid}>
                {g.items.map(({ a }, idx) => {
                  const copy = pageCopy.get(a.id.toLowerCase())
                  return (
                    <div
                      key={a.id}
                      className={s.pickCard}
                      data-on={a.id === src?.key ? 'yes' : 'no'}
                    >
                      <button
                        type="button"
                        className={s.pickOpen}
                        onClick={() => {
                          pick(sourceOf(a))
                          setPickerOpen(false)
                        }}
                      >
                        <span className={s.pickThumb}>
                          <img src={assetUrl(a.url)} alt="" loading="lazy" draggable={false} />
                          {/* 整组统一序号：与教程页序 / 客户端「第 n 页」同一套数 */}
                          <span className={`${s.pickNo} ${c.tnum}`}>{idx + 1}</span>
                        </span>
                        <span className={s.pickCardName}>{a.display}</span>
                        {copy !== undefined && (
                          <span className={s.pickMeta}>
                            <span className={s.pickCaption}>{copy.caption}</span>
                            {copy.stepText !== null && (
                              <span className={s.pickStep}>
                                步骤 {copy.stepNo} · {copy.stepText}
                              </span>
                            )}
                          </span>
                        )}
                      </button>
                      {copy !== undefined && (
                        <button
                          type="button"
                          className={s.pickEdit}
                          onClick={() =>
                            setCopyTarget({ tutorial: copy.tutorial, pageIndex: copy.pageIndex })
                          }
                        >
                          编辑文案
                        </button>
                      )}
                      {a.id === src?.key && <span className={s.pickNow}>当前</span>}
                    </div>
                  )
                })}
              </div>
            </section>
          ))}
        </div>
      </ModalC14>

      {/* 同一扇管理分组：建组 / 拉图 / 排序号都在这一框里，回来自动重取选图 */}
      <GroupManagerModal
        open={mgrOpen}
        groups={groupList}
        assets={assets ?? []}
        onClose={() => setMgrOpen(false)}
        onPreview={(a) => setZoomShot(a)}
        onSave={saveGroup}
        onRemove={removeGroup}
      />

      <ImageZoom
        open={zoomShot !== null}
        src={zoomShot === null ? '' : encodeURI(zoomShot.url)}
        alt={zoomShot?.display ?? ''}
        onClose={() => setZoomShot(null)}
      />

      {/* 标注池：一份标注给多张图用；改了这张就另存一份；没人用的在这里清 */}
      <AnnoPoolModal
        open={poolOpen}
        entries={pool}
        currentId={repo.doc?.id ?? null}
        busy={poolBusy}
        onClose={() => setPoolOpen(false)}
        onUse={useAnno}
        onRename={renameAnno}
        onRemove={removeAnno}
      />

      {/* 选图卡片上的「编辑文案」：改这一页说明 + 对应步骤的中文底稿，整份写回教程源 */}
      <TutorialCopyModal
        open={copyTarget !== null}
        target={copyTarget}
        tutorials={tutorials}
        onSaved={(next) => setTutorials(next)}
        onClose={() => setCopyTarget(null)}
      />
    </div>
  )
}
