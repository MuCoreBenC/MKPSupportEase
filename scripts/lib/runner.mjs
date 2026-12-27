/**
 * 可观察执行器（唯一实现）。
 *
 * 所有本地检查 / 预设同步 / 正式发布入口都走这里，保证同一个行为：
 * - 实时流式输出（不在内存里整段缓冲等结束）；
 * - 每个阶段打印开始时钟、结束时钟、耗时、已通过 / 失败计数与退出码；
 * - 长时间没有新输出时按心跳报告「进程仍在运行 + 当前时钟 + 已耗时 + 最近输出」；
 * - 同一时间只允许一个检查任务（`.git/mkp-check-run.lock`），重复启动当场拒绝；
 * - 正常 / 异常退出 / SIGINT / SIGTERM 都释放锁，残留锁由 pid 存活检测自动清理；
 * - 结束一定打印起止时间、总耗时与退出码，并写一份含各阶段起止/耗时的
 *   `.git/mkp-last-run.json` 供排查。
 *
 * 锁是跨进程的：父任务持有锁时会在 env 里放 `MKP_RUNNER_LOCK`，被它起的子任务
 * （例如 `check:full` 里再调 run.mjs）看到同一个锁路径就直接复用，不会自锁。
 */
import { spawn, execFileSync } from 'node:child_process'
import { closeSync, mkdirSync, openSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'

const isWin = process.platform === 'win32'

const ANSI = /\x1b\[[0-9;]*[A-Za-z]/g

export function formatDuration(ms) {
  if (ms < 60000) return `${(ms / 1000).toFixed(1)}s`
  const total = Math.floor(ms / 1000)
  const m = Math.floor(total / 60)
  const s = total % 60
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
}

export function formatClock(ms) {
  const total = Math.max(0, Math.floor(ms / 1000))
  const m = Math.floor(total / 60)
  const s = total % 60
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
}

/** 本地时钟 HH:MM:SS（终端看「现在几点」，不是相对耗时）。 */
export function localClock(ms = Date.now()) {
  return new Date(ms).toTimeString().slice(0, 8)
}

function isoTime(ms) {
  return new Date(ms).toISOString()
}

function heartbeatFrom(override) {
  if (typeof override === 'number' && Number.isFinite(override)) return override
  const n = Number(process.env.MKP_HEARTBEAT_MS ?? 10000)
  return Number.isFinite(n) && n >= 0 ? n : 10000
}

export function gitDirOf(repo) {
  try {
    return execFileSync('git', ['rev-parse', '--absolute-git-dir'], {
      cwd: repo,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    }).trim()
  } catch {
    return join(repo, '.git')
  }
}

export function defaultLockPath(repo) {
  return join(gitDirOf(repo), 'mkp-check-run.lock')
}

function pidAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false
  try {
    process.kill(pid, 0)
    return true
  } catch (e) {
    return e?.code === 'EPERM'
  }
}

/** 拿运行锁。已有存活进程持锁就抛 E_RUN_LOCKED（不排队、不重复启动）。 */
export function acquireLock(lockPath, meta = {}) {
  mkdirSync(dirname(lockPath), { recursive: true })
  const now = Date.now()
  for (let attempt = 0; attempt < 2; attempt += 1) {
    try {
      const fd = openSync(lockPath, 'wx')
      writeFileSync(
        fd,
        JSON.stringify(
          {
            pid: process.pid,
            title: meta.title ?? '',
            command: meta.command ?? process.argv.slice(2).join(' '),
            startedAt: new Date(now).toISOString(),
            startedAtMs: now,
          },
          null,
          2,
        ),
      )
      closeSync(fd)
      let released = false
      return {
        path: lockPath,
        release() {
          if (released) return
          released = true
          try {
            const cur = JSON.parse(readFileSync(lockPath, 'utf8'))
            if (cur.pid !== process.pid) return
          } catch {
            /* 文件读不动也按自己的锁清掉 */
          }
          rmSync(lockPath, { force: true })
        },
      }
    } catch (e) {
      if (e?.code !== 'EEXIST') throw e
      let info = null
      try {
        info = JSON.parse(readFileSync(lockPath, 'utf8'))
      } catch {
        /* 半截锁文件按过期处理 */
      }
      if (info && pidAlive(info.pid)) {
        const started = info.startedAtMs ?? Date.parse(info.startedAt ?? '')
        const elapsed = Number.isFinite(started) ? Math.max(0, now - started) : 0
        const err = new Error(
          `已有检查在运行（pid ${info.pid} · ${info.title || info.command || '未知任务'} · 已运行 ${formatClock(elapsed)}）：不重复启动`,
        )
        err.code = 'E_RUN_LOCKED'
        err.lockPath = lockPath
        throw err
      }
      rmSync(lockPath, { force: true })
    }
  }
  throw new Error(`拿不到运行锁：${lockPath}`)
}

/** 整个命令持有同一把锁；嵌套调用通过 env 识别为同一把锁并复用。 */
export async function withLock(lockPath, meta, fn) {
  const inherited = process.env.MKP_RUNNER_LOCK && resolve(process.env.MKP_RUNNER_LOCK) === resolve(lockPath)
  if (inherited) return fn({ inherited: true, lockPath })
  const lock = acquireLock(lockPath, meta)
  const release = () => {
    try {
      lock.release()
    } catch {
      /* 清理锁失败不掩盖原错误 */
    }
  }
  const onExit = () => release()
  const onSignal = (signal) => {
    release()
    /* 给 runner 的子进程清理监听留一个短窗口，然后按信号退出码退出 */
    setTimeout(() => process.exit(signal === 'SIGINT' ? 130 : 143), 30)
  }
  const onSigint = () => onSignal('SIGINT')
  const onSigterm = () => onSignal('SIGTERM')
  process.once('exit', onExit)
  process.once('SIGINT', onSigint)
  process.once('SIGTERM', onSigterm)
  const prev = process.env.MKP_RUNNER_LOCK
  process.env.MKP_RUNNER_LOCK = lockPath
  try {
    return await fn({ inherited: false, lockPath })
  } finally {
    process.removeListener('exit', onExit)
    process.removeListener('SIGINT', onSigint)
    process.removeListener('SIGTERM', onSigterm)
    if (prev === undefined) delete process.env.MKP_RUNNER_LOCK
    else process.env.MKP_RUNNER_LOCK = prev
    release()
  }
}

function spawnStep(step, cwd) {
  const env = { ...process.env, ...(step.env || {}) }
  const args = step.args || []
  if (isWin && /^(npm|npx)$/.test(step.cmd)) {
    const quote = (s) => (/\s/.test(s) ? `"${s}"` : s)
    return spawn('cmd.exe', ['/d', '/s', '/c', [step.cmd, ...args].map(quote).join(' ')], {
      cwd,
      env,
      stdio: ['pipe', 'pipe', 'pipe'],
    })
  }
  return spawn(step.cmd, args, { cwd, env, stdio: ['pipe', 'pipe', 'pipe'] })
}

function displayOf(step) {
  const base = [step.cmd, ...(step.args || [])].join(' ')
  return step.env && Object.keys(step.env).length
    ? `${base}` // env 不塞进命令显示，避免整行太长
    : base
}

function trimLast(text) {
  const clean = text.replace(ANSI, '').trim()
  return clean.length > 180 ? `…${clean.slice(-179)}` : clean
}

/**
 * 跑一个步骤：实时透传 stdout/stderr、跟踪最后输出、心跳、耗时、退出码。
 * 不抛异常（启动失败也变成一步失败结果）。
 */
export async function runStep(step, opts = {}) {
  const {
    index,
    total,
    cwd = process.cwd(),
    heartbeatMs,
    quiet = false,
    tally,
    log = (s) => process.stderr.write(`${s}\n`),
  } = opts
  const tag = index && total ? `[${index}/${total}] ` : ''
  const label = step.label || step.id || '步骤'
  const command = step.command || displayOf(step)

  if (step.bypassEnv && process.env[step.bypassEnv] === '1') {
    const now = Date.now()
    if (!quiet) log(`${tag}${label}  跳过（${step.bypassEnv}=1） · ${localClock(now)} · ${command}`)
    return {
      id: step.id,
      label,
      command,
      ok: true,
      skipped: true,
      bypassed: step.bypassEnv,
      exitCode: 0,
      startedAt: isoTime(now),
      finishedAt: isoTime(now),
      durationMs: 0,
      lastOutput: '',
      stdout: '',
      stderr: '',
    }
  }

  const startedAt = Date.now()
  const startedAtIso = isoTime(startedAt)
  if (!quiet) log(`${tag}${label}  运行中 · 开始 ${localClock(startedAt)} · ${command}`)
  const beatMs = heartbeatFrom(heartbeatMs)

  return await new Promise((done) => {
    let settled = false
    let child
    let timer = null
    let lastOutput = ''
    let lastDataAt = startedAt
    let stdout = ''
    let stderr = ''
    const capture = step.capture === true

    const finish = (result) => {
      if (settled) return
      settled = true
      if (timer) clearInterval(timer)
      process.removeListener('SIGINT', onSigint)
      process.removeListener('SIGTERM', onSigterm)
      const finishedAtMs = Date.now()
      const durationMs = Math.max(0, finishedAtMs - startedAt)
      const final = {
        id: step.id,
        label,
        command,
        ...result,
        startedAt: startedAtIso,
        finishedAt: isoTime(finishedAtMs),
        durationMs,
        lastOutput,
        stdout,
        stderr,
      }
      if (!quiet) {
        const tail = final.ok ? '完成' : '失败'
        const counts = tally
          ? ` · 已通过 ${tally.passed + (final.ok ? 1 : 0)} / 失败 ${tally.failed + (final.ok ? 0 : 1)}`
          : ''
        log(
          `${tag}${label}  ${tail} · 开始 ${localClock(startedAt)} → 结束 ${localClock(finishedAtMs)} · 耗时 ${formatDuration(durationMs)}${counts} · 退出码 ${final.exitCode}`,
        )
        if (!final.ok && lastOutput) log(`      最近输出：${lastOutput}`)
      }
      done(final)
    }

    const onSigint = () => {
      if (child && child.exitCode === null) child.kill('SIGINT')
    }
    const onSigterm = () => {
      if (child && child.exitCode === null) child.kill('SIGTERM')
    }

    try {
      child = spawnStep(step, cwd)
    } catch (e) {
      if (!quiet) log(`${tag}${label}  失败（无法启动：${e?.message ?? e}）`)
      return finish({ ok: false, exitCode: 127 })
    }

    child.stdout.on('data', (chunk) => {
      const text = chunk.toString('utf8')
      if (capture) stdout += text
      if (!quiet) process.stdout.write(chunk)
      const parts = text.split(/\r?\n|\r/).map((s) => s.trim()).filter(Boolean)
      if (parts.length) {
        lastOutput = trimLast(parts[parts.length - 1])
        lastDataAt = Date.now()
      }
    })
    child.stderr.on('data', (chunk) => {
      const text = chunk.toString('utf8')
      if (capture) stderr += text
      if (!quiet) process.stderr.write(chunk)
      const parts = text.split(/\r?\n|\r/).map((s) => s.trim()).filter(Boolean)
      if (parts.length) {
        lastOutput = trimLast(parts[parts.length - 1])
        lastDataAt = Date.now()
      }
    })

    if (step.input != null) child.stdin.write(String(step.input))
    child.stdin.end()

    child.on('error', (e) => {
      if (!quiet) log(`${tag}${label}  失败（无法启动：${e?.message ?? e}）`)
      lastOutput = trimLast(`无法启动：${e?.message ?? e}`)
      finish({ ok: false, exitCode: 127 })
    })

    child.on('close', (code, signal) => {
      const exitCode = code ?? (signal ? 1 : 0)
      const ok = exitCode === 0
      finish({ ok, exitCode, signal: signal ?? null })
    })

    process.once('SIGINT', onSigint)
    process.once('SIGTERM', onSigterm)

    if (beatMs > 0 && !quiet) {
      timer = setInterval(() => {
        if (settled || !child || child.exitCode !== null) return
        const now = Date.now()
        if (now - lastDataAt < beatMs) return
        const elapsed = now - startedAt
        const state = child.exitCode === null ? '进程仍在运行' : '进程已退出'
        log(
          `      … ${state} · 当前 ${localClock(now)} · 已耗时 ${formatClock(elapsed)} · 最近输出：${lastOutput || '（无输出）'}`,
        )
      }, beatMs)
    }
  })
}

/**
 * 顺序跑一组步骤（失败即停），带锁、阶段进度、退出码与运行记录。
 * 返回 { ok, exitCode, passed, failed, skipped, bypassed, durationMs, steps }。
 */
export async function runPlan(opts = {}) {
  const {
    title = '检查',
    mode = '',
    steps = [],
    cwd = process.cwd(),
    lockPath = defaultLockPath(cwd),
    heartbeatMs,
    record = true,
    quiet = false,
    log = (s) => process.stderr.write(`${s}\n`),
    notes = [],
  } = opts

  const startedAt = Date.now()
  const results = []
  let passed = 0
  let failed = 0
  const bypassed = []

  const finishRecord = (exitCode, error, endedAt = Date.now()) => {
    const payload = {
      title,
      mode,
      startedAt: isoTime(startedAt),
      finishedAt: isoTime(endedAt),
      durationMs: Math.max(0, endedAt - startedAt),
      exitCode,
      passed,
      failed,
      steps: results.map((r) => ({
        id: r.id,
        label: r.label,
        command: r.command,
        ok: r.ok,
        skipped: Boolean(r.skipped),
        bypassed: r.bypassed,
        startedAt: r.startedAt,
        finishedAt: r.finishedAt,
        exitCode: r.exitCode,
        durationMs: r.durationMs,
        lastOutput: r.lastOutput,
      })),
    }
    if (error) payload.error = error
    if (record) {
      try {
        const p = join(gitDirOf(cwd), 'mkp-last-run.json')
        writeFileSync(p, `${JSON.stringify(payload, null, 2)}\n`)
      } catch {
        /* 记录写不了不影响主流程 */
      }
    }
    return payload
  }

  let lockMetaTitle = title
  try {
    return await withLock(lockPath, { title: lockMetaTitle, command: process.argv.slice(2).join(' ') }, async () => {
      if (!quiet) {
        log(`▶ ${title}（${steps.length} 步） · 开始 ${localClock(startedAt)}`)
        for (const note of notes) log(`  · ${note}`)
      }
      let stopped = false
      const tally = { passed: 0, failed: 0 }
      for (let i = 0; i < steps.length; i += 1) {
        if (stopped) break
        const step = steps[i]
        const r = await runStep(step, {
          index: i + 1,
          total: steps.length,
          cwd,
          heartbeatMs,
          quiet,
          tally,
          log,
        })
        results.push(r)
        if (r.bypassed) bypassed.push(r.bypassed)
        if (r.ok) {
          passed += 1
          tally.passed += 1
        } else {
          failed += 1
          tally.failed += 1
        }
        if (!r.ok) stopped = true
      }
      const exitCode = failed > 0 ? 1 : 0
      const endedAt = Date.now()
      const totalMs = Math.max(0, endedAt - startedAt)
      if (!quiet) {
        if (stopped && passed + failed < steps.length) {
          log(`  （失败即停，余 ${steps.length - passed - failed} 步未执行）`)
        }
        log(
          `总结：通过 ${passed} / 失败 ${failed} · 开始 ${localClock(startedAt)} → 结束 ${localClock(endedAt)} · 总耗时 ${formatDuration(totalMs)} · 退出码 ${exitCode}`,
        )
      }
      finishRecord(exitCode, undefined, endedAt)
      return {
        ok: exitCode === 0,
        exitCode,
        passed,
        failed,
        skipped: results.filter((r) => r.skipped).length,
        bypassed,
        durationMs: totalMs,
        startedAt: isoTime(startedAt),
        finishedAt: isoTime(endedAt),
        steps: results,
      }
    })
  } catch (e) {
    if (e?.code === 'E_RUN_LOCKED') {
      if (!quiet) {
        log(`✗ ${e.message}`)
        log(`  锁文件：${e.lockPath}`)
      }
      const exitCode = 1
      const endedAt = Date.now()
      finishRecord(exitCode, e.message, endedAt)
      return {
        ok: false,
        exitCode,
        passed: 0,
        failed: 0,
        skipped: 0,
        bypassed: [],
        durationMs: Math.max(0, endedAt - startedAt),
        startedAt: isoTime(startedAt),
        finishedAt: isoTime(endedAt),
        steps: [],
        error: e.message,
        locked: true,
      }
    }
    throw e
  }
}
