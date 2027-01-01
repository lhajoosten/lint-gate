import { createHmac, timingSafeEqual } from 'node:crypto'
import { DatabaseSync } from 'node:sqlite'

const oid = /^[a-f0-9]{40}$/
const deliveryId = /^[A-Za-z0-9_-]{1,128}$/
const workflowFile = '.source/workflows/lint-gate-feedback.ts'
const id = /^[A-Za-z0-9_-]{1,128}$/

export type CiRunEvent = Readonly<{
  action: 'completed'
  run: Readonly<{
    id: string; workflow: string; workflowFile: string; event: string; ref: string; headSha: string
    pullNumber: number; status: 'completed' | 'cancelled'; conclusion: 'success' | 'failure' | 'skipped' | 'cancelled' | null
    trust: 'trusted' | 'protected'; htmlUrl: string
  }>
}>

export type WebhookBinding = Readonly<{
  installation: string
  repository: string
  fullName: string
  baseBranch: string
  appId: string
  workflow: string
  job: string
}>

export type InboxStore = Readonly<{
  enqueue(delivery: string, event: CiRunEvent): boolean | Promise<boolean>
  claim(runId?: string): Readonly<{ delivery: string; event: CiRunEvent; attempts: number }> | null | Promise<Readonly<{ delivery: string; event: CiRunEvent; attempts: number }> | null>
  acknowledge(delivery: string): void | Promise<void>
  terminal(runId: string): boolean | Promise<boolean>
  retry(delivery: string): void | Promise<void>
  close?(): void | Promise<void>
}>


function string(value: unknown, pattern?: RegExp): value is string {
  return typeof value === 'string' && (pattern === undefined || pattern.test(value))
}

function isSigned(secret: string, raw: Buffer, signature: string | null): boolean {
  const expected = Buffer.from('sha256=' + createHmac('sha256', secret).update(raw).digest('hex'))
  const given = Buffer.from(signature ?? '')
  return given.length === expected.length && timingSafeEqual(given, expected)
}

function parseRun(value: unknown, binding: WebhookBinding): CiRunEvent | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null
  const body = value as Record<string, any>
  const repo = body.repository
  const installation = body.installation
  const run = body.ci_run
  if (body.event !== 'ci_run' || body.action !== 'completed' ||
      repo?.id !== binding.repository || repo?.full_name !== binding.fullName ||
      installation?.id !== binding.installation || !run || typeof run !== 'object' ||
      !string(run.id, id) || !string(run.workflow, id) || run.workflow !== binding.workflow || run.workflow_file !== workflowFile ||
      run.event !== 'pull_request' || !string(run.ref, /^refs\/heads\/[A-Za-z0-9_.\/-]{1,500}$/) ||
      !string(run.head_sha, oid) || !Number.isSafeInteger(run.pull_number) || run.pull_number < 1 ||
      !['completed', 'cancelled'].includes(run.status) ||
      ![null, 'success', 'failure', 'skipped', 'cancelled'].includes(run.conclusion) ||
      !['trusted', 'protected'].includes(run.trust) ||
      run.html_url !== `https://source.tanstack.com/@${binding.fullName}/ci/${run.id}`) return null
  return Object.freeze({ action: 'completed', run: Object.freeze({
    id: run.id, workflow: run.workflow, workflowFile: run.workflow_file, event: run.event, ref: run.ref,
    headSha: run.head_sha, pullNumber: run.pull_number, status: run.status, conclusion: run.conclusion,
    trust: run.trust, htmlUrl: run.html_url,
  }) })
}

export class CiRunInbox {
  readonly #db: DatabaseSync

