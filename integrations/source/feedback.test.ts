import test from 'node:test'
import assert from 'node:assert/strict'
import { render, scan, type Revision } from './feedback.ts'
import { DeliveryError, Publisher, type Binding, type PublicationRevision } from './publisher.ts'

const revision: PublicationRevision = {
  headRef: 'refs/heads/topic',
  installation: 'i1', repository: 'r1', pr: 7, base: 'a'.repeat(40), head: 'b'.repeat(40),
  candidate: 'c'.repeat(40), job: 'job1', evidence: 'https://source.tanstack.com/@owner/repo/runs/1',
}
const scanner = { executable: '/nonexistent/lint-gate', sha256: '0'.repeat(64), repository: '/nonexistent/repo' }
const rescan = async (revision: Revision) => scan(scanner, revision)
const item = { rule: 'cyclomatic-complexity', status: 'reported', severity: 'error',
  path: 'a`\n![x](https://bad)/@everyone.ts', range: { start: { line: 4, column: 1 } } }
const report = { format_version: 2, scoring_version: 1, mode: 'report-only', files_scanned: 1,
  diagnostics: [], findings: [item], comparison: { format_version: 1, status: 'complete',
    base_revision: revision.base, candidate_revision: revision.candidate, base_diagnostics: [],
    unchanged: 0, changes: [{ category: 'new', rule: item.rule, current: item }] } }

