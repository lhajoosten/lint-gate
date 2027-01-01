import {
  positive,
  record,
  requireFact,
  revision,
  rows,
  type Adapter,
  type Revision,
  type Terminal,
} from './report.ts'

export type AzureHost = Readonly<{
  organization: string
  project: string
  projectId: string
  repositoryId: string
  definition: number
  policy: number
  actor: string
  baseBranch: string
  // Scoped to the named project. Only the existing Build Service publishes.
  send: typeof fetch
}>

type Ticket = Revision & Readonly<{ build: number; iteration: number; merge: string }>

function transport(host: AzureHost) {
  const { organization, project, projectId, repositoryId, actor, definition, policy, send } = host
  requireFact(
    [organization, project].every((x) => /^[A-Za-z0-9_-][A-Za-z0-9._-]*$/.test(x)) &&
      [projectId, repositoryId, actor].every((x) => /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(x)) &&
      positive(definition) &&
      positive(policy),
  )
  const root = 'https://dev.azure.com/' + organization + '/' + project
  async function api(path: string, method = 'GET', body?: object) {
    const suffix = path.startsWith('/policy/') ? '&api-version=7.1-preview.1' : '?api-version=7.1'
    const result = await send(root + '/_apis' + path + suffix, {
      method,
      redirect: 'error',
      cache: 'no-store',
      signal: AbortSignal.timeout(12000),
      headers: { 'Content-Type': 'application/json' },
      body: body && JSON.stringify(body),
    })
    if (!result.ok || result.headers.has('x-ms-continuationtoken')) {
      await result.body?.cancel()
      throw new Error('Azure discussion request refused or truncated: ' + result.status)
    }
    return record(await result.json())
  }
  return { root, api }
}

/**
 * Recover an observed cancellation without a job callback. The caller supplies
 * a scoped PR and an Azure build ID from its completion event or build inventory.
 */
export async function azureCancellation(host: AzureHost, pull: number, build: number) {
  requireFact(positive(pull) && positive(build))
  const { api } = transport(host)
  const runs = '/build/builds/' + build
  const b = await api(runs)
  if (b.status !== 'completed' || b.result !== 'canceled') return undefined
  const merge = b.sourceVersion
  requireFact(
    b.id === build &&
      b.reason === 'pullRequest' &&
      b.sourceBranch === 'refs/pull/' + pull + '/merge' &&
      record(b.repository).id === host.repositoryId &&
      record(b.definition).id === host.definition &&
      typeof merge === 'string' && /^[a-f0-9]{40}$/.test(merge),
  )

  const git = '/git/repositories/' + host.repositoryId
  const pr = git + '/pullrequests/' + pull
  const [live, iterations, commit, timeline] = await Promise.all([
    api(pr),
    api(pr + '/iterations'),
    api(git + '/commits/' + merge),
    api(runs + '/timeline'),
  ])
  const { sourceRefName: ref } = live
  requireFact(
    live.pullRequestId === pull &&
      record(live.repository).id === host.repositoryId &&
      record(record(live.repository).project).id === host.projectId &&
      !live.forkSource &&
      live.targetRefName === 'refs/heads/' + host.baseBranch &&
      typeof ref === 'string' &&
      commit.commitId === merge &&
      Array.isArray(commit.parents) && commit.parents.length === 2,
  )
  const [base, head]: unknown[] = commit.parents
  requireFact(typeof base === 'string' && typeof head === 'string')
  const matches = rows(iterations.value).filter(
    (item) => record(item.sourceRefCommit).commitId === head && record(item.targetRefCommit).commitId === base,
  )
  requireFact(matches.length === 1 && positive(matches[0].id))
  const jobs = rows(timeline.records).filter((job) => job.type === 'Job' && job.name === 'Verify')
  if (jobs.length === 0) return undefined
  requireFact(jobs.length === 1 && jobs[0].state === 'completed' && jobs[0].result === 'canceled' &&
    positive(jobs[0].attempt))

  const adapter = azure(host, { pull, build, merge, iteration: matches[0].id, ref, head, base, attempt: jobs[0].attempt })
  return {
    ...adapter,
    async observe(): Promise<Terminal> {
      requireFact(await adapter.observe() === 'cancelled')
      return 'cancelled'
    },
  }
}

