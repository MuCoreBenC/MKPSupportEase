import js from '@eslint/js'
import globals from 'globals'
import tseslint from 'typescript-eslint'
import reactHooks from 'eslint-plugin-react-hooks'
import reactRefresh from 'eslint-plugin-react-refresh'

/* 两条"语法禁区"各自成组，下面按目录拼装：
 *   客户端（`src/app` + 共用件 `src/components`）**两条都要**；
 *   工作台（`src/workbench`，内部工具）只要内联 overflow 那条。 */

/* 内联 style 是 Stylelint 的盲区，overflow 一律写进 CSS Module */
const INLINE_OVERFLOW = [
  {
    selector: "JSXAttribute[name.name='style'] Property[key.name=/^overflow/]",
    message: 'overflow 请写在 CSS Module 里，内联样式会绕过 Stylelint 的滚动条检查',
  },
  {
    selector: "JSXAttribute[name.name='style'] Property[key.value=/^overflow/]",
    message: 'overflow 请写在 CSS Module 里，内联样式会绕过 Stylelint 的滚动条检查',
  },
]

/*
 * 勾选 / 单选一律走共用件 `components/check`（2026-10-17 作者：「我发现我好多地方的
 * 按钮样子不一样…主要是**勾和框统一，圆角，勾的位置**之类的」之后拍的口径）。
 *
 * 为什么用 eslint 硬拦（而不是只靠注释约定）：原生 `<input type=checkbox|radio>` 会被
 * 系统画成"另一套样子"（框、圆角、勾的画法全不由我们定，还会吃 `tokens.css` 里那条
 * 全站 `accent-color` 的印刷机绿）—— 正是这一刀要收掉的那批。写注释挡不住下一个人手写。
 *
 * ★ 只认**字面量** `type="checkbox" / type="radio"`：共用件自己那只是
 *   `type={isRadio ? 'radio' : 'checkbox'}`（表达式），天然不被命中，不用给自己开后门。
 * ★ 预设页那个分段控件（`PresetScopeBar`）的 `type="radio"` 是**刻意藏圆点**的
 *   例外，就地 `eslint-disable` 并写明原因 —— 例外要看得见，不是悄悄放行。
 */
const NATIVE_CHOICE = [
  {
    selector:
      "JSXOpeningElement[name.name='input'] JSXAttribute[name.name='type'][value.value='checkbox']",
    message:
      '勾选 / 单选一律用共用件 `components/check` 的 `Check`，不要写原生 input[type=checkbox]（见该件 check.module.css 头注释）',
  },
  {
    selector:
      "JSXOpeningElement[name.name='input'] JSXAttribute[name.name='type'][value.value='radio']",
    message:
      '勾选 / 单选一律用共用件 `components/check` 的 `Check`，不要写原生 input[type=radio]（见该件 check.module.css 头注释）',
  },
]

/*
 * **原生 `<select>` 一律禁用**（客户端与工作台都禁）。
 *
 * 系统弹出的下拉改不了字号、勾选样式、高度也与旁边的控件对不上；全站用自绘
 * `SelectField`（客户端 `components/field`，工作台 `c14/field` / `components/field`）。
 * 用 eslint 硬拦，不给后门（确实要写例外时必须在旁边写明原因）。
 */
const NATIVE_SELECT = [
  {
    selector: "JSXOpeningElement[name.name='select']",
    message:
      '原生 <select> 已禁用：下拉一律用共用件 `SelectField`（客户端 components/field，工作台 c14/field）',
  },
]

/*
 * **后处理模态框：这一带的定高只许有两个数**（2026-10-18）。
 *
 * 作者连着两轮说「模态框尺寸变化了」，两次都是同一个坏法：板子 / 翻页槽各自内联
 * 写死一个高度数字（板子还按宽度算，实际画出 160 ⇒ 框长高 56）。eslint **量不了
 * 渲染高度**（那是探针的活），但能挡住"又在这里手写一个数"这个动作：
 *   · 结构都从 `src/app/postprocess/metrics.ts` 取（`HERO_H` / `FACTS_SLOT_H`）；
 *   · 内联 `height` 的**数字字面量**在这一带一律报错（变量、CSS 变量、字符串宽高不限）。
 *
 * ★ 只匹配**数字字面量**（`raw` 是纯数字）：`<svg height="12">` 这种字符串
 *   （图标尺寸）是另一类东西，不该被这条误伤。
 */
