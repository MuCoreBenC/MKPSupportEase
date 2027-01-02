/*
 * 浏览器演示用的**目录登记**（`catalog.files[]`）—— 一处事实两个消费者：
 *
 *   1. `mock.ts::getRuntimeCatalog()` 的 `files` 栏（预设页的云端表按它列 MKP / 切片器配置）
 *   2. `files.ts::resolveVersionFiles()` 里那一支 MKP —— **真机就是从目录查的**
 *      （`ipc/presets.rs::version_files_dto` 调 `catalog.file_of(machine, version)`）
 *
 * 2026-10-06 把这一份从 `mock.ts` 挪出来：以前只喂 ①，「这个 combo 的套餐」那一支
 * 用的是上游老命名（`machine_catalog.json` 的 `presetFile` = `A1.toml` / `A1F.toml`）。
 * 两个后果：**同一份文件在一处叫 `A1.toml`、在另一处叫 `A1-standard.toml`**；
 * 而消费端按 `{机型}-{版本小写}.toml` 找文件（`workbench/app/build.rs` §命名），
 * 老命名永远对不上 —— 首页套餐会一律显示「缺」。所以这里收成一份，两支共用。
 */

import type { RuntimeCatalogFile } from '../contract'

/**
 * 一条切片器配置（`bbs_config`）的登记。
 *
 * 9 条只差「文件名 / 落点目录 / 机型 / 字节数」这四列，写成一个函数 —— 手抄九遍
 * 抄错一格比少一条难查得多（那四列就是真机那份 catalog 里的原值）。
 */
/** 假 sha：由名字推出来的（同一份恒定、不同份不同）—— 演示数据也要自洽 */
function fakeSha(seed: string): string {
  let h = 0
  for (const ch of seed) h = (h * 31 + ch.charCodeAt(0)) >>> 0
  return h.toString(16).padStart(8, '0').repeat(8)
}

function bbsConfig(
  fileName: string,
  dir: string,
  machineId: string,
  size: number,
): RuntimeCatalogFile[] {
  return [
    {
      kind: 'bbs_config',
      fileName,
      path: `${dir}${fileName}`,
      machineId,
      versionId: '',
      sha256: fakeSha(fileName),
      size,
    },
  ]
}

/**
 * 浏览器演示里的引导图（真 id + 真 path；字节在构建期装配进 dist）。
 *
 * ★ 目录里**必须**有对应的 `kind = 'guide'` 条目：前端按 `assets/<path>` 去目录查 SHA，
 *   查不到就当作"这一处还没有图"⇒ 引导与教程**整块不出图**（只显示文字）。
 */
export const MOCK_GUIDE_ASSETS = [
  { id: 'guide-open-with-light', path: 'guides/open-with-light.rendered.webp' },
  { id: 'guide-open-with-dark', path: 'guides/open-with-dark.rendered.webp' },
  { id: 'guide-bambu-advanced', path: 'guides/bambu-advanced.compressed.webp' },
  { id: 'guide-bambu-script', path: 'guides/bambu-script-box.rendered.webp' },
  { id: 'guide-bambu-menu', path: 'guides/bambu-menu.rendered.frame.webp' },
  { id: 'guide-bambu-devmode', path: 'guides/bambu-devmode.rendered.webp' },
  { id: 'guide-reslice-plate-menu-dark', path: 'guides/reslice-plate-menu-dark.compressed.webp' },
  { id: 'guide-reslice-plate-switch-dark', path: 'guides/reslice-plate-switch-dark.compressed.webp' },
  { id: 'guide-bbs-support', path: 'guides/bbs-support-settings.frame.webp' },
  { id: 'guide-bbs-support-material', path: 'guides/bbs-support-interface-material.frame.webp' },
  { id: 'guide-bbs-glue-contact-region', path: 'guides/bbs-glue-contact-region.frame.webp' },
  { id: 'guide-calib-z-xy-params', path: 'guides/calib-z-xy-params.frame.webp' },
] as const

/** 一张引导图在演示数据里的"版本"（`AssetState.sha256` 与目录条目共用这一个） */
export function mockGuideSha(assetId: string): string {
  return fakeSha(`guide:${assetId}`)
}

/**
 * 浏览器演示用的图片教程（真形状；文字与 `presets/tutorials.toml` 一致，只带中文底稿——
 * 其余三册缺译时客户端按规矩回落中文）。
 */
