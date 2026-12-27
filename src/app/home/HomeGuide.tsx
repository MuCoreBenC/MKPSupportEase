/*
 * 首页的五步流程条 + 三张待选小卡。
 */

import { useLayoutEffect, useRef, type CSSProperties } from 'react'

import { useT, type StringKey } from '../../i18n'
import s from './HomeGuide.module.css'

const TITLES: StringKey[] = [
  'home.guide.step1',
  'home.guide.step2',
  'home.guide.step3',
  'home.guide.step4',
  'home.guide.step5',
]

/*
 * 文案宽度按字串量一次就缓存；换语言 / 改文案后字串变了，会重新量。
 * 量的是第 1 项整块（序号 + 标题）的宽度 —— 它的中心要落在最左边 0 点，
 * 其余项靠 CSS 的 max-content 自己撑，不参与测量。
 */
const widthCache = new Map<string, number>()

/**
 * 五步条：纯展示，不接点击。
 *
 * 每项以「序号 + 标题」整块的中心为锚，落在等距步距上 —— 字越长块越宽，序号越往左让。
 * 宽窗是一条直线；收窄时步距缩小、右边的项往左靠，同时奇偶平滑错开成两轨。
 * 动画只在窗口宽度变化时由 CSS 过渡驱动，不做入场演出。
 */
export function StepRail() {
  const tr = useT()
  const railRef = useRef<HTMLOListElement>(null)
  const signature = TITLES.map((key) => tr(key)).join('|')

  useLayoutEffect(() => {
    const rail = railRef.current
    const first = rail?.firstElementChild as HTMLElement | null
    if (!rail || !first) return
    let w = widthCache.get(signature)
    if (w === undefined) {
      w = first.getBoundingClientRect().width
      widthCache.set(signature, w)
    }
    rail.style.setProperty('--start', `${w / 2}px`)
  }, [signature])

  return (
    <ol className={s.rail} ref={railRef}>
      {TITLES.map((key, i) => (
        <li
          key={key}
          className={s.item}
          style={{ '--i': i } as CSSProperties}
          data-odd={i % 2 === 1 ? 'true' : undefined}
          data-step={i + 1}
        >
          <span className={s.no}>{i + 1}</span>
          <span className={s.title}>{tr(key)}</span>
        </li>
      ))}
    </ol>
  )
}


/**
 * 三张待选的小卡：序号 + 这一级叫什么 + 一条空占位。
 *
 * 刻意不写任何具体值。这块插图出现在"还没选机型"的首页上，
 * 卡里一旦写着「拓竹」「A1 mini」，看的人会以为已经替他选好了 —— 它其实只是候选位。
 * 所以第三行是一条灰条：一眼就知道那里待填，也不用再解释一遍每一级是什么意思
 * （解释在第二页的选择器里，写两遍是复读）。
 */
const CARDS: { no: string; label: StringKey }[] = [
  { no: '1', label: 'home.picker.brand' },
  { no: '2', label: 'home.picker.model' },
  { no: '3', label: 'home.picker.variant' },
]

/**
 * 未选机型时的插图：三张小卡收成一条斜梯。
 *
 * v0.0.17 这里还有一只沿斜梯走下来的线条小猫。撤掉了 —— 造型没做到「在页面里生活的
 * 小角色」那个水准，停在简笔画阶段，留着不如不留。连带撤掉的还有它那套 hover 触发、
 * 位置轨迹动画和卡片下沉，以及为它在上方预留的约 61px 站位。
 */
export function HomeCardStack() {
  const tr = useT()
  return (
    <div className={s.stage} role="img" aria-label={tr('home.guide.noMachine')}>
      {CARDS.map((c, i) => (
        <span key={c.no} className={s.slot} data-slot={i + 1}>
          <span className={s.card}>
            <b className={s.cardNo}>
              {c.no} {tr(c.label)}
            </b>
            <span className={s.cardBlank} aria-hidden="true" />
          </span>
        </span>
      ))}
    </div>
  )
}
