/**
 * 预设发布 / 软件发版共用的发布流程辅助（只读检查、分支守卫、远端快进核对）。
 *
 * 约束：
 * - 只允许当前功能分支；拒绝 main 与 detached HEAD，不 force、不覆盖远端。
 * - 推送前核对远端分支是不是本地 HEAD 的祖先（缺对象时只 fetch 到 FETCH_HEAD）；
 *   不是祖先立即停止。
 * - 检查器只读：不自动修改生成物凑绿。
 */
import { spawnSync } from 'node:child_process'

export function sh(repo, cmd, args, opts = {}) {
  const { raw = false, ...spawnOpts } = opts
  const r = spawnSync(cmd, args, {
    cwd: repo,
    encoding: 'utf8',
    maxBuffer: 16 * 1024 * 1024,
    ...spawnOpts,
  })
  return {
    ok: r.status === 0,
    status: r.status,
    out: raw ? (r.stdout ?? '') : (r.stdout ?? '').trim(),
    err: (r.stderr ?? '').trim(),
  }
}

export function git(repo, args, opts = {}) {
  return sh(repo, 'git', args, opts)
}

export function currentBranch(repo) {
  const r = git(repo, ['symbolic-ref', '--short', 'HEAD'])
  return r.ok ? r.out : null
}

/** 只允许功能分支；main 与 detached HEAD 一律拒绝。 */
export function assertFeatureBranch(repo, { allowMain = false } = {}) {
  const branch = currentBranch(repo)
  if (!branch) throw new Error('当前不在分支上（detached HEAD），拒绝发布')
  if (branch === 'main' && !allowMain) {
    throw new Error('只允许当前功能分支：禁止在 main 上发布/提交（不碰 main）')
  }
  if (!/^(feat|fix|refactor|chore|docs|style)\//.test(branch) && !allowMain) {
    throw new Error(`分支 ${branch} 没有合法功能分支前缀，拒绝发布`)
  }
  return branch
}

export function headSha(repo) {
  return git(repo, ['rev-parse', 'HEAD']).out
}

export function remoteBranchHead(repo, remote, branch) {
  const r = git(repo, ['ls-remote', '--heads', remote, `refs/heads/${branch}`])
  if (!r.ok) return { ok: false, head: null, error: r.err || r.out }
  const line = r.out.split('\n').find(Boolean)
  if (!line) return { ok: true, head: null }
  return { ok: true, head: line.split(/\s+/)[0] }
}

export function remoteStates(repo, branch, remotes = ['origin', 'gitee']) {
  const local = headSha(repo)
  return remotes.map((remote) => {
    const got = remoteBranchHead(repo, remote, branch)
    if (!got.ok) return { remote, branch, state: 'error', error: got.error }
    if (!got.head) return { remote, branch, state: 'absent', head: null }
    if (got.head === local) return { remote, branch, state: 'same', head: got.head }
    const hasObj = git(repo, ['cat-file', '-e', `${got.head}^{commit}`]).ok
    if (!hasObj) return { remote, branch, state: 'remote-ahead-or-unknown', head: got.head }
    const ancestor = git(repo, ['merge-base', '--is-ancestor', got.head, 'HEAD'])
    return {
      remote,
      branch,
      state: ancestor.ok ? 'remote-behind' : 'diverged',
      head: got.head,
    }
  })
}

export const READONLY_CHECKS = [
  'scripts/check-data-spaces.mjs',
  'scripts/check-file-truth.mjs',
  'scripts/check-catalog-compat.mjs',
  'scripts/check-release-source.mjs',
]

export function runReadonlyChecks(repo, checks = READONLY_CHECKS) {
  return checks.map((script) => {
    const r = sh(repo, 'node', [script])
    return { script, ok: r.ok, out: r.out, err: r.err }
  })
}

/** 推送前只允许快进；返回每个远端的结果（不 force）。 */
export function pushFastForward(repo, branch, remotes = ['origin', 'gitee']) {
  const results = []
  for (const remote of remotes) {
    const got = remoteBranchHead(repo, remote, branch)
    if (!got.ok) {
      results.push({ remote, ok: false, detail: `读不到远端 ${remote}：${got.error}` })
      continue
    }
    if (got.head === headSha(repo)) {
      results.push({ remote, ok: true, detail: 'already up to date' })
      continue
    }
    if (got.head) {
      /* 需要确认远端 HEAD 是本地祖先；对象不在本地就抓一次 FETCH_HEAD（不覆盖工作区）。 */
      if (!git(repo, ['cat-file', '-e', `${got.head}^{commit}`]).ok) {
        const fetch = git(repo, ['fetch', '--no-tags', remote, `refs/heads/${branch}`])
        if (!fetch.ok) {
          results.push({ remote, ok: false, detail: `fetch 失败：${fetch.err || fetch.out}` })
          continue
        }
      }
      const ancestor = git(repo, ['merge-base', '--is-ancestor', got.head, 'HEAD'])
      if (!ancestor.ok) {
        results.push({
          remote,
          ok: false,
          detail: `远端 ${remote}/${branch} (${got.head.slice(0, 8)}) 不是本地 HEAD 的祖先 —— 拒绝覆盖`,
        })
        continue
      }
    }
    const push = git(repo, ['push', remote, `HEAD:refs/heads/${branch}`])
    results.push({
      remote,
      ok: push.ok,
      detail: push.ok ? 'pushed (fast-forward)' : push.err || push.out,
    })
    if (!push.ok) break
  }
  return results
}
