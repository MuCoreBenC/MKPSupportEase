/**
 * 客户端与工作台用到的 localStorage 键，**全部收在这一处**。
 *
 * 作者还没定这套名字（方案 §6-12），所以先集中：将来改名是把这里改掉，
 * 不是去页面里翻。
 *
 * C4 收口后的现状：**三格底账（说明书 / 本机预设 / 使用中）已经退役** ——
 * 它们的对应物住在新世界（catalog / `mkp/` / `run/active-preset.json`，
 * 全部走 Rust 侧 `atomic_write`），localStorage 不再承载任何底账。
 * 留在这里的**全是纯前端偏好**（排序 / 搜索词 / 抽屉宽度 / 显示模式）。
 *
 * `cloud` 那格（模拟云端，只服务工作台那个 `ClientDataPackage` 演示管道）
 * 2026-10-04 随 `ClientDataPackage` 一并退役 —— 真实发布契约是 `catalog.path` + Git，
 * 不再有「假的云端数据结构」这一格。
 */
export const STORAGE = {
  /**
   * 预设页的「置顶」集合（一串 pinKey，JSON 数组）。**纯前端的排序偏好**，
   * 不是底账 —— 它只影响那一张表的先后。
   */
  clientPresetsPinned: 'mkp.A40.presets.pinned',

  /**
   * 参数页的「最近搜索」词表（一串搜索词，JSON 数组）。**纯前端的输入偏好**，
   * 不是底账 —— 它只影响搜索框那个下拉里的几条。
   *
   * 与上面几格一样：值沿用原来的、一个字不改，名字还没定，所以先收到这里。
   */
  clientParamsSearchHistory: 'mkp.A40.params.searchHistory',

  /**
   * 设置页「自定义数据源地址」打过的地址（一串 URL，JSON 数组，新的在前）。
   *
   * **纯前端的输入偏好**，不是底账：它只是让人少敲一遍以前那条开发地址。
   * 记的是"点过应用的那一串"，**探不通的也在里面**（探不通的最需要回来改个字符）；
   * 所以这一行里有没有某条地址，不等于它当时生效过 —— 生效与否看页面那句话。
   * 真正生效的是哪一条由后端 `run/app-state.json` 的 `presetSource` 说了算。
   */
  clientPresetSourceHistory: 'mkp.A40.settings.presetSourceHistory',

  /** 参数页「修改历史」悬浮抽屉的宽度（px，JSON 数字）。同样是纯前端偏好 */
  clientParamsHistoryDrawerW: 'mkp.A40.params.historyDrawerW',

  /**
   * 「选择预设」抽屉的宽度（px，JSON 数字）。纯前端偏好。
   *
   * 三页共用同一格（首页 / 参数页 / 校准页）—— 它们是同一颗抽屉，宽度也该是同一个，
   * 免得"在参数页拖宽了、到校准页又变窄"这种别扭。见 `shared/useDrawerWidth`。
   */
  clientPresetPickerW: 'mkp.A40.presets.pickerW',

  /**
   * 工艺页（BBS 预设查看器）的偏好：看全部还是跟 BBS 一样、抽屉宽度。
   * （「并排还是浮层」2026-10-13 改成按窗口宽度自动决定，不再落盘。）
   * **全是纯前端的显示偏好** —— 这一页不写盘（本机目录那个端点是只读的），
   * 所以都不承载底账。
   *
   * ★ `clientBbsTheme`（`mkp.A40.bbs.light`）**2026-10-12 退役**：那一页的深浅改成
   * 跟随应用主题（`useIsDark()`），不再自己记一格。用户盘上可能还留着那个旧值 ——
   * 留着不用即可（这是"换落点当成全新应用"那条口径，不写迁移逻辑）。
   */
  clientBbsView: 'mkp.A40.bbs.view',
  clientBbsDrawerW: 'mkp.A40.bbs.drawerW',
  /**
   * 右侧「详情」栏的宽度（px，JSON 数字）。2026-10-13 加：底条整条退场、
   * 那一栏搬到了右边，宽度与左抽屉走**同一套**拖宽手感（`shared/useDrawerWidth`：
   * 拖宽 + 三态吸附 + 键盘 + 记住宽度）。同样是纯前端偏好。
   */
  clientBbsRailW: 'mkp.A40.bbs.railW',
  /* ★ `clientBbsDrawerMode`（`mkp.A40.bbs.drawerMode`）2026-10-13 退役：并排 / 浮层
     改成按窗口宽度自动决定（与报告页同一个判据），旧值留着不用即可（同上口径）。 */

  /**
   * 默认用哪个切片软件打开模型（`system` / `bambu` / `orca` / `custom`，见 shared/slicer）。
   * 纯前端偏好。`custom` 时配套的那个应用见 `clientSlicerApp`。
   */
  clientSlicer: 'mkp.A40.slicer',

  /**
   * 从磁盘指定的那个切片软件（`{ name, path }`，见 `SlicerApp`）—— 设置页下拉
   * 「其他应用…」挑出来的。切回内置档**不删它**（下次想切回来不用重挑）。
   * 同样是纯前端偏好。
   */
  clientSlicerApp: 'mkp.A40.slicer.app',

  /**
   * 报告页导出框里那个「保存位置」（**上一次选过的父目录**）。
   *
   * 纯前端偏好，不是底账：它只决定框打开时路径胶囊里先写哪一串。真正往哪儿写由
   * 后端说了算（目录不在了会照实报"建不出保存位置"），所以记住一个失效的路径不会骗人。
   * 空串 = 还没选过 ⇒ 用后端给的默认值（`<桌面>/MKP-导出报告`，见 `ipc::report::DESKTOP_EXPORT_DIR`）。
   */
  clientReportExportDir: 'mkp.A40.report.exportDir',

  /**
   * 报告页左栏**标了星的记录 id**（一串 `_meta.json` 基名，JSON 数组）。
   *
   * 纯前端偏好：星标只是"这条我要回头找"，不是账 —— 记录本身由后端只读那棵
   * `gcode_history/` 树说了算。记录被删掉之后这里会留一条没人认领的 id，
   * 渲染时按现有列表现取交集，不会冒出一行空的。
   */
  clientReportStarred: 'mkp.A40.report.starred',

  /**
   * 导出框信息页那颗「导出时启用压缩」（布尔，2026-11-03）。纯前端偏好，**默认开**。
   *
   * 真 ⇒ 三件套打成一个 `<基名>.zip`；假 ⇒ 散着复制到 `<基名>/` 里。
   * 作者：默认打开，**用户关了一次就记住他的改动** —— 这里存的就是用户改过之后的那一格
   * （没存过 = 开）。与上一格同理：它只决定界面上那颗开关打开时的样子，
   * 真正往盘上写什么由后端照这一格办。
   */
  clientReportExportZip: 'mkp.A40.report.exportZip',

  /**
   * **要不要弹"保存之后的引导提示"**（布尔，2026-10-17）。纯前端偏好。
   *
   * 现在管的是"参数已保存 → 要不要回切片器重切"那一屏（`app/guide/ResliceNotice`，
   * 参数页与校准页共用同一句话）—— 作者要的是**一处关、处处关**：提示里的
   * 「不再显示」与设置页「引导」那一格**写的是同一个键**（见 `app/guide/guidesPref`）。
   *
   * **没设过 = 显示**（`true`）：默认是"问一句"，用户明确关掉才不弹。
   */
  clientShowGuides: 'mkp.A40.guide.show',

  /**
   * **应用内操作引导要不要出现**（布尔，2026-11-30）。纯前端偏好。
   *
   * 管的是两样一起：页面上贴目标按钮的**悬浮提示**（`app/onboard/TourLayer`），
   * 与首页底部按钮栏里那颗**教程胶囊**（`app/home/GuideEntry`）。关掉后两样都不出现；
   * 再打开会从头再走一遍（见 `app/onboard/onboardPref`）。
   *
   * **没设过 = 显示**（出厂值取 `presets/client-defaults.toml` 的 `[Client] OnboardShow`）。
   * 与上面那格「保存后的重新切片提示」是**两个开关**：一个管提示，一个管这套引导。
   */
  clientOnboard: 'mkp.A40.onboard.show',

  /**
   * 每一趟操作引导走到哪儿了（`{ [tourId]: { step, done } }`，JSON）。
   *
   * 纯前端偏好：它只决定"这一趟下次还提不提示"。读坏 / 越界一律当"还没开始"
   * （`app/onboard/engine.ts` 的 `normalizeProgress`）—— 不许一个坏值把引导永久关掉。
   * 设置页「重看引导」与开关的"关掉再打开"都清这一格。
   */
  clientOnboardTours: 'mkp.A40.onboard.tours',

  /**
   * **悬浮「教程」入口拖到哪儿了**（`{ left, top }`，像素，相对页面容器左上角；
   * 2026-11-30）。纯前端偏好。
   *
   * 没设过 = 跟着 CSS 的默认位（左 32px、上边距按内容区高度成比例）。
   * 拖过之后用像素记住；容器变小会被夹回可见范围。
   * **引导"从头再来"时清掉**（`resetOnboard`）—— 关掉再打开 / 重看引导，位置也回默认。
   */
  clientOnboardPos: 'mkp.A40.onboard.pos',

  /**
   * 用户点过「忽略」的那一版软件更新（版本号字符串，JSON）。纯前端偏好，不是底账：
   * 它只压标题栏那枚「可更新」胶囊和那条自动通知，不影响设置页的检查结果，
   * 也不拦手动下载。云端发了新版（版本号不同）就自动恢复提示。
   */
  clientIgnoredUpdateVersion: 'mkp.A40.update.ignoredVersion',

  /**
   * 后处理进度的**每步节奏**缓存（`{ [stepId]: msPerMB }`，JSON）——
   * `useSmoothPercent` 拿它当"这一步通常多久"的先验（跨运行学习，2026-10-14 作者批）。
   *
   * 逐行扫的那几步（`parse` / `pass1` / `pass2` / `write`）耗时**∝ 文件大小**，
   * 所以存的是**每 MB 多少毫秒**：换文件大小（大切片 / 小切片）也能直接用。
   * 第一次跑没有它 —— 退化为"运行内的实测速率"，跑完一步就学会了。
   *
   * **这是缓存、不是底账**：丢了只是下次重新学，不影响任何数据。
   */
  clientPostProcessPace: 'mkp.A40.postprocess.pace',
} as const

