import { createPublicKey, verify } from 'node:crypto'
import { DatabaseSync } from 'node:sqlite'
import { id, SOURCE, sourceJson, type Repository } from './api.ts'
import { validateRevision, type Outcome, type Revision } from './feedback.ts'
import { DeliveryError, type Publisher } from './publisher.ts'

const issuer = SOURCE + '/oidc'
const oid = /^[a-f0-9]{40}$/
const claimsPart = /^[A-Za-z0-9_-]+$/

export type Job = Readonly<{
  pull: number; ref: string; sha: string; run: string; job: string; workflow: string;
  trust: 'trusted' | 'protected'; jti: string; exp: number
}>
export type JobScope = Repository & Readonly<{ appId: string; workflow: string; job: string }>

export function jobVerifier(scope: JobScope, send: typeof fetch = fetch) {
  const { appId, repository, fullName, workflow, job } = scope
  if (![appId, repository, workflow, job].every(value => id.test(value))) throw new Error('Invalid Source job scope')
  let cache: { keys: unknown[]; until: number } | undefined
  return async (token: string): Promise<Job> => {
    const parts = token.split('.')
    if (token.length > 16384 || parts.length !== 3 || !parts.every(part => claimsPart.test(part))) {
      throw new Error('Invalid Source job identity')
    }
    const [head, body, signature] = parts
    const header = JSON.parse(Buffer.from(head, 'base64url').toString('utf8'))
    if (header?.alg !== 'RS256' || typeof header.kid !== 'string' || !id.test(header.kid) ||
        header.crit !== undefined) throw new Error('Invalid Source job identity')
    if (!cache || cache.until <= Date.now()) {
      const result = await sourceJson('/oidc/jwks', send)
      if (!Array.isArray(result.keys)) throw new Error('Invalid Source signing keys')
      cache = { keys: result.keys, until: Date.now() + 300000 }
    }
    const keys = cache.keys.filter((key): key is JsonWebKey => Boolean(key && typeof key === 'object' &&
      'kid' in key && key.kid === header.kid && 'kty' in key && key.kty === 'RSA'))
    if (keys.length !== 1 || !verify('RSA-SHA256', Buffer.from(head + '.' + body),
      createPublicKey({ key: keys[0], format: 'jwk' }), Buffer.from(signature, 'base64url'))) {
      throw new Error('Invalid Source job identity')
    }
    const c = JSON.parse(Buffer.from(body, 'base64url').toString('utf8'))
    const now = Math.floor(Date.now() / 1000)
    if (!c || c.iss !== issuer || c.aud !== 'source-app:lint-gate' ||
        c.kind !== 'app' || c.app !== 'lint-gate' || c.appId !== appId ||
        c.repo !== fullName || c.repoId !== repository || c.fork !== false ||
        !['trusted', 'protected'].includes(c.trust) || c.workflow !== workflow || c.job !== job ||
        !Number.isSafeInteger(c.pull) || c.pull <= 0 ||
        typeof c.ref !== 'string' || !/^refs\/[A-Za-z0-9._/-]{1,512}$/.test(c.ref) ||
        c.sub !== 'repo:' + fullName + ':ref:' + c.ref ||
        typeof c.sha !== 'string' || !oid.test(c.sha) ||
        ![c.run, c.jti].every(value => typeof value === 'string' && id.test(value)) ||
        !Number.isSafeInteger(c.iat) || c.iat > now || c.iat < now - 600 ||
        !Number.isSafeInteger(c.exp) || c.exp <= now || c.exp > c.iat + 600 ||
        (c.nbf !== undefined && (!Number.isSafeInteger(c.nbf) || c.nbf > now))) {
      throw new Error('Invalid Source job identity')
    }
    return Object.freeze({ pull: c.pull, ref: c.ref, sha: c.sha, run: c.run, job: c.job,
      workflow: c.workflow, trust: c.trust, jti: c.jti, exp: c.exp })
  }
}

// One protected service instance uses a durable local file. A new token after a
// failed delivery can retry the same job. Reuse of the same identity cannot.
export class ReplayLog {
  private readonly db: DatabaseSync

  constructor(path: string) {
    if (!path.startsWith('/')) throw new Error('Source replay log must use a protected absolute path')
    this.db = new DatabaseSync(path)
    this.db.exec('PRAGMA busy_timeout = 3000; CREATE TABLE IF NOT EXISTS source_seen (id TEXT PRIMARY KEY, expires INTEGER NOT NULL)')
  }

  claim(job: Job): boolean {
    const now = Math.floor(Date.now() / 1000)
    if (job.exp <= now) return false
    this.db.prepare('DELETE FROM source_seen WHERE expires <= ?').run(now)
    return this.db.prepare('INSERT OR IGNORE INTO source_seen VALUES (?, ?)').run(job.jti, job.exp).changes === 1
  }

  close(): void {
    this.db.close()
  }
}

export type Prepared = Readonly<{
  revision: Revision
  ref: string
  run: string
  job: string
  workflow: string
  trust: Job['trust']
  headRepository: string
  rescan: (revision: Revision) => Promise<Outcome>
}>

// The protected host owns prepare. It must fetch and verify job metadata and
// Git objects independently, then run the scanner in its separate sandbox.
export function jobHandler(
  scope: JobScope,
  verifyIdentity: (token: string) => Promise<Job>,
  replay: ReplayLog,
  prepare: (job: Job) => Promise<Prepared | null>,
  publisher: Publisher,
  deferPublication = false,
) {
  return async (request: Request): Promise<Response> => {
    if (new URL(request.url).pathname !== '/v1/source/jobs') return new Response(null, { status: 404 })
    if (request.method !== 'POST') return new Response(null, { status: 405 })
    const bearer = request.headers.get('authorization')?.match(/^Bearer ([A-Za-z0-9._-]{1,16384})$/)
    if (!bearer) return new Response(null, { status: 401 })
    if (request.body !== null) return new Response(null, { status: 400 })
    let job: Job
    try {
      job = await verifyIdentity(bearer[1])
    } catch (error) {
      return new Response(null, { status: error instanceof DeliveryError ? 503 : 401 })
    }
    try {
      if (!replay.claim(job)) return new Response(null, { status: 409 })
      const prepared = await prepare(job)
      if (!prepared) return new Response(null, { status: 409 })
      const { revision } = prepared
      if (revision.installation !== scope.installation || revision.repository !== scope.repository ||
          prepared.headRepository !== scope.repository || revision.pr !== job.pull || revision.head !== job.sha ||
          prepared.ref !== job.ref || prepared.run !== job.run || prepared.job !== job.job ||
          prepared.workflow !== job.workflow || prepared.trust !== job.trust || revision.job !== job.run) {
        return new Response(null, { status: 409 })
      }
      validateRevision(revision)
      const publication = { ...revision, headRef: job.ref }
      if (deferPublication) await publisher.markPending(publication)
      else await publisher.publish(publication, prepared.rescan)
      return new Response(null, { status: 204 })
    } catch (error) {
      return new Response(null, { status: error instanceof DeliveryError && error.message === 'stale' ? 409 : 503 })
    }
  }
}
