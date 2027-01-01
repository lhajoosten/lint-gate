import { unavailableAnalysis, validateRevision, type Revision, type Outcome } from './feedback.ts'

export type Binding = Readonly<{ installation: string; repository: string }>
export type PublicationRevision = Revision & Readonly<{ headRef: string }>
export type State = 'pending' | 'success' | 'failure'

export type AdvisoryUpdate = Readonly<
  { kind: 'status'; state: State } | { kind: 'section'; markdown: string }
>

// Only the protected service may supply this control plane.
export interface ControlPlane {
  write(revision: PublicationRevision, update: AdvisoryUpdate): Promise<number>
  invalidate(): void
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
  private readonly binding: Binding
  private readonly control: ControlPlane
  private tail: Promise<void> = Promise.resolve()

  constructor(binding: Binding, control: ControlPlane) {
    this.binding = Object.freeze({ ...binding })
    this.control = control
  }

  private async put(r: PublicationRevision, update: AdvisoryUpdate): Promise<void> {
    let refreshed = false
    for (let attempt = 0; attempt < 3; attempt++) {
      let status: number
      try {
        status = await this.control.write(r, update)
      } catch (error) {
        if (error instanceof DeliveryError && ['unauthorized', 'denied'].includes(error.message)) {
          this.control.invalidate()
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
        this.control.invalidate()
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
      await this.put(r, { kind: 'status', state: 'pending' })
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
      await this.put(r, { kind: 'section', markdown: result.markdown })
      await this.put(r, { kind: 'status', state: result.code === 0 ? 'success' : 'failure' })
      log('delivered')
    } catch (error) {
      const failure = error instanceof DeliveryError ? error : new DeliveryError('network')
      log(`delivery_${failure.message}`)
      throw failure
    }
  }

  async markPending(revision: PublicationRevision): Promise<void> {
    const r = Object.freeze({ ...revision })
    validateRevision(r)
    if (!same(this.binding, r)) throw new DeliveryError('binding')
    await this.put(r, { kind: 'status', state: 'pending' })
  }
}
