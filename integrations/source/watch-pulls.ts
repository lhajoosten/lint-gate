// Run from a trusted checkout. Source supplies coordinates, never scan output.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { SOURCE, SourceControl, visibleRepositories } from './api.ts'
import { render } from './feedback.ts'
import { isolatedPullScanner } from './service.ts'

const installation = '2ae85415-007b-4e0b-9842-fa38c6055f4a'
const image = 'sha256:af2f34d7fe416b82f118d32520866ad0a754fa434058d5a1680e5b8a82db66e2'
const scannerSha256 = '4740c86c749515c5656678e2f77cdedf3a9b304b30025678ed73c982fff4b164'
const oid = /^[a-f0-9]{40}$/
const local = { env: { PATH: '/usr/bin:/bin', HOME: '/nonexistent', GIT_CONFIG_NOSYSTEM: '1',
  GIT_CONFIG_GLOBAL: '/dev/null', GIT_TERMINAL_PROMPT: '0', GIT_NO_REPLACE_OBJECTS: '1' },
  stdio: ['ignore', 'pipe', 'ignore'] as const, timeout: 45000, maxBuffer: 32 * 1024 * 1024 }
const src = (...args: string[]) => JSON.parse(execFileSync('src', args, {
  encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], timeout: 30000, maxBuffer: 2 * 1024 * 1024,
}))

export function readComparison(value: Record<string, unknown>, fullName: string, pr: number) {
  const { baseSha: base, headSha: head, head: branch } = value
  if (value.number !== pr || value.state !== 'open' || value.visibility !== 'public' ||
      value.base !== 'main' || value.headRepo !== fullName ||
      typeof branch !== 'string' || !/^[A-Za-z0-9_.-]+(?:\/[A-Za-z0-9_.-]+)*$/.test(branch) ||
      branch === 'main' || typeof base !== 'string' || typeof head !== 'string' ||
      !oid.test(base) || !oid.test(head) || base === head) throw Error('Ineligible pull comparison')
  return { base, head, headRef: 'refs/heads/' + branch }
}

export function verifyParent(raw: string, base: string, head: string) {
  return raw.trim() === head + ' ' + base
}

async function reviewedRuntime(fullName: string) {
  if (fullName !== 'lhajoosten/rolling-release') return undefined
  const root = process.env.LINT_GATE_RR_RUNTIME
  if (!root?.startsWith('/')) throw Error('Missing reviewed Rolling Release resolver runtime')
  const node = join(root, 'node/node')
  const engine = join(root, 'engine')
  const libatomic = '/usr/lib/x86_64-linux-gnu/libatomic.so.1'
  const checksum = async (file: string) => createHash('sha256').update(await readFile(file)).digest('hex')
  if (await checksum(node) !== '8d6c23efd53826dd23137d83c44b504c0909357067947bfc3245513ad42027c6' ||
      await checksum(join(engine, 'package-lock.json')) !== 'f036773533d64039f6c366792c74c88b7cbe0f778d951eb7bc208cecdea854e8')
    throw Error('Unexpected resolver toolchain')
  const pins: unknown = JSON.parse(await readFile(join(root, 'reviewed.json'), 'utf8'))
  const digest = /^[a-f0-9]{64}$/
  if (!pins || typeof pins !== 'object' || Array.isArray(pins) ||
      !Object.keys(pins).length || Object.keys(pins).length > 32 ||
      Object.entries(pins).some(([key, value]) => !digest.test(key) || typeof value !== 'string' || !digest.test(value)))
    throw Error('Invalid reviewed resolver pins')
  return { node, engine, libatomic, pins: JSON.stringify(pins), store: join(root, 'reviewed') }
}

