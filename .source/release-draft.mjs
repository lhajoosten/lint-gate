import { sourceRelease } from '../release-provider/src/source/remote.ts'
import { verifyGeneratedTree } from '../release-provider/src/controller/cycle.ts'
import { requireSourceMainRule } from '../release-provider/src/source/job-context.ts'
import { sourceRefs, sourceCheckoutOrigin } from '../release-provider/src/source/lifecycle.ts'
import { preparePilotCommit, pushNewSourceProposal } from '../release-provider/src/source/proposal.ts'
import { requirePublishedSourceBoundary } from '../release-provider/src/source/self-consumer.ts'

const repository = 'lhajoosten/lint-gate'
const identity = '0a40afb9-4aa3-4528-b69b-c4baccd57af0'
const ref = 'refs/heads/release/next'
const list = '/pulls?state=open&head=release%2Fnext'

export function checkJob(env, source) {
  const forge = env.TSS_FORGE_URL
  if (!forge || forge !== env.DRAFT_FORGE || !/^https?:\/\/[a-z0-9.-]+(:\d+)?\/api\/v1\/?$/i.test(forge)
    || new URL(forge).hostname.replace(/\.$/, '') === 'source.tanstack.com'
    || env.TSS_REPO !== repository || !env.TANSTACK_SOURCE_JOB_ID
    || env.TANSTACK_SOURCE_SHA !== source || env.DRAFT_HEAD !== source
    || env.DRAFT_TRUST !== 'protected' || env.DRAFT_REF !== 'refs/heads/main'
    || env.DRAFT_EVENT !== 'manual' || !env.TSS_TOKEN || env.ROLLING_RELEASE_SOURCE_APP_SECRET
    || /^(tsi_|tsp_|tsk_|gfp_|gfa_)/.test(env.TSS_TOKEN)) throw Error('Expected the protected Source draft job')
  return forge.replace(/\/$/, '') + '/repos/' + repository
}

export function checkDraft(pr, plan, head, title) {
  if (!Number.isSafeInteger(pr.number) || pr.number < 1 || pr.state !== 'open' || pr.draft !== true
    || pr.author !== 'tanstack-source' || pr.headRepo !== repository || pr.base !== 'main'
    || pr.head !== 'release/next' || pr.baseSha !== plan.source || pr.headSha !== head
    || pr.title !== title || pr.body !== plan.review.markdown || pr.autoMerge) {
    throw Error('Existing release proposal does not match the reviewed draft')
  }
  return pr.number
}

async function native(url, path, body) {
  const response = await fetch(url + path, {
    method: body ? 'POST' : 'GET', redirect: 'error', signal: AbortSignal.timeout(10000),
    headers: { authorization: 'Bearer ' + process.env.TSS_TOKEN, 'content-type': 'application/json' },
    ...(body ? { body: JSON.stringify(body) } : {}),
  }).catch(() => { throw Error('Source job transport unavailable') })
  if (!response.ok) throw Error('Protected Source request failed, HTTP ' + response.status)
  return response.json()
}

async function openDraft(read) {
  const page = await read(list)
  if (!Array.isArray(page.items) || page.items.length > 1 || page.next !== null) throw Error('Ambiguous proposal history')
  if (!page.items.length) return null
  return read('/pulls/' + page.items[0].number)
}

export async function buildHead(root, plan, title) {
  const { source, files } = plan
  const { head } = await preparePilotCommit({ root, source, title, files, author: 'Rolling Release CI' })
  return head
}

export async function propose(root, plan, read) {
  const { source, review } = plan
  const url = checkJob(process.env, source)
  const project = await native(url, '')
  if (project.id !== identity || project.visibility !== 'public' || project.defaultBranch !== 'main') throw Error('Wrong draft target')
  await requireSourceMainRule({ read: path => native(url, path) })
  if (plan.kind !== 'release') return { kind: plan.kind, writes: false }
  if (review.provider !== 'source' || review.source !== source || review.repository !== repository
    || review.producer !== 'ad5099e0f71f23de9371bf17f9ff12fc6487536a' || !/^\d+\.\d+\.\d+$/.test(review.version)) throw Error('Invalid release record')
  const origin = await sourceCheckoutOrigin(root, repository)
  async function current() {
    if (await sourceCheckoutOrigin(root, repository) !== origin) throw Error('Checkout changed')
    const refs = await sourceRefs(root, { repository }, true, origin)
    if (refs.get('refs/heads/main') !== source) throw Error('Protected main moved')
    await requirePublishedSourceBoundary(root, source, refs, { release: async tag => sourceRelease(await read('/releases/tags/' + tag), tag) })
    return refs.get(ref)
  }
  const title = 'chore(release): prepare v' + review.version
  const before = await current()
  const existing = await openDraft(read)
  const head = await buildHead(root, plan, title)
  await verifyGeneratedTree(root, source, head, plan.files)
  if (before && before !== head) throw Error('Release branch differs from the verified plan')
  let number
  if (existing) {
    if (before !== head) throw Error('Missing matching branch')
    number = checkDraft(existing, plan, head, title)
  } else {
    if (await current() !== before) throw Error('Source refs changed')
    if (!before) await pushNewSourceProposal(root, head)
    if (await current() !== head || await openDraft(read)) throw Error('Release branch changed during draft creation')
    const saved = await native(url, '/pulls', { title, body: review.markdown, base: 'main', head: 'release/next', draft: true })
    number = saved.number
    if (!Number.isSafeInteger(number) || number < 1) throw Error('Missing Source pull request number')
  }
  const confirmed = await read('/pulls/' + number)
  if (checkDraft(confirmed, plan, head, title) !== number || await current() !== head) throw Error('Draft readback failed')
  return { number, draft: true, head, version: review.version, created: !existing }
}
