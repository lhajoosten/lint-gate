// Run on the trusted operator host, outside the PR checkout. No inbound listener.
import { createInterface } from 'node:readline'
import { setTimeout as delay } from 'node:timers/promises'
import { execFileSync, spawn } from 'node:child_process'
import { SourceControl } from './api.ts'
import type { CiRunEvent } from './webhooks.ts'
import { completionDecision } from './completion.ts'
import { render } from './feedback.ts'
import { isolatedScanner } from './service.ts'

const fullName = 'lhajoosten/lint-gate-canary-1942a5b'
const allowed = { fullName, installation: '2ae85415-007b-4e0b-9842-fa38c6055f4a',
  repository: '45a6afda-de1b-4377-8f25-fc660d5663d3' }
const scope = { ...allowed, workflow: 'lint-gate-feedback', job: 'notify', baseBranch: 'main' }
const route = '/api/v1/repos/' + fullName
const src = (...args: string[]) => execFileSync('src', args, {
  stdio: ['ignore', 'pipe', 'ignore'], encoding: 'utf8', timeout: 360000, maxBuffer: 1048576,
})

const branch = /^refs\/heads\/swarm\/lg-source-scenarios(?:-(?:fail|cancel|superseded|missing|stale))?$/
const api = (path: string) => JSON.parse(src('api', 'repos/' + fullName + path))

async function observe(id: string, mirror: string, scanner: string, follow = false) {
  if (!/^[a-f0-9-]{36}$/.test(id)) throw Error('Invalid run')
  const events = src('watch', 'run', id, '-R', fullName, '--timeout', '320').trim().split('\n')
  const event = JSON.parse(events.at(-1)!)
  if (!Number.isSafeInteger(event.pr) || event.pr < 1 || !branch.test(event.ref) ||
      event.id !== id || event.workflow !== scope.workflow || event.type !== 'run' ||
      !['completed', 'cancelled'].includes(event.status)) throw Error('No terminal CI event')
  const secret = execFileSync('secret-tool', ['lookup','service','source-app-pilot','app','lint-gate'],
    { stdio: ['ignore', 'pipe', 'ignore'], encoding: 'utf8', timeout: 12000 }).trim()
  const control = new SourceControl(scope, secret, fetch, undefined, {
    allowed, visibleCheck: true, publishAdvisory: true,
    async readTimeline(pr, cursor) {
      if (pr !== event.pr) throw Error('Wrong PR')
      const page = JSON.parse(src('api', 'repos/' + fullName + '/issues/' + pr +
        (cursor ? '?cursor=' + encodeURIComponent(cursor) : '')))
      if (page.number !== pr) throw Error('Wrong timeline')
      return page
    },
  })
  const run = await control.read(route + '/ci/runs/' + id)
  if (run.id !== id || run.event !== 'pull_request' || run.workflow !== scope.workflow ||
      run.workflowFile !== '.source/workflows/lint-gate-feedback.ts' || run.pullNumber !== event.pr ||
      run.ref !== event.ref || run.headSha !== event.headSha || run.trust !== 'trusted' ||
      run.status !== event.status || run.conclusion !== event.conclusion) throw Error('Run changed')
  const latest = () => {
    const list = JSON.parse(src('run', 'list', '-R', fullName, '--branch', event.ref.slice(11),
      '--workflow', scope.workflow, '--limit', '1', '--json', 'databaseId,headSha,conclusion'))
    if (list[0]?.databaseId !== id || list[0].headSha !== run.headSha ||
        list[0].conclusion !== run.conclusion) { console.log('Superseded run ignored:', id); throw Error('Superseded') }
  }
  latest()
  // Read objects only. Never check out, source or execute anything from the observed PR.
  if (follow && run.conclusion === 'success') {
    if (![run.baseSha, run.headSha].every(sha => typeof sha === 'string' && /^[a-f0-9]{40}$/.test(sha))) {
      throw Error('Invalid Git coordinates')
    }
    execFileSync('/usr/bin/git', ['--git-dir', mirror, '-c', 'core.hooksPath=/dev/null',
      '-c', 'http.followRedirects=false', 'fetch', '--no-tags', '--no-recurse-submodules',
      '--no-write-fetch-head', '--no-auto-maintenance', '--', 'https://source.tanstack.com/@' + fullName + '.git',
      String(run.baseSha), String(run.headSha)], { stdio: 'ignore', timeout: 45000 })
  }
  const scan = await isolatedScanner({ mirror, scanner,
    scannerSha256: 'b11656a60c6d295c2a4e318d80f0fe2ede043bc8ebe0855a45ada5a790af043f',
    workflowSha256: '217ba2f53abe93212832c1f37fbf6ac3ede836901849288e18bbcf70afa124cf',
    imageId: 'sha256:67e579f7a84d9bbe2c56f56a6e9523efcbed70b6005813d6d489c28bd1d16635' })
  const decision = await completionDecision(scope, {action:'completed', run: run as CiRunEvent['run']},
    path => control.read(path), async (runId, attempt, base) => {
      const result = await scan(base, event.headSha)
      if (!result) throw Error('No trusted scan')
      const outcome = render(result.report, result.code, { ...allowed, pr: event.pr, base,
        head: event.headSha, candidate: result.candidate, job: runId, evidence: String(run.htmlUrl) })
      return { run: runId, attempt, code: outcome.code, candidate: result.candidate, markdown: outcome.markdown }
    })
  if (!decision) throw Error('No current decision')
  const check = async () => {
    latest()
    const current = await control.read(route + '/ci/runs/' + id)
    if (current.status !== run.status || current.conclusion !== run.conclusion ||
        !Array.isArray(current.jobs) || (decision.attempt === null
          ? current.jobs.length !== 0 || decision.state !== 'failure'
          : current.jobs.length !== 1 || current.jobs[0].key !== scope.job ||
            current.jobs[0].attempt !== decision.attempt || current.jobs[0].conclusion !== run.conclusion)) {
      throw Error('Attempt changed')
    }
    const live = await control.read(route + '/pulls/' + event.pr + '/checks')
    if (live.headSha !== event.headSha || !Array.isArray(live.checks) ||
        !live.checks.some(c => c.name === 'lint-gate-feedback/notify' &&
        c.state === (decision.state === 'success' ? 'passed' : 'failed'))) throw Error('Check changed')
  }
  await check()
  const { revision, attempt, comment, state } = decision
  await control.comment(revision, id, attempt, comment)
  await check()
  const status = await control.write(revision, { kind: 'status', state })
  if (status !== 200) throw Error('Status publication refused')
  console.log(id, event.pr, revision.head, state)
}

