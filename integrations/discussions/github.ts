import {
  positive,
  record,
  requireFact,
  revision,
  rows,
  type Adapter,
  type Revision,
  type Terminal,
} from './report.ts'

// GitHub.com completion observer. The target workflow names its run
// "lg-pr-<number>-<head SHA>-<base SHA>" using provider expressions, never the PR title.
type Config = Readonly<{
  repository: number
  fullName: string
  workflow: number
  path: string
  branch: string
  send: typeof fetch
}>
type Ticket = Revision & Readonly<{ id: number }>

export function githubTarget(config: Config, ticket: Ticket): Adapter {
  revision(ticket)
  const { repository, fullName, workflow, path, branch, send } = config
  const { id, pull, head, base, attempt, ref } = ticket
  requireFact(
    positive(repository) &&
      positive(workflow) &&
      positive(id) &&
      /^[A-Za-z0-9_-]+\/[A-Za-z0-9_-][A-Za-z0-9_.-]*$/.test(fullName) &&
      /^\.github\/workflows\/[\w.-]+\.ya?ml$/.test(path) &&
      branch,
  )
  const url = 'https://github.com/' + fullName + '/actions/runs/' + id
  async function api(suffix: string, method = 'GET', body?: string) {
    const r = await send('https://api.github.com/repos/' + fullName + suffix, {
      method,
      redirect: 'error',
      cache: 'no-store',
      signal: AbortSignal.timeout(12000),
      headers: { Accept: 'application/vnd.github+json', 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify({ body }),
    })
    if (!r.ok || r.headers.get('link')?.includes('rel="next"')) {
      await r.body?.cancel()
      throw Error('GitHub discussion request refused or incomplete: ' + r.status)
    }
    return r.json() as Promise<unknown>
  }
  async function observe(): Promise<Terminal> {
    const [w, p] = await Promise.all([api('/actions/runs/' + id), api('/pulls/' + pull)])
    const run = record(w),
      pr = record(p),
      source = record(pr.head),
      target = record(pr.base)
    requireFact(
      run.id === id &&
        run.run_attempt === attempt &&
        run.event === 'pull_request_target' &&
        run.workflow_id === workflow &&
        run.path === path &&
        run.head_sha === head &&
        record(run.head_repository).id === repository &&
        'refs/heads/' + run.head_branch === ref &&
        run.status === 'completed' &&
        record(run.repository).id === repository &&
        run.display_title === 'lg-pr-' + pull + '-' + head + '-' + base,
    )
    requireFact(
      pr.number === pull &&
        record(source.repo).id === repository &&
        record(target.repo).id === repository &&
        target.ref === branch &&
        'refs/heads/' + source.ref === ref,
    )
    if (run.conclusion === 'cancelled') return 'cancelled'
    if (pr.state !== 'open' || pr.draft !== false || source.sha !== head || target.sha !== base)
      return 'superseded'
    const list = record(await api('/commits/' + head + '/check-runs?filter=all&per_page=100'))
    const all = rows(list.check_runs)
    requireFact(all.length === list.total_count)
    const matches = all.filter(
      (c) => c.name === 'Lint Gate / scan' && record(c.app).id === 15368 && c.head_sha === head,
    )
    const bound = matches.filter((c) => c.external_id === 'lg:' + pull + ':' + id + ':' + head)
    if (bound.length !== 1) return 'incomplete'
    const check = bound[0]
    requireFact(positive(check.id))
    const checkId = check.id
    if (matches.some((c) => positive(c.id) && c.id > checkId)) return 'superseded'
    if (check.status !== 'completed') return 'incomplete'
    const summary = record(check.output).summary
    const prefix = 'Run ' + id + ' · attempt ' + attempt + ' · head ' + head + ' · exit '
    if (summary !== prefix + '0' && summary !== prefix + '1' && summary !== prefix + '2') return 'incomplete'
    if (summary === prefix + '0' && check.conclusion === 'success' && run.conclusion === 'success') return 'passed'
    if (summary !== prefix + '0' && check.conclusion === 'failure' && run.conclusion === 'failure') return 'failed'
    return 'incomplete'
  }
  const comments = '/issues/' + pull + '/comments'
  return {
    run: Object.freeze({
      provider: 'github',
      repository: String(repository),
      pull,
      ref,
      base,
      head,
      tested: head,
      attempt,
      run: String(id),
      url,
    }),
    observe,
    async owned() {
      const result = []
      for (const c of rows(await api(comments + '?per_page=100'))) {
        const user = record(c.user)
        if (user.id !== 41898282 || user.login !== 'github-actions[bot]' || user.type !== 'Bot') continue
        requireFact(positive(c.id) && typeof c.body === 'string')
        result.push({ id: c.id, body: c.body })
      }
      return result
    },
    async write(change) {
      if (change.action === 'create') await api(comments, 'POST', change.body)
      else await api('/issues/comments/' + change.id, 'PATCH', change.body)
    },
  }
}