const POSTPROC_FIXED_HEIGHTS = [
  {
    selector: "JSXAttribute[name.name='style'] Property[key.name='height'] > Literal[raw=/^\\d+(\\.\\d+)?$/]",
    message:
      '这一带的高度只许从 `metrics.ts`（HERO_H）取 —— 内联写死会撑着模态框变大（2026-10-18 三轮踩过）',
  },
  {
    selector: "JSXAttribute[name.name='height'] > Literal[raw=/^\\d+(\\.\\d+)?$/]",
    message: '数值高度只许从 `metrics.ts`（HERO_H）取 —— 见该文件头注释',
  },
]

/*
 * **设置页每一行的标题旁边都必须有一颗 `?`**（2026-11-04）。
 *
 * 作者看到「智能塔位置」那行没有 `?`，原话是：「为什么不能放？缺少了？你写一种那种
 * eslint 那种？机械性的检查要用我们自己的 tooltips」。
 *
 * 起因不是"好看"，而是**一致性**：这一页 27 个 `fieldTitle` 里有 25 个都写着
 * `<Tip text=… />`，缺的那一个会让人以为"这一项没有说明"，而不是"这一项的说明藏起来了"。
 * 上一版这里手写了 `data-tip`（气泡能出来，但没有那颗圈）—— 正是这条要挡掉的那类
 * 半成品：气泡归 `TipLayer` 画，`data-tip` 是它的**认领标记**，不是对外接口。
 *
 * 判据（机器可判、不需要读心）：`className` 是 `s.fieldTitle` 的那个 `div`，
 * 孩子里必须有 `Tip`。两种形态都算：
 *   · `<Tip text={…} />`                      —— 常见形态
 *   · `{cond && <Tip text={…} />}`            —— 条件渲染（`PageSettings` 的主题 / 语言两行）
 *
 * ★ 声明：**设置页之外**不套这条 —— 那里 `data-tip` 挂在按钮 / 文件名 / 路径上是
 *   正当用法（触发物就是那个元素自己，在 `Tip` 的头注释里写着）。这条只管设置页。
 */
const SETTINGS_TITLE_NEEDS_TIP = [
  {
    /*
     * `className={s.fieldTitle}` 的 AST 是
     * `JSXExpressionContainer > MemberExpression[object.name='s'][property.name='fieldTitle']`
     * —— 不是嵌套的 object/property。
     *
     * ★ 两处踩过的坑（都是"规则写了但一条都不报"，靠探针文件才验出来）：
     *   ① `.right.object.name` 是写错的结构（MemberExpression 直接带 `object` / `property`）；
     *   ② `:has(> JSXOpeningElement …)` **不成立** —— `JSXOpeningElement` 不是 `JSXElement`
     *      的 child（esquery 的 `:has(>)` 只看 `children`）。要摸开头标签上的属性，
     *      直接把它写进同一条 descendant 链里。
     */
    selector:
      "JSXElement:not(:has(JSXElement[openingElement.name.name='Tip'])):has(JSXOpeningElement > JSXAttribute[name.name='className'] > JSXExpressionContainer > MemberExpression[object.name='s'][property.name='fieldTitle'])",
    message:
      '设置页的行标题必须带一颗 `<Tip text={…} />`（2026-11-04）：漏了它，用户看到的是"这一项没有说明"',
  },
]

/*
 * **滚动定位只许有一套**（2026-11-04 作者：「大家都用一样的」）。
 *
 * 三件事都是"编译能过、跑起来看着也能用"的坏法，所以按本仓老规矩用 eslint 硬拦
 * （与 `NATIVE_CHOICE` 同一层）：
 *
 *  ① `onClick={onOpenSettings}` 裸传 —— React 把 MouseEvent 当第一个参数塞给
 *     `openSettings(target?: SettingsTargetId)`，`settingsTarget.id` 变成事件对象，
 *     结果就是"跳过去了但没定位"。必须包一层并显式带落点常量。
 *  ② 业务层 import 底层 `glideTo` —— 滚过去/落位补测/绿底/6 秒淡出是一整套，
 *     拆开就会出现"有的定位不亮、有的亮法不一样"。`locate.ts` 自己不 import `glideTo`
 *     （它用 `glideIntoView`），所以这条不需要给自己开后门。
 *  ③ `openSettings('postproc-tower')` 这种字面量落点 —— 落点常量只有
 *     `settings/targets.ts` 一处；三个入口各写一个字符串，漏改一处就静默失效。
 *
 * ★ 整套判据（含"定位件唯一 / 绿底唯一 / 例外白名单"）在 `scripts/check-locate.mjs`，
 *   挂在 `npm run lint` 末尾，CI 已在跑这条命令 —— 自动生效、不需要人工跑。
 */
