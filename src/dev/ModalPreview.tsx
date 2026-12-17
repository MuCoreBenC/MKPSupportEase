/*
 * 单个模态框的开发预览（`/?modal=<id>`，dev-only）。
 * 只摆真组件；需要真页面上下文的条目给说明，不伪造业务状态。
 */
import type { ReactNode } from 'react'

import AboutModal from '../app/about/AboutModal'
import GuideImageModal from '../app/guide/GuideImage'
import ResliceNotice from '../app/guide/ResliceNotice'
import TutorialModal from '../app/guide/TutorialModal'
import { POSTPROC_TUTORIAL } from '../app/guide/postprocTutorial'
import HistorySnapshotsModal from '../app/presets/HistorySnapshotsModal'
import PlacementsModal from '../app/presets/PlacementsModal'
import PresetTransactionsModal from '../app/presets/PresetTransactionsModal'
import ReplaceLegacyModal from '../app/presets/ReplaceLegacyModal'
import TextDiffModal from '../app/presets/TextDiffModal'
import DebugPrefsModal from '../app/settings/DebugPrefsModal'
import LogExportModal from '../app/settings/LogExportModal'
import ResetPostprocDefaults from '../app/settings/ResetPostprocDefaults'
import s from './ModalPreview.module.css'
import { resolveModalScene, type ModalScene } from './modalScenes'

const noOp = () => {}
const host = typeof document === 'undefined' ? null : document.body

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

function Live({ id, scene }: { id: string; scene: ModalScene }): ReactNode {
  switch (id) {
    case 'about':
      return <AboutModal open onClose={noOp} />
    case 'tutorial':
      return <TutorialModal open tutorial={POSTPROC_TUTORIAL} figures={[]} host={host} onClose={noOp} />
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
          result={null}
          error={null}
          host={host}
          onConfirm={noOp}
          onCancel={noOp}
          onCompare={noOp}
          onDone={noOp}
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
    case 'preset-transactions':
      return (
        <PresetTransactionsModal
          open
          host={host}
          fileName="A1_MINI-fast.toml"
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
          load={async () => ({ available: true, reason: null, dirs: [] })}
          put={async () => ({ replaced: false, targets: 0 })}
          reveal={async () => {}}
        />
      )
    case 'history-snapshots':
      return (
        <HistorySnapshotsModal
          open
          host={host}
          releases={[]}
          presets={[]}
          onClose={noOp}
          onFetch={async () => {}}
          onSnapshotChange={noOp}
          downloadedByFile={{}}
          assetResolutions={{}}
          clientVersion="0.0.20-preview.7"
        />
      )
    case 'debug-prefs':
      return <DebugPrefsModal open onClose={noOp} />
    case 'log-export':
      return <LogExportModal open host={host} onClose={noOp} />
    case 'reset-postproc':
      return <ResetPostprocDefaults host={host} />
    default:
      return <Placeholder scene={scene} />
  }
}

export default function ModalPreview() {
  const raw = new URLSearchParams(window.location.search).get('modal')
  const scene = resolveModalScene(raw)
  if (scene === null) {
    return <Placeholder scene={{ id: 'unknown', name: '模态框预览', note: '找不到这个场景', group: 'flow' }} />
  }
  return (
    <div className={s.stage}>
      {scene.renderable === true ? <Live id={scene.id} scene={scene} /> : <Placeholder scene={scene} />}
    </div>
  )
}
