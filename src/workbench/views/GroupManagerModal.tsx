/*
 * **分组管理器**（2026-10-16 作者）：
 *
 * > 「不能只用文件名去实现，必须有一个去管理它，像那个 catalog 那种的」
 * > 「我如果能自己分一下组，就更方便了。因为有一些事情说的没有自己去动手的更方便」
 *
 * # 它管的是什么
 *
 * **一组 = 归在一起的那几张图**。登记在台账 `presets/assets.toml` 的 `[[groups]]`
 * 里（跟资产一起入库、跟仓库走、编进 catalog），这里就是那份登记的管理界面。
 *
 * 组的顺序就是序号（`[[groups]]` 的数组位置），组里按 `role` 分深浅档、档内再排 1、2、3。
 *
 * # 三条硬规矩（与后端 `Assets::check_groups` 一模一样，界面上先说清）
 *
 * 1. 成员必须指着真资产、同一组里不重复（**空组合法**：先建组、再拉图）；
 * 2. **一张资产至多属于一个组** —— 归类只能有一个答案；
 * 3. `id` 只是登记用的标识（客户端按它认组）：**建好之后不再改**，要换就删了重建。
 *
 * ★ 标注是**一张图一份**（2026-12-06）：组不再决定"哪几张共用一份框"，
 *   所以组可以跨目录、可以十几张，每张各画各的。
 *
 * # 为什么编辑是"改完点保存"而不是"点一下存一次"
 *
 * 这一组是一个**整体**（名字 + 一张张成员），中途的半成品没有意义。所以草稿留在本地、
 * 一次交出去（后端也是整组一起校）。删组另说 —— 那是个独立决定，当场问一句就落。
 */
import { useEffect, useMemo, useRef, useState } from 'react'

import { assetUrl, type AssetView, type GroupView } from '../api'
import { TIERS, tierLabel, tierOf, tierRank } from '../guideTier'
import { PLATFORMS, platformLabel, platformOf, platformRank } from '../guideTier'
import ModalC14 from '../c14/ModalC14'
import PickOrType from '../c14/PickOrType'
import s from '../c14.module.css'
import g from './GroupManagerModal.module.css'

/** 草稿里的一名成员（`display` 只为界面画得好看，落盘只交 `asset` + `role`） */
interface DraftMember {
  asset: string
  display: string
  role: string
}

/* ---------- role 是「一段一段」拼的（2026-12-07 作者：以后可能三个四个属性，也要支持） ---------- */

/**
 * `role` = 用 `-` 连起来的若干段：`light-mac` = 深浅 light + 平台 mac，
 * 以后再加什么（尺寸 / 语言 / 版本）就再往后接一段，**判据不用改数据结构**。
 *
 * 已知的两段各有预设（深浅：浅色 / 深色；平台：macOS / Windows / 通用），
 * 认不出来的段照样能输入 —— 段数不限，空段在保存时丢掉。
 */
const tokensOf = (role: string) => (role.trim() === '' ? [''] : role.split('-').map((t) => t.trim()))

/** 草稿里的拼法**保留空段**（不然刚点出来的格子一打字就没了）；保存前才清 */
const joinTokens = (tokens: string[]) => tokens.map((t) => t.trim()).join('-')

/** 落盘那一份：空段丢掉、首尾分隔符不留 */
const cleanRole = (role: string) =>
  role
    .split('-')
    .map((t) => t.trim())
    .filter((t) => t !== '')
    .join('-')

/** 这一段演什么：认得出就是已知轴，认不出就是自定义属性 */
const axisOf = (token: string): 'theme' | 'platform' | 'other' => {
  if (token.trim() === '') return 'other'
  if (tierOf(token) !== 'other') return 'theme'
  if (platformOf(token) !== 'other') return 'platform'
  return 'other'
}

