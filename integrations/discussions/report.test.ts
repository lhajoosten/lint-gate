import { strict as assert } from 'node:assert'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { azure, azureCancellation, type AzureHost } from './azure.ts'
import { source, sourceRuns, type SourceHost } from './source.ts'
import { deliver, type Reporter, type Write } from './report.ts'

const binary = process.env.LINT_GATE_BIN!
const scans = JSON.parse(
  readFileSync(process.env.REPLAY_SCANS || new URL('./scans.json', import.meta.url), 'utf8'),
)
const uuid = (id: number) => '12345678-1234-1234-1234-' + String(id).padStart(12, '0')
const ref = 'refs/heads/test/comparison'
const reporter = (n: number): Reporter => ({
  binary,
  scan: async (verifiedFor) => ({ verifiedFor, exit: scans[n].exit, report: scans[n] }),
})

function ado(n: number) {
  const build = n,
    iteration = n - 88,
    pull = 38
  const { head, base } = scans[n]
  const merge = '2'.repeat(40)
  const ticket = { pull, build, iteration, head, base, ref, merge, attempt: 1 }
  const actor = uuid(9)
  const repository = { id: uuid(1), project: { id: uuid(2) } }
  const result = n === 107 ? 'succeeded' : 'failed'
  const run = {
    id: build,
    result,
    status: 'completed',
    reason: 'pullRequest',
    definition: { id: 12 },
    repository,
    sourceVersion: merge,
    sourceBranch: 'refs/pull/38/merge',
  }
  const live = {
    pullRequestId: pull,
    repository,
    status: 'active',
    isDraft: false,
    sourceRefName: ref,
    targetRefName: 'refs/heads/main',
    lastMergeCommit: { commitId: merge },
    lastMergeSourceCommit: { commitId: head },
    lastMergeTargetCommit: { commitId: base },
  }
  const job = { type: 'Job', name: 'Verify', state: 'completed', result: String(result), attempt: 1, startTime: null }
  const timeline = { records: [job] }
  const commit = { commitId: merge, parents: [base, head] }
  const rule = {
    context: { buildId: build },
    status: n === 107 ? 'approved' : 'rejected',
    configuration: {
      id: 6,
      isBlocking: true,
      isEnabled: true,
      settings: {
        buildDefinitionId: 12,
        manualQueueOnly: false,
        queueOnSourceUpdateOnly: false,
        scope: [{ matchKind: 'Exact', repositoryId: repository.id, refName: 'refs/heads/main' }],
      },
    },
  }
  const record = { id: iteration, sourceRefCommit: { commitId: head }, targetRefCommit: { commitId: base } }
  const thread = (id: number, content: string) => ({
    id,
    comments: [{ author: { id: actor }, id: 1, parentCommentId: 0, content, commentType: 'text' }],
  })
  const threads = [thread(30, 'legacy')]
  const writes: string[] = []
  const host: AzureHost = {
    organization: 'example',
    project: 'test',
    actor,
    definition: 12,
    policy: 6,
    baseBranch: 'main',
    projectId: repository.project.id,
    repositoryId: repository.id,
    async send(input, init) {
      const url = new URL(String(input))
      assert.equal(url.origin, 'https://dev.azure.com')
      assert.equal(init?.redirect, 'error')
      const path = url.pathname.split('/_apis/')[1]
      const root = 'git/repositories/' + repository.id + '/pullrequests/38'
      if (init?.method === 'POST') {
        assert.equal(path, root + '/threads')
        threads.push(thread(51, JSON.parse(String(init.body)).comments[0].content))
        writes.push('create')
      }
      if (init?.method === 'PATCH') {
        assert.equal(path, root + '/threads/51/comments/1')
        threads[1].comments[0].content = JSON.parse(String(init.body)).content
        writes.push('replace')
        return Response.json({})
      }
      const responses: Record<string, unknown> = {
        [root]: live,
        [root + '/iterations']: { value: [record] },
        [root + '/threads']: { value: threads },
        ['build/builds/' + build]: run,
        ['build/builds/' + build + '/timeline']: timeline,
        ['git/repositories/' + repository.id + '/commits/' + merge]: commit,
        'policy/evaluations': { value: [rule] },
      }
      assert.ok(path in responses, path)
      return Response.json(responses[path])
    },
  }
  return {
    host,
    ticket,
    live,
    run,
    job,
    timeline,
    commit,
    rule,
    record,
    threads,
    writes,
    send: (h = reporter(n)) => deliver(azure(host, ticket), h),
  }
}

