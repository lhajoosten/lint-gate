// Administrative draft for the disposable pilot base. Hosted planning and hosted
// extra checkout access must be verified before making this a required check.
import { defineWorkflow, pullRequest } from '@tanstack-source/ci'

const provider = '744d54af07d751e972f691721fc7c5f14e1d7690'
const image = 'rust@sha256:bba277538a60da8b5f6c96dd08f441b97d6db4f0e8e2209ea9a0cba02517ae26'

export default defineWorkflow('lint-gate', {
  on: [pullRequest({ branches: ['pilot/lint-gate-base'] })],
}).job('scan', {
  image,
  user: 'nonroot',
  size: 'small',
  checkout: { depth: 0, extra: [{ repo: 'lhajoosten/lint-gate', ref: provider, path: '.lint-gate-provider' }] },
  egress: ['index.crates.io', 'static.crates.io'],
  dependencyCache: false,
  taskCache: false,
  timeoutMinutes: 12,
  steps: [{
    name: 'Build the pinned provider and scan committed blobs',
    async do(ctx) {
      const oid = /^[a-f0-9]{40}$/
      if (ctx.event !== 'pull_request' || !oid.test(ctx.base) || !oid.test(ctx.head)) {
        throw new Error('Lint Gate requires exact pull request revisions')
      }
      await ctx.sh`bash -euc '
        workspace=$1
        provider=$2
        base=$3
        head=$4
        work=$(mktemp -d)
        trusted="$workspace/.lint-gate-provider"
        test "$(git -C "$trusted" rev-parse HEAD)" = "$provider"
        cd "$trusted"
        env -i PATH=/usr/local/cargo/bin:/usr/bin:/bin HOME="$work" CARGO_HOME="$work/cargo" \
          RUSTUP_HOME=/usr/local/rustup CARGO_TARGET_DIR="$work/target" CARGO_BUILD_JOBS=2 \
          GIT_CONFIG_NOSYSTEM=1 cargo build --release --locked --bin lint-gate
        cd /
        env -i PATH=/usr/bin:/bin HOME=/nonexistent GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 \
          "$work/target/release/lint-gate" source-scan --root "$workspace" --base "$base" --head "$head"
      ' lint-gate ${ctx.workspace} ${provider} ${ctx.base} ${ctx.head}`
    },
  }],
})
