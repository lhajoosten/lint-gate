import test from 'node:test'
import assert from 'node:assert/strict'
import { SourceControl, visibleRepositories } from './api.ts'
import { readComparison, verifyParent } from './watch-pulls.ts'

const name = 'lhajoosten/rolling-release'
const scope = { installation: '2ae85415-007b-4e0b-9842-fa38c6055f4a',
  repository: visibleRepositories[name], baseBranch: 'main', fullName: name }
const base = 'a'.repeat(40)
const head = 'b'.repeat(40)
const pull = { number: 350, base: 'main', head: 'release/next', visibility: 'public',
  baseSha: base, headSha: head, state: 'open', headRepo: name }

test('only the exact enrolled consumer identities can publish visible checks', () => {
  const create = (config: typeof scope) => new SourceControl(config, 'tsk_fixture', fetch, undefined,
    { allowed: config, publishAdvisory: true, visibleCheck: true })
  assert.doesNotThrow(() => create(scope))
  assert.doesNotThrow(() => create({ ...scope, fullName: 'lhajoosten/upkeep-bot',
    repository: visibleRepositories['lhajoosten/upkeep-bot'] }))
  for (const wrong of [{ repository: visibleRepositories['lhajoosten/upkeep-bot'] },
    { fullName: 'lhajoosten/other' }, { baseBranch: 'topic' }, { installation: 'wrong' }]) {
    assert.throws(() => create({ ...scope, ...wrong }), /binding/)
  }
})

test('binds the current exact public same-repo comparison and requires the sole current parent', () => {
  assert.deepEqual(readComparison(pull, name, 350), { base, head, headRef: 'refs/heads/release/next' })
  for (const wrong of [{ state: 'closed' }, { headRepo: 'other/fork' }, { number: 351 },
    { visibility: 'private' }, { base: 'other' }, { baseSha: head }, { headSha: 'main' },
    { head: '--ref' + ' refs/heads/main' }]) {
    assert.throws(() => readComparison({ ...pull, ...wrong }, name, 350), /Ineligible/)
  }
  assert.ok(verifyParent(head + ' ' + base + '\n', base, head))
  assert.equal(verifyParent(head + ' ' + base + ' ' + 'c'.repeat(40), base, head), false)
  assert.equal(verifyParent(head + ' ' + 'c'.repeat(40), base, head), false)
})
