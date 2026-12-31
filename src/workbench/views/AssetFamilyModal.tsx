/*
 * **同族 · 压缩 一体**（2026-12-05）。
 *
 * > 「族类和压缩的模态框合并了」「可以看压缩前后的信息，尺寸，大小」
 * > 「可以不改变尺寸只改格式」「点击那个图片，看到尺寸大小」
 * > 「可以预览，就是不落盘的感觉……关掉模态框记得回收掉」
 *
 * # 两块
 *
 * 左：族员表（原图 / 各派生件），每行带 `宽×高 · 体积 · 格式`；行上能删、能用。
 * 右：选中那张的大图 + 压缩面板（源 / 格式 / 尺寸 / 质量 / 目标 / 预览）。
 *
 * **源就是左边选中的那一行**（作者：「我左边点击哪个，右侧的源也要一起切换」）——
 * 右边只把它显示出来，不再给第二个下拉，省得两边各选一套。
 *
 * # 目标：按比例还是按大小
 *
 * 作者要的是「原图百分之五十的大小」，所以目标有两种说法，都由**后端**换算成字节上限：
 * 按比例（源文件字节 × n%）与按大小（≤ n KB），两个都给时取更严的那个。
 * 有损格式（jpg / 有损 webp）先退质量、**尺寸一个像素都不动**；退到看着还算清楚的下限
 * 还不够（以及 png / 无损 webp 根本没有质量档）才缩尺寸。
 *
 * # 预览为什么不落盘
 *
 * 走 `wb_asset_compress_preview`：后端只在内存里 decode → resize → encode → base64，
 * 一个字节都不写。所以关掉弹窗时**没有临时文件要回收**，把 state 丢掉就行。
 */
import { useEffect, useMemo, useRef, useState } from 'react'

import { assetUrl, isAppError, wb } from '../api'
import type { AssetList, AssetView, FamilyEntry } from '../api'
import ImageZoom from '../components/ImageZoom'
import ModalC14 from '../c14/ModalC14'
import SelectField from '../c14/field/SelectField'
import s from './AssetFamilyModal.module.css'

interface Props {
  open: boolean
  asset: AssetView | null
  onClose: () => void
  /** 台账变了（删派生件 / 生成并采用）：整页清单以后端回的那份为准 */
  onChanged: (next: AssetList) => void
  onError: (text: string) => void
}

/** 与后端 `CompressOptions.format` 同一串（`webp` 有损 / `webp-lossless` 无损） */
type Format = 'webp' | 'webp-lossless' | 'png' | 'jpg'
type Mode = 'keep' | 'scale' | 'exact'
/** 目标怎么说：不限 / 源文件的百分之几 / 不超过多少 KB */
type Goal = 'none' | 'ratio' | 'size'

/** 预览回的那张压完多大（后端实测，不是前端算的） */
interface OutInfo {
  width: number
  height: number
  bytes: number
}

/** 族员表的排序口径（`role` = 后端给的族员顺：原图 → 当前 → 派生） */
type Order = 'role' | 'time-desc' | 'time-asc' | 'size-desc' | 'size-asc' | 'area-desc' | 'area-asc'

const pad2 = (n: number) => String(n).padStart(2, '0')

/** 表里那一格：`12-05 14:31`（年份不进列，全的放 tooltip） */
function shortTime(ms: number): string {
  if (!ms) return '—'
  const d = new Date(ms)
  return `${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`
}

