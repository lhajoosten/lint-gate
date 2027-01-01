import type { PublicationRevision, State } from './publisher.ts'
import type { JobScope } from './jobs.ts'
import type { CiRunEvent } from './webhooks.ts'

export type StagedResult = Readonly<{ run: string; attempt: number; code: 0 | 1 | 2; candidate: string; markdown: string }>
export type CompletionDecision = Readonly<{ revision: PublicationRevision; run: string; attempt: number | null; state: State; comment: string; result: StagedResult | null }>
export type SourceRead = (path: string) => Promise<Record<string, unknown>>

const oid = /^[a-f0-9]{40}$/
const runUrl = (fullName: string, run: string) => 'https://source.tanstack.com/@' + fullName + '/ci/' + run

export async function completionDecision(
  scope: JobScope,
  event: CiRunEvent,
  read: SourceRead,
  staged: (run: string, attempt: number, base: string) => Promise<StagedResult | null>,
): Promise<CompletionDecision | null> {
  const { run } = event
  const route = '/api/v1/repos/' + scope.fullName
  const [repo, pull, live] = await Promise.all([
    read(route), read(route + '/pulls/' + run.pullNumber), read(route + '/ci/runs/' + run.id),
  ])
  if (repo.id !== scope.repository || pull.number !== run.pullNumber || pull.state !== 'open' ||
      pull.visibility !== 'public' || pull.headRepo !== scope.fullName || pull.base !== scope.baseBranch ||
      pull.headSha !== run.headSha || pull.head !== run.ref.slice('refs/heads/'.length) ||
      live.id !== run.id || live.workflow !== scope.workflow || live.workflowFile !== run.workflowFile ||
      live.event !== 'pull_request' || live.ref !== run.ref || live.headSha !== run.headSha ||
      live.pullNumber !== run.pullNumber || live.trust !== run.trust || live.status !== run.status ||
      live.conclusion !== run.conclusion || live.htmlUrl !== runUrl(scope.fullName, run.id) ||
      typeof live.baseSha !== 'string' || !oid.test(live.baseSha) || pull.baseSha !== live.baseSha ||
      !Array.isArray(live.jobs)) return null

  const jobs = live.jobs.filter((job: any) => job?.key === scope.job)
  if (jobs.length > 1) return null
  const attempt = jobs.length === 1 ? jobs[0].attempt : null
  if (jobs.length === 1 && (typeof attempt !== 'number' || !Number.isSafeInteger(attempt) || attempt < 1)) return null
  const jobPassed = run.status === 'completed' && run.conclusion === 'success' && jobs.length === 1 &&
    jobs[0].status === 'completed' && jobs[0].conclusion === 'success' && jobs[0].reusedFrom == null
  const scan = jobPassed && attempt !== null ? await staged(run.id, attempt, live.baseSha) : null
  const result = scan && scan.run === run.id && scan.attempt === attempt && oid.test(scan.candidate) ? scan : null
  const passed = result?.code === 0
  const revision: PublicationRevision = Object.freeze({ installation: scope.installation,
    repository: scope.repository, pr: run.pullNumber, base: live.baseSha,
    head: run.headSha, candidate: result && oid.test(result.candidate) ? result.candidate : live.baseSha,
    job: run.id, evidence: runUrl(scope.fullName, run.id), headRef: run.ref })
  const state: State = passed ? 'success' : 'failure'
  const marker = '<!-- lint-gate:source-run:' + run.id + ' -->'
  const comment = marker + '\nLint Gate ' + state + ' — run ' + run.id + ', attempt ' +
    (attempt === null ? 'not started' : attempt) +
    ', head ' + run.headSha + '.\n' + runUrl(scope.fullName, run.id) +
    (result?.markdown ? '\n\n' + result.markdown : '')
  return Object.freeze({ revision, run: run.id, attempt, state, comment, result })
}
