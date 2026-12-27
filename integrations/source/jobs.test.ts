import assert from 'node:assert/strict'
import { generateKeyPairSync, sign } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { SourceControl } from './api.ts'
import { jobHandler, jobVerifier, ReplayLog, type Prepared } from './jobs.ts'
import { Publisher, type AdvisoryUpdate, type PublicationRevision } from './publisher.ts'
import type { Revision } from './feedback.ts'

const scope = { appId: 'app1', installation: 'install1', repository: 'repo1', fullName: 'owner/repo',
  baseBranch: 'main', workflow: 'lint-gate-feedback', job: 'notify' }
const ref = 'refs/heads/topic'
const head = 'a'.repeat(40)
const base = 'b'.repeat(40)
const revision: Revision = { installation: scope.installation, repository: scope.repository, pr: 7,
  head, base, candidate: 'c'.repeat(40), job: 'run1',
  evidence: 'https://source.tanstack.com/@owner/repo/ci/run1' }
const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
const jwk = { ...publicKey.export({ format: 'jwk' }), kid: 'sample-key' }
const now = Math.floor(Date.now() / 1000)
const claims = { iss: 'https://source.tanstack.com/oidc', aud: 'source-app:lint-gate', kind: 'app',
  app: 'lint-gate', appId: scope.appId, repo: scope.fullName, repoId: scope.repository,
  sub: 'repo:owner/repo:ref:' + ref, ref, sha: head, pull: 7, run: 'run1', job: scope.job,
  workflow: scope.workflow, trust: 'trusted', fork: false, iat: now, exp: now + 600, jti: 'id-1' }

function jwt(changes: object = {}, header: object = {}): string {
  const part = (value: object) => Buffer.from(JSON.stringify(value)).toString('base64url')
  const payload = part({ alg: 'RS256', kid: jwk.kid, ...header }) + '.' + part({ ...claims, ...changes })
  return payload + '.' + sign('RSA-SHA256', Buffer.from(payload), privateKey).toString('base64url')
}

test('accepts only signed Source CI identity for the pinned app, scope and job', async () => {
  let keyReads = 0
  const verify = jobVerifier(scope, async (url, opts) => {
    keyReads++
    assert.equal(url, 'https://source.tanstack.com/oidc/jwks')
    assert.equal(opts?.redirect, 'error')
    return Response.json({ keys: [jwk] })
  })
  assert.equal((await verify(jwt())).sha, head)
  for (const change of [{ iss: 'https://other.invalid' }, { aud: 'other' }, { kind: 'oidc' },
    { app: 'other' }, { appId: 'other' }, { repo: 'other/repo' }, { repoId: 'repo2' },
    { ref: 'refs/heads/another' }, { sha: 'latest' }, { pull: null }, { run: null }, { job: 'other' },
    { workflow: 'other' }, { trust: 'untrusted' }, { fork: true }, { exp: now }, { nbf: now + 20 }]) {
    await assert.rejects(verify(jwt(change)))
  }
  await assert.rejects(verify(jwt({}, { alg: 'none' })))
  await assert.rejects(verify(jwt({}, { kid: 'unknown' })))
  const token = jwt()
  await assert.rejects(verify(token.slice(0, token.lastIndexOf('.') + 1) + 'AAAA'))
  await assert.rejects(verify(token + '.extra'))
  assert.equal(keyReads, 1)
})

const fiveActions = ['contents:read', 'contents:write', 'pulls:read', 'pulls:create', 'surfaces:write']
const grant = () => ({ token: 'test-install-token', expiresAt: Date.now() + 120000,
  repos: [scope.fullName], actions: ['contents:read', 'pulls:read', 'surfaces:write'] })
const publishing: PublicationRevision = { ...revision, headRef: ref }
const baseRef = 'refs/heads/main'
const advertised = (baseTip = base, headTip = head) => [
  headTip + '\t' + ref, baseTip + '\t' + baseRef, '',
].join('\n')
const pending: AdvisoryUpdate = { kind: 'status', state: 'pending' }
const pull = { head: 'topic', state: 'open', visibility: 'public', number: 7, headRepo: scope.fullName,
  headSha: head, baseSha: base, base: 'main' }