function forge(n: number) {
  const { head, base } = scans[n]
  const pull = n,
    run = uuid(n)
  const ticket = { head, base, ref, run, pull, attempt: 1 }
  const live = {
    number: pull,
    headRepo: 'demo/gate',
    visibility: 'public',
    base: 'main',
    head: 'test/comparison',
    headSha: head,
    baseSha: base,
    state: 'open',
    draft: false,
  }
  const conclusion = n === 107 ? 'success' : 'failure'
  const ci = {
    id: run,
    pullNumber: pull,
    ref,
    event: 'pull_request',
    workflow: 'lint-gate',
    workflowFile: '.source/.hidden/lint-gate.ts',
    visibility: 'hidden',
    trust: 'trusted',
    headSha: head,
    baseSha: base,
    status: 'completed',
    conclusion,
    jobs: [{ key: 'scan', attempt: 1, status: 'completed', conclusion }],
  }
  const name = 'hidden:lint-gate/scan'
  const checks = {
    headSha: head,
    base: 'main',
    upToDate: true,
    rules: { requiredChecks: [name], requirePull: true, requireUpToDate: true, skippedCountsAsPassed: false },
    checks: [{ name, state: n === 107 ? 'passed' : 'failed' }],
  }
  const writes: Write[] = []
  const author = 'tanstack-source'
  const issue = {
    kind: 'pull',
    number: pull,
    next: null as string | null,
    timeline: [{ id: 1, author, comment: 'legacy', moderation: 'visible' }],
  }
  const host: SourceHost = {
    repository: 'r1',
    fullName: 'demo/gate',
    baseBranch: 'main',
    author,
    owns: async (_, id) => id === 2,
    async liveRefs() {
      return { head, base }
    },
    async read(path) {
      const responses: Record<string, unknown> = {
        '': { id: 'r1' },
        ['/pulls/' + pull]: live,
        ['/ci/runs/' + ci.id]: ci,
        ['/ci/runs?pull=' + pull + '&workflow=lint-gate']: { next: null, items: [ci] },
        ['/pulls/' + pull + '/checks']: checks,
        ['/issues/' + pull]: issue,
      }
      assert.ok(path.startsWith('/api/v1/repos/demo/gate'))
      return responses[path.slice('/api/v1/repos/demo/gate'.length)]
    },
    async publish(number, change) {
      assert.equal(number, pull)
      writes.push(change)
      if (change.action === 'create')
        issue.timeline.push({ id: 2, author, comment: change.body, moderation: 'visible' })
      else {
        assert.equal(change.id, 2)
        issue.timeline[1].comment = change.body
      }
    },
  }
  return {
    live,
    ci,
    checks,
    issue,
    ticket,
    writes,
    host,
    send: (h = reporter(n)) => deliver(source(host, ticket), h),
  }
}

for (const n of [105, 106, 107])
  test('Azure build ' + n + ' reconciles attempt and preserves the old thread', async () => {
    const a = ado(n)
    await a.send()
    await a.send()
    assert.deepEqual(a.writes, ['create'])
    const body = a.threads[1].comments[0].content
    assert.ok(body.includes('Exit ' + scans[n].exit) && body.includes('iteration ' + a.ticket.iteration))
    assert.ok(body.includes(a.ticket.merge) && body.includes('buildId=' + n))
    a.job.attempt = a.ticket.attempt = 2
    await a.send()
    assert.deepEqual(a.writes, ['create', 'replace'])
    assert.equal(a.threads[0].comments[0].content, 'legacy')
  })

for (const n of [3, 4, 5, 107])
  test('Source evidence ' + n + ' is bound to the hidden check', async () => {
    const s = forge(n)
    await s.send()
    await s.send()
    assert.equal(s.writes.length, 1)
    assert.match(s.writes[0].body, /sample.rs:1:1|cannot read LCOV|producer revision|No action required/)
    s.ci.jobs[0].attempt = s.ticket.attempt = 2
    await s.send()
    assert.equal(s.writes[1].action, 'replace')
    assert.equal(s.issue.timeline[0].comment, 'legacy')
  })

test('Refuse unrelated Azure jobs, changed policies and wrong iterations', async () => {
  for (const edit of [
    (a: ReturnType<typeof ado>) => a.run.definition.id++,
    (a: ReturnType<typeof ado>) => a.record.id++,
    (a: ReturnType<typeof ado>) => a.job.attempt++,
    (a: ReturnType<typeof ado>) => (a.rule.configuration.isBlocking = false),
  ]) {
    const a = ado(107)
    edit(a)
    await assert.rejects(a.send())
    assert.equal(a.writes.length, 0)
  }
})

test('Source refuses a candidate workflow, hidden PR, forged comment and truncated inventory', async () => {
  const s = forge(3)
  s.ci.visibility = 'public'
  await assert.rejects(s.send())
  s.ci.visibility = 'hidden'
  s.live.visibility = 'private'
  await assert.rejects(s.send())
  s.live.visibility = 'public'
  s.issue.next = 'next'
  await assert.rejects(s.send())
  s.issue.next = null
  s.checks.rules.requiredChecks = []
  await assert.rejects(s.send())
  s.checks.rules.requiredChecks = ['hidden:lint-gate/scan']
  await s.send()
  await assert.rejects(deliver(source({ ...s.host, owns: async () => false }, s.ticket), reporter(3)))
  assert.equal(s.writes.length, 1)
})