export const MOCK_TUTORIALS = [
  {
    id: 'reslice',
    name: '重新切片让参数生效',
    title: '重新切片让参数生效',
    lead: '参数已经写进预设文件，但切片器不会自己知道 —— 要回它那边重新切片一次。',
    note: '每次在 MKP 改了参数，都要在 Bambu Studio 里动一下任意参数（比如切换打印板），「切片单盘」才会重新可用。',
    steps: [
      { text: '点击打印板类型，展开下拉菜单' },
      { text: '点另一块打印板（当前是纹理 PEI 就点增稳低温），右上「切片单盘」会亮起' },
      { text: '再点回原本的打印板（比如纹理 PEI）' },
      { text: '点「切片单盘」重新切片' },
    ],
    pages: [
      {
        asset: 'guide-reslice-plate-menu-dark',
        step: 1,
        caption: '打印板类型下拉菜单：展开后选另一块打印板（例：增稳低温打印板）',
      },
      {
        asset: 'guide-reslice-plate-switch-dark',
        step: 2,
        caption: '切到增稳低温打印板后，右上「切片单盘」按钮亮起',
      },
    ],
  },
  {
    id: 'postproc',
    name: '后处理脚本怎么填',
    title: '后处理脚本怎么填',
    lead: '切片软件不会自己跑后处理，要在这个框里填一次命令。',
    note: '也可以在首选项里打开「开发者模式」',
    steps: [
      { text: '回本软件点「复制脚本」' },
      { text: '切片软件里切到「工艺」，点「高级」', note: '普通模式看不到这一项' },
      { text: '参数列表拉到底，切到「其他」' },
      { text: '找到「后处理脚本」，把命令粘进去' },
    ],
    pages: [
      {
        asset: 'guide-bambu-advanced',
        step: 2,
        platform: 'macos',
        caption: 'Bambu Studio 准备页：「工艺」那一行的「高级」开关',
      },
      {
        asset: 'guide-bambu-script',
        step: 4,
        platform: 'macos',
        caption: '「其他」页签拉到最底：「后处理脚本」空框',
      },
      {
        asset: 'guide-bambu-menu',
        platform: 'macos',
        caption: 'macOS 菜单栏里 Bambu Studio 的「设置…」',
      },
      {
        asset: 'guide-bambu-devmode',
        platform: 'macos',
        caption: '首选项「其他」页：「开发者模式」开关',
      },
      {
        asset: 'guide-calib-z-xy-params',
        caption: '这些参数不要去改它；先校准 Z 轴，再校准 X、Y',
      },
    ],
  },
  {
    id: 'material',
    name: '筏层耗材设置',
    title: '筏层耗材设置',
    lead: '开启「仅涂模型接触区域」时不用设置支撑/筏层界面；没有开启时，要把每个模型的支撑/筏层界面设成主体那一槽。',
    steps: [
      { text: '开启「仅涂模型接触区域」时不用改；没有开启时，选中模型 → 支撑 → 支撑/筏层界面。' },
      { text: '把这一项改成该模型主体用的那一槽。' },
    ],
    pages: [],
  },
  {
    id: 'support-guide',
    name: '工艺页 · 支撑设置教程',
    title: '支撑设置教程',
    lead: '不需要导入 BBS 工艺预设，打开模型后在支撑设置里改下面这几项即可。',
    note: '开启「仅涂模型接触区域」（MKP 软件里：参数页 → 涂胶）：只改下面这几项，顶部接触面层数 3 层。它能识别哪一层需要涂胶、哪一层不需要，层数多一点更好打印。\n关闭「仅涂模型接触区域」：顶部接触面层数 1 层，还要把「支撑/筏层界面」改成打印用的耗材（例如 1 PETG），并勾选「界面材料不用于主体」。',
    profilesVisible: false,
    profiles: [
      {
        id: '0.2',
        label: '0.2 喷嘴',
        sections: [
          {
            id: 'hybrid-tree',
            label: '混合树',
            items: [
              { key: 'enable_support', kind: 'check', label: '开启支撑' },
              { key: 'support_type', label: '类型', value: '树状(自动)' },
              { key: 'support_style', label: '样式', value: '混合树' },
              { key: 'support_threshold_angle', label: '阈值角度', value: '30°' },
              { key: 'support_on_build_plate_only', kind: 'check', label: '仅在打印板生成' },
              { key: 'support_remove_small_overhang', kind: 'check', label: '移除小悬空' },
              {
                key: 'support_interface_filament',
                visible: false,
                label: '支撑/筏层界面',
                value: '1 PETG',
                hint: '不开「仅涂模型接触区域」时，改成打印用的耗材（例：1 PETG）',
              },
              {
                key: 'support_interface_not_for_body',
                kind: 'check',
                visible: false,
                label: '界面材料不用于主体',
                hint: '不开「仅涂模型接触区域」时勾选',
              },
              { key: 'support_top_z_distance', label: '顶部Z距离', value: '0 mm' },
              { key: 'support_interface_top_layers', label: '顶部接触面层数', value: '3 层' },
              { key: 'support_interface_spacing', label: '顶部接触面线距', value: '0 mm' },
              { key: 'tree_support_tip_diameter', label: '尖端直径', value: '0.1 mm' },
            ],
          },
          {
            id: 'normal',
            label: '普通支撑',
            items: [
              { key: 'enable_support', kind: 'check', label: '开启支撑' },
              { key: 'support_type', label: '类型', value: '普通(自动)' },
              { key: 'support_style', label: '样式', value: '网格' },
              { key: 'support_threshold_angle', label: '阈值角度', value: '30°' },
              { key: 'support_top_z_distance', label: '顶部Z距离', value: '0 mm' },
              { key: 'support_interface_top_layers', label: '顶部接触面层数', value: '3 层' },
              { key: 'support_interface_spacing', label: '顶部接触面线距', value: '0 mm' },
            ],
          },
        ],
      },
      {
        id: '0.4',
        label: '0.4 喷嘴',
        sections: [
          {
            id: 'hybrid-tree',
            label: '混合树',
            items: [
              { key: 'enable_support', kind: 'check', label: '开启支撑' },
              { key: 'support_type', label: '类型', value: '树状(自动)' },
              { key: 'support_style', label: '样式', value: '混合树' },
              { key: 'support_threshold_angle', label: '阈值角度', value: '30°' },
              { key: 'support_on_build_plate_only', kind: 'check', label: '仅在打印板生成' },
              { key: 'support_remove_small_overhang', kind: 'check', label: '移除小悬空' },
              {
                key: 'support_interface_filament',
                visible: false,
                label: '支撑/筏层界面',
                value: '1 PETG',
                hint: '不开「仅涂模型接触区域」时，改成打印用的耗材（例：1 PETG）',
              },
              {
                key: 'support_interface_not_for_body',
                kind: 'check',
                visible: false,
                label: '界面材料不用于主体',
                hint: '不开「仅涂模型接触区域」时勾选',
              },
              { key: 'support_top_z_distance', label: '顶部Z距离', value: '0 mm' },
              { key: 'support_interface_top_layers', label: '顶部接触面层数', value: '3 层' },
              { key: 'support_interface_spacing', label: '顶部接触面线距', value: '0 mm' },
              { key: 'tree_support_tip_diameter', label: '尖端直径', value: '0.1 mm' },
            ],
          },
          {
            id: 'normal',
            label: '普通支撑',
            items: [
              { key: 'enable_support', kind: 'check', label: '开启支撑' },
              { key: 'support_type', label: '类型', value: '普通(自动)' },
              { key: 'support_style', label: '样式', value: '网格' },
              { key: 'support_threshold_angle', label: '阈值角度', value: '30°' },
              { key: 'support_top_z_distance', label: '顶部Z距离', value: '0 mm' },
              { key: 'support_interface_top_layers', label: '顶部接触面层数', value: '3 层' },
              { key: 'support_interface_spacing', label: '顶部接触面线距', value: '0 mm' },
            ],
          },
        ],
      },
    ],
    steps: [
      { text: '打开 Bambu Studio 并载入模型，切到「工艺」→「支撑」，打开「高级」开关。' },
      { text: '勾选「开启支撑」，类型选「树状(自动)」，样式选「混合树」，阈值角度填 30°。' },
      { text: '勾选「仅在打印板生成」和「移除小悬空」。' },
      { text: '在「树状支撑」里把「尖端直径」改成 0.1 mm。' },
      { text: '在「高级」里把「顶部Z距离」改成 0 mm、「顶部接触面层数」改成 3 层、「顶部接触面线距」改成 0 mm。' },
      { text: '其余参数不用改，直接回到预览重新切片。' },
    ],
    pages: [
      {
        asset: 'guide-bbs-support',
        caption: '支撑设置面板：红字几项按上表改（截图以 0.2 喷嘴为例，0.4 喷嘴相同）',
      },
      {
        asset: 'guide-bbs-support-material',
        caption: '不开「仅涂模型接触区域」时：把支撑/筏层界面设成打印耗材，并勾选「界面材料不用于主体」',
      },
      {
        asset: 'guide-bbs-glue-contact-region',
        inline: true,
        caption: '参数页 → 涂胶 → 仅涂模型接触区域',
      },
    ],
  },
] as const

