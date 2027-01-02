import { execFile } from 'node:child_process'
import { createHmac } from 'node:crypto'
import { promisify } from 'node:util'
import { DeliveryError, type AdvisoryUpdate, type Binding, type ControlPlane, type PublicationRevision } from './publisher.ts'

import { validateRevision } from './feedback.ts'

export const SOURCE = 'https://source.tanstack.com'
const visibleInstall = '2ae85415-007b-4e0b-9842-fa38c6055f4a'
export const visibleRepositories = Object.freeze({
  'lhajoosten/lint-gate-canary-1942a5b': '45a6afda-de1b-4377-8f25-fc660d5663d3',
  'lhajoosten/rolling-release': 'd980dbb9-ab0a-4bab-a390-280d782b5072',
  'lhajoosten/upkeep-bot': '03ca10fc-3610-4ac7-8a2c-165105913f5a',
})
const minimalActions = ['contents:read', 'pulls:read', 'surfaces:write']
const pilotActions = [...minimalActions, 'contents:write', 'pulls:create']
const visibleActions = [...pilotActions, 'jobs:read', 'issues:comment']
type Credential = Readonly<{ value: string; expiresAt: number }>
type DisposablePilot = Readonly<{
  allowed: Binding & Readonly<{ fullName: string }>
  publishAdvisory: boolean
  pickedRepositories?: readonly string[]
  visibleCheck?: boolean
  // Optional operator-side read for the canary. It receives no App credentials or write capability.
  readTimeline?: (pr: number, cursor?: string) => Promise<Record<string, unknown>>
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
    if (pilot?.visibleCheck && (!pilot.publishAdvisory ||
        config.installation !== visibleInstall || config.baseBranch !== 'main' ||
        visibleRepositories[config.fullName as keyof typeof visibleRepositories] !== config.repository)) throw new DeliveryError('binding')
    // A picked installation may serve several repositories. Each process
    // remains bound to one target, even when the token covers the whole set.
    const picked = pilot?.pickedRepositories === undefined ? [config.fullName] : pilot.pickedRepositories
    const owner = config.fullName.split('/')[0] + '/'
    if (!Array.isArray(picked) || picked.length > 500 || !picked.includes(config.fullName) ||
        picked.some(repo => typeof repo !== 'string' || !name.test(repo) || !repo.startsWith(owner)) ||
        new Set(picked.map(repo => repo.toLowerCase())).size !== picked.length) throw new DeliveryError('binding')
    this.#picked = Object.freeze([...picked])
    this.#pilot = pilot && Object.freeze({ allowed: Object.freeze({ ...pilot.allowed }),
      publishAdvisory: pilot.publishAdvisory, visibleCheck: pilot.visibleCheck, readTimeline: pilot.readTimeline })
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
    const actions = this.#pilot?.visibleCheck ? visibleActions : this.#pilot ? pilotActions : minimalActions
    const repos = result.repos
    const exactPicked = Array.isArray(repos) && repos.length === this.#picked.length &&
      this.#picked.every(repo => repos.includes(repo))
    const approvedAccountInstall = this.#pilot?.visibleCheck === true && repos === 'all'
    if ((!exactPicked && !approvedAccountInstall) ||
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
    if (update?.kind === 'status') {
      if (!Number.isSafeInteger(revision.pr) || revision.pr < 1 ||
        ![revision.installation, revision.repository, revision.job].every(v => id.test(v)) ||
        ![revision.base, revision.head].every(v => /^[a-f0-9]{40}$/.test(v)) ||
        !/^https:\/\/source\.tanstack\.com\/[A-Za-z0-9@_./-]+$/.test(revision.evidence)) {
        throw new DeliveryError('request')
      }
    } else validateRevision(revision)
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

  async comment(revision: PublicationRevision, run: string, attempt: number | null, body: string): Promise<void> {
    if (!this.#pilot?.visibleCheck || !this.#pilot.publishAdvisory ||
        !id.test(run) || revision.job !== run ||
        (attempt !== null && (!Number.isSafeInteger(attempt) || attempt < 1)) ||
        Buffer.byteLength(body) > 65536) throw new DeliveryError('denied')
    revision = Object.freeze({ ...revision })
    if (!Number.isSafeInteger(revision.pr) || revision.pr < 1 ||
        ![revision.installation, revision.repository, revision.job].every(v => id.test(v)) ||
        ![revision.base, revision.head].every(v => /^[a-f0-9]{40}$/.test(v)) ||
        !/^https:\/\/source\.tanstack\.com\/[A-Za-z0-9@_./-]+$/.test(revision.evidence)) {
      throw new DeliveryError('request')
    }
    const marker = '<!-- lint-gate:source-run:' +
      createHmac('sha256', this.#appSecret).update(this.config.repository + ':' + revision.pr + ':' + run).digest('hex') +
      ' -->'
    const suppliedMarker = '<!-- lint-gate:source-run:' + run + ' -->'
    if (!body.includes(suppliedMarker) || body.includes(marker)) throw new DeliveryError('request')
    body = body.replace(suppliedMarker, marker)
    if (!this.#credential || this.#credential.expiresAt <= Date.now() + 60000) {
      this.invalidate()
      this.#credential = await this.#mint(revision)
    }
    const { value, expiresAt } = this.#credential
    if (!await this.#current(revision, value)) throw new DeliveryError('stale')
    if (expiresAt <= Date.now()) throw new DeliveryError('expired')
    const path = this.path(revision) + '/issues/' + revision.pr
    const matches: Array<{ id: number; comment: string }> = []
    let cursor: string | undefined
    for (let page = 0; page < 20; page++) {
      const issue = this.#pilot.readTimeline
        ? await this.#pilot.readTimeline(revision.pr, cursor)
        : await sourceJson(path + (cursor ? '?cursor=' + encodeURIComponent(cursor) : ''), this.#send, {
          cache: 'no-store', headers: { authorization: 'Bearer ' + value },
        })
      if (!Array.isArray(issue.timeline)) throw new DeliveryError('request')
      matches.push(...issue.timeline.filter((entry: any) =>
        entry?.author === 'lint-gate[app]' && typeof entry.comment === 'string' && entry.comment.includes(marker)))
      if (typeof issue.next !== 'string' || !issue.next) { cursor = undefined; break }
      cursor = issue.next
    }
    if (cursor) throw new DeliveryError('request')
    if (matches.length > 1) throw new DeliveryError('stale')
    const target = matches[0]
    if (target && target.comment === body) return
    const commentPath = target ? this.path(revision) + '/issues/comments/' + target.id :
      this.path(revision) + '/issues/' + revision.pr + '/comments'
    if (target && (!Number.isSafeInteger(target.id) || target.id < 1)) throw new DeliveryError('request')
    if (!await this.#current(revision, value)) throw new DeliveryError('stale')
    await sourceJson(commentPath, this.#send, {
      method: target ? 'PATCH' : 'POST', body: JSON.stringify({ body }),
      headers: { authorization: 'Bearer ' + value, 'content-type': 'application/json' },
    })
  }

  async read(path: string): Promise<Record<string, unknown>> {
    const prefix = '/api/v1/repos/' + this.config.fullName
    if ((path !== prefix && !path.startsWith(prefix + '/')) || path.includes('..') ||
        path.includes('?') || path.includes('#') || path.includes('%')) throw new DeliveryError('binding')
    if (!this.#pilot?.visibleCheck) throw new DeliveryError('denied')
    if (!this.#credential || this.#credential.expiresAt <= Date.now() + 60000) {
      this.invalidate()
      this.#credential = await this.#mint(this.config)
    }
    try {
      return await sourceJson(path, this.#send, {
        cache: 'no-store', headers: { authorization: 'Bearer ' + this.#credential.value },
      })
    } catch (error) {
      if (error instanceof DeliveryError && ['unauthorized', 'denied'].includes(error.message)) this.invalidate()
      throw error
    }
  }
}