export function azure(config: AzureHost, ticket: Ticket): Adapter {
  revision(ticket)
  const { root, api } = transport(config)
  const { repositoryId, projectId, actor, definition, policy, baseBranch } = config
  const { merge, head, base, ref, pull, build, iteration, attempt } = ticket
  requireFact(
    positive(build) &&
      positive(iteration) &&
      /^[a-f0-9]{40}$/.test(merge) &&
      merge !== head &&
      merge !== base &&
      baseBranch,
  )
  const url = root + '/_build/results?buildId=' + build
  const pr = '/git/repositories/' + repositoryId + '/pullrequests/' + pull
  const runs = '/build/builds/' + build
  const artifact = 'vstfs:///CodeReview/CodeReviewId/' + projectId + '/' + pull
  const observe = async (): Promise<Terminal> => {
    const [b, live, history, timeline, policies] = await Promise.all([
      api(runs),
      api(pr),
      api(pr + '/iterations'),
      api(runs + '/timeline'),
      api('/policy/evaluations?artifactId=' + artifact),
    ])
    requireFact(
      b.id === build &&
        b.reason === 'pullRequest' &&
        b.status === 'completed' &&
        b.sourceBranch === 'refs/pull/' + pull + '/merge' &&
        b.sourceVersion === merge &&
        record(b.definition).id === definition &&
        record(b.repository).id === repositoryId &&
        live.pullRequestId === pull &&
        record(live.repository).id === repositoryId &&
        record(record(live.repository).project).id === projectId &&
        !live.forkSource &&
        live.sourceRefName === ref &&
        live.targetRefName === 'refs/heads/' + baseBranch,
    )
    const iterations = rows(history.value)
    const matches = iterations.filter((i) => i.id === iteration)
    requireFact(
      matches.length === 1 &&
        record(matches[0].sourceRefCommit).commitId === head &&
        record(matches[0].targetRefCommit).commitId === base,
    )
    const jobs = rows(timeline.records).filter((j) => j.type === 'Job' && j.name === 'Verify')
    requireFact(jobs.length === 1 && jobs[0].attempt === attempt && jobs[0].state === 'completed')
    if (b.result === 'canceled') {
      requireFact(jobs[0].result === 'canceled')
      return 'cancelled'
    }
    const rules = rows(policies.value).filter((p) => record(p.configuration).id === policy)
    requireFact(rules.length === 1)
    const rule = record(rules[0].configuration)
    const settings = record(rule.settings)
    const scope = rows(settings.scope)
    requireFact(
      rule.isBlocking === true &&
        rule.isEnabled === true &&
        settings.buildDefinitionId === definition &&
        settings.manualQueueOnly === false &&
        settings.queueOnSourceUpdateOnly === false &&
        scope.length === 1 &&
        scope[0].matchKind === 'Exact' &&
        scope[0].repositoryId === repositoryId &&
        scope[0].refName === live.targetRefName,
    )
    if (
      live.status !== 'active' ||
      live.isDraft !== false ||
      iterations.at(-1)?.id !== iteration ||
      record(live.lastMergeSourceCommit).commitId !== head ||
      record(live.lastMergeTargetCommit).commitId !== base ||
      record(live.lastMergeCommit).commitId !== merge ||
      record(rules[0].context).buildId !== build
    )
      return 'superseded'
    if (b.result !== jobs[0].result) return 'incomplete'
    if (b.result === 'succeeded' && rules[0].status === 'approved') return 'passed'
    if (b.result === 'failed' && rules[0].status === 'rejected') return 'failed'
    return 'incomplete'
  }
  return {
    run: Object.freeze({
      provider: 'azure',
      repository: repositoryId,
      run: String(build),
      attempt,
      iteration,
      tested: merge,
      url,
      base,
      head,
      pull,
      ref,
    }),
    observe,
    async owned() {
      const threads = rows((await api(pr + '/threads')).value)
      const comments = []
      for (const thread of threads) {
        if (thread.isDeleted) continue
        const root = rows(thread.comments)[0]
        if (!root || root.isDeleted || record(root.author).id !== actor || root.commentType !== 'text') continue
        requireFact(
          root.id === 1 && root.parentCommentId === 0 && positive(thread.id) && typeof root.content === 'string',
        )
        comments.push({ id: thread.id, body: root.content })
      }
      return comments
    },
    async write(change) {
      const content = change.body
      if (change.action === 'create') {
        await api(pr + '/threads', 'POST', {
          comments: [{ parentCommentId: 0, content, commentType: 1 }],
          status: 1,
        })
      } else {
        await api(pr + '/threads/' + change.id + '/comments/1', 'PATCH', { content })
      }
    },
  }
}
