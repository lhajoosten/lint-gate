"""Exercise the actual commands on temporary Git repositories using offline dependencies."""

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any

if not __debug__:
    raise SystemExit(2)

RUNNER = Path(__file__).resolve().parents[2] / "scripts" / "collect-native.py"
type Object = dict[str, Any]


def write(root: Path, name: str, data: str | Object) -> None:
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(data if isinstance(data, str) else json.dumps(data, sort_keys=True))


def git(root: Path, *args: str) -> str:
    return subprocess.check_output(
        [
            "git",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "user.name=Lint Gate Fixtures",
            "-c",
            "user.email=fixtures@example.invalid",
            *args,
        ],
        cwd=root,
        text=True,
        env={
            **os.environ,
            "GIT_AUTHOR_DATE": "2000-01-01T00:00:00Z",
            "GIT_COMMITTER_DATE": "2000-01-01T00:00:00Z",
        },
    ).strip()


def commit(root: Path, label: str) -> str:
    git(root, "add", "-A")
    git(root, "commit", "--allow-empty", "-qm", label)
    return git(root, "rev-parse", "HEAD")


def job(engine: str, root: str, rules: list[str], config: str | None = None) -> Object:
    return {
        "id": engine,
        "engine": engine,
        "root": root,
        "paths": ["."],
        "rules": [{"id": name, "severity": "error"} for name in rules],
        "type_aware": engine == "oxlint",
        "config": config,
    }


def profile(engine: str, root: str, modular: bool) -> Object:
    roles = (
        ["slice", "slice", "shared"]
        if modular
        else ["domain", "application", "adapter"]
    )
    return {
        "id": engine,
        "engine": engine,
        "root": root,
        "package": "orders" if engine == "import-linter" else None,
        "template": "modular@1" if modular else "clean@1",
        "roles": [
            {"name": name, "role": role}
            for name, role in zip(["model", "service", "adapter"], roles, strict=True)
        ],
    }


def policy(public: str, runtime: str, modular: bool) -> Object:
    return {
        "schema": 1,
        "public_key": public,
        "runner_sha256": runtime,
        "engines": [
            job("ruff", "py", ["F401", "F821"], "ruff.toml"),
            job("ty", "py", ["invalid-assignment", "unresolved-reference"], "ty.toml"),
            job(
                "oxlint",
                "web",
                ["eslint(no-unused-vars)", "typescript(TS2322)", "typescript(TS2303)"],
                "ox.json",
            ),
            job("clippy", "rust", ["clippy::needless_bool"]),
        ],
        "architecture": [
            profile("import-linter", "py", modular),
            profile("dependency-cruiser", "web", modular),
            profile("cargo-metadata", "rust", modular),
        ],
    }


def fixture(root: Path, public: str, runtime: str, modular: bool) -> str:
    root.mkdir()
    git(root, "init", "-q")
    write(
        root,
        ".lint-gate/policy.json",
        {
            "mode": "strict",
            "limits": {"rust": 12, "python": 12, "typescript": 12},
            "parameter_limits": {"python": 3},
            "finally_exit": True,
        },
    )
    write(root, ".lint-gate/check.json", policy(public, runtime, modular))
    write(root, "ruff.toml", '[lint]\nselect=["F"]\n')
    write(root, "ty.toml", '[environment]\npython-version = "3.14"\n')
    write(root, "ox.json", {"rules": {"no-unused-vars": "error"}})
    write(
        root,
        "web/tsconfig.json",
        {"compilerOptions": {"strict": True}, "include": ["**/*.ts"]},
    )
    write(root, "py/orders/__init__.py", "")
    write(
        root,
        "rust/Cargo.toml",
        '[workspace]\nmembers=["model","service","adapter"]\nresolver="3"\n',
    )
    for role in ["model", "service", "adapter"]:
        write(root, f"py/orders/{role}/__init__.py", "")
        write(root, f"py/orders/{role}/data.py", "quantity: int = 1\n")
        write(root, f"web/{role}/index.ts", "export const amount: number = 1;\n")
        write(
            root,
            f"rust/{role}/Cargo.toml",
            f'[package]\nname="{role}"\nversion="0.1.0"\nedition="2024"\n',
        )
        write(root, f"rust/{role}/src/lib.rs", "pub fn active(x: bool) -> bool { x }\n")
    # Positive controls are real permitted edges in both profiles.
    source, target = ("model", "adapter") if modular else ("adapter", "model")
    edge(root, source, target)
    lock(root)
    return commit(root, "healthy")


def edge(root: Path, source: str, target: str) -> None:
    write(
        root,
        f"web/{source}/index.ts",
        f'export {{ amount }} from "../{target}/index";\n',
    )
    write(
        root,
        f"py/orders/{source}/data.py",
        f"from orders.{target}.data import quantity as upstream\nquantity: int = upstream\n",
    )
    write(
        root,
        f"rust/{source}/src/lib.rs",
        "pub use upstream::active as imported;\npub fn active(x: bool) -> bool { x }\n",
    )
    manifest = root / f"rust/{source}/Cargo.toml"
    with manifest.open("a") as file:
        file.write(
            f'[dependencies]\nupstream={{package="{target}",path="../{target}"}}\n'
        )


def lock(root: Path) -> None:
    subprocess.run(
        ["cargo", "generate-lockfile", "--offline"], cwd=root / "rust", check=True
    )


def violate(root: Path, modular: bool) -> str:
    # The Clean case intentionally also creates circular TypeScript re-export
    # aliases (TS2303). Unlike import cycles, Cargo normal dependency cycles stop
    # resolution. Use a valid dev edge back to the original crate in this case.
    source = "model" if modular else "adapter"
    manifest = root / f"rust/{source}/Cargo.toml"
    manifest.write_text(manifest.read_text().split("[dependencies]")[0])
    write(root, f"rust/{source}/src/lib.rs", "pub fn active(x: bool) -> bool { x }\n")
    left, right = ("service", "model") if modular else ("model", "adapter")
    edge(root, left, right)
    if not modular:
        with (root / f"rust/{source}/src/lib.rs").open("a") as code:
            code.write("#[cfg(test)]\npub use backlink::active as test_active;\n")
        with manifest.open("a") as out:
            out.write(
                '[dev-dependencies]\nbacklink={package="model",path="../model"}\n'
            )
    write(
        root,
        "web/service/defect.ts",
        'export const total: number = "bad"; const unused = 1;\n',
    )
    write(
        root,
        "py/orders/service/defect.py",
        'import os\nquantity: int = "bad"\n\ndef crowded(a, b, c, d):\n    return a + b + c + d\n',
    )
    write(
        root,
        "rust/service/src/lib.rs",
        ("pub use upstream::active as imported;\n" if modular else "")
        + "pub fn active(x: bool) -> bool { if x {true} else {false} }\n",
    )
    # These candidate edits must never change this run's scope, tools or individual verdicts.
    write(root, ".lint-gate/check.json", {"schema": 999, "engines": []})
    write(root, ".lint-gate/policy.json", {"mode": "report-only", "allow_empty": True})
    write(root, "ruff.toml", "[lint]\nselect=[]\n")
    lock(root)
    return commit(root, "violations")


