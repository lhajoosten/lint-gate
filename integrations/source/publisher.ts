import { unavailableAnalysis, validateRevision, type Revision, type Outcome } from './feedback.ts'

export type Binding = Readonly<{ installation: string; repository: string }>
export type Token = Binding & Readonly<{ value: string; expiresAt: number }>
export type PublicationRevision = Revision & Readonly<{ headRef: string }>
export type State = 'pending' | 'success' | 'failure'

// Only the protected service may supply this control plane.
export interface ControlPlane {
  mint(binding: Binding): Promise<Token>
  current(revision: PublicationRevision, token: string): Promise<PublicationRevision | null>
  cardPath(binding: Binding, pr: number): string
  section(markdown: string): object
  status(sha: string, state: State): object
}

export class DeliveryError extends Error {
  constructor(kind: 'unauthorized' | 'binding' | 'expired' | 'stale' | 'network' | 'denied' | 'rate_limit' | 'server' | 'request') {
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

  private async assertCurrent(r: PublicationRevision, token: string): Promise<void> {
    const current = await this.control.current(r, token)
    if (!current || !same(current, r) || current.pr !== r.pr || current.head !== r.head ||
        current.headRef !== r.headRef || current.base !== r.base || current.candidate !== r.candidate || current.job !== r.job ||
        current.evidence !== r.evidence) throw new DeliveryError('stale')
  }

  private async put(r: PublicationRevision, suffix: 'status' | 'sections/lint-gate', payload: object): Promise<void> {
    const path = this.control.cardPath(this.binding, r.pr)
    if (!/^\/api\/v1\/repos\/[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+\/pulls\/[0-9]+\/app-card$/.test(path) ||
        !path.endsWith('/pulls/' + r.pr + '/app-card')) throw new DeliveryError('binding')
    const url = `https://source.tanstack.com${path}/${suffix}`
    const body = JSON.stringify(payload)
    if (Buffer.byteLength(body) > 32768) throw new DeliveryError('request')
    let refreshed = false
    for (let attempt = 0; attempt < 3; attempt++) {
      let status: number
      try {
        const token = await this.credential()
        await this.assertCurrent(r, token)
        const response = await this.send(url, {
          method: 'PUT', redirect: 'error', signal: AbortSignal.timeout(10000), body,
          headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' },
        })
        status = response.status
        await response.body?.cancel()
      } catch (error) {
        if (error instanceof DeliveryError && ['unauthorized', 'denied'].includes(error.message)) {
          this.token = undefined
          if (error.message !== 'unauthorized' || refreshed || attempt === 2) throw new DeliveryError('denied')
          refreshed = true
          continue
        }
        if (error instanceof DeliveryError && !['network', 'rate_limit', 'server'].includes(error.message)) throw error
        if (attempt === 2) throw error instanceof DeliveryError ? error : new DeliveryError('network')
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
      if (status === 422) throw new DeliveryError('stale')
      if (status !== 429 && status < 500) throw new DeliveryError('request')
      if (attempt === 2) throw new DeliveryError(status === 429 ? 'rate_limit' : 'server')
      await new Promise(resolve => setTimeout(resolve, 500 * 2 ** attempt))
    }
    throw new DeliveryError('network')
  }

  publish(revision: PublicationRevision, rescan: (revision: Revision) => Promise<Outcome>): Promise<void> {
    const r = Object.freeze({ ...revision })
    const task = this.tail.then(() => this.process(r, rescan))
    this.tail = task.catch(() => undefined)
    return task
  }

  private async process(r: PublicationRevision, rescan: (revision: Revision) => Promise<Outcome>): Promise<void> {
    validateRevision(r)
    if (!same(this.binding, r)) throw new DeliveryError('binding')
    const log = (outcome: string) => console.info(JSON.stringify({ installation: r.installation,
      repository: r.repository, pr: r.pr, sha: r.head, job: r.job, outcome }))
    try {
      await this.put(r, 'status', this.control.status(r.head, 'pending'))
      let result = unavailableAnalysis(r)
      try {
        const { code, markdown } = await rescan(r)
        if ((code === 0 || code === 1) && typeof markdown === 'string' && markdown.trim() &&
            Buffer.byteLength(JSON.stringify(markdown)) <= 32000) {
          result = { code, markdown }
        }
      } catch {
        // The isolated worker's exception may contain sensitive diagnostics.
      }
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
