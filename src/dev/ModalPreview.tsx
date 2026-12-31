/*
 * 单个模态框的开发预览（`/?modal=<id>`，dev-only）。
 * 真组件优先；住在页面流程里的框用假数据摆一版同款版面，后处理仍走 ?pp=。
 */
import { useEffect, useRef, useState, type ReactNode } from 'react'

import AboutModal from '../app/about/AboutModal'
import GuideImageModal from '../app/guide/GuideImage'
import ResliceNotice from '../app/guide/ResliceNotice'
import TutorialModal from '../app/guide/TutorialModal'
import type { TutorialViewDef } from '../app/guide/tutorials'
import PlacementsModal from '../app/presets/PlacementsModal'
import ReplaceLegacyModal from '../app/presets/ReplaceLegacyModal'
import TextDiffModal from '../app/presets/TextDiffModal'
import DebugPrefsModal from '../app/settings/DebugPrefsModal'
import LogExportModal from '../app/settings/LogExportModal'
import ParamSyncModal from '../app/params/ParamSyncModal'
import { Btn } from '../app/ui/Controls'
import { Modal } from '../components/modal'
import { mockSceneOf, paramSyncDefOf, paramSyncMany, paramSyncZero } from './modalMocks'
import s from './ModalPreview.module.css'
import { resolveModalScene, type ModalScene } from './modalScenes'

const noOp = () => {}

/* 开发预览用的假教程：形状与真数据一致，文字是占位 */
const PREVIEW_TUTORIAL: TutorialViewDef = {
  title: '后处理脚本怎么填',
  lead: '切片软件不会自己跑后处理，要在这个框里填一次命令。',
  steps: [
    { text: '回本软件点「复制脚本」' },
    { text: '切片软件里切到「工艺」，点「高级」', note: '普通模式看不到这一项' },
    { text: '参数列表拉到底，切到「其他」' },
    { text: '找到「后处理脚本」，把命令粘进去' },
  ],
  note: '也可以在首选项里打开「开发者模式」',
  profilesVisible: true,
  pages: [],
}

function Placeholder({ scene }: { scene: ModalScene }) {
  return (
    <div className={s.placeholder}>
      <a className={s.back} href="/?modal=list">
        ← 全部模态框
      </a>
      <h1 className={s.title}>{scene.name}</h1>
      <p className={s.lead}>{scene.note}</p>
      <p className={s.lead}>
        {scene.group === 'flow'
          ? '这扇框住在具体页面的真流程里（带数据、草稿或确认动作）。清单先把入口列全，不在预览页伪造它的状态。'
          : scene.group === 'mocked'
            ? '这扇框需要页面提供的假数据或回调；清单先列入口，下一步再补独立预览。'
            : scene.ppId !== undefined
              ? '后处理弹框已有 ?pp= 预览，这里不重复做。'
              : '这扇框还没有独立预览。'}
      </p>
      {scene.ppId !== undefined && (
        <p className={s.lead}>
          <a className={s.back} href={`/?pp=${scene.ppId}`}>
            打开 ?pp={scene.ppId} →
          </a>
        </p>
      )}
    </div>
  )
}

function MockSceneModal({ id, host }: { id: string; host: HTMLElement | null }): ReactNode {
  const spec = mockSceneOf(id)
  if (spec === undefined) return null
  const footer: ReactNode = (spec.footer ?? []).map((label, i, all) => (
    <Btn key={`${label}-${i}`} variant={i === all.length - 1 ? 'primary' : 'ghost'} onClick={noOp}>
      {label}
    </Btn>
  ))
  return (
    <Modal
      open
      title={spec.title}
      subtitle={spec.subtitle}
      size={spec.size ?? 'md'}
      host={host}
      onClose={noOp}
      footer={footer}
    >
      <div className={s.mockBody}>
        <span className={s.mockStamp}>mock 版面</span>
        {spec.lead !== undefined && <p className={s.mockLead}>{spec.lead}</p>}
        {spec.blocks.map((block, i) => (
          <section className={s.mockBlock} key={i}>
            {block.title !== undefined && <h3 className={s.mockBlockTitle}>{block.title}</h3>}
            {block.note !== undefined && <p className={s.mockNote}>{block.note}</p>}
            {block.rows !== undefined && (
              <div className={s.mockRows}>
                {block.rows.map((row, j) => (
                  <div className={s.mockRow} key={j}>
                    <span className={s.mockLabel}>{row.label}</span>
                    {row.value !== undefined && <span className={s.mockValue}>{row.value}</span>}
                    {row.badge !== undefined && (
                      <span className={s.mockBadge} data-tone={row.tone ?? 'muted'}>
                        {row.badge}
                      </span>
                    )}
                    {row.note !== undefined && <span className={s.mockRowNote}>{row.note}</span>}
                  </div>
                ))}
              </div>
            )}
            {block.code !== undefined && <pre className={s.mockCode}>{block.code}</pre>}
          </section>
        ))}
      </div>
    </Modal>
  )
}