test('No pass on missing, malformed, contradictory or misbound evidence', async () => {
  for (const report of [
    null,
    scans[3],
    { ...scans[107], exit: 1 },
    { ...scans[107], findings: scans[3].findings },
  ]) {
    const s = forge(107)
    await s.send({ binary, scan: async (verifiedFor) => ({ verifiedFor, exit: 0, report }) })
    assert.match(s.writes[0].body, /INCOMPLETE/)
  }
  const a = ado(107)
  await a.send({
    binary,
    scan: async () => {
      throw Error('no evidence')
    },
  })
  assert.match(a.threads[1].comments[0].content, /INCOMPLETE/)
})

test('Cancelled and superseded builds never claim success', async () => {
  const a = ado(107)
  a.run.result = 'canceled'
  a.job.result = 'canceled'
  await a.send()
  assert.match(a.threads[1].comments[0].content, /CANCELLED/)
  const s = forge(107)
  await s.send({
    binary,
    scan: async (run) => {
      s.live.headSha = 'f'.repeat(40)
      return reporter(107).scan(run)
    },
  })
  assert.match(s.writes[0].body, /SUPERSEDED/)
  const old = ado(107)
  old.rule.context.buildId++
  await old.send()
  assert.match(old.threads[1].comments[0].content, /SUPERSEDED/)
})

test('Lost response reconciles without a second POST', async () => {
  const s = forge(3)
  await assert.rejects(
    deliver(
      source(
        {
          ...s.host,
          publish: async (p, c) => {
            await s.host.publish(p, c)
            throw Error('response lost')
          },
        },
        s.ticket,
      ),
      reporter(3),
    ),
  )
  await s.send()
  assert.equal(s.writes.length, 1)
})

test('Azure refuses denied or incomplete reads and does not write a success', async () => {
  for (const failure of [
    new Response(null, { status: 403 }),
    Response.json({ value: [] }, { headers: { 'x-ms-continuationtoken': '2' } }),
  ]) {
    const a = ado(107)
    const send: typeof fetch = async (path, init) =>
      String(path).includes('/threads?') ? failure : a.host.send(path, init)
    await assert.rejects(deliver(azure({ ...a.host, send }, a.ticket), reporter(107)))
    assert.equal(a.writes.length, 0)
  }
})

test('A change during publication corrects only that run and leaves legacy history', async () => {
  const s = forge(107)
  const adapter = source(
    {
      ...s.host,
      publish: async (n, change) => {
        await s.host.publish(n, change)
        s.live.headSha = 'f'.repeat(40)
      },
    },
    s.ticket,
  )
  await deliver(adapter, reporter(107))
  assert.deepEqual(
    s.writes.map((w) => w.action),
    ['create', 'replace'],
  )
  assert.equal(s.issue.timeline.length, 2)
  assert.match(s.issue.timeline[1].comment, /SUPERSEDED/)
  assert.doesNotMatch(s.issue.timeline[1].comment, /PASSED/)
})

test('A same-head new run gets its own result and a late attempt cannot replace it', async () => {
  const s = forge(3)
  await s.send()
  s.ticket.run = s.ci.id = uuid(31)
  const host = {
    ...s.host,
    owns: async () => true,
    publish: async (_: number, c: Write) => {
      assert.equal(c.action, 'create')
      s.issue.timeline.push({ id: 3, author: s.host.author, comment: c.body, moderation: 'visible' })
    },
  }
  s.ticket.attempt = s.ci.jobs[0].attempt = 2
  await deliver(source(host, s.ticket), reporter(3))
  s.ticket.attempt = s.ci.jobs[0].attempt = 1
  await deliver(source(host, s.ticket), reporter(3))
  assert.equal(s.issue.timeline.length, 3)
  assert.match(s.issue.timeline[2].comment, /attempt 2/)
})

