import test from 'node:test'
import assert from 'node:assert/strict'
import { prepareJob } from './service.ts'
import type { Job, JobScope } from './jobs.ts'

const scope: JobScope = { installation: 'install', repository: 'repo', fullName: 'owner/pilot',
  baseBranch: 'pilot/base', appId: 'app', workflow: 'lint-gate-feedback', job: 'notify' }
const head = 'a'.repeat(40)
const base = 'b'.repeat(40)
const candidate = 'c'.repeat(40)
const job: Job = { pull: 2, ref: 'refs/heads/pilot/topic', sha: head, run: 'run-id',
  job: scope.job, workflow: scope.workflow, trust: 'trusted', jti: 'nonce', exp: 1000 }
const repo = { id: scope.repository }
const pr = { number: 2, state: 'open', visibility: 'public', headRepo: scope.fullName, base: scope.baseBranch,
  head: 'pilot/topic', headSha: head, baseSha: base }
const run = { id: job.run, event: 'pull_request', ref: job.ref, status: 'running', trust: 'trusted',
  headSha: head, baseSha: base, pullNumber: 2, workflow: scope.workflow,
  workflowFile: '.source/workflows/lint-gate-feedback.ts',
  htmlUrl: 'https://source.tanstack.com/@owner/pilot/ci/run-id',
  jobs: [{ key: scope.job, status: 'running', reusedFrom: null }] }
const report = { format_version: 2, scoring_version: 1, mode: 'strict', files_scanned: 1,
  diagnostics: [], findings: [], comparison: { format_version: 1, status: 'complete',
    base_revision: base, candidate_revision: candidate, base_diagnostics: [], unchanged: 0, changes: [] } }

test('prepare uses independently read Source metadata and validates the isolated scanner report', async () => {
  const reads: string[] = []
  const routes = ['/api/v1/repos/owner/pilot', '/api/v1/repos/owner/pilot/pulls/2',
    '/api/v1/repos/owner/pilot/ci/runs/run-id']
  const records = [repo, pr, run]
  const read = async (path: string) => { reads.push(path); return records[routes.indexOf(path)] }
  const prepare = prepareJob(scope, read, async (actualBase, actualHead) => {
    assert.deepEqual([actualBase, actualHead], [base, head])
    return { candidate, report, code: 0 }
  })
  const prepared = await prepare(job)
  assert.deepEqual(reads, routes)
  assert.equal(prepared?.revision.candidate, candidate)
  assert.equal((await prepared?.rescan(prepared.revision))?.code, 0)

  const invalidReport = prepareJob(scope, read, async () => ({
    candidate, code: 0, report: { ...report, comparison: { ...report.comparison, base_revision: head } },
  }))
  await assert.rejects(invalidReport(job))
})

test('stale or mismatched live evidence cannot reach the scanner', async () => {
  const cases = [[{ id: 'other' }, pr, run], [repo, { ...pr, headRepo: 'fork/pilot' }, run],
    [repo, { ...pr, baseSha: head }, run], [repo, pr, { ...run, pullNumber: 5 }],
    [repo, pr, { ...run, status: 'completed' }], [repo, pr, { ...run, jobs: [] }],
    [repo, pr, { ...run, workflowFile: 'other.ts' }], [repo, pr, { ...run, trust: 'untrusted' }],
    [repo, pr, { ...run, jobs: [{ ...run.jobs[0], reusedFrom: 'old-attempt' }] }]]
  for (const [repository, pull, evidence] of cases) {
    const prepare = prepareJob(scope, async path => path.includes('/ci/') ? evidence :
      path.includes('/pulls/') ? pull : repository, async () => {
      assert.fail('mismatched evidence reached scanner')
    })
    assert.equal(await prepare(job), null)
  }
})