function Live({ id, scene, host }: { id: string; scene: ModalScene; host: HTMLElement | null }): ReactNode {
  /* 替换框预览要点得动：点确认就切到完成态，看两张卡的连续位移 */
  const [replaceDone, setReplaceDone] = useState(false)
  switch (id) {
    case 'about':
      return <AboutModal open onClose={noOp} />
    case 'tutorial':
      return <TutorialModal open tutorial={PREVIEW_TUTORIAL} figures={[]} host={host} onClose={noOp} />
    case 'guide-image':
      return (
        <GuideImageModal
          open
          title="打开方式引导"
          status="已帮你打开那份文件的「显示简介」"
          figure={null}
          steps={[{ text: '在访达里右键文件', note: '选「显示简介」' }, { text: '把打开方式改成切片软件' }]}
          onClose={noOp}
        />
      )
    case 'reslice-notice':
      return <ResliceNotice open onClose={noOp} />
    case 'replace-legacy':
      return (
        <ReplaceLegacyModal
          open
          fileName="A1_MINI-fast.toml"
          oldModified={false}
          reasons={[]}
          busy={false}
          result={
            replaceDone
              ? {
                  oldRecoveryId: 'rec_demo',
                  oldModified: false,
                  oldWasActive: true,
                  newIdentityId: 'pid_demo',
                  newPath: 'presets-local/A1_MINI/FAST261111/A1_MINI-fast.toml',
                  newFileName: 'A1_MINI-fast.toml',
                  newLayout: true,
                }
              : null
          }
          error={null}
          host={host}
          onConfirm={() => setReplaceDone(true)}
          onCancel={() => setReplaceDone(false)}
          onCompare={noOp}
          onDone={() => setReplaceDone(false)}
        />
      )
    case 'replace-legacy-done':
      return (
        <ReplaceLegacyModal
          open
          fileName="A1_MINI-fast.toml"
          oldModified={false}
          reasons={[]}
          busy={false}
          result={{
            oldRecoveryId: 'rec_demo',
            oldModified: false,
            oldWasActive: true,
            newIdentityId: 'pid_demo',
            newPath: 'presets-local/A1_MINI/FAST261111/A1_MINI-fast.toml',
            newFileName: 'A1_MINI-fast.toml',
            newLayout: true,
          }}
          error={null}
          host={host}
          onConfirm={noOp}
          onCancel={noOp}
          onCompare={noOp}
          onDone={noOp}
        />
      )
    case 'text-diff':
      return (
        <TextDiffModal
          open
          host={host}
          fileName="A1_MINI-fast.toml"
          left={'[toolhead]\noffset_x = 0\n'}
          right={'[toolhead]\noffset_x = 1\n'}
          shell={{
            active: false,
            canUndo: false,
            canRedo: false,
            saveDisabled: true,
            error: null,
            onEnter: noOp,
            onUndo: noOp,
            onRedo: noOp,
            onExit: noOp,
            onSave: noOp,
          }}
          onRestore={noOp}
          onEditLine={noOp}
          onClose={noOp}
        />
      )
    case 'placements':
      return (
        <PlacementsModal
          open
          fileName="A1_MINI-fast.toml"
          host={host}
          onClose={noOp}
          onPlaced={noOp}
          load={async () => ({
            available: true,
            reason: null,
            dirs: [
              { slicer: 'bambu', account: 'default', path: '~/Bambu Studio/printer/A1 MINI', placed: true },
              { slicer: 'bambu', account: 'work', path: '~/Bambu Studio/printer/A1 mini 工作', placed: false },
              { slicer: 'orca', account: 'default', path: '~/OrcaSlicer/printer/A1 MINI', placed: false },
            ],
          })}
          put={async () => ({ replaced: false, targets: 1 })}
          reveal={async () => {}}
        />
      )
    case 'debug-prefs':
      return <DebugPrefsModal open onClose={noOp} />
    case 'log-export':
      return <LogExportModal open host={host} onClose={noOp} />
    case 'param-sync':
      return (
        <ParamSyncModal
          open
          sync={paramSyncMany}
          defOf={paramSyncDefOf}
          host={host}
          onDecide={noOp}
          onUpdateCurrent={noOp}
          onIgnore={noOp}
          onClose={noOp}
        />
      )
    case 'param-sync-zero':
      return (
        <ParamSyncModal
          open
          sync={paramSyncZero}
          defOf={paramSyncDefOf}
          host={host}
          onDecide={noOp}
          onUpdateCurrent={noOp}
          onIgnore={noOp}
          onClose={noOp}
        />
      )
    default:
      return mockSceneOf(id) === undefined ? <Placeholder scene={scene} /> : <MockSceneModal id={id} host={host} />
  }
}

export default function ModalPreview() {
  const raw = new URLSearchParams(window.location.search).get('modal')
  const scene = resolveModalScene(raw)
  /* 遮罩 portal 到左侧舞台本身，才不会被右侧场景面板盖住；首帧还没节点时退回 body */
  const stageRef = useRef<HTMLDivElement>(null)
  const [host, setHost] = useState<HTMLElement | null>(null)
  useEffect(() => setHost(stageRef.current), [])
  if (scene === null) {
    return <Placeholder scene={{ id: 'unknown', name: '模态框预览', note: '找不到这个场景', group: 'flow' }} />
  }
  return (
    <div className={s.stage} ref={stageRef}>
      {scene.renderable === true ? (
        <Live id={scene.id} scene={scene} host={host ?? document.body} />
      ) : (
        <Placeholder scene={scene} />
      )}
    </div>
  )
}
