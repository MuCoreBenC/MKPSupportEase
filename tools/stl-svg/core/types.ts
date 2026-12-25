/** 工作台与 CLI 共用的类型与默认参数 —— 这里是唯一真相，别处不许再抄一份数值 */

export type Role = 'plate' | 'pad' | 'mark' | 'glyph' | 'text' | 'ignore'

export const ROLES: Role[] = ['plate', 'pad', 'mark', 'glyph', 'text', 'ignore']

export const ROLE_CN: Record<Role, string> = {
  plate: '底板',
  pad: '刻度块',
  mark: '细线',
  glyph: '刻字',
  text: '真字',
  ignore: '丢弃',
}

export type Pt = [number, number]

export interface GeomOptions {
  /** 朝上面阈值：投影 = 所有朝上面的并集，所以默认几乎为 0 */
  nzMin: number
  /** 平板件没有上下之分：法线取绝对值，翻了面的也算（平板自动打开） */
  absNormals: boolean
  /** 面模式：一个面 = 一条轮廓，不做边抵消（平板自动打开） */
  faceMode: boolean
  /** 顶点焊接精度 mm */
  weld: number
  /** 共线简化垂距 mm（三角化模型用） */
  tol: number
  /**
   * 面模式下的简化垂距 mm，默认 0 = 不简化。
   * OBJ 的 n 边形本来就是模型自己的最小表达（每面约 22 点），再简化省不到一半，
   * 却会把字形孔洞的「桥」削掉，0 / o / 星号会填成一坨。
   */
  tolFace: number
  /** 按顶面高度分层求环，对付共面干扰 */
  byZ: boolean
  /** 分层桶高 mm */
  zBucket: number
  /** 丢弃面积小于此值的环 mm² */
  minLoopArea: number
  /** 岔口选边的转法：cw = 最顺时针，ccw = 经典面遍历 */
  walk: 'cw' | 'ccw'
  /** 朝上面跨多个高度（有斜面）时改用三角面填充，几何精确但点多 */
  triFallback: boolean
  /** 判定「算不算同一个高度」的容差 mm */
  flatTol: number
  /** 输出坐标小数位 */
  decimals: number
}

export interface GroupOptions {
  /** 尺寸聚类容差 mm：尺寸相近即算同一批刻度块 */
  padSizeTol: number
  /** 成批的最小重复次数 */
  padMinCount: number
  /** 刻度块最小边长 mm */
  padMinSize: number
  /** 细线长宽比阈值 */
  markRatio: number
  /** 刻字尺寸上限 mm */
  glyphMax: number
  /** 编号方向 */
  order: 'x' | 'y'
  /** 编号起值 / 步长 / 小数位 */
  valueFrom: number
  valueStep: number
  valueDecimals: number
}

export interface ThemeOptions {
  bg: string
  plateFill: string
  plateStroke: string
  plateWidth: number
  padFill: string
  padStroke: string
  padWidth: number
  markFill: string
  markStroke: string
  markWidth: number
  glyphFill: string
  glyphStroke: string
  glyphWidth: number
  hoverFill: string
  hoverStroke: string
  /** hover 的描边宽度。不写这一项，hover 就会漏用角色宽度或选中宽度，两种悬停永远不一致 */
  hoverWidth: number
  /**
   * 悬停只改描边，填充留角色自己的色。
   * CSS 没法「取消上一条声明」，所以实现是：勾上后就不生成 fill 那一行。
   * 把 hover 填充调成半透明并不能透出原色 —— 一个元素只有一份 fill，改了就是顶掉。
   */
  hoverKeepFill: boolean
  selFill: string
  selStroke: string
  selWidth: number
  /** 选中态单独用一套悬停样式；关掉时「选中 + 悬停」与「悬停」完全一致 */
  dualHover: boolean
  onHoverFill: string
  onHoverStroke: string
  onHoverWidth: number
  onHoverKeepFill: boolean
}

export interface HitOptions {
  /** 哪些角色可点 —— 线条也要能点 */
  clickableRoles: Role[]
  selectMode: 'single' | 'multi'
  /** 热区外扩 mm：细线太细不好点 */
  hitGrow: number
  /** 命中用图形本身还是额外矩形 */
  hitShape: 'path' | 'rect'
  /** 把热区框画出来（默认不画，只在需要核对时开） */
  showHit: boolean
}