export function mockCatalogFiles(): RuntimeCatalogFile[] {
  return [
    {
      kind: 'mkp_preset',
      fileName: 'A1-standard.toml',
      path: 'delivery/mkp/presets/A1-standard.toml',
      machineId: 'A1',
      versionId: 'STANDARD',
      sha256: '0'.repeat(64),
      size: 2048,
    },
    {
      kind: 'mkp_preset',
      fileName: 'A1-fast.toml',
      path: 'delivery/mkp/presets/A1-fast.toml',
      machineId: 'A1',
      versionId: 'FAST',
      sha256: '1'.repeat(64),
      size: 2048,
    },
    {
      /* 「内容异常」那一档的演示：盘上有它、但与目录对不上，而且哪儿都查不出它是哪一版 */
      kind: 'mkp_preset',
      fileName: 'A1mini-standard.toml',
      path: 'delivery/mkp/presets/A1mini-standard.toml',
      machineId: 'A1_MINI',
      versionId: 'STANDARD',
      sha256: '2'.repeat(64),
      size: 2048,
    },
    {
      /*
       * ★★ 2026-10-14：**「未获取 → 下载」主路径的演示份**（本机没有它 ⇒ 三态是
       * 「未获取」⇒ 操作列是可点的「下载」）。原三份把 已下载 / 旧版本 / 内容异常
       * 三档都占了，云端表里**没有一行是普通的"未获取"** —— 最常见的那条路
       * （点了下载 → 水位走完 → 变「本地已有」）在演示里反而走不到。
       * 机型 / 版本照真机 catalog 补（A1 mini 也有 fast 版）。
       */
      kind: 'mkp_preset',
      fileName: 'A1mini-fast.toml',
      path: 'delivery/mkp/presets/A1mini-fast.toml',
      machineId: 'A1_MINI',
      versionId: 'FAST',
      sha256: '3'.repeat(64),
      size: 2048,
    },
    /*
     * 切片器那一类的交付文件（`bbs_config`）：预设页按 `kind` 把它分流进
     * 「切片器配置 → 云端」——MKP 档**不列它**（2026-10-02 作者截图里混进 MKP 表的就有它）。
     *
     * ★ 2026-10-13 补齐到 **9 条**（文件名 / 落点 / 机型 / 字节数照真机那份
     *   `preset-data/production/delivery/catalog.json` 逐条抄）—— 原来是 1 条，只为让预设页那张表有行。
     *   现在它多了一个消费者：**工艺页的「MKP 工艺」档**（那 9 份减去已下载的，
     *   就是"还没下载"那几份灰着列出来的那一批）。条数不实，那一档在预览里就看不到东西。
     */
    ...bbsConfig('MKPProcess A1 0.2 0.10.json', 'assets/bbs/Process/0.2mm/', 'A1', 1308),
    ...bbsConfig('MKPProcess A1 0.4 0.20.json', 'assets/bbs/Process/0.4mm/', 'A1', 1332),
    ...bbsConfig('MKPProcess A1 mini 0.2 0.10.json', 'assets/bbs/Process/0.2mm/', 'A1_MINI', 1315),
    ...bbsConfig('MKPProcess A1 mini 0.4 0.20.json', 'assets/bbs/Process/0.4mm/', 'A1_MINI', 1301),
    ...bbsConfig('MKPProcess P1S 0.2 0.10.json', 'assets/bbs/Process/0.2mm/', 'P1S', 1906),
    ...bbsConfig('MKPProcess P1S 0.4 0.24.json', 'assets/bbs/Process/0.4mm/', 'P1S', 1872),
    ...bbsConfig('MKPProcess P2S 0.4 0.24.json', 'assets/bbs/Process/0.4mm/', 'P2S', 1264),
    ...bbsConfig('MKPProcess X1 0.2 0.10.json', 'assets/bbs/Process/0.2mm/', 'X1C', 1904),
    ...bbsConfig('MKPProcess X1 0.4 0.24.json', 'assets/bbs/Process/0.4mm/', 'X1C', 1925),
    {
      /*
       * 图标（`icon`）：**不归预设页** —— 它是资源，由自己的资源体系消费。
       * 登记在 catalog 里只为钉住一条判据：「登记了」不等于「预设页要显示」
       * （同截图的 `a1.svg`）。
       */
      kind: 'icon',
      fileName: 'a1.svg',
      path: 'assets/icons/a1.svg',
      machineId: 'A1',
      versionId: '',
      sha256: '4'.repeat(64),
      size: 2400,
    },
    /* 引导图：登记了才能按 `assets/<path>` 查到 SHA（见 `MOCK_GUIDE_ASSETS` 那段） */
    ...MOCK_GUIDE_ASSETS.map((a) => ({
      kind: 'guide',
      fileName: a.path.split('/').at(-1) ?? '',
      path: `assets/${a.path}`,
      machineId: '',
      versionId: '',
      sha256: mockGuideSha(a.id),
      size: 0,
    })),
  ]
}
