import { execFile } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import { mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { id, SOURCE, SourceControl } from './api.ts'
import { completionDecision } from './completion.ts'
import { render, validateRevision, type Outcome, type Revision } from './feedback.ts'
import type { Job, JobScope, Prepared } from './jobs.ts'
import { Publisher } from './publisher.ts'
import type { InboxStore } from './webhooks.ts'
import { createNeonInbox } from './postgres-inbox.ts'
import { pollInboxOnce } from './poller.ts'

const oid = /^[a-f0-9]{40}$/
const digest = /^[a-f0-9]{64}$/
const run = promisify(execFile)
const scrubbed = { PATH: '/usr/bin:/bin', HOME: '/nonexistent', GIT_CONFIG_NOSYSTEM: '1',
  GIT_CONFIG_GLOBAL: '/dev/null', GIT_TERMINAL_PROMPT: '0' }
const workflowFile = '.source/workflows/lint-gate-feedback.ts'
type Read = (path: string) => Promise<Record<string, unknown>>
type Scan = (base: string, head: string) => Promise<{ candidate: string; report: unknown; code: number } | null>

export function prepareJob(scope: JobScope, read: Read, rescan: Scan) {
  const route = '/api/v1/repos/' + scope.fullName
  return async (job: Job): Promise<Prepared | null> => {
    if (!id.test(job.run) || !Number.isSafeInteger(job.pull) || job.pull < 1 ||
        !oid.test(job.sha) || job.workflow !== scope.workflow || job.job !== scope.job) return null
    const [repo, pull, evidence] = await Promise.all([
      read(route), read(route + '/pulls/' + job.pull), read(route + '/ci/runs/' + job.run),
    ])
    const base = pull.baseSha
    const url = SOURCE + '/@' + scope.fullName + '/ci/' + job.run
    if (repo.id !== scope.repository || pull.number !== job.pull || pull.state !== 'open' ||
        pull.visibility !== 'public' || pull.headRepo !== scope.fullName || pull.base !== scope.baseBranch ||
        typeof pull.head !== 'string' || 'refs/heads/' + pull.head !== job.ref || pull.headSha !== job.sha ||
        typeof base !== 'string' || !oid.test(base) || evidence.id !== job.run ||
        evidence.workflow !== job.workflow || evidence.workflowFile !== workflowFile ||
        evidence.ref !== job.ref || evidence.event !== 'pull_request' || evidence.trust !== job.trust ||
        evidence.headSha !== job.sha || evidence.baseSha !== base || evidence.pullNumber !== job.pull ||
        evidence.htmlUrl !== url || evidence.status !== 'running' || !Array.isArray(evidence.jobs)) return null
    const jobs = evidence.jobs.filter(entry => entry?.key === job.job)
    if (jobs.length !== 1 || jobs[0].status !== 'running' || jobs[0].reusedFrom != null) return null
    const scan = await rescan(base, job.sha)
    if (!scan) return null
    const revision: Revision = { installation: scope.installation, repository: scope.repository,
      pr: job.pull, base, head: job.sha, candidate: scan.candidate, job: job.run, evidence: url }
    validateRevision(revision)
    const outcome: Outcome = render(scan.report, scan.code, revision)
    return { revision, ref: job.ref, run: job.run, job: job.job, workflow: job.workflow,
      trust: job.trust, headRepository: scope.repository, rescan: async () => outcome }
  }
}

type ScannerWorker = Readonly<{ mirror: string; scanner: string; scannerSha256: string; imageId: string }>
type Worker = ScannerWorker & Readonly<{ workflowSha256: string }>

export async function isolatedScanner(config: Worker): Promise<Scan> {
  if (!digest.test(config.workflowSha256)) throw Error('Invalid workflow digest')
  return runIsolatedScanner(config, config.workflowSha256)
}

// The operator directly observes Source PRs in this route. There is no runner
// evidence or PR-controlled workflow to validate.
type ResolverRuntime = Readonly<{ node: string; engine: string; store: string; pins: string; libatomic: string }>

export function isolatedPullScanner(config: ScannerWorker, runtime?: ResolverRuntime): Promise<Scan> {
  return runIsolatedScanner(config, undefined, runtime)
}

async function runIsolatedScanner(config: ScannerWorker, workflowSha256?: string, runtime?: ResolverRuntime): Promise<Scan> {
  const { scannerSha256, imageId } = config
  if (!digest.test(scannerSha256) ||
      !/^sha256:[a-f0-9]{64}$/.test(imageId) || !config.scanner.startsWith('/') || !config.mirror.startsWith('/')) {
    throw new Error('Invalid scanner configuration')
  }
  const scanner = await realpath(config.scanner)
  const mirror = await realpath(config.mirror)
  const uid = process.getuid?.()
  const gid = process.getgid?.()
  if (!uid || gid === undefined || scanner.includes(',') || mirror.includes(',')) throw new Error('Invalid scanner host')
  const local = { env: scrubbed, cwd: '/', timeout: 30000, maxBuffer: 16 * 1024 * 1024 }
  const fingerprint = (input: string | Buffer) => createHash('sha256').update(input).digest('hex')
  const mount = (src: string, dst: string) => ['--mount', 'type=bind,src=' + src + ',dst=' + dst + ',readonly']
  const mounts = runtime ? [
    ...mount(await realpath(runtime.node), '/tools/node'),
    ...mount(await realpath(runtime.libatomic), '/usr/lib/x86_64-linux-gnu/libatomic.so.1'),
    ...mount(await realpath(runtime.engine), '/tools/engine'),
    ...mount(await realpath(runtime.store), '/resolver'),
  ] : []
  if (mounts.some((arg, i) => i % 2 === 1 && arg.split(',').length !== 4)) throw Error('Invalid runtime path')
  const runtimeEnv = runtime ? [
    'PATH=/tools:/usr/bin:/bin', 'LINT_GATE_DEPCRUISE=/tools/engine/node_modules/.bin/depcruise',
    'LINT_GATE_NODE_STORE=/resolver', 'LINT_GATE_NODE_PINS=' + runtime.pins,
  ] : ['PATH=/usr/bin:/bin']
  return async (base, head) => {
    if (!oid.test(base) || !oid.test(head)) return null
    const folder = await mkdtemp(join(tmpdir(), 'lint-gate-worker-'))
    const objects = join(folder, 'objects.git')
    const binary = join(folder, 'lint-gate')
    const container = 'lint-gate-pilot-' + randomUUID()
    try {
      const executable = await readFile(scanner)
      if (fingerprint(executable) !== scannerSha256) return null
      await writeFile(binary, executable, { mode: 0o500, flag: 'wx' })
      await run('/usr/bin/git', ['init', '--bare', objects], local)
      await run('/usr/bin/git', ['-C', objects, 'fetch', '--no-tags', '--', mirror, base, head], local)
      for (const sha of workflowSha256 ? [base, head] : []) {
        const blob = await run('/usr/bin/git', ['--no-replace-objects', '-C', objects,
          'cat-file', 'blob', sha + ':' + workflowFile], { ...local, encoding: 'buffer' })
        if (fingerprint(blob.stdout) !== workflowSha256) return null
      }
      const args = ['run', '--name', container, '--rm', '--pull', 'never', '--network', 'none',
        '--read-only', '--tmpfs', '/tmp:rw,nosuid,nodev,noexec', '--user', uid + ':' + gid,
        '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges', '--memory', '512m', '--pids-limit', '64',
        '--mount', 'type=bind,src=' + binary + ',dst=/opt/lint-gate,readonly',
        '--mount', 'type=bind,src=' + objects + ',dst=/objects.git', ...mounts, '--entrypoint', '/usr/bin/env',
        imageId, '-i', ...runtimeEnv, 'HOME=/nonexistent', 'GIT_CONFIG_NOSYSTEM=1',
        '/usr/bin/timeout', '100s', '/opt/lint-gate', 'source-scan', '--root', '/objects.git', '--base', base, '--head', head]
      const result = await run('/usr/bin/docker', args, { ...local, timeout: 110000 }).then(
        value => ({ stdout: value.stdout, code: 0 }),
        error => error?.code === 1 && typeof error.stdout === 'string' ? { stdout: error.stdout, code: 1 } : null,
      )
      if (!result) return null
      const report = JSON.parse(result.stdout)
      const candidate = report?.comparison?.candidate_revision
      if (typeof candidate !== 'string' || !oid.test(candidate)) return null
      return { candidate, report, code: result.code }
    } catch {
      return null
    } finally {
      await run('/usr/bin/docker', ['rm', '-f', container], local).catch(() => undefined)
      await rm(folder, { recursive: true, force: true })
    }
  }
}

type Settings = Readonly<{ scope: JobScope; allowed: { installation: string; repository: string; fullName: string };
  pickedRepositories?: readonly string[]; worker: Worker; webhookInbox: InboxStore; publishAdvisory: boolean }>

export async function serve(config: Settings, appSecret: string) {
  const { scope } = config
  if (typeof appSecret !== 'string' || appSecret.length < 32 || !config.publishAdvisory) {
    throw new Error('Invalid service configuration')
  }
  const control = new SourceControl(scope, appSecret, fetch, undefined, {
    allowed: config.allowed, publishAdvisory: config.publishAdvisory,
    visibleCheck: true,
    ...(config.pickedRepositories === undefined ? {} : { pickedRepositories: config.pickedRepositories }),
  })
  const scan = await isolatedScanner(config.worker)
  const inbox = config.webhookInbox
  const read: Read = path => control.read(path)
  const publisher = new Publisher(scope, control)
  let draining = false
  const drain = async () => {
    if (draining) return
    draining = true
    try {
      await pollInboxOnce(inbox, async item => {
        const decision = await completionDecision(scope, item.event, read, async (runId, attempt, base) => {
          if (item.attempts > 8 || item.event.run.status !== 'completed' ||
              item.event.run.conclusion !== 'success') return null
          const result = await scan(base, item.event.run.headSha)
          if (!result) return null
          const revision: Revision = { installation: scope.installation, repository: scope.repository,
            pr: item.event.run.pullNumber, base, head: item.event.run.headSha, candidate: result.candidate,
            job: runId, evidence: SOURCE + '/@' + scope.fullName + '/ci/' + runId }
          try {
            const outcome = render(result.report, result.code, revision)
            return { run: runId, attempt, code: outcome.code, candidate: result.candidate, markdown: outcome.markdown }
          } catch {
            return { run: runId, attempt, code: 2 as const, candidate: result.candidate,
              markdown: 'Lint Gate comparison unavailable; the run remains blocked.' }
          }
        })
        if (decision) {
          await control.comment(decision.revision, decision.run, decision.attempt, decision.comment)
          if (decision.result) {
            const result = decision.result
            await publisher.publish(decision.revision, async () => ({ code: result.code, markdown: result.markdown }))
          } else {
            const status = await control.write(decision.revision, { kind: 'status', state: 'failure' })
            if (status < 200 || status >= 300) throw new Error('Source status write failed')
          }
        }
      })
    } finally {
      draining = false
    }
  }
  const timer = setInterval(() => { void drain() }, 1000)
  return {
    stop() {
      clearInterval(timer)
      void inbox.close?.()
    },
  }
}

if (import.meta.main) {
  try {
    process.umask(0o077)
    const input = await readFile(process.argv[2], 'utf8')
    let supplied = ''
    for await (const chunk of process.stdin) {
      supplied += chunk
      if (supplied.length > 32768) throw new Error('Invalid credential input')
    }
    const credentials = supplied.trim() ? JSON.parse(supplied) : {}
    const appSecret = process.env.SOURCE_APP_SECRET ?? credentials.appSecret
    const databaseUrl = process.env.DATABASE_URL
    if (!databaseUrl || typeof appSecret !== 'string') throw new Error('Missing worker configuration')
    const config = JSON.parse(input) as Omit<Settings, 'webhookInbox'>
    const webhookInbox = await createNeonInbox(databaseUrl, config.scope.installation, config.scope.repository)
    await serve({ ...config, webhookInbox }, appSecret)
    console.info('Lint Gate Source outbound poller running')
  } catch {
    console.error('Lint Gate Source worker startup refused')
    process.exitCode = 1
  }
}