  constructor(path: string) {
    if (!path.startsWith('/')) throw new Error('Source webhook inbox needs a protected absolute path')
    this.#db = new DatabaseSync(path)
    this.#db.exec(`PRAGMA busy_timeout = 3000;
      CREATE TABLE IF NOT EXISTS source_ci_inbox (
        delivery TEXT PRIMARY KEY, payload TEXT NOT NULL, state TEXT NOT NULL,
        updated INTEGER NOT NULL, attempts INTEGER NOT NULL DEFAULT 0
      );
      CREATE TABLE IF NOT EXISTS source_ci_completed (
        run_id TEXT PRIMARY KEY, completed INTEGER NOT NULL
      );`)
  }

  enqueue(delivery: string, event: CiRunEvent): boolean {
    if (!deliveryId.test(delivery)) return false
    const now = Date.now()
    if (this.terminal(event.run.id)) return false
    return this.#db.prepare('INSERT OR IGNORE INTO source_ci_inbox VALUES (?, ?, ?, ?, 0)')
      .run(delivery, JSON.stringify(event), 'queued', now).changes === 1
  }

  claim(runId?: string): Readonly<{ delivery: string; event: CiRunEvent; attempts: number }> | null {
    const now = Date.now()
    this.#db.exec('BEGIN IMMEDIATE')
    try {
      const row = this.#db.prepare(`SELECT delivery, payload, attempts FROM source_ci_inbox
        WHERE ((state = 'queued' AND updated <= ?) OR (state = 'working' AND updated < ?) OR state = 'failed')
          AND (? IS NULL OR json_extract(payload, '$.run.id') = ?)
        ORDER BY updated, delivery LIMIT 1`).get(now, now - 180000, runId ?? null, runId ?? null) as { delivery: string; payload: string; attempts: number } | undefined
      if (!row) { this.#db.exec('COMMIT'); return null }
      this.#db.prepare("UPDATE source_ci_inbox SET state = 'working', updated = ?, attempts = attempts + 1 WHERE delivery = ?")
        .run(now, row.delivery)
      this.#db.exec('COMMIT')
      return { delivery: row.delivery, event: JSON.parse(row.payload) as CiRunEvent, attempts: row.attempts + 1 }
    } catch (error) {
      this.#db.exec('ROLLBACK')
      throw error
    }
  }

  acknowledge(delivery: string): void {
    this.#db.exec('BEGIN IMMEDIATE')
    try {
      const row = this.#db.prepare('SELECT payload FROM source_ci_inbox WHERE delivery = ?')
        .get(delivery) as { payload: string } | undefined
      if (row) {
        const event = JSON.parse(row.payload) as CiRunEvent
        this.#db.prepare('INSERT OR IGNORE INTO source_ci_completed VALUES (?, ?)')
          .run(event.run.id, Date.now())
      }
      this.#db.prepare('DELETE FROM source_ci_inbox WHERE delivery = ?').run(delivery)
      this.#db.exec('COMMIT')
    } catch (error) {
      this.#db.exec('ROLLBACK')
      throw error
    }
  }

  terminal(runId: string): boolean {
    return this.#db.prepare('SELECT 1 FROM source_ci_completed WHERE run_id = ?')
      .get(runId) !== undefined
  }

  retry(delivery: string): void {
    const row = this.#db.prepare('SELECT attempts FROM source_ci_inbox WHERE delivery = ?')
      .get(delivery) as { attempts: number } | undefined
    if (!row) return
    if (row.attempts >= 8) {
      this.#db.prepare("UPDATE source_ci_inbox SET state = 'failed', updated = ? WHERE delivery = ?")
        .run(Date.now(), delivery)
      return
    }
    const delay = Math.min(60000, 1000 * 2 ** Math.min(row.attempts, 6))
    this.#db.prepare("UPDATE source_ci_inbox SET state = 'queued', updated = ? WHERE delivery = ?")
      .run(Date.now() + delay, delivery)
  }

  close(): void { this.#db.close() }
}

export function ciRunWebhookHandler(binding: WebhookBinding, secret: string, inbox: InboxStore) {
  if (![binding.installation, binding.repository, binding.appId].every(value => id.test(value)) ||
      secret.length < 32 ||
      binding.fullName !== 'lhajoosten/lint-gate-canary-1942a5b' ||
      binding.workflow !== 'lint-gate-feedback' || binding.job !== 'notify') {
    throw new Error('Invalid Source webhook binding')
  }
  return async (request: Request): Promise<Response> => {
    if (new URL(request.url).pathname !== '/v1/source/webhooks') return new Response(null, { status: 404 })
    if (request.method !== 'POST') return new Response(null, { status: 405 })
    const length = Number(request.headers.get('content-length') ?? 0)
    if (!Number.isSafeInteger(length) || length > 65536) return new Response(null, { status: 413 })
    const raw = Buffer.from(await request.arrayBuffer())
    if (raw.length > 65536 || !isSigned(secret, raw, request.headers.get('x-source-signature-256'))) {
      return new Response(null, { status: 401 })
    }
    if (request.headers.get('x-source-event') !== 'ci_run' ||
        request.headers.get('x-source-app-id') !== binding.appId ||
        request.headers.get('x-source-installation-id') !== binding.installation ||
        request.headers.get('x-source-hook-id') !== binding.installation) return new Response(null, { status: 403 })
    let body: unknown
    try { body = JSON.parse(raw.toString('utf8')) } catch { return new Response(null, { status: 400 }) }
    if (body && typeof body === 'object' && (body as Record<string, unknown>).action === 'started') {
      return (body as Record<string, unknown>).event === 'ci_run' ? new Response(null, { status: 204 }) :
        new Response(null, { status: 400 })
    }
    const event = parseRun(body, binding)
    if (!event || (body as Record<string, unknown>).event !== request.headers.get('x-source-event')) {
      return new Response(null, { status: 400 })
    }
    const delivery = request.headers.get('x-source-delivery')
    if (!delivery || !deliveryId.test(delivery)) return new Response(null, { status: 400 })
    try {
      await inbox.enqueue(delivery, event)
      return new Response(null, { status: 202 })
    } catch {
      return new Response(null, { status: 503 })
    }
  }
}