test('report-only findings retain safe coordinates and change classes', () => {
  const result = render(report, 0, revision)
  assert.match(result.markdown, /introduced 1/)
  assert.match(result.markdown, /cyclomatic-complexity/)
  assert.match(result.markdown, /\.ts:4:1/)
  assert.doesNotMatch(result.markdown, /!\[|@everyone|https:\/\/bad/)
  assert.equal(result.code, 0)
})

test('incomplete or inconsistent evidence cannot become success', () => {
  for (const bad of [null, {}, { ...report, diagnostics: [{}] }, { ...report, findings: [{}] },
    { ...report, comparison: { ...report.comparison, status: 'unavailable' } },
    { ...report, comparison: { ...report.comparison, base_revision: revision.head } },
    { ...report, findings: [{ ...item, status: 'blocking' }] }]) {
    assert.throws(() => render(bad, 0, revision))
  }
  assert.throws(() => render(report, 1, revision))
  assert.equal(scan(scanner, revision).code, 2)
})

function control() {
  return {
    mint: async (binding: Binding) => ({ ...binding, value: 'private-token', expiresAt: Date.now() + 120000 }),
    current: async (): Promise<PublicationRevision | null> => revision,
    cardPath: () => '/api/v1/repos/test/repo/pulls/7/app-card',
    section: (markdown: string) => ({ markdown }),
    status: (sha: string, state: string) => ({ sha, state }),
  }
}

function makePublisher(binding: Binding, fixture: ReturnType<typeof control>, send: typeof fetch) {
  let ready = false
  return new Publisher(binding, {
    invalidate() { ready = false },
    async write(r, update) {
      if (!ready) {
        await fixture.mint(binding)
        ready = true
      }
      const current = await fixture.current()
      if (!current || current.head !== r.head || current.job !== r.job) throw new DeliveryError('stale')
      const section = update.kind === 'section'
      const payload = section ? fixture.section(update.markdown) : fixture.status(r.head, update.state)
      const url = 'https://source.tanstack.com' + fixture.cardPath() + (section ? '/sections/lint-gate' : '/status')
      return (await send(url, { method: 'PUT', redirect: 'error', body: JSON.stringify(payload) })).status
    },
  })
}

test('closed, outdated and cross-installation jobs cause no mutation', async () => {
  let writes = 0
  const send = async () => { writes++; return new Response(null, { status: 204 }) }
  for (const current of [null, { ...revision, head: 'd'.repeat(40) }, { ...revision, job: 'newer' }]) {
    const publisher = makePublisher(revision, { ...control(), current: async () => current }, send)
    await assert.rejects(publisher.publish(revision, rescan), /stale/)
  }
  const publisher = makePublisher(revision, control(), send)
  await assert.rejects(publisher.publish({ ...revision, installation: 'i2' }, rescan), /binding/)
  await assert.rejects(publisher.publish({ ...revision, repository: 'r2' }, rescan), /binding/)
  assert.equal(writes, 0)
})

test('refresh once on 401 and never publish success for an unavailable scanner', async () => {
  let issued = 0
  const writes: string[] = []
  const publisher = makePublisher(revision, { ...control(), mint: async (binding: Binding) => ({ ...binding,
    value: `token${++issued}`, expiresAt: Date.now() + 120000 }) }, async (url, init) => {
    assert.equal(init?.method, 'PUT')
    assert.equal(init?.redirect, 'error')
    writes.push(`${url} ${init?.body}`)
    return new Response(null, { status: writes.length === 1 ? 401 : 204 })
  })
  await publisher.publish(revision, rescan)
  assert.equal(issued, 2)
  assert.equal(writes.length, 4)
  assert.equal(writes[0], writes[1])
  assert.match(writes[2], /sections\/lint-gate/)
  assert.match(writes[3], /failure/)
  assert.ok(writes[3].includes(revision.head))
  assert.ok(writes.every(write => !write.includes('success')))
})

test('403 stops immediately without exposing credentials or response body', async () => {
  let writes = 0
  const publisher = makePublisher(revision, control(), async () => {
    writes++
    return new Response('private-token', { status: 403 })
  })
  await assert.rejects(publisher.publish(revision, rescan), { message: 'denied' })
  assert.equal(writes, 1)
})

test('revision changes between pending and section prevent subsequent writes', async () => {
  let writes = 0
  const publisher = makePublisher(revision, { ...control(), current: async () => writes ? null : revision },
    async () => { writes++; return new Response(null, { status: 204 }) })
  await assert.rejects(publisher.publish(revision, rescan), /stale/)
  assert.equal(writes, 1)
})

test('rate limit and server failure retry one payload and recheck current evidence', async () => {
  const bodies: (BodyInit | null | undefined)[] = []
  let reads = 0
  const publisher = makePublisher(revision, { ...control(), current: async () => { reads++; return revision } },
    async (_url, init) => {
      bodies.push(init?.body)
      const status = [429, 503, 204, 204, 204][bodies.length - 1]
      return new Response(null, { status })
    })
  await publisher.publish(revision, rescan)
  assert.equal(reads, 5)
  assert.deepEqual(bodies.slice(0, 3), [bodies[0], bodies[0], bodies[0]])
})

test('repeated unauthorized responses stop and remint only once', async () => {
  let mints = 0
  let writes = 0
  const helper = control()
  const publisher = makePublisher(revision, { ...helper, mint: async (binding: Binding) => {
    mints++
    return helper.mint(binding)
  } }, async () => {
    writes++
    return new Response(null, { status: 401 })
  })
  await assert.rejects(publisher.publish(revision, rescan), /denied/)
  assert.equal(mints, 2)
  assert.equal(writes, 2)
})

test('thrown and invalid scan outcomes publish a redacted failure for the current head', async () => {
  const badResults = [
    async () => { throw new Error('private scan details') },
    async () => ({ code: 0, markdown: {} } as never),
    async () => ({ code: 3, markdown: 'private scan details' } as never),
    async () => ({ code: 2 as const, markdown: 'private scan details' }),
  ]
  for (const badResult of badResults) {
    const writes: string[] = []
    const publisher = makePublisher(revision, control(), async (_url, init) => {
      writes.push(String(init?.body))
      return new Response(null, { status: 204 })
    })
    await publisher.publish(revision, badResult)
    assert.deepEqual(JSON.parse(writes[0]), { sha: revision.head, state: 'pending' })
    assert.match(JSON.parse(writes[1]).markdown, /Analysis unavailable/)
    assert.deepEqual(JSON.parse(writes[2]), { sha: revision.head, state: 'failure' })
    assert.equal(writes.length, 3)
    assert.doesNotMatch(writes.join(' '), /private scan details|success/)
  }
})

test('a rescan that becomes stale before throwing publishes neither a section nor failure', async () => {
  let current = true
  const writes: object[] = []
  const publisher = makePublisher(revision, { ...control(), current: async () => current ? revision : null },
    async (_url, init) => {
      writes.push(JSON.parse(String(init?.body)))
      return new Response(null, { status: 204 })
    })
  await assert.rejects(publisher.publish(revision, async () => {
    current = false
    throw new Error('private scan details')
  }), { message: 'stale' })
  assert.deepEqual(writes, [{ sha: revision.head, state: 'pending' }])
})
