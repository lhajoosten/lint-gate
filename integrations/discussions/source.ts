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

export function source(host: SourceHost, ticket: Revision & { run: string }): Adapter {
  revision(ticket)
  const { fullName, repository, baseBranch, author } = host
  const { run, pull, head, base, ref, attempt } = ticket
  requireFact(
    /^[a-zA-Z0-9_-][a-zA-Z0-9._-]*\/[a-zA-Z0-9_-][a-zA-Z0-9._-]*$/.test(fullName) &&
      /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(run) &&
      repository &&
      author &&
      baseBranch,
  )
  const root = '/api/v1/repos/' + fullName
  const read = async (suffix: string) => record(await host.read(root + suffix))
  const observe = async (): Promise<Terminal> => {
    const [repo, pr, ci, latest, checks] = await Promise.all([
      read(''),
      read('/pulls/' + pull),
      read('/ci/runs/' + run),
      read('/ci/runs?pull=' + pull + '&workflow=lint-gate'),
      read('/pulls/' + pull + '/checks'),
    ])
    requireFact(
      repo.id === repository &&
        pr.number === pull &&
        pr.headRepo === fullName &&
        pr.visibility === 'public' &&
        pr.base === baseBranch &&
        pr.head === ref.slice(11),
    )
    requireFact(
      ci.id === run &&
        ci.pullNumber === pull &&
        ci.ref === ref &&
        ci.event === 'pull_request' &&
        ci.workflow === 'lint-gate' &&
        ci.workflowFile === '.source/.hidden/lint-gate.ts' &&
        ci.visibility === 'hidden' &&
        ci.trust === 'trusted' &&
        ci.headSha === head &&
        ci.baseSha === base &&
        (ci.status === 'completed' || (ci.status === 'cancelled' && ci.conclusion === 'cancelled')),
    )
    const jobs = rows(ci.jobs).filter((j) => j.key === 'scan')
    requireFact(jobs.length === 1 && jobs[0].attempt === attempt && jobs[0].status === 'completed')
    if (ci.conclusion === 'cancelled') return 'cancelled'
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
