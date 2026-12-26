import { DeliveryError, type Binding, type ControlPlane, type State, type Token } from './publisher.ts'
import type { Revision } from './feedback.ts'

export const SOURCE = 'https://source.tanstack.com'
const actions = ['contents:read', 'pulls:read', 'surfaces:write']
export const id = /^[A-Za-z0-9_-]{1,128}$/
const name = /^[A-Za-z0-9_-][A-Za-z0-9_.-]*\/[A-Za-z0-9_-][A-Za-z0-9_.-]*$/

export async function sourceJson(path: string, send: typeof fetch, init?: RequestInit): Promise<Record<string, unknown>> {
  let response: Response
  try {
    response = await send(SOURCE + path, { ...init, redirect: 'error', signal: AbortSignal.timeout(10000) })
  } catch {
    throw new DeliveryError('network')
  }
  if (!response.ok) {
    await response.body?.cancel().catch(() => undefined)
    if (response.status === 401) throw new DeliveryError('unauthorized')
    if ([403, 404].includes(response.status)) throw new DeliveryError('denied')
    if (response.status === 429) throw new DeliveryError('rate_limit')
    throw new DeliveryError(response.status >= 500 ? 'server' : 'request')
  }
  const reader = response.body?.getReader()
  if (!reader) throw new DeliveryError('request')
  try {
    const chunks: Uint8Array[] = []
    let size = 0
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      size += value.byteLength
      if (size > 65536) throw new DeliveryError('request')
      chunks.push(value)
    }
    const value = JSON.parse(Buffer.concat(chunks).toString('utf8'))
    if (!value || typeof value !== 'object' || Array.isArray(value)) throw new DeliveryError('request')
    return value
  } catch {
    throw new DeliveryError('request')
  } finally {
    await reader.cancel().catch(() => undefined)
  }
}

export type Repository = Binding & Readonly<{ fullName: string; baseBranch: string }>

export class SourceControl implements ControlPlane {
  private readonly config: Repository
  private readonly appSecret: string
  private readonly send: typeof fetch

  constructor(config: Repository, appSecret: string, send: typeof fetch = fetch) {
    if (!id.test(config.installation) || !id.test(config.repository) || !name.test(config.fullName) ||
        !config.baseBranch || !/^tsk_[A-Za-z0-9_-]+$/.test(appSecret)) throw new DeliveryError('binding')
    this.config = Object.freeze({ ...config })
    this.appSecret = appSecret
    this.send = send
  }

  private path(binding: Binding): string {
    if (binding.installation !== this.config.installation || binding.repository !== this.config.repository) {
      throw new DeliveryError('binding')
    }
    return '/api/v1/repos/' + this.config.fullName
  }

  async mint(binding: Binding): Promise<Token> {
    this.path(binding)
    const result = await sourceJson('/api/v1/app/installs/' + binding.installation + '/token', this.send, {
      method: 'POST', headers: { authorization: 'Bearer ' + this.appSecret },
    }).catch(error => {
      if (error instanceof DeliveryError && error.message === 'unauthorized') throw new DeliveryError('denied')
      throw error
    })
    // The exchange returns the granted installation scope. Require a picked
    // installation limited to this repository and the requested permissions.
    if (!Array.isArray(result.repos) || result.repos.length !== 1 || result.repos[0] !== this.config.fullName ||
        !Array.isArray(result.actions) || result.actions.length !== actions.length ||
        !actions.every(action => (result.actions as unknown[]).includes(action)) ||
        typeof result.token !== 'string') throw new DeliveryError('binding')
    const expiry = result.expiresAt
    const expiresAt = typeof expiry === 'number' ? expiry : typeof expiry === 'string' &&
      /^\d{4}-\d\d-\d\dT/.test(expiry) ? Date.parse(expiry) : NaN
    if (!Number.isSafeInteger(expiresAt) || expiresAt <= Date.now() ||
        expiresAt > Date.now() + 3660000) throw new DeliveryError('expired')
    return { ...binding, value: result.token, expiresAt }
  }

  async current(revision: Revision, token: string): Promise<Revision | null> {
    const path = this.path(revision)
    const request = { headers: { authorization: 'Bearer ' + token } }
    const repository = await sourceJson(path, this.send, request)
    if (repository.id !== this.config.repository) return null
    const pull = await sourceJson(path + '/pulls/' + revision.pr, this.send, request)
    if (pull.number !== revision.pr || pull.state !== 'open' || pull.visibility !== 'public' ||
        pull.headRepo !== this.config.fullName || pull.base !== this.config.baseBranch ||
        pull.headSha !== revision.head || pull.baseSha !== revision.base) return null
    return revision
  }

  cardPath(binding: Binding, pr: number): string {
    return this.path(binding) + '/pulls/' + pr + '/app-card'
  }

  section(markdown: string): object {
    return { title: 'Lint Gate', markdown, buttons: [] }
  }

  status(sha: string, state: State): object {
    return { sha, state }
  }
}