interface Props {
  open: boolean
  groups: GroupView[]
  /** 全量资产（挑成员用） */
  assets: AssetView[]
  onClose: () => void
  /**
   * 落一次盘（新建或改写）。失败就把话抛出来（调用方转通知）。
   *
   * `order` = 这一组排第几位（0 起）：`[[groups]]` 的数组位置就是序号，界面上的 ↑ ↓ 也是它。
   */
  /** 落一次盘。**交回成功没有**：失败了不许显示"已写进草稿" */
  onSave: (
    id: string,
    name: string,
    members: { asset: string; role: string }[],
    order?: number,
  ) => Promise<boolean>
  /** 删一个组。成员原地变回"未分组" */
  onRemove: (id: string) => Promise<void>
  /** 点缩略图放大看（调用方自己有放大层；不给就不弹） */
  onPreview?: (asset: AssetView) => void
}

/*
 * **档位**：组里按深色 / 浅色分档，档内再按序号排（2026-12-06 作者：
 * 「你要按照深色，浅色，序号分，这样就不会把深色浅色拍成 1234 这种」）。
 *
 * 判据在 `guideTier` 那一处 —— 选图那边分档走的是同一条（`role` 带平台后缀也认）。
 */

/**
 * 组名 → 建议的 id。
 *
 * ★ 只管**文件名里不能有的那些字符**（`/ \ : * ? " < > |` 与空白 ⇒ 全折成 `-`），
 *   **中文照留** —— 作者给东西起名就是中文（「不能只用文件名去实现」这句本身就是中文语境），
 *   逼他再想一个英文 id 是白添一步。后端那两道闸（`check_relative`）也只拦空 / 绝对路径 / `..`，
 *   中文文件名一路通。
 */