def check(
    cli: Path,
    root: Path,
    base: str,
    candidate: str,
    directory: Path,
    runtime: str,
    *,
    incomplete: bool = False,
    one: bool = False,
    proofs: Path | None = None,
    expected: int | None = None,
) -> Object:
    cmd = [
        str(cli),
        "check",
        "--root",
        str(root),
        "--base",
        base,
        "--candidate",
        candidate,
    ]
    plan = directory / "plan.json"
    plan.write_bytes(subprocess.check_output([*cmd, "--plan"]))
    evidence = directory / "evidence.json"
    signature = directory / "signature"
    producer = [
        sys.executable,
        "-I",
        str(RUNNER),
        "--plan",
        str(plan),
        "--repo",
        str(root),
        "--runner-sha256",
        runtime,
    ]
    if proofs is not None:
        assert not one
        producer.extend(["--tests", str(proofs)])
    if one:
        preview = json.loads(plan.read_bytes())
        expected_plan = preview["plan"]
        job_id = expected_plan["jobs"][0]["id"]
        assert len(expected_plan["jobs"]) == 1
        unrequested = subprocess.run(
            [*producer, "--only", "unrequested"], capture_output=True, check=False
        )
        assert unrequested.returncode == 2 and not unrequested.stdout, unrequested
        run = json.loads(subprocess.check_output([*producer, "--only", job_id]))
        assert run["id"] == job_id
        receipt = {
            key: expected_plan[key]
            for key in ("schema", "base", "candidate", "runner_sha256")
        }
        receipt.update(plan_sha256=preview["plan_sha256"], runs=[run], tests=[])
        evidence.write_text(json.dumps(receipt))
    else:
        evidence.write_bytes(subprocess.check_output(producer))
    subprocess.run(
        [
            "openssl",
            "pkeyutl",
            "-sign",
            "-rawin",
            "-inkey",
            str(directory / "test.key"),
            "-in",
            str(evidence),
            "-out",
            str(signature),
        ],
        check=True,
    )
    verify = [
        *cmd,
        "--evidence",
        str(evidence),
        "--signature",
        str(signature),
        "--explain",
    ]
    result = subprocess.run(verify, capture_output=True, check=False)
    report = json.loads(result.stdout)
    (directory / "report.json").write_bytes(result.stdout)
    print(candidate, result.returncode, report["diagnostics"], flush=True)
    if expected is None:
        expected = 2 if incomplete else int(base != candidate)
    assert result.returncode == expected, report["diagnostics"]
    assert report["status"] == ("passed", "blocking", "incomplete")[expected]
    assert len(report["engines"]) == len(report["plan"]["jobs"])
    return report


def signing_fixture(directory: Path) -> tuple[str, str]:
    directory.mkdir()
    key = directory / "test.key"
    subprocess.run(
        ["openssl", "genpkey", "-algorithm", "Ed25519", "-out", str(key)], check=True
    )
    public = subprocess.check_output(
        ["openssl", "pkey", "-in", str(key), "-pubout", "-outform", "DER"]
    )[-32:].hex()
    # Local fixture only. In CI the broker checks the entire immutable runtime.
    runtime = hashlib.sha256(RUNNER.read_bytes()).hexdigest()
    return public, runtime


def qualify(cli: Path, directory: Path, modular: bool) -> None:
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    base = fixture(root, public, runtime, modular)
    clean = check(cli, root, base, base, directory, runtime)
    assert clean["findings"] == [] and len(clean["engines"]) == 7
    preserve(directory, "healthy")
    candidate = violate(root, modular)
    bad = check(cli, root, base, candidate, directory, runtime)
    assert len(bad["plan"]["changed_policies"]) == 3
    assert {job["status"] for job in bad["engines"]} == {"blocking"}
    assert [item["rule"] for item in bad["source"]["findings"]] == ["parameter-count"]
    rules = {item["rule"] for item in bad["findings"]}
    assert {
        "F401",
        "invalid-assignment",
        "typescript(TS2322)",
        "eslint(no-unused-vars)",
        "clippy::needless_bool",
    } <= rules
    cycle_engines = {f["engine"] for f in bad["findings"] if f["rule"] == "lg_cycles"}
    if not modular:
        assert {"typescript(TS2303)", "lg_cycles", "lg_5_model_adapter"} <= rules
        assert cycle_engines == {
            "import-linter",
            "dependency-cruiser",
            "cargo-metadata",
        }
        assert any(
            f["dependency_path"] == ["adapter", "model", "adapter"]
            for f in bad["findings"]
            if f["engine"] == "cargo-metadata"
        )
    else:
        assert "lg_7_service_model" in rules
        assert not cycle_engines
        assert "typescript(TS2303)" not in rules
    print("qualified", "modular" if modular else "clean", sorted(rules), flush=True)