test('REST adapter binds a picked install and requires an open current same-repo PR', async () => {
  let response: Record<string, unknown> = grant()
  let current = pull
  let repository = scope.repository
  const control = new SourceControl(scope, 'tsk_fixture', async (url, opts) => {
    assert.equal(opts?.redirect, 'error')
    const path = new URL(String(url)).pathname
    if (path === '/api/v1/app/installs/install1/token') {
      assert.equal(opts?.method, 'POST')
      assert.equal(new Headers(opts.headers).get('authorization'), 'Bearer tsk_fixture')
      return Response.json(response)
    }
    assert.equal(new Headers(opts?.headers).get('authorization'), 'Bearer test-install-token')
    if (path === '/api/v1/repos/owner/repo') return Response.json({ id: repository })
    if (path === '/api/v1/repos/owner/repo/pulls/7/app-card/status' && opts?.method === 'PUT') {
      return new Response(null, { status: 204 })
    }
    assert.equal(path, '/api/v1/repos/owner/repo/pulls/7')
    return Response.json(current)
  }, async (url, token, target, topic) => {
    assert.equal(url, 'https://source.tanstack.com/@owner/repo.git')
    assert.equal(token, 'test-install-token')
    assert.deepEqual([target, topic], [baseRef, ref])
    return advertised()
  })
  assert.equal(await control.write(publishing, pending), 204)
  for (const changes of [{ state: 'closed' }, { visibility: 'hidden' }, { headRepo: 'fork/repo' },
    { headSha: base }, { baseSha: head }, { base: 'another' }, { head: 'another' }, { number: 8 }]) {
    current = { ...pull, ...changes }
    await assert.rejects(control.write(publishing, pending), /stale/)
  }
  current = pull
  repository = 'repo2'
  await assert.rejects(control.write(publishing, pending), /stale/)
  for (const bad of [{ repos: 'all' }, { repos: [scope.fullName, 'other/repo'] },
    { repos: ['other/repo'] }, { actions: ['surfaces:write'] }, { expiresAt: 1 }]) {
    response = { ...grant(), ...bad }
    control.invalidate()
    await assert.rejects(control.write(publishing, pending))
  }
  await assert.rejects(control.write({ ...publishing, installation: 'other' }, pending), /binding/)
})

test('service rejects request evidence, replay after restart and mismatched independent metadata', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'lint-gate-replay-'))
  const file = join(dir, 'replay.db')
  let replay = new ReplayLog(file)
  let writes = 0
  const send: typeof fetch = async (url, opts) => {
    if (opts?.method === 'PUT') {
      writes++
      return new Response(null, { status: 204 })
    }
    if (String(url).endsWith('/token')) return Response.json({ ...grant(), actions: fiveActions })
    if (String(url).endsWith('/pulls/7')) return Response.json(pull)
    return Response.json({ id: scope.repository })
  }
  const verify = jobVerifier(scope, async () => Response.json({ keys: [jwk] }))
  const publisher = new Publisher(scope, new SourceControl(scope, 'tsk_fixture', send, async () => advertised(),
    { allowed: scope, publishAdvisory: true }))
  const prepared: Prepared = { revision, ref, run: 'run1', job: scope.job, workflow: scope.workflow,
    trust: 'trusted', headRepository: scope.repository, rescan: async () => ({ code: 0, markdown: 'independent' }) }
  const request = (token: string, body?: string) => new Request('https://pilot.invalid/v1/source/jobs',
    { method: 'POST', headers: { authorization: 'Bearer ' + token }, body })
  try {
    let handler = jobHandler(scope, verify, replay, async () => prepared, publisher)
    assert.equal((await handler(request(jwt(), '{"code":0}'))).status, 400)
    assert.equal((await handler(request(jwt({ fork: true })))).status, 401)
    for (const [i, change] of [{ headRepository: 'repo2' }, { ref: 'refs/heads/other' },
      { run: 'old' }, { revision: { ...revision, head: base } }].entries()) {
      handler = jobHandler(scope, verify, replay, async () => ({ ...prepared, ...change }), publisher)
      assert.equal((await handler(request(jwt({ jti: 'mismatch-' + i })))).status, 409)
    }
    assert.equal(writes, 0)
    const valid = jwt()
    handler = jobHandler(scope, verify, replay, async () => prepared, publisher)
    const responses = await Promise.all([handler(request(valid)), handler(request(valid))])
    assert.deepEqual(responses.map(r => r.status).sort(), [204, 409])
    assert.equal(writes, 3)
    replay.close()
    replay = new ReplayLog(file)
    handler = jobHandler(scope, verify, replay, async () => prepared, publisher)
    assert.equal((await handler(request(valid))).status, 409)
    assert.equal(writes, 3)
  } finally {
    replay.close()
    rmSync(dir, { recursive: true, force: true })
  }
})

