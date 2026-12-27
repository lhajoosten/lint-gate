import { defineWorkflow, pullRequest } from '@tanstack-source/ci'

const provider = 'ef87db1ba8ce3a7f1c2e1e9e63698a99d3d125e8'

export default defineWorkflow('lint-gate', {
  on: [pullRequest({ branches: ['main'] })],
}).job('scan', {
  size: 'small',
  checkout: { depth: 0, extra: [{ repo: 'lhajoosten/lint-gate', ref: provider, path: 'scanner-provider' }] },
  egress: ['static.rust-lang.org', 'index.crates.io', 'static.crates.io'],
  dependencyCache: false,
  taskCache: false,
  timeoutMinutes: 12,
  steps: [{
    name: 'Compare committed trees against the trusted base policy',
    async do(ctx) {
      const oid = /^[a-f0-9]{40}$/
      if (ctx.event !== 'pull_request' || !oid.test(ctx.base) || !oid.test(ctx.head)) {
        throw new Error('Missing PR revisions')
      }
      const controls = `import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import assert from 'node:assert/strict'

const [binary, root, base, head, ...paths] = process.argv.slice(2)
const git = (cwd, ...args) => execFileSync('git', args, { cwd, encoding: 'utf8' }).trim()
const policy = JSON.parse(git(root, 'show', base + ':.lint-gate/policy.json'))
assert.equal(policy.mode, 'strict')
assert.notEqual(policy.allow_empty, true)
assert.ok(paths.length)
function verdict(code, report, revision) {
  if (![0, 1].includes(code) || report?.mode !== 'strict' ||
      report.comparison?.status !== 'complete' || report.comparison.base_revision !== revision ||
      report.comparison.base_diagnostics?.length !== 0 || report.diagnostics?.length !== 0 ||
      !Number.isInteger(report.files_scanned) || report.files_scanned < 1 ||
      !Array.isArray(report.findings)) return 2
  if (report.findings.some(f => !['warn', 'info', 'error'].includes(f.severity))) return 2
  return code || Number(report.findings.some(f => f.severity === 'error' || f.status === 'blocking'))
}
function scan(cwd, a, b) {
  const p = spawnSync(binary, ['source-scan', '--root', cwd, '--base', a, '--head', b],
    { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024, timeout: 90000 })
  let report
  try { report = JSON.parse(p.stdout) } catch { return { code: 2 } }
  return { code: verdict(p.status, report, a), report }
}
function control(path) {
  const dir = mkdtempSync('/tmp/lint-controls-')
  git(dir, 'init', '-q')
  const commit = () => {
    git(dir, 'add', '.')
    git(dir, '-c', 'user.name=Lint Gate', '-c', 'user.email=lint@example.invalid', 'commit', '-qm', 'control')
    return git(dir, 'rev-parse', 'HEAD')
  }
  mkdirSync(join(dir, '.lint-gate'))
  mkdirSync(join(dir, dirname(path)), { recursive: true })
  const config = join(dir, '.lint-gate/policy.json')
  const sample = join(dir, path)
  const python = path.endsWith('.py')
  const rust = path.endsWith('.rs')
  const prefix = python ? 'def check(x):\\n' : rust ? 'fn check(x: i32) {\\n' : 'function check(x: number) {\\n'
  const suffix = python ? '    return x\\n' : '}\\n'
  const high = prefix + Array.from({ length: 18 }, (_, i) =>
    python ? '    if x == ' + i + ':\\n        return x\\n' :
      '  if ' + (rust ? 'x == ' + i : '(x === ' + i + ')') + ' { return; }\\n').join('') + suffix
  writeFileSync(config, JSON.stringify(policy))
  writeFileSync(sample, prefix + suffix)
  const a = commit()
  writeFileSync(sample, prefix + (python ? '    # harmless\\n' : '  // harmless\\n') + suffix)
  const clean = scan(dir, a, commit())
  assert.equal(clean.code, 0)
  assert.equal(clean.report.findings.length, 0)
  writeFileSync(sample, high)
  const bad = scan(dir, a, commit())
  assert.equal(bad.code, 1)
  assert.ok(bad.report.findings.some(f => f.path === path && f.severity === 'error' && f.status === 'blocking'))
  writeFileSync(sample, prefix + suffix)
  writeFileSync(config, JSON.stringify({ mode: 'strict', severities: { 'cyclomatic-complexity': 'warn', 'cognitive-complexity': 'warn' } }))
  const warningBase = commit()
  writeFileSync(sample, high)
  const warning = scan(dir, warningBase, commit())
  assert.equal(warning.code, 0)
  assert.ok(warning.report.findings.some(f => f.severity === 'warn'))
  assert.equal(verdict(0, { ...clean.report, findings: [{severity: 'info', status: 'reported'}] }, a), 0)
  assert.equal(verdict(0, { ...clean.report, findings: [{severity: 'error', status: 'reported'}] }, a), 1)
  assert.equal(scan(dir, a, a).code, 2)
  console.log('Verified clean, error, warning and unavailable controls for ' + path)
}
for (const path of paths) control(path)
const result = scan(root, base, head)
if (result.code === 2) throw Error('Strict comparison unavailable')
const errors = result.report.findings.filter(f => f.severity === 'error').length
console.log('Verified strict comparison. Errors ' + errors + ', other findings ' + (result.report.findings.length - errors))
process.exitCode = result.code === 1 ? 91 : 0
`
      const result = await ctx.sh.nothrow`bash -euc '
        set -o pipefail
        trusted="$1/scanner-provider"
        test "$(git -C "$trusted" rev-parse HEAD)" = "$2"
        work=$(mktemp -d)
        git -C "$trusted" archive "$2" | tar -xf - -C "$work"
        cd "$work"
        curl -fsS https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init -o /tmp/rustup-init
        echo "20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  /tmp/rustup-init" | sha256sum -c -
        chmod 700 /tmp/rustup-init
        /tmp/rustup-init --profile minimal --default-toolchain 1.88.0 --no-modify-path -y
        CARGO_TARGET_DIR=/tmp/scan "$HOME/.cargo/bin/cargo" +1.88.0 build --locked --bin lint-gate
        cd /
        printf "%s" "$5" > "$work/controls.mjs"
        env -i PATH=/usr/bin:/bin HOME=/nonexistent GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 "$(command -v node)" "$work/controls.mjs" /tmp/scan/debug/lint-gate "$1" "$3" "$4" src/control.rs
      ' lint-gate ${ctx.workspace} ${provider} ${ctx.base} ${ctx.head} ${controls}`
      if (result.code === 91) throw new Error('Strict Lint Gate found blocking errors')
      if (result.code !== 0) throw new Error('Strict Lint Gate could not verify the comparison')
      ctx.summary('Strict Lint Gate verified the base policy and comparison. No errors.')
    },
  }],
})