export interface TextOptions {
  /** 载入后自动把刻字聚成文本行 */
  autoRuns: boolean
  /** 粗成行时允许的最大间隙（× 全局字号），只用来找「同一行有哪些字」 */
  lineGap: number
  /** 同一行内相邻字的最大间隙（× 本行字号），超过就断成两段 */
  charGap: number
  /** 判定「在同一行」所需的跨行重叠比 */
  overlap: number
  /** 字号 = 行高 × 该系数 */
  sizeFactor: number
  /** 基线微调 mm（正数往下） */
  baselineNudge: number
  fontFamily: string
  fontWeight: number
  /** 行宽对齐方式 */
  letterFit: 'textLength' | 'letterSpacing' | 'none'
  /** 小于该尺寸且接近方形的单独成符号项 */
  symbolMax: number
  /** 对照层：把原折线刻字描边叠在真字下面 */
  ghost: boolean
}

/** 一段文本：记住原刻字的包围盒与方向，用真字按它对齐 */
export interface TextRun {
  id: string
  text: string
  /** 原刻字整段的包围盒（SVG 坐标，mm） */
  bbox: [number, number, number, number]
  vertical: boolean
  /** 旋转角度（度），竖排默认 90 */
  rotate: number
  fontSize: number
  /** 沿排版方向的目标长度 = 原包围盒对应边长 */
  runLength: number
  anchor: 'start' | 'middle' | 'end'
  /** 成员图形 id（= 原来的折线刻字） */
  members: string[]
  /** 是否已填文案 */
  filled: boolean
  hit: boolean
  symbol: boolean
}

/** 具名配色套：套名 → 相对「内置默认」的差异 */
export type Palettes = Record<string, Partial<ThemeOptions>>

/**
 * 与模型无关的偏好：换模型时可以继承。
 * 其余（几何 / 分组 / 热区 / 角色改动 / 文案）都跟这块板的图形绑死 —— 一块板上
 * 「这根线是底板」硬套到另一块板的相近位置只会出错，所以绝不跨模型。
 * `text` 段要拆着看：字体栈 / 字重 / 行宽对齐是审美，行间隙那些是按本板字号实测出来的。
 */
export const MODEL_FREE = {
  whole: ['theme', 'palette'] as const,
  text: ['fontFamily', 'fontWeight', 'letterFit'] as const,
}

export interface Config {
  geom: GeomOptions
  group: GroupOptions
  theme: ThemeOptions
  hit: HitOptions
  text: TextOptions
  /** 当前选中哪一套配色；导出的 config.json 顺带记录这份产物用的是哪一套 */
  palette?: string
  /** 各套配色的手工改动（只存差异），换套无损靠它 */
  palettes?: Palettes
  /** 文案与手工调整，按包围盒就近匹配复用 */
  texts?: TextPatch[]
  /** 手工改过的图形角色 / 隐藏 / 刻度值 */
  shapes?: ShapePatch[]
}

export interface TextPatch {
  match: { center: [number, number]; size: [number, number] }
  text: string
  fontSize?: number
  anchor?: 'start' | 'middle' | 'end'
  rotate?: number
  hit?: boolean
}

/** 手工改过的图形（角色 / 隐藏 / 刻度值），按包围盒就近认回来 */
export interface ShapePatch {
  match: { center: [number, number]; size: [number, number] }
  role?: Role
  hidden?: boolean
  value?: number
  label?: string
}

/** 一个连通体转出来的图形 */
export interface Shape {
  id: string
  role: Role
  /** 闭环，已简化；SVG 单位 = mm，y 已翻转 */
  loops: Pt[][]
  /** 未闭合（模型有洞或法线翻转）：描边画出来，别静默吞掉 */
  open: boolean
  /** 用三角面填充画的（有斜面的壳体）：nonzero 填充、不描边 */
  tri?: boolean
  bbox: [number, number, number, number]
  w: number
  h: number
  area: number
  z: number
  points: number
  /** pad 的刻度值与标签，由自动编号或手工指定 */
  value?: number
  label?: string
  index?: number
  hidden?: boolean
  locked?: boolean
}

