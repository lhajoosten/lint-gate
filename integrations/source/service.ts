import { execFile } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import { createServer } from 'node:http'
import { mkdtemp, readFile, realpath, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { promisify } from 'node:util'
import { id, SOURCE, SourceControl, sourceJson } from './api.ts'
import { render, validateRevision, type Outcome, type Revision } from './feedback.ts'
import { jobHandler, jobVerifier, ReplayLog, type Job, type JobScope, type Prepared } from './jobs.ts'
import { Publisher } from './publisher.ts'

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

type Worker = Readonly<{ mirror: string; scanner: string; scannerSha256: string;
  imageId: string; workflowSha256: string }>

export async function isolatedScanner(config: Worker): Promise<Scan> {
  const { scannerSha256, imageId, workflowSha256 } = config
  if (!digest.test(scannerSha256) || !digest.test(workflowSha256) ||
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
      for (const sha of [base, head]) {
        const blob = await run('/usr/bin/git', ['--no-replace-objects', '-C', objects,
          'cat-file', 'blob', sha + ':' + workflowFile], { ...local, encoding: 'buffer' })
        if (fingerprint(blob.stdout) !== workflowSha256) return null
      }
      const args = ['run', '--name', container, '--rm', '--pull', 'never', '--network', 'none',
        '--read-only', '--tmpfs', '/tmp:rw,nosuid,nodev,noexec', '--user', uid + ':' + gid,
        '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges', '--memory', '512m', '--pids-limit', '64',
        '--mount', 'type=bind,src=' + binary + ',dst=/opt/lint-gate,readonly',
        '--mount', 'type=bind,src=' + objects + ',dst=/objects.git', '--entrypoint', '/usr/bin/env',
        imageId, '-i', 'PATH=/usr/bin:/bin', 'HOME=/nonexistent', 'GIT_CONFIG_NOSYSTEM=1',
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
  pickedRepositories?: readonly string[]; worker: Worker; replayPath: string; port: number; publishAdvisory: boolean }>

export async function serve(config: Settings, appSecret: string, reader: string) {
  const { scope } = config
  // This listener is private. Source must reach it through an owner-approved HTTPS receiver.
  if (!Number.isSafeInteger(config.port) || config.port < 1 || config.port > 65535 ||
      typeof reader !== 'string' || reader === appSecret || !/^[A-Za-z0-9._~-]{1,8192}$/.test(reader)) throw new Error('Invalid service configuration')
  const control = new SourceControl(scope, appSecret, fetch, undefined, {
    allowed: config.allowed, publishAdvisory: config.publishAdvisory,
    ...(config.pickedRepositories === undefined ? {} : { pickedRepositories: config.pickedRepositories }),
  })
  const scan = await isolatedScanner(config.worker)
  const replay = new ReplayLog(config.replayPath)
  const read: Read = path => sourceJson(path, fetch, {
    method: 'GET', cache: 'no-store', headers: { authorization: 'Bearer ' + reader },
  })
  const handle = jobHandler(scope, jobVerifier(scope), replay, prepareJob(scope, read, scan), new Publisher(scope, control))
  let active = false
  const server = createServer(async (req, res) => {
    if (req.url !== '/v1/source/jobs') { res.writeHead(404).end(); return }
    if (req.method !== 'POST') { res.writeHead(405).end(); return }
    if (req.headers['transfer-encoding'] || (req.headers['content-length'] ?? '0') !== '0') {
      res.writeHead(400, { connection: 'close' }).end()
      return
    }
    if (!config.publishAdvisory || active) { res.writeHead(503).end(); return }
    active = true
    try {
      const response = await handle(new Request('http://localhost/v1/source/jobs', {
        method: 'POST', headers: { authorization: req.headers.authorization ?? '' },
      }))
      res.writeHead(response.status).end()
    } catch {
      res.writeHead(503).end()
    } finally {
      active = false
    }
  })
  server.once('close', () => replay.close())
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject)
    server.listen(config.port, '127.0.0.1', resolve)
  })
  return server
}

if (import.meta.main) {
  try {
    process.umask(0o077)
    const input = await readFile(process.argv[2], 'utf8')
    let credentials = ''
    for await (const chunk of process.stdin) {
      credentials += chunk
      if (credentials.length > 32768) throw new Error('Invalid credential input')
    }
    const { appSecret, reader } = JSON.parse(credentials)
    await serve(JSON.parse(input), appSecret, reader)
    console.info('Lint Gate publisher listening on loopback')
  } catch {
    console.error('Lint Gate publisher startup refused')
    process.exitCode = 1
  }
}