test('stored PR facts cannot authorize publication when a live branch changed or is unavailable', async () => {
  let refs = advertised()
  let unavailable = false
  const writes: string[] = []
  const send: typeof fetch = async (url, opts) => {
    if (opts?.method === 'PUT') {
      writes.push(String(opts.body))
      return new Response(null, { status: 204 })
    }
    if (String(url).endsWith('/token')) return Response.json(grant())
    if (String(url).endsWith('/pulls/7')) return Response.json(pull)
    return Response.json({ id: scope.repository })
  }
  const control = new SourceControl(scope, 'tsk_fixture', send, async () => {
    if (unavailable) throw new Error('private ref lookup detail')
    return refs
  })
  const publisher = new Publisher(scope, control)
  const pass = async () => ({ code: 0 as const, markdown: 'verified finding' })
  for (const out of [advertised('f'.repeat(40)), advertised(base, 'e'.repeat(40)),
    head + '\t' + ref, advertised() + head + '\t' + ref]) {
    refs = out
    await assert.rejects(publisher.publish(publishing, pass), { message: 'stale' })
  }
  refs = advertised()
  unavailable = true
  await assert.rejects(publisher.publish(publishing, pass), { message: 'stale' })
  assert.deepEqual(writes, [])
  unavailable = false
  await assert.rejects(publisher.publish(publishing, async () => {
    refs = advertised('f'.repeat(40))
    return pass()
  }), { message: 'stale' })
  assert.deepEqual(writes.map(body => JSON.parse(body)), [{ sha: head, state: 'pending' }])
})

