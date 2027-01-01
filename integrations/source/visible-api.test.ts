import assert from 'node:assert/strict'
import { createHmac } from 'node:crypto'
import test from 'node:test'
import { SourceControl } from './api.ts'
import type { PublicationRevision } from './publisher.ts'

const scope = { installation: '2ae85415-007b-4e0b-9842-fa38c6055f4a',
  repository: '45a6afda-de1b-4377-8f25-fc660d5663d3',
  fullName: 'lhajoosten/lint-gate-canary-1942a5b', baseBranch: 'main' }
const head = 'a'.repeat(40)
const base = 'b'.repeat(40)
const ref = 'refs/heads/topic'
const revision: PublicationRevision = { ...scope, pr: 12, base, head, candidate: 'c'.repeat(40),
  job: 'run-1', evidence: 'https://source.tanstack.com/@lhajoosten/lint-gate-canary-1942a5b/ci/run-1',
  headRef: ref }
const actions = ['contents:read', 'pulls:read', 'surfaces:write', 'contents:write',
  'pulls:create', 'jobs:read', 'issues:comment']
const pull = { number: 12, state: 'open', visibility: 'public', headRepo: scope.fullName,
  head: 'topic', headSha: head, base: 'main', baseSha: base }
const appSecret = 'tsk_fixture'

test('visible canary adapter enforces exact seven grants and idempotently upserts a per-run comment', async () => {
  let timeline: Array<{ id: number; author: string; comment: string }> = []
  const calls: string[] = []
  const send: typeof fetch = async (url, init) => {
    const path = new URL(String(url)).pathname
    const method = init?.method ?? 'GET'
    calls.push(method + ' ' + path)
    if (path.endsWith('/token')) return Response.json({ token: 'test-install-token',
      expiresAt: Date.now() + 120000, repos: 'all', actions })
    if (path.endsWith('/issues/12') && method === 'GET') return Response.json({ timeline })
    if (path.endsWith('/issues/12/comments') && method === 'POST') {
      const body = JSON.parse(String(init?.body)).body
      timeline = [{ id: 41, author: 'lint-gate[app]', comment: body }]
      return Response.json({ id: 41 }, { status: 201 })
    }
    if (path.endsWith('/issues/comments/41') && method === 'PATCH') {
      timeline = [{ id: 41, author: 'lint-gate[app]', comment: JSON.parse(String(init?.body)).body }]
      return Response.json({ id: 41 })
    }
    if (path.endsWith('/app-card/status') && method === 'PUT') {
      assert.equal(JSON.parse(String(init?.body)).sha, head)
      return new Response(null, { status: 204 })
    }
    if (path.endsWith('/pulls/12')) return Response.json(pull)
    if (path === '/api/v1/repos/' + scope.fullName) return Response.json({ id: scope.repository })
    assert.fail('unexpected Source route ' + method + ' ' + path)
  }
  const refs = async () => [head + '\t' + ref, base + '\trefs/heads/main', ''].join('\n')
  const control = new SourceControl(scope, appSecret, send, refs, {
    allowed: scope, publishAdvisory: true, visibleCheck: true,
    readTimeline: async pr => { assert.equal(pr, 12); return { timeline } },
  })
  const plainMarker = '<!-- lint-gate:source-run:run-1 -->'
  const body = plainMarker + '\nLint Gate passed: run-1 attempt 2 head ' + head
  await control.comment(revision, 'run-1', 2, body)
  await control.comment(revision, 'run-1', 2, body)
  assert.equal(await control.write(revision, { kind: 'status', state: 'success' }), 204)
  assert.deepEqual(calls.filter(call => call.endsWith('/issues/12/comments') || call.endsWith('/issues/comments/41')),
    ['POST /api/v1/repos/lhajoosten/lint-gate-canary-1942a5b/issues/12/comments'])
  assert.equal(timeline.length, 1)
  assert.ok(timeline[0].comment.includes(createHmac('sha256', appSecret)
    .update(scope.repository + ':12:run-1').digest('hex')))
  assert.equal(calls.filter(call => call.endsWith('/token')).length, 1)
})

test('visible canary adapter refuses extra grants and stale heads', async () => {
  let writes = 0
  let grants = actions
  const send: typeof fetch = async (url, init) => {
    const path = new URL(String(url)).pathname
    if (path.endsWith('/token')) return Response.json({ token: 'test-install-token',
      expiresAt: Date.now() + 120000, repos: 'all', actions: grants })
    if (path.endsWith('/pulls/12')) return Response.json({ ...pull, headSha: 'd'.repeat(40) })
    if (path === '/api/v1/repos/' + scope.fullName) return Response.json({ id: scope.repository })
    if (path.endsWith('/issues/12') && init?.method === 'GET') return Response.json({ timeline: [] })
    writes++
    return Response.json({ id: 41 }, { status: 201 })
  }
  const refs = async () => [head + '\t' + ref, base + '\trefs/heads/main', ''].join('\n')
  const control = new SourceControl(scope, appSecret, send, refs, {
    allowed: scope, publishAdvisory: true, visibleCheck: true,
  })
  const body = '<!-- lint-gate:source-run:run-1 -->\nresult'
  await assert.rejects(control.comment(revision, 'run-1', 1, body), /stale/)
  assert.equal(writes, 0)
  grants = [...actions, 'admin']
  control.invalidate()
  await assert.rejects(control.comment(revision, 'run-1', 1, body), /binding/)
  assert.equal(writes, 0)
  assert.throws(() => new SourceControl({ ...scope, installation: 'wrong' }, appSecret, send, refs, {
    allowed: scope, publishAdvisory: true, visibleCheck: true,
  }), /binding/)
})