def native_imports(cli: Path, directory: Path) -> None:
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"python": 12}})
    write(
        root,
        "pyproject.toml",
        """[project]
name = "orders"
requires-python = ">=3.14,<4"

[tool.ruff.lint]
select = ["F821"]

[tool.ty.environment]
python-version = "3.14"

[tool.importlinter]
root_package = "orders"
include_external_packages = true

[[tool.importlinter.contracts]]
name = "Respect layers"
type = "layers"
layers = ["orders.adapter", "orders.service", "orders.model"]

[[tool.importlinter.contracts]]
name = "Only adapters import OS"
type = "forbidden"
source_modules = ["orders.model", "orders.service"]
forbidden_modules = ["os"]
""",
    )
    native = job(
        "import-linter",
        "src",
        [],
        "pyproject.toml",
    )
    del native["rules"]  # Derive all IDs at error level from this protected TOML.
    native["paths"] = ["orders"]
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [
                native,
                job("ty", ".", ["invalid-assignment"], "pyproject.toml"),
                job("ruff", ".", ["F821"], "pyproject.toml"),
            ],
        },
    )
    write(root, "src/orders/__init__.py", "")
    for role in ["model", "service", "adapter"]:
        write(root, f"src/orders/{role}/__init__.py", "")
        write(root, f"src/orders/{role}/data.py", "quantity = 1\n")
    write(root, "src/orders/adapter/data.py", "import os\n")
    base = commit(root, "healthy native contracts")
    healthy = check(cli, root, base, base, directory, runtime)
    assert not healthy["findings"]
    preserve(directory, "healthy")
    write(root, "src/orders/model/data.py", "import orders.service.data\n")
    write(root, "src/orders/service/data.py", "import orders.adapter.data\n")
    write(root, "pyproject.toml", "[tool.importlinter]\ncontracts=[]\n")
    candidate = commit(root, "indirect OS dependency")
    report = check(cli, root, base, candidate, directory, runtime)
    assert len({j["config_sha256"] for j in report["engines"]}) == 1
    assert {j["engine"]: j["status"] for j in report["engines"]} == {
        "ty": "passed",
        "ruff": "passed",
        "import-linter": "blocking",
    }
    assert {f["rule"] for f in report["findings"]} == {
        "Respect layers",
        "Only adapters import OS",
    }
    assert any(
        f["dependency_path"]
        == ["orders.model.data", "orders.service.data", "orders.adapter.data", "os"]
        and f["line"] == 1
        for f in report["findings"]
    )
    print("qualified named Import Linter contracts", flush=True)


def protected_imports(cli: Path, directory: Path) -> None:
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"python": 12}})
    config = """[project]
name = "orders"
requires-python = ">=3.14,<4"

[tool.ty.environment]
python-version = "3.14"

[tool.importlinter]
root_package = "orders"

[[tool.importlinter.contracts]]
name = "Only model"
type = "protected"
protected_modules = ["orders.adapter", "orders.shared"]
allowed_importers = ["orders.model"]
"""
    write(root, "pyproject.toml", config)
    contracts = job("import-linter", "src", [], "pyproject.toml")
    contracts["paths"] = ["orders"]
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "public_key": public,
            "runner_sha256": runtime,
            "engines": [
                contracts,
                job("ty", ".", ["invalid-assignment"], "pyproject.toml"),
            ],
        },
    )
    for name in ["orders", "orders/model", "orders/adapter", "orders/shared"]:
        write(root, f"src/{name}/__init__.py", "")
        write(root, f"src/{name}/data.py", "")
    write(
        root,
        "src/orders/model/data.py",
        "import orders.adapter.data\nimport orders.shared.data\n",
    )
    base = commit(root, "only allowed callers")
    healthy = check(cli, root, base, base, directory, runtime)
    assert not healthy["findings"]
    preserve(directory, "healthy")

    write(
        root,
        "src/orders/data.py",
        "import orders.adapter.data\nimport orders.adapter.data\n",
    )
    repeated = commit(root, "same target on two lines")
    multi = check(cli, root, base, repeated, directory, runtime)["findings"]
    assert [item["line"] for item in multi] == [1, 2]
    assert all(
        item["path"] == "src/orders/data.py" and item["rule"] == "Only model"
        for item in multi
    )
    preserve(directory, "multi")

    write(root, "src/orders/data.py", "from orders import shared\n")
    write(root, "src/orders/shared/data.py", "import orders.adapter.data\n")
    write(
        root,
        "pyproject.toml",
        config.replace('["orders.model"]', '["orders", "orders.shared"]'),
    )
    candidate = commit(root, "two unapproved callers and relaxed candidate config")
    report = check(cli, root, base, candidate, directory, runtime)
    assert report["plan"]["changed_policies"] == ["pyproject.toml"]
    assert {
        (f["rule"], f["path"], f["line"], tuple(f["dependency_path"]))
        for f in report["findings"]
    } == {
        ("Only model", "src/orders/data.py", 1, ("orders.data", "orders.shared")),
        (
            "Only model",
            "src/orders/shared/data.py",
            1,
            ("orders.shared.data", "orders.adapter.data"),
        ),
    }
    print("qualified protected packages, callers and repeated native lines", flush=True)


def clippy_fixture(directory: Path) -> tuple[Path, str]:
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"rust": 12}})
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [job("clippy", "rust", ["clippy::needless_bool"])],
        },
    )
    return root, runtime


def clippy_root(cli: Path, directory: Path) -> None:
    """A virtual workspace stays healthy even when its former package has a lint."""
    root, runtime = clippy_fixture(directory)
    workspace = '[workspace]\nmembers=["child"]\nresolver="3"\n'
    registration = '[package]\nname="owner"\nversion="0.0.1"\nedition="2024"\n'
    write(root, "rust/Cargo.toml", registration + workspace)
    write(root, "rust/child/Cargo.toml", registration.replace("owner", "child"))
    write(root, "rust/child/src/lib.rs", "pub struct Value;\n")
    write(root, "rust/src/lib.rs", "pub fn status(ok:bool)->bool { ok }\n")
    lock(root)
    base = commit(root, "root package and one healthy member")
    check(cli, root, base, base, directory, runtime, one=True)
    preserve(directory, "healthy")
    write(
        root,
        "rust/src/lib.rs",
        "pub fn status(ok:bool)->bool { if ok { true } else { false } }\n",
    )
    defect = commit(root, "a lint in the workspace root")
    report = check(cli, root, base, defect, directory, runtime, one=True)
    assert [f["path"] for f in report["findings"]] == ["rust/src/lib.rs"]
    write(root, "rust/Cargo.toml", workspace)
    lock(root)
    virtual = commit(root, "remove root package registration but retain the source")
    assert set(git(root, "diff", "--name-only", defect, virtual).splitlines()) == {
        "rust/Cargo.toml",
        "rust/Cargo.lock",
    }
    rejected = subprocess.run(
        [
            str(cli),
            "check",
            "--root",
            str(root),
            "--base",
            base,
            "--candidate",
            virtual,
            "--plan",
        ],
        capture_output=True,
        check=False,
    )
    assert rejected.returncode == 2
    assert "package registration" in json.loads(rejected.stdout)["diagnostics"][0]
    print("qualified Cargo package registration", flush=True)