type Run = { id: string; workflow: string; ref: string; headSha: string; pullNumber: number
  status: string; event: string; trust: string; finishedAt: number }

export function currentRuns(items: Run[]) {
  const heads = new Set<string>()
  return items.filter(run => {
    if (run.workflow !== scope.workflow || run.event !== 'pull_request' ||
        !branch.test(run.ref) || heads.has(run.ref)) return false
    heads.add(run.ref) // A newer pending head invalidates an older completion too.
    return run.trust === 'trusted' && Number.isSafeInteger(run.pullNumber) && run.pullNumber > 0 &&
      /^[a-f0-9-]{36}$/.test(run.id) && ['completed','cancelled'].includes(run.status)
  })
}

async function follow(mirror: string, scanner: string, audit: boolean) {
  const handled = new Map<string, string>()
  async function sync() {
    const runs = currentRuns(api('/ci/runs?workflow=lint-gate-feedback&limit=100').items)
    for (const run of runs) {
      const key = run.id + ':' + run.finishedAt
      if (handled.get(run.ref) === key) continue
      try {
        const path = '/pulls/' + run.pullNumber
        const checks = api(path + '/checks')
        if (checks.headSha !== run.headSha) continue
        const app = checks.checks.find((c: any) => c.name === 'app:lint-gate')
        const live = api('/ci/runs/' + run.id)
        const attempt = live.jobs.find((j: any) => j.key === scope.job)?.attempt ?? 'not started'
        const marker = 'run ' + run.id + ', attempt ' + attempt + ', head ' + run.headSha + '.'
        const comments = api('/issues/' + run.pullNumber).timeline.filter((e: any) =>
          e.author === 'lint-gate[app]' && typeof e.comment === 'string' && e.comment.includes(marker))
        const complete = comments.length === 1 && app && ['passed','failed'].includes(app.state) &&
          comments[0].comment.includes('Lint Gate ' + (app.state === 'passed' ? 'success' : 'failure') + ' — ' + marker)
        if (audit || complete) console.log(run.pullNumber, run.id, complete ? 'already published' : 'pending')
        if (!complete && !audit) await observe(run.id, mirror, scanner, true)
        handled.set(run.ref, key)
      } catch {
        console.error('Will retry current Source run', run.id)
        if (audit) process.exitCode = 1
      }
    }
  }
  if (audit) return sync()
  for (;;) {
    try {
      await sync()
      const stream = spawn('src', ['watch','repo','-R',fullName,'--events','run','--timeout','120'],
        { stdio: ['ignore','pipe','ignore'] })
      stream.once('spawn', () => console.log('Watching Source CI run events for', fullName))
      stream.on('error', () => console.error('Source stream unavailable'))
      try {
        // Events only wake the reader. All coordinates are independently fetched from Source.
        for await (const line of createInterface({input: stream.stdout})) if (line) await sync()
      } finally { stream.kill() }
    } catch { console.error('Source watch disconnected. Rechecking latest runs.') }
    await delay(5000)
  }
}

if (import.meta.main) {
  const [, , mode, mirror, scanner] = process.argv
  if (mode !== '--audit' && (!mirror?.startsWith('/') || !scanner?.startsWith('/'))) {
    console.error('Supply absolute paths to the canary Git directory and pinned scanner.')
    process.exit(1)
  }
  const task = mode === '--follow' || mode === '--audit'
    ? follow(mirror, scanner, mode === '--audit') : observe(mode, mirror, scanner)
  task.catch(() => {
    console.error('Source observation failed or superseded. Check current run, refs and App grants.')
    process.exitCode = 1
  })
}
