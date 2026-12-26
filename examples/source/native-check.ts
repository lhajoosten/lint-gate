// Pilot template for a Source hidden workflow. Replace the image with a reviewed
// digest before installation. Source's local CLI runs the job on the host.
import { defineWorkflow, pullRequest } from '@tanstack-source/ci'

export default defineWorkflow('lint-gate', {
  on: [pullRequest({ branches: ['main'] })],
}).job('scan', {
  image: 'registry.example.invalid/lint-gate@sha256:0000000000000000000000000000000000000000000000000000000000000000',
  user: 'nonroot',
  checkout: { depth: 0 },
  dependencyCache: false,
  taskCache: false,
  timeoutMinutes: 5,
  steps: [{
    name: 'Compare the committed merge against base policy',
    async do(ctx) {
      const oid = /^[a-f0-9]{40}$/
      if (ctx.event !== 'pull_request' || !oid.test(ctx.base) || !oid.test(ctx.head)) {
        throw new Error('Lint Gate requires the exact pull request base and head')
      }
      // The local CLI runs on the host. Hosted runs always use the image copy.
      const binary = ctx.trust === 'local' ? process.env.LINT_GATE_LOCAL_BINARY : '/usr/local/bin/lint-gate'
      if (!binary?.startsWith('/')) throw new Error('Provide an absolute path to the reviewed local scanner')
      const result = await ctx.sh.nothrow`/usr/bin/env -i PATH=/usr/bin:/bin HOME=/nonexistent GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 ${binary} source-scan --root ${ctx.workspace} --base ${ctx.base} --head ${ctx.head}`
      if (result.code !== 0) {
        throw new Error(result.code === 1 ? 'Lint Gate found blocking violations' : 'Lint Gate analysis unavailable')
      }
    },
  }],
})