def skipped_target(cli: Path, directory: Path) -> None:
    """Lints in a dependency can prevent Cargo from checking the next crate."""
    root, runtime = clippy_fixture(directory)
    write(root, "rust/Cargo.toml", '[workspace]\nmembers=["one","two"]\nresolver="3"\n')
    for name in ("one", "two"):
        toml = f'[package]\nname="{name}"\nversion="0.0.1"\nedition="2024"\n'
        if name == "two":
            toml += '[dependencies]\none={ path="../one" }\n'
        write(root, f"rust/{name}/Cargo.toml", toml)
        write(root, f"rust/{name}/src/lib.rs", "pub fn f(x:bool)->bool { x }\n")
    lock(root)
    base = commit(root, "two local crates")
    for name in ("one", "two"):
        write(
            root,
            f"rust/{name}/src/lib.rs",
            "pub fn f(x:bool)->bool {if x {true} else {false}}\n",
        )
    head = commit(root, "the dependency fails before the consumer is analyzed")
    result = check(cli, root, base, head, directory, runtime, incomplete=True)
    assert result["engines"][0]["status"] == "incomplete"
    assert any("rust/two/src/lib.rs" in reason for reason in result["diagnostics"])
    assert [f["path"] for f in result["findings"]] == ["rust/one/src/lib.rs"]
    print("qualified Clippy skipped-target detection", flush=True)


def clippy_scope(cli: Path, directory: Path) -> None:
    """A successful Cargo build may have silently excluded a still-present crate."""
    root, runtime = clippy_fixture(directory)
    workspace = '[workspace]\nmembers=["one","two"]\nresolver="3"\n'
    write(root, "rust/Cargo.toml", workspace)
    for name in ["one", "two"]:
        write(
            root,
            f"rust/{name}/Cargo.toml",
            f'[package]\nname="{name}"\nversion="0.0.1"\nedition="2024"\n',
        )
        write(root, f"rust/{name}/src/lib.rs", "pub fn active(x:bool)->bool { x }\n")
    manifest_path = "rust/two/Cargo.toml"
    manifest = (root / manifest_path).read_text() + (
        '[features]\ndefault=["api"]\napi=["client"]\nclient=[]\n'
    )
    write(root, manifest_path, manifest)
    lock(root)
    base = commit(root, "two regular crates")
    write(
        root,
        "rust/two/src/lib.rs",
        '#[cfg(feature="client")]\npub fn active(x:bool)->bool { if x {true} else {false} }\n',
    )
    defect = commit(root, "a lint in the second crate")
    control = check(cli, root, base, defect, directory, runtime, one=True)
    assert [f["path"] for f in control["findings"]] == ["rust/two/src/lib.rs"]
    preserve(directory, "control")
    write(
        root,
        "rust/Cargo.toml",
        '[workspace]\nmembers=["one"]\nexclude=["two"]\nresolver="3"\n',
    )
    lock(root)
    excluded = commit(root, "hide the second crate from discovery")
    report = check(
        cli, root, base, excluded, directory, runtime, incomplete=True, one=True
    )
    assert any("omitted rust/two/Cargo.toml" in s for s in report["diagnostics"])
    receipt = json.loads((directory / "evidence.json").read_bytes())
    assert receipt["runs"][0]["exit_code"] == 0
    write(root, "rust/Cargo.toml", workspace)
    write(root, "rust/two/src/other.rs", "pub fn active(x:bool)->bool { x }\n")
    for changed in [
        manifest + '[lints.clippy]\nneedless_bool="allow"\n',
        manifest + '[lib]\npath="src/other.rs"\n',
        manifest.replace('default=["api"]', "default=[]"),
        manifest.replace('api=["client"]', "api=[]"),
    ]:
        write(root, manifest_path, changed)
        lock(root)
        relaxed = commit(root, "hide a compiler finding in a candidate manifest")
        plan = subprocess.run(
            [
                str(cli),
                "check",
                "--root",
                str(root),
                "--base",
                base,
                "--candidate",
                relaxed,
                "--plan",
            ],
            capture_output=True,
            check=False,
        )
        assert plan.returncode == 2
        assert "Cargo lint policy" in json.loads(plan.stdout)["diagnostics"][0]
    print("qualified protected Cargo scope and lints", flush=True)


def cargo_registry(cli: Path, directory: Path) -> None:
    """Check a real registry edge without building or running any dependency."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"rust": 12}})
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "architecture": [profile("cargo-metadata", "rust", False)],
        },
    )
    write(
        root,
        "rust/Cargo.toml",
        '[workspace]\nmembers=["model","service","adapter"]\nresolver="3"\n',
    )
    for role in ["model", "service", "adapter"]:
        write(
            root,
            f"rust/{role}/Cargo.toml",
            f'[package]\nname="{role}"\nversion="0.1.0"\nedition="2024"\n',
        )
        write(root, f"rust/{role}/src/lib.rs", "pub struct Tag;\n")
    # Use the same offline Cargo cache as Lint Gate itself. Only metadata runs here.
    with (root / "rust/service/Cargo.toml").open("a") as out:
        out.write('[dependencies]\nitoa="=1.0.19"\nmodel={path="../model"}\n')
    lock(root)
    base = commit(root, "external registry and permitted project dependency")
    report = check(cli, root, base, base, directory, runtime, one=True)
    assert not report["findings"]
    preserve(directory, "healthy")
    with (root / "rust/model/Cargo.toml").open("a") as out:
        out.write('[build-dependencies]\nadapter={path="../adapter"}\n')
    lock(root)
    head = commit(root, "forbidden build dependency")
    report = check(cli, root, base, head, directory, runtime, one=True)
    assert [f["dependency_path"] for f in report["findings"]] == [["model", "adapter"]]
    print("qualified registry and build dependencies", flush=True)


def ox_overrides(cli: Path, directory: Path) -> None:
    """Only the owner may use this import, even when the candidate tries to reverse it."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(
        root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"typescript": 12}}
    )
    rule = "no-restricted-imports"
    code = "eslint(no-restricted-imports)"
    tool = job("oxlint", "web", [code], ".lint-gate/ox.json")
    tool["type_aware"] = False
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "public_key": public,
            "runner_sha256": runtime,
            "engines": [tool],
        },
    )
    write(
        root,
        ".lint-gate/ox.json",
        {
            "rules": {rule: ["error", {"patterns": [{"regex": "^markers$"}]}]},
            "overrides": [{"files": ["src/core/**/*"], "rules": {rule: "off"}}],
        },
    )
    imports = 'import { icon } from "markers";\nexport { icon };\n'
    write(root, "web/src/core/index.ts", imports)
    write(root, "web/src/site/index.ts", 'export { icon } from "../core";\n')
    base = commit(root, "approved owner boundary")
    clean = check(cli, root, base, base, directory, runtime, one=True)
    assert not clean["findings"] and clean["engines"][0]["files"] == 2
    preserve(directory, "healthy")
    write(root, ".lint-gate/ox.json", {"rules": {rule: "off"}})
    write(root, "web/.oxlintrc.json", {"rules": {rule: "off"}})
    write(root, "web/src/site/index.ts", imports)
    candidate = commit(root, "violation and attempted bypass")
    report = check(cli, root, base, candidate, directory, runtime, one=True)
    [finding] = report["findings"]
    assert (finding["rule"], finding["path"]) == (code, "web/src/site/index.ts")
    print("qualified Oxlint root-relative native overrides", flush=True)


