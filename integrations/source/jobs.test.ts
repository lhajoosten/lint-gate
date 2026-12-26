import assert from 'node:assert/strict'
import { generateKeyPairSync, sign } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { SourceControl } from './api.ts'
import { jobHandler, jobVerifier, ReplayLog, type Prepared } from './jobs.ts'
import { Publisher, type PublicationRevision } from './publisher.ts'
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

const grant = () => ({ token: 'test-install-token', expiresAt: Date.now() + 120000,
  repos: [scope.fullName], actions: ['contents:read', 'pulls:read', 'surfaces:write'] })
const publishing: PublicationRevision = { ...revision, headRef: ref }
const baseRef = 'refs/heads/main'
const advertised = (baseTip = base, headTip = head) => [
  headTip + '\t' + ref, baseTip + '\t' + baseRef, '',
].join('\n')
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
    assert.equal(path, '/api/v1/repos/owner/repo/pulls/7')
    return Response.json(current)
  }, async (url, token, target, topic) => {
    assert.equal(url, 'https://source.tanstack.com/@owner/repo.git')
    assert.equal(token, 'test-install-token')
    assert.deepEqual([target, topic], [baseRef, ref])
    return advertised()
  })
  const token = await control.mint(scope)
  assert.equal(control.cardPath(scope, 7), '/api/v1/repos/owner/repo/pulls/7/app-card')
  assert.deepEqual(await control.current(publishing, token.value), publishing)
  for (const changes of [{ state: 'closed' }, { visibility: 'hidden' }, { headRepo: 'fork/repo' },
    { headSha: base }, { baseSha: head }, { base: 'another' }, { head: 'another' }, { number: 8 }]) {
    current = { ...pull, ...changes }
    assert.equal(await control.current(publishing, token.value), null)
  }
  current = pull
  repository = 'repo2'
  assert.equal(await control.current(publishing, token.value), null)
  for (const bad of [{ repos: 'all' }, { repos: [scope.fullName, 'other/repo'] },
    { repos: ['other/repo'] }, { actions: ['surfaces:write'] }, { expiresAt: 1 }]) {
    response = { ...grant(), ...bad }
    await assert.rejects(control.mint(scope))
  }
  await assert.rejects(control.mint({ ...scope, installation: 'other' }), /binding/)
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
    if (String(url).endsWith('/token')) return Response.json(grant())
    if (String(url).endsWith('/pulls/7')) return Response.json(pull)
    return Response.json({ id: scope.repository })
  }
  const verify = jobVerifier(scope, async () => Response.json({ keys: [jwk] }))
  const publisher = new Publisher(scope, new SourceControl(scope, 'tsk_fixture', send, async () => advertised()), send)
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
  const publisher = new Publisher(scope, control, send)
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