function fullTime(ms: number): string {
  if (!ms) return '文件时间读不到'
  const d = new Date(ms)
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}`
}

export default function AssetFamilyModal({
  open,
  asset,
  onClose,
  onChanged,
  onError,
}: Props) {
  /* 回调进 ref：写进依赖会让"拉族员 → setState → 重渲染 → 新函数 → 再拉"无限转 */
  const errRef = useRef(onError)
  errRef.current = onError
  const changedRef = useRef(onChanged)
  changedRef.current = onChanged
  const assetId = asset?.id ?? ''

  const [family, setFamily] = useState<readonly FamilyEntry[]>([])
  const [picked, setPicked] = useState<string | null>(null)
  const [zoom, setZoom] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  /* 压缩面板 */
  const [format, setFormat] = useState<Format>('webp')
  const [mode, setMode] = useState<Mode>('keep')
  const [maxSide, setMaxSide] = useState(1600)
  const [width, setWidth] = useState(0)
  const [height, setHeight] = useState(0)
  const [lockRatio, setLockRatio] = useState(true)
  const [quality, setQuality] = useState(85)
  const [goal, setGoal] = useState<Goal>('none')
  /** 目标 = 源文件的百分之几 */
  const [ratio, setRatio] = useState(50)
  /** 目标 = 不超过多少 KB；空串 = 不限 */
  const [sizeKb, setSizeKb] = useState('')
  const [shot, setShot] = useState<string | null>(null)
  const [out, setOut] = useState<OutInfo | null>(null)
  /** 族员表的排序（默认 = 后端给的族员顺） */
  const [order, setOrder] = useState<Order>('role')

  const pickedRow = family.find((r) => r.rel === picked)
  /** 源 = 左边选中的那一行；还没选过就退回台账当前那张 */
  const srcRel = pickedRow?.rel ?? asset?.path ?? ''
  /** 大图下面那行数字说的是**屏幕上这张**：预览过就是压完那份，否则是源那一份 */
  const shown: OutInfo | null =
    out ??
    (pickedRow === undefined
      ? null
      : { width: pickedRow.width, height: pickedRow.height, bytes: pickedRow.bytes })

  /* 排序只在界面上做（就这几行，后端那趟已经按族员顺给过一份） */
  const sorted = useMemo(() => {
    const rows = [...family]
    const area = (r: FamilyEntry) => r.width * r.height
    switch (order) {
      case 'time-desc':
        return rows.sort((a, b) => b.modified - a.modified)
      case 'time-asc':
        return rows.sort((a, b) => a.modified - b.modified)
      case 'size-desc':
        return rows.sort((a, b) => b.bytes - a.bytes)
      case 'size-asc':
        return rows.sort((a, b) => a.bytes - b.bytes)
      case 'area-desc':
        return rows.sort((a, b) => area(b) - area(a))
      case 'area-asc':
        return rows.sort((a, b) => area(a) - area(b))
      default:
        return rows
    }
  }, [family, order])

  useEffect(() => {
    if (!open || assetId === '') return
    let alive = true
    setFamily([])
    setPicked(null)
    setShot(null)
    setOut(null)
    void (async () => {
      try {
        const f = await wb.assetFamily(assetId)
        if (!alive) return
        setFamily(f)
        /* 默认选原图（压缩的源）；没有原图就选当前那张 */
        const start = f.find((x) => x.tag === '原图') ?? f.find((x) => x.tag === '当前') ?? f[0]
        if (start !== undefined) {
          setPicked(start.rel)
          setWidth(start.width)
          setHeight(start.height)
        }
      } catch (e) {
        if (alive) errRef.current(isAppError(e) ? e.message : String(e))
      }
    })()
    return () => {
      alive = false
    }
  }, [open, assetId])

  const kb = sizeKb.trim() === '' ? null : Math.round(Number(sizeKb))
  const lossy = format === 'jpg' || format === 'webp'

  const opts = useMemo(
    () => ({
      format,
      mode,
      maxSide: mode === 'scale' ? maxSide : null,
      width: mode === 'exact' ? width : null,
      height: mode === 'exact' ? height : null,
      lockRatio,
      quality: lossy ? quality : null,
      targetKb: goal === 'size' && kb !== null && Number.isFinite(kb) && kb > 0 ? kb : null,
      targetPercent:
        goal === 'ratio' && Number.isFinite(ratio) && ratio > 0 ? Math.min(100, Math.round(ratio)) : null,
    }),
    [format, mode, maxSide, width, height, lockRatio, lossy, quality, goal, kb, ratio],
  )

  /* 参数一动，上一张预览就不是"这一套参数"的图了 */
  useEffect(() => {
    setShot(null)
    setOut(null)
  }, [opts, srcRel])

  const pick = (row: FamilyEntry) => {
    setPicked(row.rel)
    if (mode === 'exact') {
      setWidth(row.width)
      setHeight(row.height)
    }
  }

  const preview = () => {
    setBusy(true)
    void (async () => {
      try {
        const p = await wb.assetCompressPreview(assetId, srcRel, opts)
        const mime = format === 'jpg' ? 'jpeg' : 'webp'
        setShot(`data:image/${mime};base64,${p.data}`)
        setOut({ width: p.width, height: p.height, bytes: p.bytes })
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      } finally {
        setBusy(false)
      }
    })()
  }

  /** 写盘并采用（旧图退进同族留档，随时能「用」回来） */
  const generate = () => {
    setBusy(true)
    void (async () => {
      try {
        changedRef.current(await wb.assetCompress(assetId, srcRel, opts, true))
        setShot(null)
        onClose()
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      } finally {
        setBusy(false)
      }
    })()
  }

  /* 删完要重拉族员：文件真删了，表里那一行也得跟着没 */
  const drop = (rel: string) => {
    setBusy(true)
    void (async () => {
      try {
        changedRef.current(await wb.variantDelete(assetId, rel))
        const f = await wb.assetFamily(assetId)
        setFamily(f)
        if (picked === rel) {
          const next = f.find((x) => x.tag === '原图') ?? f[0]
          setPicked(next?.rel ?? null)
        }
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      } finally {
        setBusy(false)
      }
    })()
  }

  /** 切到这一张（名字不叫 useThis：`use` 开头会被当成 Hook） */
  const applyThis = (rel: string) => {
    if (rel === asset?.path) return
    setBusy(true)
    void (async () => {
      try {
        changedRef.current(await wb.setAssetVariant(assetId, rel))
        /*
         * ★ **不关框**（作者 2026-12-05）：切完还可能接着删别的派生件，
         * 关了就得重开。重拉族员表让「当前」标签挪到刚选中那张，
         * 左边选中的那一行保持不动 —— 右边的大图还是刚看的这一张。
         */
        setFamily(await wb.assetFamily(assetId))
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      } finally {
        setBusy(false)
      }
    })()
  }

  return (
    <ModalC14
      open={open}
      size="xl"
      title="同族 · 压缩"
      subtitle={asset?.display ?? ''}
      /* 左右两列各自滚，外壳那一条不再跟着滚 */
      bodyScroll={false}
      onClose={onClose}
      footLead="预览不落盘；只有「生成」才写文件"
      footer={
        <>
          <button type="button" className={s.btn} onClick={onClose} disabled={busy}>
            取消
          </button>
          <button
            type="button"
            className={s.btnPrimary}
            onClick={() => generate()}
            disabled={busy}
          >
            {busy ? '正在处理…' : '生成并采用'}
          </button>
        </>
      }
    >
      <div className={s.wrap}>
        <div className={s.left}>
          {/* 排序：一族里"谁最新、谁最大"是挑图时最先要问的两句 */}
          <div className={s.sortBar}>
            <div className={s.sortField}>
              <span className={s.label}>排序</span>
              <SelectField
                label="排序"
                size="sm"
                value={order}
                options={[
                  { value: 'role', label: '原图 · 当前在前' },
                  { value: 'time-desc', label: '时间 新→旧' },
                  { value: 'time-asc', label: '时间 旧→新' },
                  { value: 'size-desc', label: '体积 大→小' },
                  { value: 'size-asc', label: '体积 小→大' },
                  { value: 'area-desc', label: '尺寸 大→小' },
                  { value: 'area-asc', label: '尺寸 小→大' },
                ]}
                onChange={(v) => setOrder(v as Order)}
              />
            </div>
            <span className={s.count}>{sorted.length} 张</span>
          </div>

          <table className={s.table}>
            <thead>
              <tr>
                <th className={s.thThumb}>预览</th>
                <th>文件</th>
                <th className={s.thTime}>时间</th>
                <th className={s.thTag}>状态</th>
                <th className={s.thOps}>操作</th>
              </tr>
            </thead>
            <tbody>
              {sorted.map((r) => (
                <tr
                  key={r.rel}
                  className={s.row}
                  data-on={r.rel === srcRel ? 'yes' : 'no'}
                  onClick={() => pick(r)}
                >
                  <td>
                    <img className={s.thumb} src={assetUrl(r.url)} alt={r.rel} loading="lazy" />
                  </td>
                  <td>
                    <div className={s.rel}>{r.rel}</div>
                    <div className={s.meta}>
                      <span>
                        {r.width}×{r.height}
                      </span>
                      <span>{(r.bytes / 1024).toFixed(0)} KB</span>
                      <span>{r.format}</span>
                    </div>
                  </td>
                  <td className={s.time} title={fullTime(r.modified)}>
                    {shortTime(r.modified)}
                  </td>
                  <td>
                    <span className={s.tag} data-tag={r.tag}>
                      {r.tag}
                    </span>
                  </td>
                  <td className={s.ops}>
                    <button
                      type="button"
                      className={s.btn}
                      disabled={busy || r.rel === asset?.path}
                      onClick={(e) => {
                        e.stopPropagation()
                        applyThis(r.rel)
                      }}
                    >
                      用
                    </button>
                    <button
                      type="button"
                      className={s.btn}
                      disabled={busy || r.rel === asset?.path || r.tag === '原图'}
                      title={r.tag === '原图' ? '原图不让删' : '删掉这个派生件'}
                      onClick={(e) => {
                        e.stopPropagation()
                        drop(r.rel)
                      }}
                    >
                      删
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>

        <div className={s.side}>
          <button
            type="button"
            className={s.preview}
            onClick={() => {
              const src = shot ?? (srcRel === '' ? null : assetUrl(`/assets/${srcRel}`))
              if (src !== null) setZoom(src)
            }}
            title="点开看大图"
          >
            {shot !== null ? (
              <img className={s.big} src={shot} alt="预览" />
            ) : srcRel !== '' ? (
              <img className={s.big} src={assetUrl(`/assets/${srcRel}`)} alt="预览" />
            ) : (
              <span className={s.hint}>还没有可预览的图</span>
            )}
            {/* 图下面就是它自己的尺寸与体积：预览过后换成压完那一份（不再另开一行说同一件事） */}
            {shown !== null && (
              <span className={s.cap}>
                {shown.width}×{shown.height} · {(shown.bytes / 1024).toFixed(0)} KB
              </span>
            )}
          </button>

          <div className={s.form}>
            <div className={s.field}>
              <span className={s.label}>源</span>
              <span className={s.ro}>
                {pickedRow === undefined ? '没选' : `${pickedRow.tag} · ${pickedRow.rel}`}
              </span>
            </div>
            <div className={s.pair}>
              <div className={s.field}>
                <span className={s.label}>格式</span>
                <SelectField
                  label="格式"
                  size="sm"
                  value={format}
                  options={[
                    { value: 'webp', label: 'webp 有损' },
                    { value: 'webp-lossless', label: 'webp 无损' },
                    { value: 'png', label: 'png 无损' },
                    { value: 'jpg', label: 'jpg 有损' },
                  ]}
                  onChange={(v) => setFormat(v as Format)}
                />
              </div>
              <div className={s.field}>
                <span className={s.label}>尺寸</span>
                <SelectField
                  label="尺寸"
                  size="sm"
                  value={mode}
                  options={[
                    { value: 'keep', label: '不动' },
                    { value: 'scale', label: '按长边' },
                    { value: 'exact', label: '指定宽高' },
                  ]}
                  onChange={(v) => setMode(v as Mode)}
                />
              </div>
            </div>

            {mode === 'scale' && (
              <label className={s.field}>
                <span className={s.label}>长边</span>
                <span className={s.inputWrap}>
                  <input
                    className={s.input}
                    type="number"
                    min={16}
                    max={8192}
                    value={maxSide}
                    onChange={(e) => setMaxSide(Number(e.target.value))}
                  />
                  <span className={s.unit}>px</span>
                </span>
              </label>
            )}
            {mode === 'exact' && (
              <>
                <div className={s.pair}>
                  <label className={s.field}>
                    <span className={s.label}>宽</span>
                    <span className={s.inputWrap}>
                      <input
                        className={s.input}
                        type="number"
                        value={width}
                        onChange={(e) => setWidth(Number(e.target.value))}
                      />
                    </span>
                  </label>
                  <label className={s.field}>
                    <span className={s.label}>高</span>
                    <span className={s.inputWrap}>
                      <input
                        className={s.input}
                        type="number"
                        value={height}
                        onChange={(e) => setHeight(Number(e.target.value))}
                      />
                    </span>
                  </label>
                </div>
                <label className={s.field}>
                  <span className={s.label}>锁定比例</span>
                  <input
                    type="checkbox"
                    checked={lockRatio}
                    onChange={(e) => setLockRatio(e.target.checked)}
                  />
                </label>
              </>
            )}

            <div className={s.pair}>
              {lossy && (
                <label className={s.field}>
                  <span className={s.label}>质量</span>
                  <span className={s.inputWrap}>
                    <input
                      className={s.input}
                      type="number"
                      min={1}
                      max={100}
                      value={quality}
                      onChange={(e) => setQuality(Number(e.target.value))}
                    />
                    <span className={s.unit}>%</span>
                  </span>
                </label>
              )}
              <div className={s.field}>
                <span className={s.label}>目标</span>
                <SelectField
                  label="目标"
                  size="sm"
                  value={goal}
                  options={[
                    { value: 'none', label: '不限' },
                    { value: 'ratio', label: '按原体积' },
                    { value: 'size', label: '按大小' },
                  ]}
                  onChange={(v) => setGoal(v as Goal)}
                />
              </div>
            </div>

            {goal === 'ratio' && (
              <label className={s.field}>
                <span className={s.label}>比例</span>
                <span className={s.inputWrap}>
                  <input
                    className={s.input}
                    type="number"
                    min={1}
                    max={100}
                    value={ratio}
                    onChange={(e) => setRatio(Number(e.target.value))}
                  />
                  <span className={s.unit}>%</span>
                </span>
              </label>
            )}
            {goal === 'size' && (
              <label className={s.field}>
                <span className={s.label}>上限</span>
                <span className={s.inputWrap}>
                  <input
                    className={s.input}
                    type="number"
                    min={1}
                    placeholder="不限"
                    value={sizeKb}
                    onChange={(e) => setSizeKb(e.target.value)}
                  />
                  <span className={s.unit}>KB</span>
                </span>
              </label>
            )}

            <div className={s.previewRow}>
              <button type="button" className={s.btn} onClick={preview} disabled={busy}>
                预览
              </button>
            </div>
          </div>
        </div>
      </div>

      <ImageZoom open={zoom !== null} src={zoom ?? ''} alt="同族预览" onClose={() => setZoom(null)} />
    </ModalC14>
  )
}
