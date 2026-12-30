#!/usr/bin/env bash
# One reviewed snapshot only. All application code runs in offline disposable containers.
set -euo pipefail
umask 077
revision=789590bc22f0858adf6a2d86ad158c468147de42
tree=e558a989c3eb0bd2d81db6edbb4c9ad55ece6c50
image=sha256:47145dcd375f5f2a29b245a79009b5a341c6001cf42e9bff5f5e5ab9f4abf16a
repo=$(realpath "${1:?Product Tree repository}")
out=${2:?new private output directory}
test "$(git -C "$repo" rev-parse "$revision^{tree}")" = "$tree"
mkdir "$out"
cd "$out"
root=$PWD
mkdir snapshot deps
git -C "$repo" archive "$revision" backend frontend | tar -x -C snapshot
cp -r snapshot/frontend web
cp web/pnpm-lock.yaml deps/
node -e 'let {dependencies,devDependencies,packageManager}=require("./web/package.json"); console.log(JSON.stringify({name:"isolated-deps",private:true,dependencies,devDependencies,packageManager}))' > deps/package.json
test "$(node -v)" = v26.15.1
test "$(pnpm --version)" = 12.31.0
(cd deps && pnpm install --offline --ignore-scripts --ignore-pnpmfile --frozen-lockfile)
(cd snapshot/backend && uv sync --offline --frozen --no-install-project --no-build --python 3.14)
box=(docker run --pull=never --rm --network none --read-only --cap-drop ALL --security-opt no-new-privileges
     --pids-limit 160 --memory 2g --cpus=2 --user "$(id -u):$(id -g)" --tmpfs /tmp:rw,nosuid,nodev,size=256m -e HOME=/tmp)
pydir=$(dirname "$(dirname "$(readlink -f snapshot/backend/.venv/bin/python)")")
pybox=("${box[@]}" -v "$pydir:/python:ro" -v "$root/snapshot/backend:/backend:ro" -w /backend
       -e PYTHONPATH=/backend:/backend/.venv/lib/python3.14/site-packages -e PYTHONDONTWRITEBYTECODE=1 "$image")
"${pybox[@]}" /python/bin/python3.14 -c 'from app.main import app;import json;print(json.dumps(app.openapi(),sort_keys=True))' > schema.json
mkdir web/node_modules
webbox=("${box[@]}" -v "$(which node):/usr/local/bin/node:ro" -v "$root/deps/node_modules:/web/node_modules:ro"
        -v "$root/schema.json:/schema.json:ro" -w /web -e OPENAPI_SCHEMA_URL=/schema.json -e PATH=/web/node_modules/.bin:/usr/local/bin:/usr/bin:/bin)
"${webbox[@]}" -v "$root/web:/web:rw" "$image" sh -ec 'openapi-ts && tsr generate'
# Reject generator side effects on original inputs. Only the explicit owner changes below.
python3.14 -IB - <<'PY'
if not __debug__:
    raise SystemExit(2)
import json
from pathlib import Path
src=Path("snapshot/frontend")
for f in src.rglob("*"):
    if f.is_file() and f.read_bytes()!=(Path("web")/f.relative_to(src)).read_bytes():
        raise ValueError(f"generator changed {f}")
p=Path("web/tsconfig.node.json")
s=p.read_text()
assert s.count('"vite.config.ts"')==1 and '"vite-log.ts"' not in s
p.write_text(s.replace('"vite.config.ts"', '"vite.config.ts", "vite-log.ts"'))
PY
lint=("${webbox[@]}" -v "$root/web:/web:ro" "$image")
for project in node app e2e; do
    "${lint[@]}" tsrs --showConfig -p "tsconfig.$project.json" > "$project.inventory"
done
mapfile -d '' -t files < <(cd snapshot/frontend && find . -type f \( -name '*.ts' -o -name '*.tsx' \) -print0 | LC_ALL=C sort -z)
test "${#files[@]}" = 325
"${lint[@]}" oxlint --type-aware --type-check --threads 2 --format json "${files[@]}" > ox.json
# Run Python tools against the unmodified snapshot, including scripts.
cd snapshot/backend
mapfile -d '' -t inputs < <(find . -path ./.venv -prune -o -name '*.py' -print0 | LC_ALL=C sort -z)
test "${#inputs[@]}" = 299
.venv/bin/ruff check --no-cache "${inputs[@]}"
.venv/bin/ty check --python .venv --error-on-warning "${inputs[@]}"
cd ../..
graph() {
    "${pybox[@]}" /python/bin/python3.14 -c 'import grimp,json;print(json.dumps(sorted(grimp.build_graph("app",cache_dir=None).modules)))'
}
graph > original.json
touch snapshot/backend/app/migrations/versions/__init__.py
graph > controlled.json
"${pybox[@]}" /python/bin/python3.14 .venv/bin/lint-imports --no-logo --no-cache importlinter.toml > graph.log
grep -F 'Contracts: 14 kept, 0 broken.' graph.log
python3.14 -IB - "$revision" "$tree" "$image" <<'PY'
if not __debug__:
    raise SystemExit(2)
import json,sys,hashlib
from pathlib import Path
from collections import Counter
def read(name):
    return json.loads(Path(name).read_bytes())
def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
owners=Counter(f.removeprefix("./") for p in Path(".").glob("*.inventory") for f in read(p)["files"])
src=Path("snapshot/frontend")
files=[p.relative_to(src).as_posix() for p in src.rglob("*") if p.suffix in (".ts",".tsx")]
assert len(files)==325 and all(owners[f]==1 for f in files)
assert "./vite-log.ts" in read("node.inventory")["files"]
ox=read("ox.json")
assert ox["number_of_files"]==325 and ox["number_of_rules"]==234
assert all(d["severity"]=="warning" and d["code"]!="typescript(TS2307)" for d in ox["diagnostics"])
root=Path("snapshot/backend")
modules={p.relative_to(root).with_suffix("").as_posix().replace("/",".").removesuffix(".__init__") for p in (root/"app").rglob("*.py")}
gap=modules-set(read("original.json"))
assert len(gap)==49 and all(m.startswith("app.migrations.versions") for m in gap)
assert modules==set(read("controlled.json")) and len(modules)==209
generated=[Path("web/src/routeTree.gen.ts"),*sorted(Path("web/src/api/generated").rglob("*.ts"))]
assert len(generated)>1
pins=[Path(p) for p in ("snapshot/backend/uv.lock","snapshot/backend/pyproject.toml","snapshot/frontend/pnpm-lock.yaml","web/openapi-ts.config.ts","web/tsr.config.json","web/tsconfig.node.json","schema.json","ox.json","graph.log","original.json","controlled.json","node.inventory","app.inventory","e2e.inventory")]
result=dict(revision=sys.argv[1],tree=sys.argv[2],runtime=sys.argv[3],source_files=len(files),controlled_modules=len(modules),warnings=[d["code"] for d in ox["diagnostics"]],digests={str(p):sha(p) for p in pins+generated})
Path("manifest.json").write_text(json.dumps(result,sort_keys=True,indent=2)+"\n")
print("Qualified controlled snapshot",sha(Path("manifest.json")))
PY