export interface Doc {
  model: string
  /** [0, 0, W, H]，单位 mm */
  viewBox: [number, number, number, number]
  shapes: Shape[]
  texts: TextRun[]
  stats: {
    triangles: number
    vertices: number
    components: number
    bbox: [number, number, number, number, number, number]
    thickness: number
    rawPoints: number
    points: number
    ms: number
    /** 文本行数与其中待填文案的行数 */
    runs: number
    pending: number
    /** 实际用来投影的平面（自动摆正的结果）：XY / XZ / YZ */
    plane: string
  }
}

export const DEFAULT_GEOM: GeomOptions = {
  nzMin: 0.000001,
  absNormals: false,
  faceMode: false,
  weld: 0.001,
  tol: 0.02,
  tolFace: 0,
  byZ: false,
  zBucket: 0.05,
  minLoopArea: 0,
  walk: 'cw',
  triFallback: true,
  flatTol: 0.01,
  decimals: 3,
}

export const DEFAULT_GROUP: GroupOptions = {
  padSizeTol: 0.3,
  padMinCount: 3,
  padMinSize: 3,
  markRatio: 4,
  glyphMax: 3,
  order: 'x',
  valueFrom: 0.5,
  valueStep: -0.1,
  valueDecimals: 1,
}

/**
 * 默认浅色：Apple 浅色那套中性灰阶（分组底 #F2F2F7、卡片白、分隔 #C6C6C8、
 * 次要元素 systemGray #8E8E93），强调色用 systemRed #FF3B30 —— 他不要蓝绿。
 */
export const DEFAULT_THEME: ThemeOptions = {
  bg: '#f2f2f7',
  plateFill: '#ffffff',
  plateStroke: '#c6c6c8',
  plateWidth: 0.18,
  padFill: '#f7f7f9',
  padStroke: '#aeaeb2',
  padWidth: 0.18,
  markFill: '#8e8e93',
  markStroke: '#00000000',
  markWidth: 0,
  glyphFill: '#1c1c1e',
  glyphStroke: '#00000000',
  glyphWidth: 0,
  hoverFill: '#ff3b3014',
  hoverStroke: '#ff3b30',
  hoverWidth: 0.3,
  hoverKeepFill: false,
  selFill: '#ff3b3026',
  selStroke: '#ff3b30',
  selWidth: 0.45,
  dualHover: false,
  onHoverFill: '#ff3b3033',
  onHoverStroke: '#ff3b30',
  onHoverWidth: 0.55,
  onHoverKeepFill: false,
}

export const DEFAULT_HIT: HitOptions = {
  clickableRoles: ['pad', 'mark'],
  selectMode: 'single',
  hitGrow: 0.5,
  hitShape: 'path',
  showHit: false,
}

export const DEFAULT_TEXT: TextOptions = {
  autoRuns: false,
  lineGap: 4,
  charGap: 0.9,
  overlap: 0.35,
  sizeFactor: 1.32,
  baselineNudge: 0,
  fontFamily: 'system-ui, "Microsoft YaHei", sans-serif',
  fontWeight: 400,
  letterFit: 'textLength',
  symbolMax: 3,
  ghost: false,
}

export const DEFAULTS: Config = {
  geom: DEFAULT_GEOM,
  group: DEFAULT_GROUP,
  theme: DEFAULT_THEME,
  hit: DEFAULT_HIT,
  text: DEFAULT_TEXT,
}

export const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v))

/** 安全栏，不是审美限制 */
export const LIMITS = {
  nzMin: [0, 0.5],
  weld: [0.0001, 0.05],
  tol: [0, 0.3],
  tolFace: [0, 0.3],
  zBucket: [0.01, 5],
  minLoopArea: [0, 5],
  flatTol: [0, 1],
  decimals: [1, 4],
  padSizeTol: [0, 3],
  padMinCount: [2, 20],
  padMinSize: [0.5, 20],
  markRatio: [1.5, 20],
  glyphMax: [0.5, 12],
  hitGrow: [0, 3],
  width: [0, 2],
  charGap: [0.1, 4],
  lineGap: [0.5, 12],
  overlap: [0, 0.9],
  sizeFactor: [0.5, 2.5],
  baselineNudge: [-3, 3],
  symbolMax: [0.5, 12],
} as const
