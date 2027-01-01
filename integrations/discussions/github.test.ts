import { strict as assert } from 'node:assert'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { githubTarget } from './github.ts'
import { deliver } from './report.ts'

const binary = process.env.LINT_GATE_BIN!
const scans = JSON.parse(readFileSync(new URL('./scans.json', import.meta.url), 'utf8'))

function fixture(n = 107) {
  const report = structuredClone(scans[n])
  const { head, base, exit } = report
  const repo = { id: 123 }
  const path = '.github/workflows/target.yml'
  const ticket = { pull: 3, ref: 'refs/heads/test', head, base, id: 17, attempt: 1 }
  const conclusion = exit ? 'failure' : 'success'
  const run = {
    id: 17,
    event: 'pull_request_target',
    path,
    repository: repo,
    head_repository: repo,
    workflow_id: 1,
    head_sha: head,
    head_branch: 'test',
    status: 'completed',
    conclusion,
    run_attempt: 1,
    display_title: 'lg-pr-3-' + head + '-' + base,
  }
  const pr = {
    number: 3,
    state: 'open',
    draft: false,
    head: { repo, ref: 'test', sha: head },
    base: { repo, ref: 'main', sha: base },
  }
  const check = {
    id: 12,
    name: 'Lint Gate / scan',
    app: { id: 15368 },
    head_sha: head,
    external_id: 'lg:3:17:' + head,
    status: 'completed',
    conclusion,
    output: { summary: 'Run 17 · attempt 1 · head ' + head + ' · exit ' + exit },
  }
  const list = { total_count: 1, check_runs: [check] }
  const bot = { id: 41898282, login: 'github-actions[bot]', type: 'Bot' }
  const comments = [{ id: 1, body: 'history', user: bot }]
  const writes: string[] = []
  const root = 'https://api.github.com/repos/example/fixture'
  const reads: Record<string, unknown> = {
    '/actions/runs/17': run,
    '/pulls/3': pr,
    ['/commits/' + head + '/check-runs?filter=all&per_page=100']: list,
    '/issues/3/comments?per_page=100': comments,
  }
  const headers = new Headers()
  const adapter = githubTarget(
    {
      repository: 123,
      fullName: 'example/fixture',
      workflow: 1,
      path,
      branch: 'main',
      send: async (url, opts) => {
        assert.equal(opts?.redirect, 'error')
        assert.ok(String(url).startsWith(root + '/'))
        const key = String(url).slice(root.length)
        if (opts?.method === 'GET') {
          assert.ok(Object.hasOwn(reads, key))
          return Response.json(reads[key], { headers })
        }
        const { body } = JSON.parse(String(opts?.body))
        const action = opts?.method + ' ' + key
        writes.push(action)
        if (action === 'POST /issues/3/comments') comments.push({ id: 2, body, user: bot })
        else {
          assert.equal(action, 'PATCH /issues/comments/2')
          comments[1].body = body
        }
        return Response.json({})
      },
    },
    ticket,
  )
  let scansRun = 0
  const publish = () =>
    deliver(adapter, {
      binary,
      scan: async (verifiedFor) => {
        scansRun++
        return { verifiedFor, exit, report }
      },
    })
  return { report, run, pr, check, list, headers, comments, writes, publish, adapter, scansRun: () => scansRun }
}

test('target completion publishes one bot result per run with a readback', async () => {
  for (const [n, verdict] of [
    [105, 'FAILED'],
    [106, 'INCOMPLETE'],
    [107, 'PASSED'],
  ] as const) {
    const f = fixture(n)
    await f.publish()
    f.comments.push({ id: 3, body: f.comments[1].body, user: { id: 42, login: 'user', type: 'User' } })
    await f.publish()
    assert.deepEqual(f.writes, ['POST /issues/3/comments'])
    assert.ok(f.comments[1].body.includes(verdict))
    f.pr.head.sha = 'f'.repeat(40)
    await f.publish()
    assert.equal(f.comments[0].body, 'history')
    assert.ok(f.comments[1].body.includes('SUPERSEDED'))
    assert.equal(f.writes.at(-1), 'PATCH /issues/comments/2')
    assert.equal(f.scansRun(), 2)
  }
})

test('target completion requires immutable run and comparison data', async () => {
  const f = fixture()
  for (const change of [
    { event: 'pull_request' },
    { workflow_id: 2 },
    { path: 'other' },
    { head_sha: f.pr.base.sha },
    { head_repository: { id: 7 } },
    { head_branch: 'other' },
    { run_attempt: 2 },
    { status: 'in_progress' },
    { display_title: 'PR title' },
    { repository: { id: 2 } },
  ]) {
    const g = fixture()
    Object.assign(g.run, change)
    await assert.rejects(g.publish())
    assert.equal(g.writes.length, 0)
  }
  f.pr.head.repo = { id: 2 }
  await assert.rejects(f.publish())
  const partial = fixture()
  partial.headers.set('Link', '<next>; rel="next"')
  await assert.rejects(partial.publish())
  const truncated = fixture()
  truncated.list.total_count = 2
  await assert.rejects(truncated.publish())
})

test('no trusted check or wrong attempt cannot turn green', async () => {
  for (const change of [
    { app: { id: 1 } },
    { external_id: 'another run' },
    { status: 'in_progress' },
    { conclusion: 'failure' },
    { output: { summary: 'wrong attempt' } },
  ]) {
    const f = fixture()
    Object.assign(f.check, change)
    await f.publish()
    assert.ok(f.comments[1].body.includes('INCOMPLETE'))
    assert.equal(f.scansRun(), 0)
  }
  const f = fixture()
  f.list.check_runs.push({ ...f.check, id: 13, external_id: 'later' })
  f.list.total_count++
  assert.equal(await f.adapter.observe(), 'superseded')
  f.run.conclusion = 'cancelled'
  await f.publish()
  assert.ok(f.comments[1].body.includes('CANCELLED'))
  assert.equal(f.scansRun(), 0)
})

test('zero eligible lines require the native not_applicable verdict', async () => {
  for (const total of [0, 1]) {
    const f = fixture()
    Object.assign(f.report.gate.coverage, { status: 'not_applicable', total, covered: total })
    await f.publish()
    assert.ok(f.comments[1].body.includes(total === 0 ? 'PASSED' : 'INCOMPLETE'))
  }
})
