import {
  positive,
  record,
  requireFact,
  revision,
  rows,
  type Adapter,
  type Reader,
  type Revision,
  type Terminal,
  type Write,
} from './report.ts'

// The hidden job has no write permission. These are capabilities of a separate,
// trusted host, scoped to one installation, repository and PR.
export type SourceHost = Readonly<{
  repository: string
  fullName: string
  baseBranch: string
  read: Reader
  liveRefs: (baseRef: string, headRef: string) => Promise<{ base: string; head: string }>
  author: string
  // A shared bot name does not establish ownership. Verify against the writer's receipts.
  owns: (pull: number, id: number) => Promise<boolean>
  publish: (pull: number, change: Write) => Promise<void>
}>

const sourceRunId = /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/

function sourceReader(host: SourceHost) {
  requireFact(
    /^[a-zA-Z0-9_-][a-zA-Z0-9._-]*\/[a-zA-Z0-9_-][a-zA-Z0-9._-]*$/.test(host.fullName) &&
      host.repository &&
      host.author &&
      host.baseBranch,
  )
  const root = '/api/v1/repos/' + host.fullName
  return async (suffix: string) => record(await host.read(root + suffix))
}

function authoritativePull(host: SourceHost, pr: Record<string, unknown>, pull: number) {
  return pr.number === pull && pr.headRepo === host.fullName &&
    pr.visibility === 'public' && pr.base === host.baseBranch && typeof pr.head === 'string'
}

function authoritativeHiddenRun(ci: Record<string, unknown>, run: string, pull: number, ref: string) {
  return ci.id === run && ci.pullNumber === pull && ci.ref === ref && ci.event === 'pull_request' &&
    ci.workflow === 'lint-gate' && ci.workflowFile === '.source/.hidden/lint-gate.ts' &&
    ci.visibility === 'hidden' && ci.trust === 'trusted'
}

function terminalRun(ci: Record<string, unknown>) {
  return ci.status === 'completed' || (ci.status === 'cancelled' && ci.conclusion === 'cancelled')
}

// Recover independently observable runs after a missed event. No scan or write is
// performed here. The serialized host can deliver each returned run separately.
export async function sourceRuns(host: SourceHost, pull: number) {
  requireFact(positive(pull))
  const read = sourceReader(host)
  const [repo, pr, history] = await Promise.all([
    read(''), read('/pulls/' + pull), read('/ci/runs?pull=' + pull + '&workflow=lint-gate'),
  ])
  requireFact(repo.id === host.repository && authoritativePull(host, pr, pull) && history.next === null)
  const ref = 'refs/heads/' + pr.head
  const ids = rows(history.items)
    .filter((run) => run.visibility === 'hidden' && run.workflow === 'lint-gate' && run.pullNumber === pull)
    .map((run) => run.id)
  requireFact(ids.length <= 100 && new Set(ids).size === ids.length)

  const runs: Adapter[] = []
  const unavailable: string[] = []
  for (const id of ids.reverse()) {
    requireFact(typeof id === 'string' && sourceRunId.test(id))
    const ci = await read('/ci/runs/' + id)
    requireFact(authoritativeHiddenRun(ci, id, pull, ref))
    if (!terminalRun(ci)) continue
    const jobs = rows(ci.jobs).filter((job) => job.key === 'scan')
    if (!jobs.length || (jobs.length === 1 && !positive(jobs[0].attempt))) {
      unavailable.push(id)
      continue
    }
    const { headSha: head, baseSha: base } = ci
    requireFact(jobs.length === 1 && positive(jobs[0].attempt) && jobs[0].status === 'completed' &&
      typeof head === 'string' && typeof base === 'string')
    const adapter = source(host, { run: id, pull, head, base, ref, attempt: jobs[0].attempt })
    runs.push({ ...adapter, preserveSuperseded: true })
  }
  return { runs, unavailable }
}

export function source(host: SourceHost, ticket: Revision & { run: string }): Adapter {
  revision(ticket)
  const { fullName, repository, baseBranch, author } = host
  const { run, pull, head, base, ref, attempt } = ticket
  requireFact(sourceRunId.test(run))
  const read = sourceReader(host)
  const observe = async (): Promise<Terminal> => {
    const [repo, pr, ci, latest, checks] = await Promise.all([
      read(''),
      read('/pulls/' + pull),
      read('/ci/runs/' + run),
      read('/ci/runs?pull=' + pull + '&workflow=lint-gate'),
      read('/pulls/' + pull + '/checks'),
    ])
    requireFact(repo.id === repository && authoritativePull(host, pr, pull) && pr.head === ref.slice(11))
    requireFact(
      authoritativeHiddenRun(ci, run, pull, ref) &&
      ci.headSha === head && ci.baseSha === base && terminalRun(ci),
    )
    const jobs = rows(ci.jobs).filter((j) => j.key === 'scan')
    requireFact(jobs.length === 1 && jobs[0].attempt === attempt && jobs[0].status === 'completed')
    if (ci.conclusion === 'cancelled') {
      requireFact(jobs[0].conclusion === 'cancelled')
      return 'cancelled'
    }
    const native = rows(latest.items).filter((r) => r.visibility === 'hidden' && r.pullNumber === pull)
    requireFact(native.length && native[0].workflow === 'lint-gate')
    const refs = await host.liveRefs('refs/heads/' + baseBranch, ref)
    if (
      pr.state !== 'open' ||
      pr.draft !== false ||
      pr.headSha !== head ||
      pr.baseSha !== base ||
      refs.head !== head ||
      refs.base !== base ||
      native[0].id !== run ||
      checks.headSha !== head
    )
      return 'superseded'
    const name = 'hidden:lint-gate/scan'
    const rules = record(checks.rules)
    const scan = rows(checks.checks).filter((c) => c.name === name)
    requireFact(
      Array.isArray(rules.requiredChecks) &&
        rules.requiredChecks.includes(name) &&
        rules.requirePull === true &&
        rules.requireUpToDate === true &&
        rules.skippedCountsAsPassed === false &&
        scan.length === 1 &&
        checks.base === baseBranch,
    )
    if (ci.conclusion !== jobs[0].conclusion || checks.upToDate !== true) return 'incomplete'
    if (ci.conclusion === 'success' && scan[0].state === 'passed') return 'passed'
    if (ci.conclusion === 'failure' && scan[0].state === 'failed') return 'failed'
    return 'incomplete'
  }
  return {
    run: Object.freeze({
      provider: 'source',
      repository,
      run,
      head,
      base,
      attempt,
      ref,
      pull,
      tested: head,
      url: 'https://source.tanstack.com/@' + fullName + '/ci/' + run,
    }),
    observe,
    async owned() {
      const issue = await read('/issues/' + pull)
      requireFact(issue.number === pull && issue.kind === 'pull' && issue.next === null)
      const comments = []
      for (const item of rows(issue.timeline)) {
        if (
          item.author !== author ||
          typeof item.comment !== 'string' ||
          !item.comment.startsWith('<!-- lint-gate:discussion:v2:source:' + run + ':')
        )
          continue
        requireFact(positive(item.id) && item.moderation === 'visible' && (await host.owns(pull, item.id)))
        comments.push({ id: item.id, body: item.comment })
      }
      return comments
    },
    write: (change) => host.publish(pull, change),
  }
}
