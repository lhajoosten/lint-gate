import { execFileSync } from 'node:child_process'
import { dirname, isAbsolute } from 'node:path'

export type Revision = Readonly<{ pull: number; head: string; base: string; ref: string; attempt: number }>
export type Run = Revision &
  Readonly<{
    provider: 'azure' | 'source' | 'github'
    repository: string
    run: string
    tested: string
    iteration?: number
    url: string
  }>
export type Terminal = 'passed' | 'failed' | 'cancelled' | 'superseded' | 'incomplete'
export type Comment = Readonly<{ id: number; body: string }>
export type Write = Readonly<{ action: 'create'; body: string } | { action: 'replace'; id: number; body: string }>
export type Reader = (path: string) => Promise<unknown>
type Evidence = Readonly<{ verifiedFor: Run; exit: number; report: unknown }>
export type Reporter = Readonly<{
  binary: string
  // The host obtains the exit and evidence from its own pinned scan, never PR data.
  scan: (run: Run) => Promise<Evidence>
}>
export type Adapter = Readonly<{
  run: Run
  preserveSuperseded?: boolean
  observe: () => Promise<Terminal>
  owned: () => Promise<Comment[]>
  write: (change: Write) => Promise<void>
}>

export function requireFact(ok: unknown): asserts ok {
  if (!ok) throw new Error('Unverified discussion input')
}
export function positive(n: unknown): n is number {
  return typeof n === 'number' && Number.isSafeInteger(n) && n > 0
}
export function record(x: unknown): Record<string, unknown> {
  requireFact(x && typeof x === 'object' && !Array.isArray(x))
  return x as Record<string, unknown>
}
export function rows(x: unknown): Record<string, unknown>[] {
  requireFact(Array.isArray(x))
  return x.map(record)
}
export function revision(r: Revision) {
  requireFact(
    positive(r.pull) &&
      positive(r.attempt) &&
      r.head !== r.base &&
      [r.head, r.base].every((x) => /^[0-9a-f]{40}$/.test(x)) &&
      /^refs\/heads\/[A-Za-z0-9._/-]{1,250}$/.test(r.ref),
  )
}

function safe(x: unknown) {
  requireFact(typeof x === 'string' && x.trim())
  return x.replace(/[^\p{L}\p{N} ._/:,()=+-]/gu, ' ').slice(0, 240)
}

function finding(f: Record<string, unknown>) {
  const loc = record(record(f.range).start)
  requireFact(positive(loc.line) && positive(loc.column))
  const detail =
    positive(f.score) && Number.isSafeInteger(f.limit) ? ' (' + f.score + ' against limit ' + f.limit + ')' : ''
  return '- `' + safe(f.path) + ':' + loc.line + ':' + loc.column + '` ' + safe(f.rule) + detail
}

function details(run: Run, state: Terminal, evidence: Evidence) {
  const bound = evidence.verifiedFor
  requireFact(
    bound.provider === run.provider &&
      bound.repository === run.repository &&
      bound.pull === run.pull &&
      bound.run === run.run &&
      bound.attempt === run.attempt &&
      bound.iteration === run.iteration &&
      bound.ref === run.ref &&
      bound.head === run.head &&
      bound.base === run.base &&
      bound.tested === run.tested,
  )
  const r = record(evidence.report)
  const gate = record(r.gate)
  const coverage = record(gate.coverage)
  const findings = rows(r.findings)
  const exit = evidence.exit
  requireFact(
    [0, 1, 2].includes(exit) &&
      exit === r.exit &&
      (exit === 0) === (state === 'passed') &&
      r.head === run.head &&
      r.base === run.base &&
      coverage.candidate === run.head &&
      coverage.base === run.base &&
      gate.status === ['passed', 'blocking', 'incomplete'][exit] &&
      Array.isArray(coverage.errors),
  )
  const errors = coverage.errors.map(safe)
  const lines = findings.map(finding)
  requireFact(
    findings.every(
      (f) => typeof f.status === 'string' && ['reported', 'blocking', 'baselined'].includes(f.status),
    ) &&
      typeof r.scan === 'number' &&
      [0, 1, 2].includes(r.scan) &&
      gate.source === ['passed', 'blocking', 'incomplete'][r.scan],
  )
  const blocked = findings.some((f) => f.status === 'blocking')
  const badCoverage = coverage.status === 'blocking'
  if (exit !== 2) {
    const { minimum, total, covered } = coverage
    requireFact(
      typeof minimum === 'number' &&
        minimum >= 0 &&
        minimum <= 100 &&
        typeof total === 'number' &&
        Number.isSafeInteger(total) &&
        total >= 0 &&
        typeof covered === 'number' &&
        Number.isSafeInteger(covered) &&
        covered >= 0 &&
        covered <= total &&
        badCoverage === covered * 100 < total * minimum,
    )
    requireFact(
      !errors.length &&
        r.scan === Number(blocked) &&
        (badCoverage || coverage.status === (total === 0 ? 'not_applicable' : 'passed')) &&
        exit === Number(blocked || badCoverage),
    )
  }
  return [
    'Exit ' + exit + ' · Findings ' + findings.length + ' · Evidence errors ' + errors.length,
    ...lines.slice(0, 5),
    ...errors.slice(0, 3).map((e) => '- `' + e + '`'),
    [
      'No action required for this scan.',
      'Fix the blocking findings or missing coverage and rerun.',
      'Restore valid evidence for this exact commit and rerun.',
    ][exit],
  ]
}

