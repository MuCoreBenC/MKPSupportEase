import type { WorkbenchModel } from '../../src/app/glueLab/pipelineEvents'

const NODES = [
  { id: 'input', label: '输入', hint: '原始 G-code' },
  { id: 'pass1', label: 'Pass 1', hint: '扫描 · 特征 · 注释' },
  { id: 'pass2', label: 'Pass 2', hint: '消费注释 · 改路径' },
  { id: 'output', label: '输出', hint: '处理后 G-code' },
] as const

/** L1 管线概览：只画内核真实给出的 pass 事件数量，不推断阶段细节。 */
export class PipelineView {
  private root: HTMLElement
  private onPick: (pass: 1 | 2) => void

  constructor(root: HTMLElement, onPick: (pass: 1 | 2) => void) {
    this.root = root
    this.onPick = onPick
  }

  setModel(model: WorkbenchModel): void {
    this.root.innerHTML = ''
    const p1 = model.events.filter((e) => e.pass === 1).length
    const p2 = model.events.filter((e) => e.pass === 2).length
    for (const node of NODES) {
      const button = document.createElement('button')
      button.type = 'button'
      button.className = 'pipe-node'
      if (node.id === 'pass1' || node.id === 'pass2') {
        const pass = node.id === 'pass1' ? 1 : 2
        button.addEventListener('click', () => this.onPick(pass))
        button.title = `只看 Pass ${pass} 的事件`
      }
      const label = document.createElement('span')
      label.className = 'pipe-node-label'
      label.textContent = node.label
      const hint = document.createElement('span')
      hint.className = 'pipe-node-hint'
      const count = node.id === 'pass1' ? p1 : node.id === 'pass2' ? p2 : 0
      hint.textContent = count > 0 ? `${node.hint} · ${count} 事件` : node.hint
      button.append(label, hint)
      this.root.appendChild(button)
    }
  }
}