function suggestId(name: string): string {
  return name
    .trim()
    .replace(/[\\/:*?"<>|\s]+/g, '-')
    .replace(/^[.-]+/, '')
    .replace(/[.-]+$/, '')
    .slice(0, 60)
}

export default function GroupManagerModal({
  open,
  groups,
  assets,
  onClose,
  onSave,
  onRemove,
  onPreview,
}: Props) {
  /** 正在编辑哪一组；`null` = 新建 */
  const [selId, setSelId] = useState<string | null>(groups[0]?.id ?? null)
  const [draftId, setDraftId] = useState('')
  const [draftName, setDraftName] = useState('')
  const [draftMembers, setDraftMembers] = useState<DraftMember[]>([])
  const [adding, setAdding] = useState(false)
  /** 「添加资产」那扇里的搜索词 */
  const [addQuery, setAddQuery] = useState('')
  const [confirmDel, setConfirmDel] = useState(false)
  const [busy, setBusy] = useState(false)
  /** 行内回执（写进草稿那一刻）—— 框开着时 toast 会被遮罩压住，这里就近说一声 */
  const [flash, setFlash] = useState<string | null>(null)
  const isNew = selId === null

  /* 换选中（或外面数据变了）就把草稿重新铺一遍 —— 草稿是这一组的镜像，不是另一份真相 */
  useEffect(() => {
    if (!open) return
    const g0 = groups.find((x) => x.id === selId) ?? null
    if (g0 === null && selId !== null) {
      /* 选中的那组没了（刚被删掉）⇒ 退到第一组 */
      setSelId(groups[0]?.id ?? null)
      return
    }
    if (g0 === null) {
      setDraftId('')
      setDraftName('')
      setDraftMembers([])
      return
    }
    setDraftId(g0.id)
    setDraftName(g0.name)
    setDraftMembers(
      g0.members.map((m) => ({ asset: m.asset, display: m.display, role: m.role })),
    )
  }, [open, groups, selId])

  /*
   * 每次**打开**都把选中收敛一次：`selId` 的初值取的是挂载那一帧的 `groups`，
   * 那时台账常常还没读回来（空数组）⇒ 一打开就是一张空白的新建表单。
   */
  const wasOpen = useRef(false)
  useEffect(() => {
    if (open && !wasOpen.current) {
      setSelId((prev) =>
        prev !== null && groups.some((g0) => g0.id === prev) ? prev : (groups[0]?.id ?? null),
      )
    }
    wasOpen.current = open
  }, [open, groups])

  /** id → 资产（成员行要显示缩略图；组列表那行也用它） */
  const byId = useMemo(() => new Map(assets.map((a) => [a.id, a])), [assets])

  /** 已经属于**别的**组的资产 id（小写）—— 规矩 2，不许拉进来 */
  const takenElsewhere = useMemo(() => {
    const mine = new Set(draftMembers.map((m) => m.asset.toLowerCase()))
    const out = new Set<string>()
    for (const grp of groups) {
      if (grp.id === selId) continue
      for (const m of grp.members) out.add(m.asset.toLowerCase())
    }
    for (const x of mine) out.add(x)
    return out
  }, [groups, selId, draftMembers])

  /**
   * 能拉进来的候选：**只列图**（image / icon / guide）、且还没进别的组。
   * 模型 / 切片器 / MKP 预设那些进组没有意义，混在列表里只是噪音（2026-12-06 作者截图）。
   */
  const candidates = useMemo(() => {
    const want = addQuery.trim().toLowerCase()
    return assets
      .filter((a) => a.kind === 'image' || a.kind === 'icon' || a.kind === 'guide')
      .filter((a) => !takenElsewhere.has(a.id.toLowerCase()))
      .filter(
        (a) =>
          want === '' ||
          a.display.toLowerCase().includes(want) ||
          a.id.toLowerCase().includes(want),
      )
      .sort((x, y) => x.display.localeCompare(y.display))
  }, [assets, takenElsewhere, addQuery])

  /**
   * 成员按 **平台 → 深浅** 两层摆（2026-12-06 作者：「一组里面再分 mac，win，深浅，排序」）。
   *
   * 序号 = 「平台 + 深浅」这一格里第几张：macOS 浅色 1、2、3；Windows 浅色另数 1、2、3。
   * 平台与深浅都写在成员那一格 `role` 上（`light-mac` / `dark-win`），不另开字段。
   */
  const walls = useMemo(
    () =>
      PLATFORMS.map((pl) => ({
        platform: pl,
        label: platformLabel(pl),
        tiers: TIERS.map((tier) => ({
          tier,
          label: tierLabel(tier),
          items: draftMembers
            .map((m, i) => ({ m, i }))
            .filter((x) => platformOf(x.m.role) === pl && tierOf(x.m.role) === tier),
        })).filter((b) => b.items.length > 0),
      })).filter((w) => w.tiers.length > 0),
    [draftMembers],
  )

  /**
   * 档内上下移。**只跟同档的邻居换位** —— 深浅是内容属性（客户端靠它挑图），
   * 换个位次不该顺手把一张图的档也改了；要换档就改 `role` 那一格。
   */
  const moveMember = (at: number, dir: -1 | 1) => {
    const pl = platformOf(draftMembers[at].role)
    const tier = tierOf(draftMembers[at].role)
    const same = draftMembers
      .map((m, j) => ({ m, j }))
      .filter((x) => platformOf(x.m.role) === pl && tierOf(x.m.role) === tier)
      .map((x) => x.j)
    const p = same.indexOf(at)
    const q = p + dir
    if (q < 0 || q >= same.length) return
    setDraftMembers((ms) => {
      const out = [...ms]
      const a = same[p]
      const b = same[q]
      ;[out[a], out[b]] = [out[b], out[a]]
      return out
    })
  }

  /** 交给后端的那一份：**先按平台、再按深浅聚类**，序号的先后才落得下来（数组位置就是序号） */
  const orderedMembers = () =>
    draftMembers
      .map((m, i) => ({ m, i }))
      .sort(
        (x, y) =>
          platformRank(x.m.role) - platformRank(y.m.role) ||
          tierRank(x.m.role) - tierRank(y.m.role) ||
          x.i - y.i,
      )
      .map((x) => ({ asset: x.m.asset, role: cleanRole(x.m.role) }))

  /* 行内回执 4 秒后自己收走 */
  useEffect(() => {
    if (flash === null) return
    const t = window.setTimeout(() => setFlash(null), 4000)
    return () => window.clearTimeout(t)
  }, [flash])

  const save = async () => {
    const id = isNew ? draftId.trim() : selId
    if (id === null || id === '') return
    setBusy(true)
    try {
      const ok = await onSave(id, draftName, orderedMembers())
      if (isNew && ok) setSelId(id)
      if (ok) setFlash('已写进草稿 · 要保存才进仓库')
    } finally {
      setBusy(false)
    }
  }

  /**
   * 组列表的 ↑ / ↓：**挪位置当场落盘**（与删组同一类 —— 一个独立决定，不做草稿）。
   *
   * 挪的是正在编辑的那一组时，交出去的是**草稿**（名字 / 成员一起带上）——
   * 否则"我正在改名，顺手挪一位"会把改动冲掉。
   */
  const moveGroup = async (grp: GroupView, dir: -1 | 1) => {
    const from = groups.findIndex((x) => x.id === grp.id)
    const to = from + dir
    if (from < 0 || to < 0 || to >= groups.length) return
    setBusy(true)
    try {
      if (selId === grp.id) {
        await onSave(grp.id, draftName, orderedMembers(), to)
      } else {
        await onSave(
          grp.id,
          grp.name,
          grp.members.map((m) => ({ asset: m.asset, role: m.role })),
          to,
        )
      }
    } finally {
      setBusy(false)
    }
  }

  return (
    <ModalC14
      open={open}
      title="管理分组"
      subtitle="一组 = 归在一起的那几张图；登记在台账 `[[groups]]`，跟着仓库走"
      size="xl"
      onClose={onClose}
      footer={
        <>
          <span className={s.grow} />
          <button type="button" className={s.btn} onClick={onClose}>
            关闭
          </button>
        </>
      }
    >
      <div className={g.wrap}>
        {/* 左：组列表 */}
        <div className={g.left}>
          <div className={g.leftHead}>
            <span className={s.dimSrc}>分组 · {groups.length}</span>
            <button
              type="button"
              className={`${s.btn} ${s.btnSm}`}
              onClick={() => {
                setSelId(null)
                setDraftId('')
                setDraftName('')
                setDraftMembers([])
                setAdding(false)
                setConfirmDel(false)
              }}
            >
              + 新建分组
            </button>
          </div>
          <div className={g.leftList}>
            {groups.length === 0 && <div className={s.emptyHint}>还没有分组</div>}
            {groups.map((grp, i) => (
              <div
                key={grp.id}
                className={`${s.row} ${g.grpRow} ${selId === grp.id ? s.rowOn : ''}`}
              >
                {/* 序号 = 它在 `[[groups]]` 里的位置，也就是选图里这几套图的先后 */}
                <span className={`${g.grpIdx} ${s.tnum}`}>{i + 1}</span>
                {grp.members[0] !== undefined && (
                  <img
                    className={g.grpThumb}
                    src={assetUrl(byId.get(grp.members[0].asset)?.url ?? '')}
                    alt=""
                    loading="lazy"
                    draggable={false}
                  />
                )}
                <button
                  type="button"
                  className={g.grpPick}
                  onClick={() => {
                    setSelId(grp.id)
                    setAdding(false)
                    setConfirmDel(false)
                  }}
                >
                  <span className={s.rowName}>
                    {grp.name.trim() !== '' ? grp.name : grp.id}
                  </span>
                  <span className={s.rowMeta}>{grp.members.length} 张</span>
                </button>
                <button
                  type="button"
                  className={g.grpMove}
                  aria-label="这一组上移"
                  title="序号往前挪一位"
                  disabled={busy || i === 0}
                  onClick={() => void moveGroup(grp, -1)}
                >
                  ↑
                </button>
                <button
                  type="button"
                  className={g.grpMove}
                  aria-label="这一组下移"
                  title="序号往后挪一位"
                  disabled={busy || i === groups.length - 1}
                  onClick={() => void moveGroup(grp, 1)}
                >
                  ↓
                </button>
              </div>
            ))}
          </div>
        </div>

        {/* 右：这一组的编辑区 */}
        <div className={g.right}>
          <label className={g.field}>
            <span className={g.fieldLabel}>组名</span>
            <input
              className={s.inp}
              value={draftName}
              placeholder="可留空（界面兜底显示组 id）"
              onChange={(e) => {
                setDraftName(e.target.value)
                if (isNew && draftId === '') setDraftId(suggestId(e.target.value))
              }}
            />
          </label>
          <label className={g.field}>
            <span className={g.fieldLabel}>
              组 id（客户端按它认组：{draftId || '…'}）
            </span>
            <input
              className={s.inp}
              value={draftId}
              disabled={!isNew}
              placeholder="例：open-with"
              onChange={(e) => setDraftId(e.target.value)}
            />
            <span className={s.dimSrc}>
              {isNew
                ? '空白会自动折成 `-`，中文可以。建好之后不再改'
                : '建好之后不再改（改它等于让客户端认不出这一组）'}
            </span>
          </label>

          <div className={g.memHead}>
            <span className={s.dimSrc}>
              成员 · {draftMembers.length} 张
            </span>
            <button
              type="button"
              className={`${s.btn} ${s.btnSm}`}
              disabled={candidates.length === 0}
              onClick={() => setAdding((v) => !v)}
            >
              {adding ? '收起' : '+ 添加资产…'}
            </button>
          </div>

          {adding && (
            <div className={g.addBox}>
              <input
                className={s.inp}
                placeholder="搜名字或 id…"
                value={addQuery}
                onChange={(e) => setAddQuery(e.target.value)}
              />
              {candidates.length === 0 && (
                <div className={s.emptyHint}>
                  {addQuery.trim() === '' ? '没有能加的了（都在别的组里了）' : '没有匹配的图'}
                </div>
              )}
              {candidates.map((a) => (
                <div key={a.id} className={g.listRow}>
                  <button
                    type="button"
                    className={g.rowShot}
                    title={onPreview === undefined ? a.path : '点击放大'}
                    onClick={() => onPreview?.(a)}
                  >
                    <img src={assetUrl(a.url)} alt="" loading="lazy" draggable={false} />
                  </button>
                  <span className={g.rowName} title={a.path}>
                    {a.display}
                  </span>
                  <button
                    type="button"
                    className={`${s.btn} ${s.btnSm}`}
                    onClick={() =>
                      setDraftMembers((ms) => [
                        ...ms,
                        { asset: a.id, display: a.display, role: '' },
                      ])
                    }
                  >
                    加入
                  </button>
                </div>
              ))}
            </div>
          )}

          <div className={g.memList}>
            {draftMembers.length === 0 && (
              <div className={s.emptyHint}>这一组还没有成员，点上面「添加资产…」拉几张进来</div>
            )}
            {/* 表头：两格下拉没标签会看不懂（左边那格是深浅、右边那格是平台） */}
            {draftMembers.length > 0 && (
              <div className={g.listHead}>
                <span className={g.headShot} />
                <span className={g.headNo}>#</span>
                <span className={g.rowName}>图</span>
                <span className={g.headCell}>属性</span>
                <span className={g.headOps} />
              </div>
            )}
            {walls.map((w) => (
              <div key={w.platform} className={g.plat}>
                <div className={g.platHead}>{w.label}</div>
                {w.tiers.map((b) => (
                  <div key={b.tier} className={g.bucket}>
                    <div className={g.bucketHead}>
                      <span className={g.bucketName}>{b.label}</span>
                      <span className={s.rowMeta}>{b.items.length} 张</span>
                    </div>
                    {b.items.map(({ m, i }, k) => (
                      <div key={m.asset} className={g.listRow}>
                        <button
                          type="button"
                          className={g.rowShot}
                          title={onPreview === undefined ? m.display : '点击放大'}
                          onClick={() => {
                            const a = byId.get(m.asset)
                            if (a !== undefined) onPreview?.(a)
                          }}
                        >
                          <img
                            src={assetUrl(byId.get(m.asset)?.url ?? '')}
                            alt=""
                            loading="lazy"
                            draggable={false}
                          />
                        </button>
                        {/* 序号 = 「平台 + 深浅」这一格里的位次，那四张就是 1、2、3、4 */}
                        <span className={`${g.rowNo} ${s.tnum}`}>{k + 1}</span>
                        <span className={g.rowName} title={m.display}>
                          {m.display}
                        </span>
                        {/* 属性段：深浅 / 平台 / 以后加的任何一段，都在这排里编 */}
                        <span className={g.attrs}>
                          {tokensOf(m.role).map((tok, ti) => {
                            const axis = axisOf(tok)
                            const options =
                              axis === 'theme'
                                ? [
                                    { value: 'light', label: 'light' },
                                    { value: 'dark', label: 'dark' },
                                  ]
                                : axis === 'platform'
                                  ? [
                                      { value: 'mac', label: 'mac' },
                                      { value: 'win', label: 'win' },
                                    ]
                                  : /* 新加的一段还没认出来：两套预设都给，挑或者自己打 */
                                    [
                                      { value: 'light', label: 'light' },
                                      { value: 'dark', label: 'dark' },
                                      { value: 'mac', label: 'mac' },
                                      { value: 'win', label: 'win' },
                                    ]
                            return (
                              <span key={ti} className={g.roleCell}>
                                <PickOrType
                                  label={axis === 'theme' ? '深浅' : axis === 'platform' ? '平台' : '属性'}
                                  value={tok}
                                  options={options}
                                  emptyLabel={axis === 'theme' ? '未设' : '属性'}
                                  onChange={(next) =>
                                    setDraftMembers((ms) =>
                                      ms.map((x, j) => {
                                        if (j !== i) return x
                                        const toks = tokensOf(x.role)
                                        toks[ti] = next
                                        return { ...x, role: joinTokens(toks) }
                                      }),
                                    )
                                  }
                                />
                              </span>
                            )
                          })}
                          <button
                            type="button"
                            className={g.grpMove}
                            aria-label="再加一段属性"
                            title="再加一段属性（按 `-` 接在后面）"
                            onClick={() =>
                              setDraftMembers((ms) =>
                                ms.map((x, j) =>
                                  j === i ? { ...x, role: `${joinTokens(tokensOf(x.role))}-` } : x,
                                ),
                              )
                            }
                          >
                            ＋
                          </button>
                        </span>
                        <button
                          type="button"
                          className={g.grpMove}
                          aria-label="这张前移一位"
                          title="这一格里往前挪一位"
                          disabled={k === 0}
                          onClick={() => moveMember(i, -1)}
                        >
                          ↑
                        </button>
                        <button
                          type="button"
                          className={g.grpMove}
                          aria-label="这张后移一位"
                          title="这一格里往后挪一位"
                          disabled={k === b.items.length - 1}
                          onClick={() => moveMember(i, 1)}
                        >
                          ↓
                        </button>
                        <button
                          type="button"
                          className={`${s.btn} ${s.btnSm}`}
                          title="从这一组移出去（它不会删，只是变回未分组）"
                          onClick={() => setDraftMembers((ms) => ms.filter((_, j) => j !== i))}
                        >
                          移出
                        </button>
                      </div>
                    ))}
                  </div>
                ))}
              </div>
            ))}
          </div>

          <div className={g.ops}>
            <button
              type="button"
              className={`${s.btn} ${s.btnPrimary}`}
              disabled={busy || draftId.trim() === ''}
              onClick={() => void save()}
            >
              {busy ? '正在写…' : isNew ? '建立这一组' : '保存这一组'}
            </button>
            {flash !== null && <span className={g.flash}>{flash}</span>}
            {!isNew && (
              <>
                <span className={s.grow} />
                {confirmDel ? (
                  <>
                    <span className={s.dimSrc}>删了之后成员变回"未分组"，图不会动</span>
                    <button
                      type="button"
                      className={`${s.btn} ${s.btnSm}`}
                      onClick={() => setConfirmDel(false)}
                    >
                      取消
                    </button>
                    <button
                      type="button"
                      className={`${s.btn} ${s.btnSm}`}
                      disabled={busy}
                      onClick={() => {
                        void (async () => {
                          setBusy(true)
                          try {
                            await onRemove(selId)
                          } finally {
                            setBusy(false)
                            setConfirmDel(false)
                          }
                        })()
                      }}
                    >
                      确认删除
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    className={`${s.btn} ${s.btnSm}`}
                    onClick={() => setConfirmDel(true)}
                  >
                    删除这个分组
                  </button>
                )}
              </>
            )}
          </div>
        </div>
      </div>
    </ModalC14>
  )
}