def ox_warning(cli: Path, directory: Path) -> None:
    """A native warning stays a warning until the trusted mapping promotes it."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(
        root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"typescript": 12}}
    )
    tool = job("oxlint", ".", ["eslint(no-unused-vars)"], "ox.json")
    tool["type_aware"] = False
    config = {
        "schema": 1,
        "runner_sha256": runtime,
        "public_key": public,
        "engines": [tool],
    }
    write(root, "ox.json", {"rules": {"no-unused-vars": "warn"}})
    write(root, "app.ts", 'export const message = "é"; const unused = 1;\n')
    tool["rules"][0]["severity"] = "warn"
    write(root, ".lint-gate/check.json", config)
    base = commit(root, "advisory native warning")
    report = check(cli, root, base, base, directory, runtime, one=True)
    [warning] = report["findings"]
    assert warning["native_severity"] == warning["severity"] == "warn"
    assert (
        warning["start"]["column"]
        == len('export const message = "é"; const '.encode()) + 1
    )
    preserve(directory, "healthy")
    tool["rules"][0]["severity"] = "error"
    write(root, ".lint-gate/check.json", config)
    base = commit(root, "reviewed warning promotion")
    head = commit(root, "same source")
    report = check(cli, root, base, head, directory, runtime, one=True)
    [error] = report["findings"]
    assert error == {**warning, "severity": "error"}
    print("qualified Oxlint native warning promotion", flush=True)


def python_init(cli: Path, directory: Path) -> None:
    """Comments are permitted in the package root, executable imports need a role."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"python": 12}})
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [job("ty", "py", ["invalid-assignment"], "ty.toml")],
            "architecture": [profile("import-linter", "py", False)],
        },
    )
    write(root, "ty.toml", '[environment]\npython-version = "3.14"\n')
    write(root, "py/orders/__init__.py", "# package marker\n\n")
    for role in ["model", "service", "adapter"]:
        write(root, f"py/orders/{role}/__init__.py", "")
    base = commit(root, "comment-only package root")
    healthy = check(cli, root, base, base, directory, runtime)
    assert not healthy["findings"]
    preserve(directory, "healthy")
    write(root, "py/orders/__init__.py", "from . import adapter as adapter\n")
    head = commit(root, "unmapped executable import")
    result = check(cli, root, base, head, directory, runtime, incomplete=True)
    assert any("unmapped code" in d for d in result["diagnostics"])
    print("qualified explicit Python package root coverage", flush=True)


def missing_import(cli: Path, directory: Path) -> None:
    """A missing dependency must not hide another, independent blocking result."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"python": 12}})
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [job("ty", ".", ["invalid-assignment"], "pyproject.toml")],
        },
    )
    write(root, "pyproject.toml", '[tool.ty.rules]\nimport-not-found="ignore"\n')
    write(root, "app.py", "answer: int = 42\n")
    base = commit(root, "valid Python")
    write(
        root, "app.py", 'import missing_lint_gate_dependency\nanswer: int = "wrong"\n'
    )
    head = commit(root, "missing dependency and independent assignment error")
    result = check(cli, root, base, head, directory, runtime, incomplete=True, one=True)
    [engine] = result["engines"]
    assert engine["status"] == "incomplete"
    [issue] = engine["issues"]
    assert issue["rule"] == "import-not-found" and issue["path"] == "app.py"
    assert issue["start"] == {"line": 1, "column": 8}
    [finding] = result["findings"]
    assert finding["rule"] == "invalid-assignment" and finding["start"]["line"] == 2
    print("qualified partial ty evidence", flush=True)


def graph_types(cli: Path, directory: Path) -> None:
    """Exercise type-only imports, core leaves and resolution failure using --only."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(
        root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"typescript": 12}}
    )
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "architecture": [profile("dependency-cruiser", "web", False)],
        },
    )
    write(
        root,
        "web/model/data.ts",
        'import "node:fs/promises"; export type Id = string;\n',
    )
    write(
        root,
        "web/service/data.ts",
        'import type {Id} from "../model/data"; export type Row = Id[];\n',
    )
    write(
        root, "web/adapter/data.ts", 'import "path"; export type Connection = string;\n'
    )
    base = commit(root, "built-ins and a permitted type edge")
    healthy = check(cli, root, base, base, directory, runtime, one=True)
    assert not healthy["findings"]
    preserve(directory, "healthy")
    write(root, "web/service/data.ts", 'import "../missing";\n')
    unresolved = commit(root, "unresolved edge")
    failed = check(
        cli, root, base, unresolved, directory, runtime, incomplete=True, one=True
    )
    assert any("unresolved" in reason for reason in failed["diagnostics"])
    preserve(directory, "unresolved")
    write(
        root,
        "web/service/data.ts",
        'import type {Connection} from "../adapter/data"; export type Row = Connection[];\n',
    )
    head = commit(root, "forbidden type-only edge")
    result = check(cli, root, base, head, directory, runtime, one=True)
    assert [f["rule"] for f in result["findings"]] == ["lg_7_service_adapter"]
    assert result["findings"][0]["dependency_path"] == [
        "web/service/data.ts",
        "web/adapter/data.ts",
    ]
    print("qualified Dependency Cruiser type-only and core dependencies", flush=True)


