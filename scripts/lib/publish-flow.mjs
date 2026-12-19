/**
 * 发布流程共用辅助（分支守卫、远端状态、快进推送）。
 *
 * 约束：
 * - 功能分支是正常发布分支，不需要切到 main / 合并 main；拒绝 main 与 detached HEAD，
 *   不 force、不覆盖远端。
 * - 推送前核对远端分支是不是本地 HEAD 的祖先（缺对象时只 fetch 到 FETCH_HEAD）；
 *   不是祖先立即停止。
 * - 推送走 `runner.runStep` 实时输出；不再用 spawnSync 整段缓冲等结束。
 *
 * 普通同步（`preset-sync.mjs`）与正式发布（`preset-publish.mjs`）只共用这里的
 * 低层 git 查询/推送辅助；两条链路的入口、步骤计划、是否写账本完全分开。
 */
import { spawnSync } from 'node:child_process'
import { runStep } from './runner.mjs'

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
    throw new Error('请在功能分支上发布（不需要切到 main；main 仅由 PR 推进）')
  }
  if (!/^(feat|fix|refactor|chore|docs|style)\//.test(branch) && !allowMain) {
    throw new Error(`分支 ${branch} 没有合法功能分支前缀（功能分支是正常发布分支），拒绝发布`)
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

/**
 * 推送前只允许快进；每个远端流式输出（不 force）。
 * 返回每个远端的结果数组（调用方 await）。
 */
export async function pushFastForward(repo, branch, remotes = ['origin', 'gitee'], opts = {}) {
  const results = []
  const log = opts.log ?? ((s) => process.stderr.write(`${s}\n`))
  for (let i = 0; i < remotes.length; i += 1) {
    const remote = remotes[i]
    const got = remoteBranchHead(repo, remote, branch)
    if (!got.ok) {
      results.push({ remote, ok: false, detail: `读不到远端 ${remote}：${got.error}` })
      log(`  ✗ 推送 ${remote}/${branch}：读不到远端（${got.error}）`)
      continue
    }
    if (got.head === headSha(repo)) {
      results.push({ remote, ok: true, detail: 'already up to date' })
      log(`  ✓ 推送 ${remote}/${branch}：already up to date`)
      continue
    }
    if (got.head) {
      /* 需要确认远端 HEAD 是本地祖先；对象不在本地就抓一次 FETCH_HEAD（不覆盖工作区）。 */
      if (!git(repo, ['cat-file', '-e', `${got.head}^{commit}`]).ok) {
        const fetch = git(repo, ['fetch', '--no-tags', remote, `refs/heads/${branch}`])
        if (!fetch.ok) {
          results.push({ remote, ok: false, detail: `fetch 失败：${fetch.err || fetch.out}` })
          log(`  ✗ 推送 ${remote}/${branch}：fetch 失败（${fetch.err || fetch.out}）`)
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
        log(`  ✗ 推送 ${remote}/${branch}：远端不是本地 HEAD 的祖先，拒绝覆盖`)
        continue
      }
    }
    const r = await runStep(
      {
        id: `push-${remote}`,
        label: `推送 ${remote}/${branch}`,
        command: `git push ${remote} HEAD:refs/heads/${branch}`,
        cmd: 'git',
        args: ['push', remote, `HEAD:refs/heads/${branch}`],
      },
      { index: i + 1, total: remotes.length, cwd: repo, quiet: Boolean(opts.quiet), log },
    )
    results.push({
      remote,
      ok: r.ok,
      detail: r.ok ? 'pushed (fast-forward)' : r.lastOutput || `退出码 ${r.exitCode}`,
    })
    if (!r.ok) break
  }
  return results
}