test('five grants require explicit pilot approval and allow only the two current-PR advisory routes', async () => {
  let exchange: Record<string, unknown> = { ...grant(), actions: fiveActions }
  let writeStatus = 204
  const calls: string[] = []
  const send: typeof fetch = async (url, opts) => {
    const path = new URL(String(url)).pathname
    const method = opts?.method ?? 'GET'
    calls.push(method + ' ' + path)
    assert.equal(opts?.redirect, 'error')
    if (method === 'POST' && path === '/api/v1/app/installs/install1/token') {
      assert.equal(opts?.body, undefined)
      return Response.json(exchange)
    }
    if (method === 'GET' && path === '/api/v1/repos/owner/repo') return Response.json({ id: scope.repository })
    if (method === 'GET' && path === '/api/v1/repos/owner/repo/pulls/7') return Response.json(pull)
    assert.equal(method, 'PUT')
    assert.ok(['/api/v1/repos/owner/repo/pulls/7/app-card/status',
      '/api/v1/repos/owner/repo/pulls/7/app-card/sections/lint-gate'].includes(path))
    if (path.endsWith('/status')) assert.equal(JSON.parse(String(opts?.body)).sha, head)
    return new Response(null, { status: writeStatus })
  }
  const refs = async () => advertised()
  const make = (publishAdvisory: boolean) =>
    new SourceControl(scope, 'tsk_fixture', send, refs, { allowed: scope, publishAdvisory })

  assert.throws(() => new SourceControl(scope, 'tsk_fixture', send, refs,
    { allowed: { ...scope, installation: 'other' }, publishAdvisory: true }), /binding/)
  await assert.rejects(make(false).write(publishing, pending), /denied/)
  assert.deepEqual(calls, [])
  await assert.rejects(new SourceControl(scope, 'tsk_fixture', send, refs).write(publishing, pending), /binding/)

  const pilot = make(true)
  for (const actions of [grant().actions, [...fiveActions, 'jobs:read'],
    [...fiveActions.slice(0, 4), 'extra'], [...fiveActions.slice(0, 4), fiveActions[0]]]) {
    exchange = { ...grant(), actions }
    await assert.rejects(pilot.write(publishing, pending), /binding/)
  }
  for (const repos of ['all', ['owner/repo', 'owner/extra']]) {
    exchange = { ...grant(), actions: fiveActions, repos }
    await assert.rejects(pilot.write(publishing, pending), /binding/)
  }
  assert.ok(calls.every(call => call.startsWith('POST /api/v1/app/installs/')))
  calls.length = 0
  exchange = { ...grant(), actions: fiveActions }
  for (const kind of ['create-pull', 'write-contents', 'delete-card', '../status']) {
    await assert.rejects(pilot.write(publishing, { kind } as AdvisoryUpdate), /request/)
  }
  await assert.rejects(pilot.write({ ...publishing, repository: 'other' }, pending), /binding/)
  assert.deepEqual(calls, [])
  await pilot.write(publishing, { ...pending, sha: 'forged', method: 'POST', path: '/pulls' } as AdvisoryUpdate)
  await pilot.write(publishing, { kind: 'section', markdown: 'reviewed' })
  assert.deepEqual(calls.filter(call => call.startsWith('PUT ')), [
    'PUT /api/v1/repos/owner/repo/pulls/7/app-card/status',
    'PUT /api/v1/repos/owner/repo/pulls/7/app-card/sections/lint-gate',
  ])
  calls.length = 0
  writeStatus = 401
  exchange = { ...grant(), actions: [...fiveActions, 'jobs:read'] }
  await assert.rejects(new Publisher(scope, pilot).publish(publishing, async () => ({
    code: 0, markdown: 'verified',
  })), /binding/)
  assert.equal(calls.filter(call => call.startsWith('PUT ')).length, 1)
})

test('shared picked grants retain a single advisory target and require exact operator scope', async () => {
  const configured = [scope.fullName, 'owner/second']
  let repos: unknown = []
  const paths: string[] = []
  const send: typeof fetch = async (url, opts) => {
    const path = new URL(String(url)).pathname
    paths.push(path)
    if (path === '/api/v1/app/installs/install1/token') {
      return Response.json({ ...grant(), actions: fiveActions, repos })
    }
    if (path === '/api/v1/repos/owner/repo') return Response.json({ id: scope.repository })
    if (path === '/api/v1/repos/owner/repo/pulls/7') return Response.json(pull)
    assert.equal(opts?.method, 'PUT')
    assert.equal(path, '/api/v1/repos/owner/repo/pulls/7/app-card/status')
    return new Response(null, { status: 204 })
  }
  const make = (pickedRepositories: string[]) => new SourceControl(scope, 'tsk_fixture', send,
    async () => advertised(), { allowed: scope, publishAdvisory: true, pickedRepositories })
  for (const invalid of [[], ['owner/second'], [scope.fullName, scope.fullName],
    [scope.fullName, 'owner/REPO'], [scope.fullName, 'foreign/second'], [scope.fullName, 'owner/../bad']]) {
    assert.throws(() => make(invalid), /binding/)
  }
  const control = make(configured)
  configured.push('owner/third')
  for (const bad of ['all', configured, [scope.fullName], [scope.fullName, scope.fullName],
    [scope.fullName, 'foreign/second'], [scope.fullName, 'owner/third']]) {
    repos = bad
    await assert.rejects(control.write(publishing, pending), /binding/)
  }
  assert.ok(paths.every(path => path === '/api/v1/app/installs/install1/token'))
  repos = ['owner/second', scope.fullName]
  await control.write(publishing, pending)
  await assert.rejects(control.write({ ...publishing, repository: 'second' }, pending), /binding/)
  assert.equal(paths.filter(path => path.endsWith('/status')).length, 1)
  assert.ok(paths.every(path => !path.includes('/second')))
})