async function run(fullName: string, selector: string, mode: string) {
  if (fullName !== 'lhajoosten/rolling-release' && fullName !== 'lhajoosten/upkeep-bot')
    throw Error('Select an enrolled consumer')
  if (!['--preview', '--publish', '--follow'].includes(mode) ||
      (mode === '--follow' ? selector !== '-' : !/^[1-9][0-9]{0,8}$/.test(selector)))
    throw Error('Usage: watch-pulls.ts owner/repo PR --preview|--publish, or owner/repo - --follow')
  const allowed = { installation, repository: visibleRepositories[fullName], fullName }
  const binding = { ...allowed, baseBranch: 'main' }
  const path = '/api/v1/repos/' + fullName
  const readNative = (suffix: string) => src('api', 'repos/' + fullName + suffix)
  const control = mode === '--preview' ? undefined : appControl()
  function appControl() {
    const secret = execFileSync('secret-tool', ['lookup', 'service', 'source-app-pilot', 'app', 'lint-gate'],
      { stdio: ['ignore', 'pipe', 'ignore'], encoding: 'utf8', timeout: 12000 }).trim()
    return new SourceControl(binding, secret, fetch, undefined, {
      allowed, visibleCheck: true, publishAdvisory: true,
      async readTimeline(pr, cursor) {
        const page = src('api', 'repos/' + fullName + '/issues/' + pr +
          (cursor ? '?cursor=' + encodeURIComponent(cursor) : ''))
        if (page.number !== pr) throw Error('Unexpected timeline')
        return page
      },
    })
  }
  const read = (suffix: string) => control ? control.read(path + suffix) : readNative(suffix)
  const repo = await read('')
  if (repo.id !== allowed.repository || repo.defaultBranch !== 'main') throw Error('Repository changed')
  const folder = await mkdtemp(join(tmpdir(), 'lint-gate-consumer-'))
  try {
    const scanner = join(folder, 'lint-gate')
    const mirror = join(folder, 'objects.git')
    const executable = execFileSync('/usr/bin/docker', ['run', '--rm', '--pull', 'never', '--network', 'none',
      '--read-only', '--cap-drop', 'ALL', '--security-opt', 'no-new-privileges',
      '--entrypoint', '/usr/bin/cat', image, '/usr/local/bin/lint-gate'], local)
    await writeFile(scanner, executable, { mode: 0o500, flag: 'wx' })
    execFileSync('/usr/bin/git', ['init', '--bare', mirror], local)
    const scan = await isolatedPullScanner({ mirror, scanner, imageId: image, scannerSha256 }, await reviewedRuntime(fullName))
    const reported = new Map<number, string>()
    async function check(pr: number) {
      const pullPath = '/pulls/' + pr
      const comparison = readComparison(await read(pullPath), fullName, pr)
      const { base, head } = comparison
      const key = base + '-' + head
      if (reported.get(pr) === key) return
      const revision = { ...allowed, ...comparison, pr, job: key, evidence: SOURCE + '/@' + fullName + '/pull/' + pr }
      if (control && ![200, 204].includes(await control.write(revision, { kind: 'status', state: 'pending' })))
        throw Error('Pending App status refused')
      let outcome: { code: number; markdown: string }
      try {
        execFileSync('/usr/bin/git', ['--git-dir', mirror, '-c', 'core.hooksPath=/dev/null',
          '-c', 'http.followRedirects=false', 'fetch', '--no-tags', '--no-recurse-submodules',
          '--no-write-fetch-head', '--no-auto-maintenance', '--', SOURCE + '/@' + fullName + '.git', base, head], local)
        const parents = execFileSync('/usr/bin/git', ['--git-dir', mirror, 'rev-list', '--parents', '-n', '1', head],
          { ...local, encoding: 'utf8' })
        // Source records App status on the head. Requiring main as the sole
        // parent prevents reusing success when main advances under linear history.
        if (!verifyParent(parents, base, head)) throw Error('Expected a single commit on current main')
        const result = await scan(base, head)
        if (!result) throw Error('No trusted scan')
        outcome = render(result.report, result.code, { ...revision, candidate: result.candidate })
      } catch {
        outcome = { code: 2, markdown: 'Comparison incomplete. Confirm that this PR has one commit on current main and that the RC4 worker can scan it.' }
      }
      const state = outcome.code === 0 ? 'success' : 'failure'
      console.log(fullName, pr, base, head, state, outcome.code)
      if (!control) {
        if (outcome.code !== 0) process.exitCode = outcome.code
        return
      }
      const comment = '<!-- lint-gate:source-run:' + key + ' -->\n' +
        'Lint Gate ' + state + ' · RC4 · base `' + base + '` · head `' + head + '`\n\n' + outcome.markdown
      await control.comment(revision, key, null, comment)
      const rules = readNative('/ci/rules')
      if (!Array.isArray(rules) || !rules.some((rule: any) => rule.pattern === 'main' &&
            rule.requireLinearHistory === true && rule.requireUpToDate === true && rule.requirePull === true))
        throw Error('Source main merge protections are missing')
      if (![200, 204].includes(await control.write(revision, { kind: 'status', state })))
        throw Error('Final App status refused')
      const checks = src('api', 'repos/' + fullName + '/pulls/' + pr + '/checks')
      if (checks.headSha !== head || !Array.isArray(checks.checks) ||
          !checks.checks.some((entry: any) => entry.name === 'app:lint-gate' &&
          entry.state === (state === 'success' ? 'passed' : 'failed'))) throw Error('Native App check readback failed')
      const timeline = readNative('/issues/' + pr)
      const live = readComparison(await read(pullPath), fullName, pr)
      if (live.base !== base || live.head !== head || !Array.isArray(timeline.timeline) ||
          !timeline.timeline.some((entry: any) => entry.author === 'lint-gate[app]' &&
            typeof entry.comment === 'string' && entry.comment.includes('· RC4 · base \`' + base + '\` · head \`' + head + '\`')))
        throw Error('Native App comment or comparison readback failed')
      reported.set(pr, key)
      console.log('Verified app:lint-gate', fullName, pr, checks.headSha, state)
    }
    if (mode !== '--follow') return await check(Number(selector))
    for (;;) {
      try {
        const open = src('pr', 'list', '-R', fullName, '--state', 'open', '--limit', '100', '--json', 'number')
        if (!Array.isArray(open) || open.length >= 100) throw Error('Open PR list may be incomplete')
        for (const item of open) {
          if (!Number.isSafeInteger(item.number) || item.number < 1) continue
          try { await check(item.number) } catch { console.error('Source PR waiting or ineligible', fullName, item.number) }
        }
        const active = new Set(open.map(item => item.number))
        for (const pr of reported.keys()) if (!active.has(pr)) reported.delete(pr)
      } catch { console.error('Source PR inventory unavailable', fullName) }
      await delay(30000)
    }
  } finally {
    await rm(folder, { recursive: true, force: true })
  }
}

if (import.meta.main) {
  const [, , fullName, selector, mode] = process.argv
  run(fullName, selector, mode).catch(() => {
    console.error('Lint Gate Source comparison failed. Check repository binding, App access and native refs.')
    process.exitCode = 1
  })
}