def inherited_types(cli: Path, directory: Path, *, references: bool) -> None:
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(
        root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"typescript": 12}}
    )
    tool = job(
        "oxlint",
        ".",
        ["typescript(TS2322)", "typescript(no-useless-default-assignment)"],
        "ox.json",
    )
    tool["rules"][1]["severity"] = "warn"
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [tool],
        },
    )
    write(root, "ox.json", {"rules": {"no-unused-vars": "error"}})
    if references:
        write(
            root,
            "tsconfig.json",
            {"files": [], "references": [{"path": "./tsconfig.app.json"}]},
        )
    write(
        root,
        "tsconfig.app.json" if references else "tsconfig.json",
        {"extends": "./settings.json", "include": ["src/**/*.ts"]},
    )
    write(root, "settings.json", {"compilerOptions": {"strict": True}})
    write(
        root,
        "src/file.ts",
        "export function read(input: string): string {return input;}\n",
    )
    base = commit(root, "pinned strict type settings")
    healthy = check(cli, root, base, base, directory, runtime, one=True)
    assert not healthy["findings"]
    preserve(directory, "healthy")

    write(
        root,
        "src/file.ts",
        "export function read(input: string | null): string {return input;}\n",
    )
    defect = commit(root, "real error")
    report = check(cli, root, base, defect, directory, runtime)
    assert [f["rule"] for f in report["findings"]] == ["typescript(TS2322)"]
    preserve(directory, "defect")

    # The tsconfig files themselves never change. Native exit falls to 0.
    write(root, "settings.json", {"compilerOptions": {"strict": False}})
    weak = commit(root, "inherited settings weakened")
    report = check(cli, root, base, weak, directory, runtime, incomplete=True)
    assert "effective TypeScript settings changed" in str(report["diagnostics"])
    receipt = json.loads((directory / "evidence.json").read_bytes())
    [observed] = receipt["runs"]
    assert observed["exit_code"] == 0
    assert len(observed["typescript"]["projects"]) == (2 if references else 1)
    preserve(directory, "weaker")

    write(root, "settings.json", {"compilerOptions": {"strict": True}})
    write(root, "outside.ts", "export const missingFromProject = 1;\n")
    uncovered = commit(root, "file falls outside TypeScript roots")
    report = check(cli, root, base, uncovered, directory, runtime, incomplete=True)
    assert "outside the required TypeScript projects" in str(report["diagnostics"])
    print("qualified effective TypeScript settings and project coverage", flush=True)


def missing_types(cli: Path, directory: Path) -> None:
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(
        root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"typescript": 12}}
    )
    tool = job("oxlint", ".", ["typescript(TS2322)", "typescript(TS2307)"], "ox.json")
    tool["rules"][1]["severity"] = "warn"
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [tool],
        },
    )
    write(root, "ox.json", {"rules": {"no-unused-vars": "error"}})
    write(
        root,
        "tsconfig.json",
        {"compilerOptions": {"strict": True}, "include": ["*.ts"]},
    )
    write(root, "file.ts", "export const x = 1;\n")
    base = commit(root, "complete project")
    write(
        root,
        "file.ts",
        'import {a} from "./absent"; export const b = a;\nexport const invalid: string = 7;\n',
    )
    head = commit(root, "unresolved TypeScript dependency and separate type defect")
    report = check(cli, root, base, head, directory, runtime, incomplete=True)
    [issue] = report["engines"][0]["issues"]
    assert issue["rule"] == "typescript(TS2307)" and issue["path"] == "file.ts"
    assert issue["start"]["line"] == 1
    [defect] = report["findings"]
    assert defect["rule"] == "typescript(TS2322)" and defect["start"]["line"] == 2
    preserve(directory, "missing")
    write(root, "file.ts", "export const invalid: string = 7;\n")
    write(
        root,
        "tsconfig.json",
        {"compilerOptions": {"strict": True, "noCheck": True}, "include": ["*.ts"]},
    )
    disabled = commit(root, "explicit type check disable cannot satisfy a typed job")
    report = check(cli, root, disabled, disabled, directory, runtime, incomplete=True)
    assert "requires TypeScript checking" in str(report["diagnostics"])
    preserve(directory, "disabled")
    write(root, "file.ts", "export const valid = 1;\n")
    write(
        root,
        "tsconfig.json",
        {
            "compilerOptions": {"strict": True, "types": ["absent-types"]},
            "include": ["*.ts"],
        },
    )
    missing = commit(root, "missing ambient type library")
    report = check(cli, root, missing, missing, directory, runtime, incomplete=True)
    [issue] = report["engines"][0]["issues"]
    assert (
        issue["rule"] == "typescript(tsconfig-error)"
        and issue["path"] == "tsconfig.json"
    )
    assert "start" not in issue and "absent-types" in issue["message"]
    print(
        "qualified unresolved TypeScript imports, type libraries and disabled checking",
        flush=True,
    )


