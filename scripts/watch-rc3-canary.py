"""Forward verified terminal GitHub runs from the fixed public RC3 canary only."""
import json
import re
import subprocess
import time

CANARY = 'lhajoosten/lint-gate-rc3-private-canary'
PUBLISHER = 'lhajoosten/lint-gate'
CANARY_ID = 1520723089
OWNER = 168067651
WORKFLOW = 476885548


def api(path, payload=None):
    args = ['gh', 'api', 'repos/' + path]
    if payload is not None:
        args += ['--method', 'POST', '--input', '-']
    raw = subprocess.check_output(args, input=json.dumps(payload).encode() if payload else b'', timeout=30)
    return json.loads(raw) if raw else None


def verify():
    for repo, repo_id in ((CANARY, CANARY_ID), (PUBLISHER, 1466479881)):
        info = api(repo)
        if (info['id'], info['full_name'], info['private'], info['default_branch']) != (repo_id, repo, False, 'main'):
            raise ValueError('repository mismatch')
    workflow = api(CANARY + '/actions/workflows/rc3-qualification.yml')
    if workflow['id'] != WORKFLOW or workflow['state'] != 'active':
        raise ValueError('unexpected qualifying workflow')


def terminal_runs():
    path = CANARY + f'/actions/workflows/{WORKFLOW}/runs?event=pull_request_target&per_page=100'
    newest = set()
    for run in api(path)['workflow_runs']:
        if run['head_sha'] in newest:
            continue
        newest.add(run['head_sha'])
        if (run['status'] != 'completed' or run['event'] != 'pull_request_target'
                or run['workflow_id'] != WORKFLOW or run['actor']['id'] != OWNER
                or run['repository']['id'] != CANARY_ID or (run.get('head_repository') or {}).get('id') != CANARY_ID
                or not re.fullmatch('[0-9a-f]{40}', run['head_sha']) or len(run['pull_requests']) != 1):
            continue
        pr = run['pull_requests'][0]
        if pr['base']['ref'] == 'main' and pr['head']['sha'] == run['head_sha']:
            yield run, pr['number']


def watch():
    verify()
    delivered = set()
    while True:
        try:
            for run, number in terminal_runs():
                rid, head = run['id'], run['head_sha']
                key = (rid, run['run_attempt'])
                if key in delivered:
                    continue
                pr = api(CANARY + f'/pulls/{number}')
                if (pr['state'] != 'open' or pr['base']['ref'] != 'main' or pr['user']['id'] != OWNER
                        or pr['head']['repo']['id'] != CANARY_ID or pr['head']['sha'] != head):
                    delivered.add(key)
                    continue
                marker = f'<!-- lint-gate-feedback:v1:{number}:{head}:{rid} -->'
                comments = api(CANARY + f'/issues/{number}/comments?per_page=100')
                if not any(c['user']['id'] == 359848345 and c['body'].startswith(marker)
                           and c['updated_at'] >= run['updated_at'] for c in comments):
                    verify()
                    api(PUBLISHER + '/dispatches', {
                        'event_type': 'lint-gate-rc3-qualification-completed',
                        'client_payload': {'repository_id': CANARY_ID, 'pull_request': number,
                                           'head_sha': head, 'source_run': rid}})
                    print('Dispatched', number, head, rid, run['run_attempt'], flush=True)
                delivered.add(key)
        except (subprocess.SubprocessError, OSError):
            print('GitHub unavailable, retrying after readback', flush=True)
        time.sleep(20)


if __name__ == '__main__':
    watch()
