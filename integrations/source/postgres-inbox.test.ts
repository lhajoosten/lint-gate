import assert from 'node:assert/strict'
import test from 'node:test'
import { createHmac } from 'node:crypto'
import { PostgresCiRunInbox, type SqlClient } from './postgres-inbox.ts'
import { ciRunWebhookHandler, type CiRunEvent, type WebhookBinding } from './webhooks.ts'
import { pollInboxOnce } from './poller.ts'

const event: CiRunEvent = { action: 'completed', run: {
  id: 'run-atomic', workflow: 'lint-gate-feedback', workflowFile: '.source/workflows/lint-gate-feedback.ts',
  event: 'pull_request', ref: 'refs/heads/topic', headSha: 'a'.repeat(40), pullNumber: 12,
  status: 'cancelled', conclusion: 'cancelled', trust: 'trusted',
  htmlUrl: 'https://source.tanstack.com/@lhajoosten/lint-gate-canary-1942a5b/ci/run-atomic',
} }

class MockPostgres implements SqlClient {
  readonly statements: Array<{ text: string; values?: readonly unknown[] }> = []
  row: { delivery: string; runKey: string; payload: CiRunEvent; state: string; attempts: number; leased: boolean } | null = null
  readonly completed = new Set<string>()

  async query<Row extends Record<string, unknown>>(text: string, values: readonly unknown[] = []) {
    this.statements.push({ text, values })
    if (text.includes('INSERT INTO source_ci_inbox')) {
      if (this.row || this.completed.has(String(values[1])) || values[0] === 'delivery-1') return { rows: [] as Row[] }
      this.row = { delivery: String(values[0]), runKey: String(values[1]), payload: JSON.parse(String(values[2])) as CiRunEvent,
        state: 'queued', attempts: 0, leased: false }
      return { rows: [{ delivery: this.row.delivery } as Row] }
    }
    if (text.includes('WITH candidate AS')) {
      if (!this.row || (this.row.state === 'working' && this.row.leased)) return { rows: [] as Row[] }
      assert.match(text, /FOR UPDATE SKIP LOCKED/)
      this.row.state = 'working'
      this.row.attempts++
      this.row.leased = true
      return { rows: [{ delivery: this.row.delivery, payload: this.row.payload, attempts: this.row.attempts } as Row] }
    }
    if (text.startsWith('UPDATE source_ci_inbox')) {
      if (this.row && values[0] === this.row.delivery) {
        this.row.state = this.row.attempts >= 8 ? 'failed' : 'queued'
        this.row.leased = false
      }
      return { rows: [] as Row[] }
    }
    if (text.includes('WITH finished AS')) {
      if (this.row?.delivery === values[0]) {
        this.completed.add(this.row.runKey)
        this.row = null
      }
      return { rows: [] as Row[] }
    }
    if (text.startsWith('SELECT EXISTS')) {
      return { rows: [{ terminal: this.completed.has(String(values[0])) } as Row] }
    }
    if (text.startsWith('DELETE FROM source_ci_inbox')) {
      if (this.row?.delivery === values[0]) this.row = null
      return { rows: [] as Row[] }
    }
    return { rows: [] as Row[] }
  }
}