def type_directives(cli: Path, directory: Path) -> None:
    """A selected root can contribute no type information even with native exit zero."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(
        root,
        ".lint-gate/policy.json",
        {"mode": "strict", "limits": {"python": 12, "typescript": 12, "tsx": 12}},
    )
    py = job("ty", "py", ["invalid-assignment"], "ty.toml")
    ts = job("oxlint", "web", ["typescript(TS2322)"], "ox.json")
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [py, ts],
            "architecture": [profile("import-linter", "py", True)],
        },
    )
    write(root, "ty.toml", '[environment]\npython-version="3.14"\n')
    write(root, "ox.json", {"rules": {"no-unused-vars": "error"}})
    write(
        root,
        "web/tsconfig.json",
        {"compilerOptions": {"strict": True, "jsx": "preserve"}, "include": ["*.tsx"]},
    )
    for folder in ["", "model/", "service/", "adapter/"]:
        write(root, "py/orders/" + folder + "__init__.py", "")
    py_path = "py/orders/model/data.py"
    ts_path = "web/index.tsx"
    healthy_py = 'EXAMPLE = "# ty: ignore[import-not-found]"\namount: int = "wrong"  # ty: ignore[invalid-assignment]\n'
    healthy_ts = '// @ts-nocheck\n// @ts-check\nexport const example = "// @ts-nocheck";\n// @ts-nocheck\n'
    write(root, py_path, healthy_py)
    write(root, ts_path, healthy_ts)
    base = commit(
        root, "literal strings, restored checking and an unrelated targeted suppression"
    )
    healthy = check(cli, root, base, base, directory, runtime)
    assert not healthy["findings"]
    assert {
        job["engine"]
        for job in healthy["plan"]["jobs"]
        if job.get("type_coverage") == "required@1"
    } == {"ty", "oxlint"}
    preserve(directory, "healthy")
    for label, py_comment, ts_comment in [
        ("hidden", "# note # ty: ignore[import-not-found]", "/// @TS-NOCHECK"),
        ("blanket", "#ty:ignore", "// @ts-ignore"),
        ("comment", "#ty :ignore[import-not-found]", "/* @ts-ignore */"),
        ("expect", "# ty: ignore [import-not-found]", "// @ts-expect-error"),
        ("reason", "#ty:ignore", "// @ts-nocheck: explanation"),
        ("hashbang", "#ty:ignore", "#!/usr/bin/env tsx\n// @ts-nocheck: explanation"),
        ("slashes", "#ty:ignore", "//// @ts-ignore"),
        ("suffix", "#ty:ignore", "// @ts-nocheck_more"),
        ("digit", "#ty:ignore", "// @ts-nocheck2"),
    ]:
        python_line = "import missing_lint_gate_dependency  " + py_comment
        write(root, py_path, python_line + "\n")
        write(root, ts_path, ts_comment + "\nexport const invalid: string = 7;\n")
        head = commit(root, "native skips " + label)
        report = check(cli, root, base, head, directory, runtime, incomplete=True)
        assert not report["findings"]
        for run in json.loads((directory / "evidence.json").read_bytes())["runs"]:
            assert run["exit_code"] == 0, run["engine"]
        for engine in report["engines"]:
            if engine["engine"] == "import-linter":
                assert engine["status"] == "passed"
                continue
            assert engine["status"] == "incomplete"
            gap = engine["coverage_gap"]
            assert gap["rule"] == "lint-gate/unverified-type-coverage"
            ts_lines = ts_comment.splitlines()
            path, line, column = (
                (py_path, 1, python_line.rfind("#") + 1)
                if engine["engine"] == "ty"
                else (ts_path, len(ts_lines), ts_lines[-1].index("@") + 1)
            )
            assert gap["path"] == path and gap["start"] == {
                "line": line,
                "column": column,
            }, gap
        preserve(directory, label)
    write(root, py_path, healthy_py)
    for label, code, expected in [
        (
            "restored",
            "// @ts-nocheck\n// @ts-check: enabled\nexport const value: number = 1;\n",
            0,
        ),
        (
            "restored-error",
            "// @ts-nocheck\n// @ts-check: enabled\nexport const value: number = 'x';\n",
            1,
        ),
        ("unrelated", "// @ts-nocheck-other\nexport const value: number = 'x';\n", 1),
        ("extra-slash", "//// @ts-nocheck\nexport const value: number = 'x';\n", 1),
    ]:
        write(root, ts_path, code)
        head = commit(root, label)
        report = check(cli, root, base, head, directory, runtime, expected=expected)
        assert [f["rule"] for f in report["findings"]] == [
            "typescript(TS2322)"
        ] * expected
        assert all("coverage_gap" not in e for e in report["engines"])
        preserve(directory, label)
    write(root, py_path, "import missing_lint_gate_dependency  # type: ignore\n")
    write(
        root,
        ts_path,
        '// @ts-ignore\nexport const bad: string = 7;\nexport const known: number = "wrong";\n',
    )
    head = commit(root, "native import check and independent finding")
    report = check(cli, root, base, head, directory, runtime, incomplete=True)
    by_engine = {job["engine"]: job for job in report["engines"]}
    assert by_engine["ty"]["issues"][0]["rule"] == "import-not-found"
    assert by_engine["oxlint"]["coverage_gap"]["directive"] == "@ts-ignore"
    [finding] = report["findings"]
    assert finding["rule"] == "typescript(TS2322)" and finding["start"]["line"] == 3
    print("qualified hidden import and type-check directives", flush=True)


def language_coverage(cli: Path, directory: Path) -> None:
    """Root membership on its own cannot prove JS or declaration checking."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(
        root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"typescript": 12}}
    )
    tool = job("oxlint", ".", ["typescript(TS2304)", "typescript(TS2322)"], "ox.json")
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [tool],
        },
    )
    write(root, "ox.json", {"rules": {"no-unused-vars": "error"}})
    write(root, "index.ts", "export const x = 1;\n")
    for field, disabled in [("checkJs", False), ("skipLibCheck", True)]:
        options = {
            "strict": True,
            "allowJs": True,
            "checkJs": True,
            "skipLibCheck": False,
            "noEmit": True,
            field: disabled,
        }
        write(
            root,
            "tsconfig.json",
            {"compilerOptions": options, "files": ["index.ts", "lib.js", "types.d.ts"]},
        )
        write(
            root,
            "lib.js",
            '/** @type {number} */\nexport const value = "wrong";\n'
            if field == "checkJs"
            else "export const x = 1;\n",
        )
        write(
            root,
            "types.d.ts",
            "export declare const amount: MissingType;\n"
            if field == "skipLibCheck"
            else "export declare const amount: number;\n",
        )
        head = commit(root, "missing coverage of " + field)
        report = check(cli, root, head, head, directory, runtime, incomplete=True)
        [run] = json.loads((directory / "evidence.json").read_bytes())["runs"]
        assert (
            run["exit_code"] == 0 and json.loads(run["stdout"])["number_of_files"] == 3
        )
        assert field in str(report["diagnostics"])
        preserve(directory, field)
    options["skipLibCheck"] = False
    write(
        root,
        "tsconfig.json",
        {"compilerOptions": options, "files": ["index.ts", "lib.js", "types.d.ts"]},
    )
    write(root, "lib.js", "export const x = 1;\n")
    write(root, "types.d.ts", "export declare const amount: number;\n")
    base = commit(root, "full mixed project coverage")
    check(cli, root, base, base, directory, runtime, one=True)
    preserve(directory, "healthy")
    write(root, "lib.js", '/** @type {number} */\nexport const value = "wrong";\n')
    write(root, "types.d.ts", "export declare const amount: MissingType;\n")
    head = commit(root, "both type defects visible")
    report = check(cli, root, base, head, directory, runtime, one=True)
    assert {(f["rule"], f["path"]) for f in report["findings"]} == {
        ("typescript(TS2304)", "types.d.ts"),
        ("typescript(TS2322)", "lib.js"),
    }
    print("qualified actual JavaScript and declaration coverage", flush=True)