const LOCATE_SINGLE_ENTRY = [
  {
    selector:
      "JSXAttribute[name.name='onClick'] > JSXExpressionContainer > Identifier[name='onOpenSettings']",
    message:
      '「去设置」的 onClick 必须包一层并带落点常量（onClick={() => onOpenSettings(SETTINGS_TARGET_TOWER)}）—— 裸传会把鼠标事件当成落点 id',
  },
  {
    selector:
      "ImportDeclaration[source.value=/components\\/scroll\\/glide$/] ImportSpecifier[imported.name='glideTo']",
    message:
      '业务层不许直接调底层 glideTo —— 滚动定位走 components/scroll/locate.ts（滚 + 落位 + 绿底是一整套）',
  },
  {
    selector:
      "CallExpression[callee.name=/^(openSettings|onOpenSettings)$/] Literal[value='postproc-tower']",
    message:
      '落点 id 不许写字面量 —— 从 settings/targets.ts 引 SETTINGS_TARGET_TOWER（唯一出处）',
  },
]

/*
 * **界面文案写死中文一律硬拦**（2027-01-02 作者：「凡是涉及到语言的，一定要复用四语化，
 * 就是说你都不能直接把中文写进去，写进去直接报错」）。
 *
 * 判据是 AST 级的三条选择器（注释不在 AST 里，天然豁免 —— 全仓的中文注释不受影响）：
 *   ① `JSXText`        —— JSX 正文里手写的中文；
 *   ② `Literal`        —— 字符串字面量（含 JSX 属性的字符串值，如 `title="上移"`）；
 *   ③ `TemplateElement` —— 模板串。带变量的句子走 `t(key, { 占位符 })`，不走模板拼接。
 *
 * ★ 范围只盖 **MKP 客户端**（src/app + src/components + src/api）；`src/workbench` 是
 *   内部工具、界面本来就是中文，不在这条闸里。白名单（数据 / 演示 / 测试文件，中文是
 *   "内容"不是"文案"）在文件末尾那块统一关掉本规则 —— 例外要成清单，不许悄悄放行。
 */
const RAW_CJK = [
  {
    selector:
      "JSXText[value=/[\\u3400-\\u4dbf\\u4e00-\\u9fff\\uf900-\\ufaff]/]",
    message:
      '界面文案写死了中文 —— 一律走 i18n（t()/msg()，键进 src/i18n 四语）；注释不受这条管',
  },
  {
    selector:
      "Literal[value=/[\\u3400-\\u4dbf\\u4e00-\\u9fff\\uf900-\\ufaff]/]:not(CallExpression[callee.object.name='console'] Literal)",
    message:
      '字符串字面量写死了中文 —— 一律走 i18n（console.* 的开发日志豁免；数据 / 演示文件在 eslint.config.js 末尾的白名单里显式列出）',
  },
  {
    selector:
      "TemplateElement[value.raw=/[\\u3400-\\u4dbf\\u4e00-\\u9fff\\uf900-\\ufaff]/]:not(CallExpression[callee.object.name='console'] TemplateElement)",
    message:
      '模板串写死了中文 —— 带变量的句子走 t(key, { 占位符 })，不走模板拼接（console.* 的开发日志豁免）',
  },
]

