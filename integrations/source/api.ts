import { execFile } from 'node:child_process'
import { promisify } from 'node:util'
import { DeliveryError, type AdvisoryUpdate, type Binding, type ControlPlane, type PublicationRevision } from './publisher.ts'

import { validateRevision } from './feedback.ts'

export const SOURCE = 'https://source.tanstack.com'
const minimalActions = ['contents:read', 'pulls:read', 'surfaces:write']
const pilotActions = [...minimalActions, 'contents:write', 'pulls:create']
type Credential = Readonly<{ value: string; expiresAt: number }>
type DisposablePilot = Readonly<{
  allowed: Binding & Readonly<{ fullName: string }>
  publishAdvisory: boolean
  pickedRepositories?: readonly string[]
}>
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

const heads = 'refs/heads/'
const refPattern = /^refs\/heads\/[A-Za-z0-9_.-]+(?:\/[A-Za-z0-9_.-]+)*$/
const runGit = promisify(execFile)
type ReadRefs = (url: string, token: string, baseRef: string, headRef: string) => Promise<string>

const readRefs: ReadRefs = async (url, token, baseRef, headRef) => {
  const { stdout } = await runGit('/usr/bin/git',
    ['ls-remote', '--refs', '--exit-code', '--', url, baseRef, headRef], {
      cwd: '/', timeout: 10000, killSignal: 'SIGKILL', maxBuffer: 8192,
      env: {
        PATH: '/usr/bin:/bin', HOME: '/nonexistent', GIT_TERMINAL_PROMPT: '0',
        GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_COUNT: '2',
        GIT_CONFIG_KEY_0: 'http.followRedirects', GIT_CONFIG_VALUE_0: 'false',
        GIT_CONFIG_KEY_1: 'http.extraHeader', GIT_CONFIG_VALUE_1: 'Authorization: Bearer ' + token,
      },
    })
  return stdout
}

export class SourceControl implements ControlPlane {
  private readonly config: Repository
  readonly #appSecret: string
  #credential?: Credential
  readonly #pilot?: DisposablePilot
  readonly #picked: readonly string[]
  readonly #send: typeof fetch
  readonly #refs: ReadRefs