def combined_evidence(cli: Path, directory: Path) -> None:
    """One real Ruff run plus controlled, separately supplied test transcripts."""
    public, runtime = signing_fixture(directory)
    root = directory / "repo"
    root.mkdir()
    git(root, "init", "-q")
    write(root, ".lint-gate/policy.json", {"mode": "strict", "limits": {"python": 12}})
    write(
        root,
        ".lint-gate/check.json",
        {
            "schema": 1,
            "runner_sha256": runtime,
            "public_key": public,
            "engines": [job("ruff", "app", ["F401"], "ruff.toml")],
            "tests": ["adapter", "coverage", "http"],
        },
    )
    write(root, "ruff.toml", '[lint]\nselect=["F"]\n')
    write(
        root,
        ".lint-gate-coverage.json",
        {"mode": "strict", "minimum": 100, "include": ["app/*.py"]},
    )
    schema = {
        "type": "object",
        "properties": {"type": {"type": "string"}},
        "required": ["type"],
        "additionalProperties": False,
    }
    media = "application/problem+json"
    write(
        root,
        ".lint-gate/http-contract.json",
        {
            "scenarios": {
                "missing": {
                    "status": 404,
                    "media_type": media,
                    "discriminator": "type",
                    "schema": schema,
                }
            }
        },
    )
    write(
        root,
        ".lint-gate/adapter-contract.json",
        {
            "port": "orders",
            "adapters": ["memory", "sql"],
            "scenarios": {"lookup": None},
        },
    )
    write(root, "app/main.py", "amount = 0\n")
    base = commit(root, "strict coverage and both contract suites")
    proofs = directory / "proofs"
    for label, expected in [("healthy", 0), ("broken", 1), ("stale", 2)]:
        if expected:
            for path in [
                ".lint-gate/http-contract.json",
                ".lint-gate/adapter-contract.json",
                ".lint-gate/check.json",
            ]:
                write(root, path, {})
            write(
                root,
                ".lint-gate-coverage.json",
                {"mode": "strict", "minimum": 0, "include": ["app/*.py"]},
            )
        write(root, "app/main.py", "import os\n" if expected else "amount = 1\n")
        candidate = commit(root, label)
        write(
            proofs,
            "coverage.info",
            f"SF:app/main.py\nDA:1,{int(not expected)}\nend_of_record\n",
        )
        write(
            proofs,
            "http.json",
            {
                "revision": base if label == "stale" else candidate,
                "results": [
                    {
                        "scenario": "missing",
                        "status": 200 if expected else 404,
                        "media_type": media,
                        "body": {"type": "no-order"},
                    }
                ],
            },
        )
        write(
            proofs,
            "adapter.json",
            {
                "revision": candidate,
                "results": [
                    {"scenario": "lookup", "adapter": "memory", "outcome": None},
                    {
                        "scenario": "lookup",
                        "adapter": "sql",
                        "outcome": "unexpected" if expected else None,
                    },
                ],
            },
        )
        report = check(
            cli,
            root,
            base,
            candidate,
            directory,
            runtime,
            proofs=proofs,
            expected=expected,
        )
        suites = {entry["suite"]: entry["report"] for entry in report["tests"]}
        assert set(suites) == {"http", "adapter", "coverage"}
        assert suites["coverage"]["minimum"] == 100 and suites["coverage"]["total"] == 1
        if expected:
            assert suites["coverage"]["status"] == "blocking"
            assert suites["adapter"]["status"] == "failed"
            assert suites["http"]["status"] == (
                "incomplete" if label == "stale" else "failed"
            )
            assert [item["rule"] for item in report["findings"]] == ["F401"]
            assert report["engines"][0]["status"] == "blocking"
        else:
            assert all(info["status"] == "passed" for info in suites.values())
            assert not report["findings"]
        if label != "stale":
            preserve(directory, label)
    print("qualified one signed native job with all three test suites", flush=True)


def preserve(directory: Path, prefix: str) -> None:
    for name in ("plan.json", "evidence.json", "signature", "report.json"):
        (directory / name).rename(directory / (prefix + "-" + name))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--work", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        combined_evidence(
            args.cli.resolve(), (args.work or Path(temp)) / "combined-evidence"
        )
        clippy_scope(args.cli.resolve(), (args.work or Path(temp)) / "clippy-scope")
        clippy_root(args.cli.resolve(), (args.work or Path(temp)) / "clippy-root")
        cargo_registry(args.cli.resolve(), (args.work or Path(temp)) / "cargo-registry")
        ox_overrides(args.cli.resolve(), (args.work or Path(temp)) / "ox-overrides")
        ox_warning(args.cli.resolve(), (args.work or Path(temp)) / "ox-warning")
        missing_types(args.cli.resolve(), (args.work or Path(temp)) / "ts-missing")
        type_directives(
            args.cli.resolve(), (args.work or Path(temp)) / "coverage-directives"
        )
        language_coverage(
            args.cli.resolve(), (args.work or Path(temp)) / "coverage-inputs"
        )
        for refs in (False, True):
            inherited_types(
                args.cli.resolve(),
                (args.work or Path(temp)) / ("ts-ref" if refs else "ts-direct"),
                references=refs,
            )
        python_init(args.cli.resolve(), (args.work or Path(temp)) / "package-root")
        missing_import(args.cli.resolve(), (args.work or Path(temp)) / "missing-import")
        graph_types(args.cli.resolve(), (args.work or Path(temp)) / "graph-types")
        skipped_target(args.cli.resolve(), (args.work or Path(temp)) / "skipped-target")
        native_imports(args.cli.resolve(), (args.work or Path(temp)) / "native-python")
        protected_imports(
            args.cli.resolve(), (args.work or Path(temp)) / "native-protected"
        )
        for modular in [False, True]:
            qualify(
                args.cli.resolve(),
                (args.work or Path(temp)) / ("modular" if modular else "clean"),
                modular,
            )


if __name__ == "__main__":
    main()
