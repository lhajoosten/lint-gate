// Protected worker only. No endpoint accepts a candidate-supplied report.
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'

export type Revision = Readonly<{
  installation: string
  repository: string
  pr: number
  base: string
  head: string
  candidate: string
  job: string
  evidence: string
}>

export type Scanner = Readonly<{ executable: string; sha256: string; repository: string }>
export type Outcome = Readonly<{ code: 0 | 1 | 2; markdown: string }>

type ObjectValue = Record<string, unknown>
function object(value: unknown): ObjectValue {
  if (!value || typeof value !== 'object' || Array.isArray(value)) throw new Error('invalid object')
  return value as ObjectValue
}
function list(value: unknown): unknown[] {
  if (!Array.isArray(value)) throw new Error('invalid list')
  return value
}
function integer(value: unknown): number {
  if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 0) throw new Error('invalid count')
  return value
}
function text(value: unknown): string {
  if (typeof value !== 'string' || !value) throw new Error('missing text')
  return value
}
function safe(value: unknown): string {
  return Array.from(text(value)).slice(0, 180).map(c => /^[a-zA-Z0-9._/-]$/.test(c)
    ? c : `%${c.codePointAt(0)!.toString(16).toUpperCase().padStart(2, '0')}`).join('')
}
function location(value: unknown): string {
  const item = object(value)
  const start = object(object(item.range).start)
  const line = integer(start.line)
  const column = integer(start.column)
  if (!line || !column) throw new Error('invalid coordinate')
  return `${safe(item.path)}:${line}:${column}`
}
function positions(item: ObjectValue): string {
  if (item.rule !== 'source-duplication') return location(item)
  const pair = list(item.occurrences)
  if (pair.length !== 2) throw new Error('invalid occurrences')
  return pair.map(location).join(' and ')
}

export function validateRevision(r: Revision): void {
  if (!Number.isSafeInteger(r.pr) || r.pr < 1 ||
      ![r.installation, r.repository, r.job].every(v => /^[A-Za-z0-9_-]{1,128}$/.test(v)) ||
      ![r.base, r.head, r.candidate].every(v => /^[a-f0-9]{40}$/.test(v)) ||
      new Set([r.base, r.head, r.candidate]).size !== 3 ||
      !/^https:\/\/source\.tanstack\.com\/[A-Za-z0-9@_./-]+$/.test(r.evidence)) {
    throw new Error('invalid trusted revision')
  }
}

export function render(raw: unknown, code: number, r: Revision): Outcome {
  validateRevision(r)
  const report = object(raw)
  const comparison = object(report.comparison)
  const mode = text(report.mode)
  const reportVersion = integer(report.format_version)
  const comparisonVersion = integer(comparison.format_version)
  const supported = ([2, 3].includes(reportVersion) && [1, 2].includes(comparisonVersion)) ||
    (reportVersion === 4 && comparisonVersion === 3)
  if (!supported || !integer(report.scoring_version) ||
      !['strict', 'baseline', 'report-only'].includes(mode) ||
      comparison.status !== 'complete' ||
      comparison.base_revision !== r.base || comparison.candidate_revision !== r.candidate ||
      list(report.diagnostics).length || list(comparison.base_diagnostics).length) {
    throw new Error('incomplete comparison')
  }
  const counts = new Map([['blocking', 0], ['reported', 0], ['baselined', 0]])
  const samples: string[] = []
  for (const value of list(report.findings)) {
    const item = object(value)
    const status = text(item.status)
    const count = counts.get(status)
    if (count === undefined || (status === 'blocking' && mode === 'report-only') ||
        (status === 'baselined' && mode !== 'baseline') ||
        !['warn', 'error'].includes(text(item.severity)) ||
        (item.severity === 'warn' && status !== 'reported')) throw new Error('invalid disposition')
    counts.set(status, count + 1)
    const where = positions(item)
    const rule = safe(item.rule)
    if (samples.length < 8) samples.push(`- ${status} · \`${rule}\` · \`${where}\``)
  }
  const expected = counts.get('blocking') ? 1 : 0
  if (code !== expected) throw new Error('scanner outcome mismatch')
  const groups = new Map<string, number>(['new', 'worsened', 'improved', 'fixed', 'removed'].map(k => [k, 0]))
  const changes: string[] = []
  for (const value of list(comparison.changes)) {
    const change = object(value)
    const category = text(change.category)
    const count = groups.get(category)
    if (count === undefined) throw new Error('invalid change')
    groups.set(category, count + 1)
    const observation = object(category === 'removed' ? change.previous : change.current)
    const where = positions({ ...observation, rule: change.rule })
    const label = category === 'new' ? 'introduced' : category
    if (changes.length < 8) changes.push(`- ${label} · \`${safe(change.rule)}\` · \`${where}\``)
  }
  const summary = [...groups].map(([k, n]) => `${k === 'new' ? 'introduced' : k} ${n}`)
  summary.push(`unchanged ${integer(comparison.unchanged)}`)
  const verdict = expected ? 'Blocking findings' : samples.length ? 'Passed with findings' : 'Clean'
  return { code: expected, markdown: [
    `### Lint Gate · ${verdict}`, `Mode **${mode}** · ${integer(report.files_scanned)} files`,
    [...counts].map(([k, n]) => `${k} ${n}`).join(' · '), summary.join(' · '),
    `Head \`${r.head}\` · [Scan evidence](${r.evidence})`,
    `Base \`${r.base}\` · Merge \`${r.candidate}\``,
    'Coordinates refer to the merge tree, or the base for removals.',
    ...changes, ...samples,
  ].join('\n\n') }
}

export function unavailableAnalysis(r: Revision): Outcome {
  return { code: 2, markdown: `### Lint Gate · Analysis unavailable\n\nHead \`${r.head}\` · [Scan evidence](${r.evidence})` }
}

export function scan(scanner: Scanner, r: Revision): Outcome {
  validateRevision(r)
  const unavailable = unavailableAnalysis(r)
  try {
    if (!scanner.executable.startsWith('/') || !scanner.repository.startsWith('/') ||
        !/^[a-f0-9]{64}$/.test(scanner.sha256) ||
        createHash('sha256').update(readFileSync(scanner.executable)).digest('hex') !== scanner.sha256) return unavailable
    const result = spawnSync(scanner.executable, ['source-scan', '--root', scanner.repository,
      '--base', r.base, '--head', r.head, '--candidate', r.candidate], {
      cwd: '/', encoding: 'utf8', timeout: 120000, killSignal: 'SIGKILL', maxBuffer: 16 * 1024 * 1024,
      env: { PATH: '/usr/bin:/bin', HOME: '/nonexistent', GIT_CONFIG_NOSYSTEM: '1', GIT_TERMINAL_PROMPT: '0' },
    })
    if (result.error || result.signal || result.status === null || result.status > 1) return unavailable
    return render(JSON.parse(result.stdout), result.status, r)
  } catch {
    // Never log scanner output or candidate-controlled error text at this boundary.
    return unavailable
  }
}