export default tseslint.config(
  /* 构建产物一律不扫。
     target 是 `tauri build` 之后才出现的 —— 里面有 tauri-codegen 生成的资产 .js
     （压缩过的二进制字节），eslint 会在那上面报 Parsing error。本地一跑 build 就红，
     CI 上因为 target 不入库反而看不见，是个只在本机出现的假故障。

     建了 workspace（b04 Task 13）之后产物目录搬到了仓库根，所以几个都要列：
     根上的 `target` 是新的，`src-tauri/target` 是切换之前留下的，
     `target-workbench` 是后厨工作台那一份（CARGO_TARGET_DIR，与客户端 target 分开）。 */
  {
    ignores: [
      'dist',
      'node_modules',
      'target',
      'target-workbench',
      'src-tauri/target',
      'src-tauri/gen',
      '.scratch',
    ],
  },
  {
    files: ['src/**/*.{ts,tsx}'],
    extends: [js.configs.recommended, ...tseslint.configs.recommended],
    languageOptions: {
      ecmaVersion: 2022,
      globals: globals.browser,
    },
    plugins: {
      'react-hooks': reactHooks,
      'react-refresh': reactRefresh,
    },
    rules: {
      ...reactHooks.configs.recommended.rules,
      'react-refresh/only-export-components': ['warn', { allowConstantExport: true }],
      'no-restricted-syntax': ['error', ...INLINE_OVERFLOW, ...NATIVE_SELECT, ...LOCATE_SINGLE_ENTRY],
    },
  },
  /*
   * 客户端这一侧**多一条**：勾选 / 单选必须走共用件（见上面 `NATIVE_CHOICE`）。
   * 工作台（`src/workbench`）不在这块里 —— 它是内部工具，有自己那套控件语言。
   *
   * ★ 这里必须把 `INLINE_OVERFLOW` 一起带上：flat config 里后一块会把同一条规则
   *   **整条覆盖**掉，漏带就等于把上面那条 overflow 检查从客户端删了。
   */
  {
    files: ['src/app/**/*.{ts,tsx}', 'src/components/**/*.{ts,tsx}'],
    rules: {
      'no-restricted-syntax': [
        'error',
        ...INLINE_OVERFLOW,
        ...NATIVE_SELECT,
        ...NATIVE_CHOICE,
        ...LOCATE_SINGLE_ENTRY,
        ...RAW_CJK,
      ],
    },
  },
  /*
   * API 层（bridge / contract / mock）也有用户可见句子（错误回执、演示数据），
   * 同样进 CJK 闸；mock / mockServer 在末尾白名单里关。
   */
  {
    files: ['src/api/**/*.{ts,tsx}'],
    rules: {
      'no-restricted-syntax': [
        'error',
        ...INLINE_OVERFLOW,
        ...NATIVE_SELECT,
        ...NATIVE_CHOICE,
        ...LOCATE_SINGLE_ENTRY,
        ...RAW_CJK,
      ],
    },
  },
  /*
   * 后处理模态框那一带多一条：定高只许来自 `metrics.ts`（见 `POSTPROC_FIXED_HEIGHTS`）。
   * ★ 同样要把前两组**一起带上**（flat config 后一块整条覆盖同一条规则）。
   */
  {
    files: ['src/app/postprocess/**/*.{ts,tsx}'],
    rules: {
      'no-restricted-syntax': [
        'error',
        ...INLINE_OVERFLOW,
        ...NATIVE_SELECT,
        ...NATIVE_CHOICE,
        ...POSTPROC_FIXED_HEIGHTS,
        ...LOCATE_SINGLE_ENTRY,
        ...RAW_CJK,
      ],
    },
  },
  /*
   * 设置页多一条：行标题旁边必须有那颗 `?`（见上面 `SETTINGS_TITLE_NEEDS_TIP`）。
   * ★ 同样要把前几组**一起带上** —— flat config 里后一块会把同一条规则整条覆盖掉。
   */
  {
    files: ['src/app/settings/**/*.{ts,tsx}'],
    rules: {
      'no-restricted-syntax': [
        'error',
        ...INLINE_OVERFLOW,
        ...NATIVE_SELECT,
        ...NATIVE_CHOICE,
        ...SETTINGS_TITLE_NEEDS_TIP,
        ...LOCATE_SINGLE_ENTRY,
        ...RAW_CJK,
      ],
    },
  },
  /*
   * **CJK 硬闸的白名单**（2027-01-02）：下面这些文件里的中文是**内容**（演示数据、
   * 测试夹具、语言自己写自己），不是界面文案 —— 整条语法闸关掉。新增文件要进来，
   * 必须在这里显式列名；"忘了这条闸存在"不是进白名单的理由。
   */
  {
    files: [
      'src/i18n/**/*.{ts,tsx}',
      'src/api/mock.ts',
      'src/api/mockServer/**/*.{ts,tsx}',
      'src/dev/**/*.{ts,tsx}',
      /* 涂胶实验室（内部调试页，不在客户端路由里，界面本来就是中文） */
      'src/app/glueLab/**/*.{ts,tsx}',
      /* 单位 token 的键 = 解析出来的数据原文（'层' / '次' / '秒'），必须与数据一致 */
      'src/app/shared/dataLabel.ts',
      'src/**/*.test.ts',
      'src/**/*.test.tsx',
    ],
    rules: {
      'no-restricted-syntax': 'off',
    },
  },
)
