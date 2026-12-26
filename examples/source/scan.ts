// Run from a protected, immutable copy of the adapter with Node 24 or newer.
// This entry point consumes trusted runner metadata, never a PR-owned event file.
import { scan } from '../../integrations/source/feedback.ts'

function required(name: string): string {
  const value = process.env[name]
  if (!value) throw new Error(`Missing protected runner setting ${name}`)
  return value
}

try {
  const result = scan({
    executable: required('LINT_GATE_BINARY'),
    sha256: required('LINT_GATE_BINARY_SHA256'),
    repository: required('LINT_GATE_OBJECT_STORE'),
  }, {
    installation: required('LINT_GATE_INSTALLATION_ID'),
    repository: required('LINT_GATE_REPOSITORY_ID'),
    pr: Number(required('LINT_GATE_PR')),
    base: required('LINT_GATE_BASE'),
    head: required('LINT_GATE_HEAD'),
    candidate: required('LINT_GATE_MERGE'),
    job: required('LINT_GATE_JOB_ID'),
    evidence: required('LINT_GATE_EVIDENCE_URL'),
  })
  console.log(result.markdown)
  process.exitCode = result.code
} catch {
  console.error('Lint Gate could not establish trusted Source scan inputs')
  process.exitCode = 2
}
