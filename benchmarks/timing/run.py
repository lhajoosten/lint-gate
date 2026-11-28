#!/usr/bin/env python3
"""Measure paired scanner runs and reject any observable timing regression."""
import argparse
import hashlib
import json
import os
import platform
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument('--cli', required=True, type=Path)
p.add_argument('--root', required=True, type=Path)
p.add_argument('--complexity-policy', required=True, type=Path)
p.add_argument('--duplication-policy', required=True, type=Path)
p.add_argument('--reference-cli', type=Path, help='optional compatible earlier scanner')
p.add_argument('--repeat', type=int, default=5)
p.add_argument('--output', required=True, type=Path)
p.add_argument('--analyzer-revision', required=True, help='Git revision used to build --cli')
p.add_argument('--rust-toolchain', default='1.88.0', help='Rustup toolchain used to build --cli')
a = p.parse_args()
if a.repeat < 1:
    p.error('--repeat must be positive')
a.cli, a.root = a.cli.resolve(), a.root.resolve()

def command(*args):
    return subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)

def git(*args):
    result = command('git', '-C', str(a.root), *args)
    return result.stdout.decode().strip() if result.returncode == 0 else None

def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def run(cli, policy, timing):
    env = os.environ.copy()
    env.pop('LINT_GATE_TIMING_FILE', None)
    if timing:
        env['LINT_GATE_TIMING_FILE'] = str(timing)
    start = time.perf_counter_ns()
    result = subprocess.run([str(cli), 'scan', '--root', str(a.root), '--config', str(policy)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    elapsed = time.perf_counter_ns() - start
    return (result.returncode, json.loads(result.stdout), result.stderr.decode()), elapsed

def processor():
    cpuinfo = Path('/proc/cpuinfo')
    if cpuinfo.is_file():
        for line in cpuinfo.read_text().splitlines():
            if line.startswith('model name'):
                return line.split(':', 1)[1].strip()
    return platform.processor()

rustc = command('rustup', 'run', a.rust_toolchain, 'rustc', '--version')
if rustc.returncode != 0:
    raise SystemExit(rustc.stderr.decode().strip())

result = {
    'format_version': 1,
    'runner': {
        'os': platform.platform(),
        'architecture': platform.machine(),
        'processor': processor(),
        'python': platform.python_version(),
    },
    'analyzer_revision': a.analyzer_revision,
    'revision': git('rev-parse', 'HEAD'),
    'dirty': bool(git('status', '--porcelain')),
    'git_status': git('status', '--porcelain'),
    'rustc': rustc.stdout.decode().strip(),
    'cli_sha256': digest(a.cli),
    'cache_state': 'fresh process per sample, no filesystem cache eviction',
    'cases': {},
}
with tempfile.TemporaryDirectory() as temp:
    for name, policy in [('complexity', a.complexity_policy.resolve()), ('duplication', a.duplication_policy.resolve())]:
        samples = []
        for i in range(a.repeat):
            artifact = Path(temp) / 'timing.json'
            artifact.unlink(missing_ok=True)
            plain, plain_ns = run(a.cli, policy, None)
            timed, timed_ns = run(a.cli, policy, artifact)
            if plain[0] != 0:
                raise SystemExit(f'{name} sample {i}: expected report-only success, got {plain[0]}: {plain[1]}')
            if plain != timed or not artifact.is_file():
                raise SystemExit(f'{name} sample {i}: timing changed output/status or artifact missing')
            if a.reference_cli:
                reference, _ = run(a.reference_cli.resolve(), policy, None)
                if plain != reference:
                    raise SystemExit(f'{name} sample {i}: reference scanner differs')
            samples.append({'untimed_ns': plain_ns, 'timed_ns': timed_ns, 'analysis': json.loads(artifact.read_text()), 'exit_status': plain[0]})
        result['cases'][name] = {'policy': json.loads(policy.read_text()), 'policy_sha256': digest(policy), 'files_scanned': plain[1]['files_scanned'], 'files_skipped': plain[1]['files_skipped'], 'samples': samples, 'median_untimed_ns': statistics.median(x['untimed_ns'] for x in samples), 'median_timed_ns': statistics.median(x['timed_ns'] for x in samples), 'range_untimed_ns': [min(x['untimed_ns'] for x in samples), max(x['untimed_ns'] for x in samples)]}
a.output.write_text(json.dumps(result, indent=2) + '\n')