test('Postgres inbox dedupes delivery and run, atomically leases, retries, and recovers after lease expiry', async () => {
  const db = new MockPostgres()
  const inbox = new PostgresCiRunInbox(db, 'install', 'repo')
  assert.equal(await inbox.enqueue('delivery-2', event), true)
  assert.equal(await inbox.enqueue('delivery-2', event), false)
  assert.equal(await inbox.enqueue('delivery-3', event), false, 'unique install/repo/run key blocks alternate delivery IDs')
  const [first, concurrent] = await Promise.all([inbox.claim(event.run.id), inbox.claim(event.run.id)])
  assert.deepEqual(db.statements.find(s => s.text.includes('FOR UPDATE SKIP LOCKED'))?.values,
    ['install:repo:run-atomic', 'install:repo:run-atomic'])
  assert.equal(first?.delivery, 'delivery-2')
  assert.equal(concurrent, null)
  await inbox.retry('delivery-2')
  const retried = await inbox.claim()
  assert.equal(retried?.event.run.id, event.run.id)
  assert.match(db.statements.find(s => s.text.startsWith('UPDATE source_ci_inbox'))!.text, /attempts >= 8/)
  assert.match(db.statements[0].text, /run_key text NOT NULL UNIQUE/)
  assert.match(db.statements.find(s => s.text.includes('INSERT INTO source_ci_inbox'))!.text, /ON CONFLICT DO NOTHING/)
  assert.equal(JSON.stringify(db.statements).includes('secret'), false)
  db.row!.leased = false // simulate worker death and an expired 60-second lease
  const recovered = await inbox.claim()
  assert.equal(recovered?.delivery, 'delivery-2')
  await inbox.acknowledge('delivery-2')
  assert.equal(await inbox.claim(), null)

  const exhaustedDb = new MockPostgres()
  const exhaustedInbox = new PostgresCiRunInbox(exhaustedDb, 'install', 'repo')
  await exhaustedInbox.enqueue('delivery-exhausted', event)
  for (let attempt = 0; attempt < 8; attempt++) {
    const claimed = await exhaustedInbox.claim(event.run.id)
    assert.ok(claimed)
    await exhaustedInbox.retry(claimed.delivery)
  }
  const finalClaim = await exhaustedInbox.claim(event.run.id)
  assert.equal(finalClaim?.attempts, 9, 'the worker gets one terminal-failure attempt after eight retries')
})

test('signed ingress persists while the worker is stopped; a restarted poller retries and publishes once', async () => {
  const db = new MockPostgres()
  const ingressInbox = new PostgresCiRunInbox(db, 'install', 'repo')
  const binding: WebhookBinding = { installation: 'install', repository: 'repo',
    fullName: 'lhajoosten/lint-gate-canary-1942a5b', baseBranch: 'main',
    workflow: 'lint-gate-feedback', job: 'notify', appId: 'lint-gate-app' }
  const webhookSecret = 'mock-source-webhook-secret-with-at-least-32-chars'
  const payload = {
    event: 'ci_run', action: 'completed',
    repository: { id: binding.repository, full_name: binding.fullName },
    installation: { id: binding.installation },
    ci_run: { id: 'run-atomic', workflow: binding.workflow,
      workflow_file: '.source/workflows/lint-gate-feedback.ts', event: 'pull_request',
      ref: event.run.ref, head_sha: event.run.headSha, pull_number: 12, status: 'cancelled',
      conclusion: 'cancelled', trust: 'trusted',
      html_url: 'https://source.tanstack.com/@lhajoosten/lint-gate-canary-1942a5b/ci/run-atomic' },
  }
  const raw = Buffer.from(JSON.stringify(payload))
  const sourceRequest = () => new Request('https://ingress.invalid/v1/source/webhooks', {
    method: 'POST',
    headers: {
      'content-length': String(raw.length), 'x-source-event': 'ci_run',
      'x-source-delivery': 'source-delivery', 'x-source-hook-id': binding.installation,
      'x-source-installation-id': binding.installation, 'x-source-app-id': binding.appId,
      'x-source-signature-256': 'sha256=' + createHmac('sha256', webhookSecret).update(raw).digest('hex'),
    },
    body: raw,
  })
  const webhook = ciRunWebhookHandler(binding, webhookSecret, ingressInbox)
  assert.equal((await webhook(sourceRequest())).status, 202)
  assert.equal(db.row?.state, 'queued', 'ingress durably enqueues while local worker is stopped')

  // A restarted process opens the same database-backed inbox and resumes pending work.
  const restartedInbox = new PostgresCiRunInbox(db, 'install', 'repo')
  let attempts = 0
  let terminalPublications = 0
  const first = await pollInboxOnce(restartedInbox, async () => {
    attempts++
    throw new Error('simulated transient provider failure')
  })
  assert.equal(first, false)
  assert.equal(db.row?.state, 'queued')
  const duplicate = await webhook(sourceRequest())
  assert.equal(duplicate.status, 202)
  const completed = await pollInboxOnce(restartedInbox, async item => {
    attempts++
    assert.equal(item.event.run.id, 'run-atomic')
    terminalPublications++
  })
  assert.equal(completed, true)
  assert.equal(terminalPublications, 1)
  assert.equal(await restartedInbox.terminal('run-atomic'), true)
  assert.equal(await pollInboxOnce(restartedInbox, async () => { terminalPublications++ }), false)
  assert.equal(terminalPublications, 1, 'completed duplicate does not publish twice')
})