  constructor(config: Repository, appSecret: string, send: typeof fetch = fetch, refs: ReadRefs = readRefs, pilot?: DisposablePilot) {
    if (!id.test(config.installation) || !id.test(config.repository) || !name.test(config.fullName) ||
        !refPattern.test(heads + config.baseBranch) || !/^tsk_[A-Za-z0-9_-]+$/.test(appSecret)) throw new DeliveryError('binding')
    if (pilot !== undefined && (!pilot?.allowed ||
        pilot.allowed.installation !== config.installation || pilot.allowed.repository !== config.repository ||
        pilot.allowed.fullName !== config.fullName || typeof pilot.publishAdvisory !== 'boolean')) {
      throw new DeliveryError('binding')
    }
    // A picked installation may serve several repositories. Each process
    // remains bound to one target, even when the token covers the whole set.
    const picked = pilot?.pickedRepositories === undefined ? [config.fullName] : pilot.pickedRepositories
    const owner = config.fullName.split('/')[0] + '/'
    if (!Array.isArray(picked) || picked.length > 500 || !picked.includes(config.fullName) ||
        picked.some(repo => typeof repo !== 'string' || !name.test(repo) || !repo.startsWith(owner)) ||
        new Set(picked.map(repo => repo.toLowerCase())).size !== picked.length) throw new DeliveryError('binding')
    this.#picked = Object.freeze([...picked])
    this.#pilot = pilot && Object.freeze({ allowed: Object.freeze({ ...pilot.allowed }),
      publishAdvisory: pilot.publishAdvisory })
    this.config = Object.freeze({ ...config })
    this.#appSecret = appSecret
    this.#send = send
    this.#refs = refs
  }

  private path(binding: Binding): string {
    if (binding.installation !== this.config.installation || binding.repository !== this.config.repository) {
      throw new DeliveryError('binding')
    }
    return '/api/v1/repos/' + this.config.fullName
  }

  async #mint(binding: Binding): Promise<Credential> {
    this.path(binding)
    const result = await sourceJson('/api/v1/app/installs/' + binding.installation + '/token', this.#send, {
      method: 'POST', headers: { authorization: 'Bearer ' + this.#appSecret },
    }).catch(error => {
      if (error instanceof DeliveryError && error.message === 'unauthorized') throw new DeliveryError('denied')
      throw error
    })
    // Compare the entire grant with operator configuration. Never infer the
    // allowlist from the token response or accept account-wide access.
    const actions = this.#pilot ? pilotActions : minimalActions
    const repos = result.repos
    if (!Array.isArray(repos) || repos.length !== this.#picked.length ||
        !this.#picked.every(repo => repos.includes(repo)) ||
        !Array.isArray(result.actions) || result.actions.length !== actions.length ||
        !actions.every(action => (result.actions as unknown[]).includes(action)) ||
        typeof result.token !== 'string' || !/^[A-Za-z0-9._~-]{1,8192}$/.test(result.token)) throw new DeliveryError('binding')
    const expiry = result.expiresAt
    const expiresAt = typeof expiry === 'number' ? expiry : typeof expiry === 'string' &&
      /^\d{4}-\d\d-\d\dT/.test(expiry) ? Date.parse(expiry) : NaN
    if (!Number.isSafeInteger(expiresAt) || expiresAt <= Date.now() + 60000 ||
        expiresAt > Date.now() + 3660000) throw new DeliveryError('expired')
    return { value: result.token, expiresAt }
  }

  async #current(revision: PublicationRevision, token: string): Promise<PublicationRevision | null> {
    const path = this.path(revision)
    const baseRef = heads + this.config.baseBranch
    const headRef = revision.headRef
    if (!refPattern.test(headRef) || baseRef === headRef) return null
    const request = { cache: 'no-store' as const, headers: { authorization: 'Bearer ' + token } }
    const repository = await sourceJson(path, this.#send, request)
    if (repository.id !== this.config.repository) return null
    const pull = await sourceJson(path + '/pulls/' + revision.pr, this.#send, request)
    if (pull.number !== revision.pr || pull.state !== 'open' || pull.visibility !== 'public' ||
        pull.headRepo !== this.config.fullName || pull.base !== this.config.baseBranch ||
        pull.head !== headRef.slice(heads.length) ||
        pull.headSha !== revision.head || pull.baseSha !== revision.base) return null
    // PR metadata is a stored comparison. Compare both exact branch refs
    // from one live, authenticated Git HTTPS lookup before allowing each write.
    try {
      const advertised = await this.#refs(SOURCE + '/@' + this.config.fullName + '.git', token, baseRef, headRef)
      const lines = advertised.trimEnd().split('\n')
      if (lines.length !== 2 || !lines.includes(revision.base + '\t' + baseRef) ||
          !lines.includes(revision.head + '\t' + headRef)) return null
    } catch {
      // Missing refs, authorization failures and Git stderr never reach publication.
      return null
    }
    return revision
  }

  invalidate(): void {
    this.#credential = undefined
  }

  async write(revision: PublicationRevision, update: AdvisoryUpdate): Promise<number> {
    if (this.#pilot && !this.#pilot.publishAdvisory) throw new DeliveryError('denied')
    revision = Object.freeze({ ...revision })
    validateRevision(revision)
    const path = this.path(revision) + '/pulls/' + revision.pr + '/app-card'
    let suffix: string
    let body: string
    if (update?.kind === 'status' && ['pending', 'success', 'failure'].includes(update.state)) {
      suffix = '/status'
      body = JSON.stringify({ sha: revision.head, state: update.state })
    } else if (update?.kind === 'section' && typeof update.markdown === 'string') {
      suffix = '/sections/lint-gate'
      body = JSON.stringify({ title: 'Lint Gate', markdown: update.markdown, buttons: [] })
    } else {
      throw new DeliveryError('request')
    }
    if (Buffer.byteLength(body) > 32768) throw new DeliveryError('request')
    if (!this.#credential || this.#credential.expiresAt <= Date.now() + 60000) {
      this.invalidate()
      this.#credential = await this.#mint(revision)
    }
    const { value, expiresAt } = this.#credential
    if (!await this.#current(revision, value)) throw new DeliveryError('stale')
    if (expiresAt <= Date.now()) throw new DeliveryError('expired')
    try {
      const response = await this.#send(SOURCE + path + suffix, {
        method: 'PUT', redirect: 'error', signal: AbortSignal.timeout(10000), body,
        headers: { authorization: 'Bearer ' + value, 'content-type': 'application/json' },
      })
      await response.body?.cancel().catch(() => undefined)
      if ([401, 403, 404].includes(response.status)) this.invalidate()
      return response.status
    } catch {
      throw new DeliveryError('network')
    }
  }
}
