import { artifact, defineWorkflow, manual, setup } from '@tanstack-source/ci'

export default defineWorkflow('rolling-release', {
  on: [manual({
    inputs: {
      recoverOriginals: { type: 'boolean', description: 'Recover exact PR #177 Git objects', default: false },
    },
  })],
}).job('plan', {
  size: 'small',
  timeoutMinutes: 10,
  checkout: { depth: 0 },
  // Source requires this grant for the native pull list. The worker only reads.
  permissions: { pulls: 'create' },
  egress: ['source.tanstack.com', 'registry.npmjs.org', 'nodejs.org'],
  dependencyCache: false,
  taskCache: false,
  steps: [
    setup.node({ version: '26.15.1' }),
    {
      name: 'Generate the proposal using the protected Source transport',
      do: async (ctx) => {
        if (ctx.trust !== 'protected' || ctx.ref !== 'refs/heads/main' ||
            ctx.event !== 'manual' || ctx.env.TSS_REPO !== 'lhajoosten/lint-gate')
          throw Error('Expected a manual preview on protected Lint Gate main')
        if (ctx.inputs.recoverOriginals) {
          await ctx.sh`bash scripts/rolling-release-recover-177.sh ${ctx.head}`
          await artifact({ name: 'lint-gate-pr-177-originals', paths: ['release-recovery/**'], retentionDays: 3 })
          return
        }
        await ctx.sh`bash scripts/rolling-release-plan.sh ${ctx.head}`
      },
    },
  ],
})
