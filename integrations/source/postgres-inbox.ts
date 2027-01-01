import type { CiRunEvent, InboxStore } from './webhooks.ts'

export type QueryResult<Row> = Readonly<{ rows: readonly Row[] }>
export type SqlClient = Readonly<{
  query<Row extends Record<string, unknown> = Record<string, unknown>>(
    text: string, values?: readonly unknown[],
  ): Promise<QueryResult<Row>>
}>

type Claimed = Readonly<{ [key: string]: unknown; delivery: string; payload: CiRunEvent; attempts: number }>

const createTable = `CREATE TABLE IF NOT EXISTS source_ci_inbox (
  delivery text PRIMARY KEY,
  run_key text NOT NULL UNIQUE,
  payload jsonb NOT NULL,
  state text NOT NULL CHECK (state IN ('queued', 'working', 'failed')),
  available_at timestamptz NOT NULL DEFAULT now(),
  lease_until timestamptz,
  attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0)
)`
const createCompleted = `CREATE TABLE IF NOT EXISTS source_ci_completed (
  run_key text PRIMARY KEY,
  completed_at timestamptz NOT NULL DEFAULT now()
)`
const createIndex = `CREATE INDEX IF NOT EXISTS source_ci_inbox_ready
  ON source_ci_inbox (available_at, delivery) WHERE state IN ('queued', 'working')`

export class PostgresCiRunInbox implements InboxStore {
  readonly #client: SqlClient
  readonly #installation: string
  readonly #repository: string
  readonly #ready: Promise<unknown>

  constructor(client: SqlClient, installation: string, repository: string) {
    if (!installation || !repository) throw new Error('Invalid Postgres inbox scope')
    this.#client = client
    this.#installation = installation
    this.#repository = repository
    this.#ready = client.query(createTable).then(() => client.query(createCompleted)).then(() => client.query(createIndex))
  }

  async enqueue(delivery: string, event: CiRunEvent): Promise<boolean> {
    await this.#ready
    const runKey = [this.#installation, this.#repository, event.run.id].join(':')
    const result = await this.#client.query(
      `INSERT INTO source_ci_inbox (delivery, run_key, payload, state)
       SELECT $1, $2, $3::jsonb, 'queued'
       WHERE NOT EXISTS (SELECT 1 FROM source_ci_completed WHERE run_key = $2)
       ON CONFLICT DO NOTHING
       RETURNING delivery`,
      [delivery, runKey, JSON.stringify(event)],
    )
    return result.rows.length === 1
  }

  async claim(runId?: string): Promise<Readonly<{ delivery: string; event: CiRunEvent; attempts: number }> | null> {
    await this.#ready
    // One statement is the transaction boundary: row lock, lease and payload return are atomic.
    const result = await this.#client.query<Claimed>(
      `WITH candidate AS (
         SELECT delivery FROM source_ci_inbox
         WHERE ((state = 'queued' AND available_at <= now())
            OR (state = 'working' AND lease_until < now()) OR state = 'failed')
           AND ($1::text IS NULL OR run_key = $2)
         ORDER BY available_at, delivery
         FOR UPDATE SKIP LOCKED
         LIMIT 1
       )
       UPDATE source_ci_inbox AS inbox
       SET state = 'working', attempts = inbox.attempts + 1,
           lease_until = now() + interval '180 seconds'
       FROM candidate
       WHERE inbox.delivery = candidate.delivery
       RETURNING inbox.delivery, inbox.payload, inbox.attempts`,
      [runId === undefined ? null : [this.#installation, this.#repository, runId].join(':'),
       runId === undefined ? null : [this.#installation, this.#repository, runId].join(':')],
    )
    const row = result.rows[0]
    return row ? { delivery: row.delivery, event: row.payload, attempts: row.attempts } : null
  }

  async acknowledge(delivery: string): Promise<void> {
    await this.#ready
    await this.#client.query(
      `WITH finished AS (
         SELECT run_key FROM source_ci_inbox WHERE delivery = $1
       ), recorded AS (
         INSERT INTO source_ci_completed (run_key)
         SELECT run_key FROM finished
         ON CONFLICT DO NOTHING
         RETURNING run_key
       )
       DELETE FROM source_ci_inbox WHERE delivery = $1`,
      [delivery],
    )
  }

  async terminal(runId: string): Promise<boolean> {
    await this.#ready
    const runKey = [this.#installation, this.#repository, runId].join(':')
    const result = await this.#client.query(
      'SELECT EXISTS (SELECT 1 FROM source_ci_completed WHERE run_key = $1) AS terminal',
      [runKey],
    )
    return result.rows[0]?.terminal === true
  }

  async retry(delivery: string): Promise<void> {
    await this.#ready
    await this.#client.query(
      `UPDATE source_ci_inbox
       SET state = CASE WHEN attempts >= 8 THEN 'failed' ELSE 'queued' END,
           available_at = now() + (LEAST(60000, 1000 * power(2, LEAST(attempts, 6))) * interval '1 millisecond'),
           lease_until = NULL
       WHERE delivery = $1 AND state = 'working'`,
      [delivery],
    )
  }
}

export async function createNeonInbox(connectionString: string, installation: string, repository: string) {
  if (!connectionString.startsWith('postgres://') && !connectionString.startsWith('postgresql://')) {
    throw new Error('Invalid database connection string')
  }
  const { neon } = await import('@neondatabase/serverless')
  const sql = neon(connectionString)
  const client: SqlClient = {
    query: async <Row extends Record<string, unknown> = Record<string, unknown>>(
      text: string, values: readonly unknown[] = [],
    ): Promise<QueryResult<Row>> => ({
      rows: await sql.query(text, [...values]) as Row[],
    }),
  }
  return new PostgresCiRunInbox(client, installation, repository)
}
