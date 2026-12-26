import { scan, validateRevision, type Revision, type Scanner } from './feedback.ts'

export type Binding = Readonly<{ installation: string; repository: string }>
export type Token = Binding & Readonly<{ value: string; expiresAt: number }>
export type State = 'pending' | 'success' | 'failure'

// Only a protected control plane may implement these operations. The Source beta
// wire contract must be checked before supplying a production implementation.
export interface ControlPlane {
  mint(binding: Binding): Promise<Token>
  current(binding: Binding, pr: number): Promise<Revision | null>
  cardPath(binding: Binding, pr: number): string
  section(markdown: string): object
  status(sha: string, state: State): object
}

export class DeliveryError extends Error {
  constructor(kind: 'binding' | 'expired' | 'stale' | 'network' | 'denied' | 'rate_limit' | 'server' | 'request') {
    super(kind)
  }
}

function same(a: Binding, b: Binding): boolean {
  return a.installation === b.installation && a.repository === b.repository
}

export class Publisher {
  private token?: Token
  private readonly binding: Binding
  private readonly control: ControlPlane
  private readonly send: typeof fetch
  private tail: Promise<void> = Promise.resolve()

  constructor(binding: Binding, control: ControlPlane, send: typeof fetch = fetch) {
    this.binding = Object.freeze({ ...binding })
    this.control = control
    this.send = send
  }

  private async credential(): Promise<string> {
    if (!this.token || this.token.expiresAt <= Date.now() + 60000) {
      this.token = undefined
      const next = await this.control.mint(this.binding)
      if (!same(next, this.binding)) throw new DeliveryError('binding')
      if (!Number.isSafeInteger(next.expiresAt) || next.expiresAt <= Date.now() + 60000 ||
          !/^[\x21-\x7e]{1,8192}$/.test(next.value)) throw new DeliveryError('expired')
      this.token = Object.freeze({ ...next })
    }
    return this.token.value
  }

  private async assertCurrent(r: Revision): Promise<void> {
    const current = await this.control.current(this.binding, r.pr)
    if (!current || !same(current, r) || current.pr !== r.pr || current.head !== r.head ||
        current.base !== r.base || current.candidate !== r.candidate || current.job !== r.job ||
        current.evidence !== r.evidence) throw new DeliveryError('stale')
  }

  private async put(r: Revision, suffix: 'status' | 'sections/lint-gate', payload: object): Promise<void> {
    const path = this.control.cardPath(this.binding, r.pr)
    if (!/^\/[A-Za-z0-9_@/-]+\/app-card$/.test(path) || path.includes('//')) throw new DeliveryError('binding')
    const url = `https://source.tanstack.com${path}/${suffix}`
    const body = JSON.stringify(payload)
    if (Buffer.byteLength(body) > 32768) throw new DeliveryError('request')
    let refreshed = false
    for (let attempt = 0; attempt < 3; attempt++) {
      const token = await this.credential()
      await this.assertCurrent(r)
      let status: number
      try {
        const response = await this.send(url, {
          method: 'PUT', redirect: 'error', signal: AbortSignal.timeout(10000), body,
          headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' },
        })
        status = response.status
        await response.body?.cancel()
      } catch {
        if (attempt === 2) throw new DeliveryError('network')
        await new Promise(resolve => setTimeout(resolve, 250 * 2 ** attempt))
        continue
      }
      if (status >= 200 && status < 300) return
      if ([401, 403, 404].includes(status)) {
        this.token = undefined
        if (status !== 401 || refreshed || attempt === 2) throw new DeliveryError('denied')
        refreshed = true
        continue
      }
      if (status !== 429 && status < 500) throw new DeliveryError('request')
      if (attempt === 2) throw new DeliveryError(status === 429 ? 'rate_limit' : 'server')
      await new Promise(resolve => setTimeout(resolve, 500 * 2 ** attempt))
    }
    throw new DeliveryError('network')
  }

  publish(revision: Revision, scanner: Scanner): Promise<void> {
    const r = Object.freeze({ ...revision })
    const task = this.tail.then(() => this.process(r, scanner))
    this.tail = task.catch(() => undefined)
    return task
  }

  private async process(r: Revision, scanner: Scanner): Promise<void> {
    validateRevision(r)
    if (!same(this.binding, r)) throw new DeliveryError('binding')
    const log = (outcome: string) => console.info(JSON.stringify({ installation: r.installation,
      repository: r.repository, pr: r.pr, sha: r.head, job: r.job, outcome }))
    try {
      await this.assertCurrent(r)
      await this.put(r, 'status', this.control.status(r.head, 'pending'))
      const result = scan(scanner, r)
      log(['passed', 'blocked', 'incomplete'][result.code])
      await this.put(r, 'sections/lint-gate', this.control.section(result.markdown))
      await this.put(r, 'status', this.control.status(r.head, result.code === 0 ? 'success' : 'failure'))
      log('delivered')
    } catch (error) {
      const failure = error instanceof DeliveryError ? error : new DeliveryError('network')
      log(`delivery_${failure.message}`)
      throw failure
    }
  }
}