function summary(run: Run, state: Terminal, evidence?: Evidence) {
  let lines = ['No approval. Check validation for the latest revision.']
  if (state === 'passed' || state === 'failed' || state === 'incomplete') {
    try {
      requireFact(evidence && state !== 'incomplete')
      lines = details(run, state, evidence)
      if (evidence.exit === 2) state = 'incomplete'
    } catch {
      state = 'incomplete'
      lines = ['No consistent verified result. Check the run log and restore evidence before rerunning.']
    }
  }
  return [
    '**Lint Gate · ' +
      state.toUpperCase() +
      '** · [Run ' +
      run.run +
      '](' +
      run.url +
      ') · attempt ' +
      run.attempt,
    'PR #' + run.pull + (run.iteration ? ' · iteration ' + run.iteration : '') + ' · head `' + run.head + '`',
    'Base `' + run.base + '` · ' + (state === 'cancelled' ? 'comparison' : 'tested') + ' `' + run.tested + '`',
    ...lines,
    'This result covers only this revision. Required provider checks decide merge eligibility.',
  ].join('\n\n')
}

function plan(binary: string, run: Run, comments: Comment[], text: string) {
  const { provider, run: id, attempt, head, base, tested, iteration } = run
  const owned = comments.map((c) => {
    requireFact(positive(c.id) && typeof c.body === 'string')
    return [c.id, c.body]
  })
  const input = JSON.stringify({ provider, run: id, attempt, head, base, tested, iteration, owned, summary: text })
  requireFact(isAbsolute(binary) && Buffer.byteLength(input) <= 8 * 1024 * 1024)
  return JSON.parse(
    execFileSync(binary, ['discussion-plan'], {
      input,
      encoding: 'utf8',
      cwd: dirname(binary),
      env: {},
      maxBuffer: 65536,
      timeout: 5000,
      stdio: 'pipe',
    }),
  ) as Write | { action: 'unchanged' }
}

// One serialized, protected writer per repository/PR. Each retry reads first.
export async function deliver(adapter: Adapter, host: Reporter) {
  const { run } = adapter
  const initial = await adapter.observe()
  const evidence =
    initial === 'passed' || initial === 'failed' ? await host.scan(run).catch(() => undefined) : undefined
  for (let pass = 0; pass < 2; pass++) {
    const comments = await adapter.owned()
    const state = await adapter.observe()
    requireFact(state === initial || state === 'cancelled' || state === 'superseded')
    const text = summary(run, state, evidence)
    const change = plan(host.binary, run, comments, text)
    // A reconnect may first observe an already superseded run. Preserve its
    // previously recorded result after the planner verifies the owned marker.
    if (adapter.preserveSuperseded && initial === 'superseded' && change.action === 'replace') return
    if (change.action !== 'unchanged') {
      await adapter.write(change)
      const after = await adapter.owned()
      requireFact(
        after.filter((c) => c.body === change.body).length === 1 &&
          plan(host.binary, run, after, text).action === 'unchanged',
      )
    }
    if ((await adapter.observe()) === state) return
  }
  throw new Error('Run changed during delivery')
}