/**
 * 抹掉**本程序写下的全部 localStorage 偏好**（设置页「清理数据」用，2026-11-01）。
 *
 * ★ 为什么要它：盘上那棵树由后端 `clear_app_data` 删，但"置顶哪些行 / 抽屉多宽 /
 *   切片器指到哪儿"这些是 WebView 自己的，Rust 那侧碰不到。不一起清的话，
 *   重开之后预设全没了、置顶表却还在——那是最难解释的一种"没清干净"。
 *
 * ★ 按前缀扫而不是逐个键名删：`STORAGE` 里以后加一格不必记得来这里补一句。
 *   本程序写下的键一律以 `mkp` 开头（`mkp.A40.…` / `mkp.wb.…` / `mkpse.boot.…`）。
 *
 * 存的是**纯前端偏好**，丢了只是下次回到出厂摆法 —— 不属于业务数据。
 */
export function clearClientPrefs(): void {
  try {
    const doomed: string[] = []
    for (let i = 0; i < localStorage.length; i += 1) {
      const key = localStorage.key(i)
      if (key !== null && key.startsWith('mkp')) doomed.push(key)
    }
    for (const key of doomed) localStorage.removeItem(key)
  } catch {
    /* 存储不可用（隐私模式 / 配额满）就没有东西要清 —— 不挡"清理数据"这一步 */
  }
}