test('No evidence or candidate markup can author instructions or unverified locations', async () => {
  const s = forge(3)
  const report = structuredClone(scans[3])
  report.findings[0].path = 'user\u0060\n@reviewer [host](https://example.invalid)'
  await s.send({ binary, scan: async (verifiedFor) => ({ verifiedFor, exit: 1, report }) })
  assert.doesNotMatch(s.writes[0].body, /@reviewer|\[host\]|user`/)
  const malformed = forge(3)
  report.findings[0].range.start.line = 0
  await malformed.send({ binary, scan: async (verifiedFor) => ({ verifiedFor, exit: 1, report }) })
  assert.match(malformed.writes[0].body, /INCOMPLETE/)
})

test('A valid pass from another attempt or iteration is incomplete', async () => {
  for (const edit of [{ attempt: 7 }, { iteration: 8 }, { repository: uuid(11) }, { run: '1' }]) {
    const a = ado(107)
    await a.send({
      binary,
      scan: async (run) => ({ verifiedFor: { ...run, ...edit }, exit: 0, report: scans[107] }),
    })
    assert.match(a.threads[1].comments[0].content, /INCOMPLETE/)
  }
})

test('Source cancelled run with a completed cancelled scan reconciles once without scanning', async () => {
  const s = forge(107)
  s.ci.status = 'cancelled'
  s.ci.conclusion = 'cancelled'
  s.ci.jobs[0].conclusion = 'cancelled'
  let scans = 0
  const host = {
    binary,
    scan: async () => {
      scans++
      throw Error('unexpected scan')
    },
  }
  await s.send(host)
  await s.send(host)
  assert.equal(scans, 0)
  assert.equal(s.writes.length, 1)
  assert.match(s.writes[0].body, /CANCELLED/)
  assert.doesNotMatch(s.writes[0].body, /PASSED|Exit 0/)
})

test('Source rejects contradictory cancellation, missing attempt and running jobs', async () => {
  for (const change of ['conclusion', 'job verdict', 'attempt', 'job', 'running', 'identity', 'base', 'head']) {
    const s = forge(107)
    s.ci.status = 'cancelled'
    s.ci.conclusion = change === 'conclusion' ? 'success' : 'cancelled'
    s.ci.jobs[0].conclusion = change === 'job verdict' ? 'success' : 'cancelled'
    if (change === 'attempt') s.ci.jobs[0].attempt++
    if (change === 'job') s.ci.jobs = []
    if (change === 'running') s.ci.jobs[0].status = 'running'
    if (change === 'identity') s.ci.visibility = 'public'
    if (change === 'base') s.ci.baseSha = 'e'.repeat(40)
    if (change === 'head') s.ci.headSha = 'f'.repeat(40)
    await assert.rejects(s.send())
    assert.equal(s.writes.length, 0)
  }
})

test('Azure discovers a cancelled Verify attempt with no start time from the native timeline', async () => {
  const a = ado(107)
  a.run.result = a.job.result = 'canceled'
  const host = { binary, scan: async () => assert.fail('No scanner ran before cancellation') }
  for (let replay = 0; replay < 2; replay++) {
    const cancelled = await azureCancellation(a.host, a.ticket.pull, a.ticket.build)
    assert.ok(cancelled)
    assert.equal(cancelled.run.attempt, 1)
    await deliver(cancelled, host)
  }
  assert.deepEqual(a.writes, ['create'])
  const comment = a.threads[1].comments[0].content
  assert.match(comment, /CANCELLED.*buildId=107/s)
  assert.ok(comment.includes('comparison `' + a.ticket.merge + '`'))
  assert.doesNotMatch(comment, /tested|Exit 0/)
  assert.equal(a.threads[0].comments[0].content, 'legacy')
  a.timeline.records = []
  assert.equal(await azureCancellation(a.host, a.ticket.pull, a.ticket.build), undefined)
  a.commit.parents.reverse()
  await assert.rejects(azureCancellation(a.host, a.ticket.pull, a.ticket.build))
})

test('Source reconnects from native detail after an event was missed and replays its own comment', async () => {
  const s = forge(3)
  for (let replay = 0; replay < 2; replay++) {
    const { runs, unavailable } = await sourceRuns(s.host, 3)
    assert.equal(runs.length, 1)
    assert.deepEqual(unavailable, [])
    assert.deepEqual(runs[0].run, source(s.host, s.ticket).run)
    await deliver(runs[0], reporter(3))
  }
  assert.equal(s.writes.length, 1)
  s.ci.jobs.length = 0
  assert.deepEqual(await sourceRuns(s.host, 3), { runs: [], unavailable: [s.ci.id] })
  const truncated = {
    ...s.host,
    async read(path: string) {
      return path.includes('/ci/runs?') ? { next: 'more', items: [] } : s.host.read(path)
    },
  }
  await assert.rejects(sourceRuns(truncated, 3))
})


test('Reconnect preserves a result that was recorded before the run was superseded', async () => {
  const s = forge(107)
  await s.send()
  const original = s.issue.timeline[1].comment
  s.live.headSha = 'f'.repeat(40)
  const { runs } = await sourceRuns(s.host, 107)
  assert.equal(runs.length, 1)
  await deliver(runs[0], { binary, scan: async () => assert.fail('Superseded runs do not scan') })
  assert.equal(s.issue.timeline[1].comment, original)
  assert.match(original, /PASSED/)
  assert.equal(s.writes.length, 1)
})
