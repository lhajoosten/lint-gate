import assert from 'node:assert/strict'
import test from 'node:test'
import { completionDecision } from './completion.ts'
import type { CiRunEvent } from './webhooks.ts'

const scope = { installation: '2ae85415-007b-4e0b-9842-fa38c6055f4a',
  repository: '45a6afda-de1b-4377-8f25-fc660d5663d3',
  fullName: 'lhajoosten/lint-gate-canary-1942a5b', baseBranch: 'main',
  appId: 'lint-gate-app', workflow: 'lint-gate-feedback', job: 'notify' }
const head = 'a'.repeat(40)
const base = 'b'.repeat(40)
const candidate = 'c'.repeat(40)
const runId = 'run-1'
const url = 'https://source.tanstack.com/@' + scope.fullName + '/ci/' + runId
const event: CiRunEvent = { action: 'completed', run: { id: runId, workflow: scope.workflow,
  workflowFile: '.source/workflows/lint-gate-feedback.ts', event: 'pull_request',
  ref: 'refs/heads/topic', headSha: head, pullNumber: 12, status: 'completed',
  conclusion: 'success', trust: 'trusted', htmlUrl: url } }
const repo = { id: scope.repository }
const pull = { number: 12, state: 'open', visibility: 'public', headRepo: scope.fullName,
  base: 'main', head: 'topic', headSha: head, baseSha: base }
const live = { id: runId, workflow: scope.workflow, workflowFile: event.run.workflowFile,
  event: 'pull_request', ref: event.run.ref, headSha: head, baseSha: base, pullNumber: 12,
  status: 'completed', conclusion: 'success', trust: 'trusted', htmlUrl: url,
  jobs: [{ key: 'notify', attempt: 3, status: 'completed', conclusion: 'success', reusedFrom: null }] }

test('completion binds exact live run, attempt, base, head, and successful target job', async () => {
  const read = async (path: string) => path.endsWith('/ci/runs/' + runId) ? live :
    path.endsWith('/pulls/12') ? pull : repo
  const decision = await completionDecision(scope, event, read, async (run, attempt, actualBase) => {
    assert.deepEqual([run, attempt, actualBase], [runId, 3, base])
    return { run, attempt, code: 0, candidate, markdown: 'Verified clean scan' }
  })
  assert.equal(decision?.state, 'success')
  assert.equal(decision?.revision.head, head)
  assert.equal(decision?.revision.candidate, candidate)
  assert.equal(decision?.attempt, 3)
  assert.match(decision?.comment ?? '', /attempt 3/)
  for (const changed of [
    { ...live, headSha: base },
    { ...live, trust: 'untrusted' },
  ]) {
    const invalidRead = async (path: string) => path.endsWith('/ci/runs/' + runId) ? changed :
      path.endsWith('/pulls/12') ? pull : repo
    assert.equal(await completionDecision(scope, event, invalidRead, async () => null), null)
  }
  const failedJob = { ...live, jobs: [{ key: 'notify', attempt: 3, status: 'completed', conclusion: 'failure' }] }
  const failedRead = async (path: string) => path.endsWith('/ci/runs/' + runId) ? failedJob :
    path.endsWith('/pulls/12') ? pull : repo
  const failed = await completionDecision(scope, event, failedRead, async () => assert.fail('Failed jobs must not scan'))
  assert.equal(failed?.state, 'failure')
  assert.equal(failed?.result, null)
  const retry = { ...live, jobs: [{ key: 'notify', attempt: 4, status: 'completed', conclusion: 'success', reusedFrom: null }] }
  const retryRead = async (path: string) => path.endsWith('/ci/runs/' + runId) ? retry :
    path.endsWith('/pulls/12') ? pull : repo
  const oldAttempt = await completionDecision(scope, event, retryRead, async () =>
    ({ run: runId, attempt: 3, code: 0, candidate, markdown: 'old attempt' }))
  assert.equal(oldAttempt?.state, 'failure')
  assert.equal(oldAttempt?.result, null)
})

test('a canceled before-start run becomes failure with one stable run-comment marker', async () => {
  const canceled: CiRunEvent = { action: 'completed', run: { ...event.run, status: 'cancelled',
    conclusion: 'cancelled' } }
  const canceledRun = { ...live, status: 'cancelled', conclusion: 'cancelled', jobs: [] }
  const read = async (path: string) => path.endsWith('/ci/runs/' + runId) ? canceledRun :
    path.endsWith('/pulls/12') ? pull : repo
  const decision = await completionDecision(scope, canceled, read, async () => null)
  assert.equal(decision?.state, 'failure')
  assert.equal(decision?.attempt, null)
  assert.equal(decision?.result, null)
  assert.ok(decision?.comment.includes('<!-- lint-gate:source-run:run-1 -->'))
  assert.match(decision?.comment ?? '', /attempt not started/)
})
