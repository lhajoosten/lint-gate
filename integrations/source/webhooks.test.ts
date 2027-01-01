import assert from 'node:assert/strict'
import { createHmac } from 'node:crypto'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { CiRunInbox, ciRunWebhookHandler, type WebhookBinding } from './webhooks.ts'

const scope: WebhookBinding = { installation: '2ae85415-007b-4e0b-9842-fa38c6055f4a',
  repository: '45a6afda-de1b-4377-8f25-fc660d5663d3', fullName: 'lhajoosten/lint-gate-canary-1942a5b',
  baseBranch: 'main', appId: 'lint-gate-app', workflow: 'lint-gate-feedback', job: 'notify' }
const secret = 'local-webhook-test-secret-with-enough-entropy'
const payload = {
  event: 'ci_run', action: 'completed',
  repository: { id: scope.repository, full_name: scope.fullName },
  installation: { id: scope.installation },
  ci_run: { id: 'run-1', workflow: 'lint-gate-feedback', workflow_file: '.source/workflows/lint-gate-feedback.ts',
    event: 'pull_request', ref: 'refs/heads/topic', head_sha: 'a'.repeat(40), pull_number: 12,
    status: 'cancelled', conclusion: 'cancelled', trust: 'trusted',
    html_url: `https://source.tanstack.com/@${scope.fullName}/ci/run-1` },
}
const raw = Buffer.from(JSON.stringify(payload))
const signature = 'sha256=' + createHmac('sha256', secret).update(raw).digest('hex')

function request(changes: { body?: Buffer; headers?: Record<string, string>; path?: string; method?: string } = {}) {
  const body = changes.body ?? raw
  return new Request('https://receiver.invalid' + (changes.path ?? '/v1/source/webhooks'), {
    method: changes.method ?? 'POST', body,
    headers: { 'content-type': 'application/json', 'x-source-event': 'ci_run',
      'x-source-delivery': 'delivery-1', 'x-source-hook-id': scope.installation,
      'x-source-installation-id': scope.installation, 'x-source-app-id': scope.appId,
      'x-source-signature-256': 'sha256=' + createHmac('sha256', secret).update(body).digest('hex'),
      ...changes.headers },
  })
}

test('accepts signed, exact-canary terminal events including cancellation before job start', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'source-webhook-'))
  const inbox = new CiRunInbox(join(dir, 'inbox.sqlite'))
  try {
    const handle = ciRunWebhookHandler(scope, secret, inbox)
    assert.equal((await handle(request())).status, 202)
    const queued = inbox.claim()
    assert.equal(queued?.delivery, 'delivery-1')
    assert.deepEqual(queued?.event, { action: 'completed', run: {
      id: 'run-1', workflow: 'lint-gate-feedback', workflowFile: '.source/workflows/lint-gate-feedback.ts',
      event: 'pull_request', ref: 'refs/heads/topic', headSha: 'a'.repeat(40), pullNumber: 12,
      status: 'cancelled', conclusion: 'cancelled', trust: 'trusted',
      htmlUrl: `https://source.tanstack.com/@${scope.fullName}/ci/run-1`,
    } })
    assert.equal(inbox.enqueue('delivery-1', queued!.event), false)
    inbox.acknowledge('delivery-1')
    assert.equal(inbox.claim(), null)
  } finally {
    inbox.close()
    rmSync(dir, { recursive: true, force: true })
  }
})

test('fails closed on bad signature, headers, repository, workflow, or run identity', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'source-webhook-'))
  const inbox = new CiRunInbox(join(dir, 'inbox.sqlite'))
  const handle = ciRunWebhookHandler(scope, secret, inbox)
  try {
    assert.equal((await handle(request({ headers: { 'x-source-signature-256': 'sha256=00' } }))).status, 401)
    assert.equal((await handle(request({ headers: { 'x-source-installation-id': 'other' } }))).status, 403)
    const foreign = Buffer.from(JSON.stringify({ ...payload, repository: { ...payload.repository, id: 'other' } }))
    assert.equal((await handle(request({ body: foreign }))).status, 400)
    const workflow = Buffer.from(JSON.stringify({ ...payload, ci_run: { ...payload.ci_run, workflow_file: 'untrusted.ts' } }))
    assert.equal((await handle(request({ body: workflow }))).status, 400)
  } finally {
    inbox.close()
    rmSync(dir, { recursive: true, force: true })
  }
})
