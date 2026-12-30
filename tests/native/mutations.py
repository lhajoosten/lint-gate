"""Re-sign malformed *test* records to get past the signature check and exercise each decoder."""

import argparse
import copy
import json
import subprocess
import tempfile
from collections.abc import Iterator
from pathlib import Path
from typing import Any

if not __debug__:
    raise SystemExit(2)

type Object = dict[str, Any]
type Change = tuple[str, Any]

# JSON pointers to protocol fields from the actual pinned tools, no synthetic success reports.
CHANGES: dict[str, list[Change]] = {
    "cargo-metadata": [
        ("version", 2),
        ("workspace_root", "/elsewhere"),
        ("workspace_members", []),
        ("packages/1/name", "unexpected"),
        ("packages/1/name", "adapter"),
        ("packages/0/id", "orphan"),
        ("resolve/nodes", []),
        ("resolve/nodes/0/dependencies", []),
        ("resolve/nodes/0/deps/0/dep_kinds", []),
        ("resolve/nodes/0/deps/0/dep_kinds/0/kind", "unknown"),
        ("packages/1/manifest_path", "/unreviewed/Cargo.toml"),
    ],
    "dependency-cruiser": [
        ("summary/error", 0),
        ("summary/warn", 1),
        ("summary/advisedExitCode", 0),
        ("summary/optionsUsed/tsPreCompilationDeps", False),
        ("summary/environment/nodeVersionFound", "v22.1.0"),
        ("summary/environment/issues", ["no compiler"]),
        ("summary/environment/transpilersFound", []),
        ("summary/violations/0/rule/severity", "warn"),
        ("summary/violations/0/type", "cycle"),
        ("summary/totalCruised", 0),
        ("summary/totalDependenciesCruised", 0),
        ("summary/environment/version", "other"),
        ("summary/ruleSetUsed/forbidden", []),
        ("summary/ruleSetUsed/forbidden/0/scope", "folder"),
        ("summary/ruleSetUsed/forbidden/0/name", "lg_cycles_replaced"),
        ("summary/ruleSetUsed/forbidden/0/severity", "warn"),
        ("summary/ruleSetUsed/forbidden/0/from", {"path": "^model/"}),
        ("summary/ruleSetUsed/forbidden/0/to", {"circular": False}),
        ("summary/violations", []),
        ("modules/0/source", "missing.ts"),
        ("modules/0/valid", False),
        ("modules/0/coreModule", 1),
        ("modules/0/dependencies/0/dependencyTypes", []),
        ("modules/0/dependencies/0/dependencyTypes", ["core"]),
        ("modules/0/dependencies/0/followable", False),
        ("modules/0/dependencies/0/coreModule", None),
        ("modules/0/dependencies/0/valid", True),
        ("modules/0/dependencies/0/rules", {}),
        ("modules/0/dependencies/0/rules/0/severity", "warn"),
        ("modules/0/dependencies/0/rules/0/name", None),
        ("modules/0/dependencies/0/circular", False),
        ("modules/0/source", "model/index.ts"),
        ("modules/0/dependencies/0/resolved", "outside.ts"),
        ("modules/0/dependencies/0/coreModule", True),
        ("modules/0/dependencies/0/couldNotResolve", None),
        ("modules/0/dependencies/0/couldNotResolve", True),
        ("modules/0/dependencies/0/resolved", "service/index.ts"),
    ],
    "oxlint": [
        ("number_of_files", 0),
        ("number_of_rules", 0),
        ("threads_count", 0),
        ("start_time", -1),
        ("diagnostics/0/code", "new-tool-rule"),
        ("diagnostics/0/severity", "new-level"),
        ("diagnostics/0/filename", "../../oops.ts"),
        ("diagnostics/0/labels", []),
        ("diagnostics/0/labels/0/span/offset", 1000000),
        ("diagnostics/0/labels/0/span/line", 17),
        ("diagnostics/0/labels/0/span/length", 1000000),
        ("diagnostics/0/labels/0/span/column", 9000),
        ("diagnostics/0/code", "typescript(tsconfig-error)"),
        ("diagnostics/0/labels/0/span/length", 2**64 - 1),
    ],
    "ty": [
        ("version", "2.0.0"),
        ("runs", []),
        ("runs/0/tool/driver/name", "other"),
        ("runs/0/tool/driver/version", "other"),
        ("runs/0/tool/driver/rules", []),
        ("runs/0/results/0/locations", []),
        ("runs/0/results/0/level", "unexpected"),
        ("runs/0/results/0/message/text", ""),
        (
            "runs/0/results/0/locations/0/physicalLocation/artifactLocation/uri",
            "http://example.invalid/x",
        ),
        (
            "runs/0/results/0/locations/0/physicalLocation/artifactLocation/uri",
            "file:///tmp/%z",
        ),
        (
            "runs/0/results/0/locations/0/physicalLocation/artifactLocation/uri",
            "file:///tmp/%FF",
        ),
        ("runs/0/results/0/locations/0/physicalLocation/region/startLine", 0),
        ("runs/0/results/0/locations/0/physicalLocation/region/endColumn", 99999),
    ],
    "ruff": [
        ("0/code", "E902"),
        ("0/code", "unknown"),
        ("0/filename", "../elsewhere.py"),
        ("0/location/row", 0),
        ("0/message", ""),
        ("0/message", "X" * 8193),
        ("0/end_location/column", 999),
        ("0/end_location/column", 1),  # F401 starts at column 8
    ],
}


def change(data: Any, pointer: str, value: Any) -> None:
    path = pointer.split("/")
    for key in path[:-1]:
        data = data[int(key)] if isinstance(data, list) else data[key]
    data[path[-1]] = value


def damaged(engine: str, output: str) -> Iterator[tuple[str, str]]:
    yield "truncated", output[: len(output) // 2]
    yield "trailing bytes", output + "\nunexpected"
    if engine == "clippy":
        events = [json.loads(line) for line in output.splitlines()]
        index = next(
            i for i, event in enumerate(events) if event["reason"] == "compiler-message"
        )
        warning_only = copy.deepcopy(events)
        for event in warning_only:
            if event["reason"] == "compiler-message":
                event["message"]["level"] = "warning"
        yield (
            "no native error despite exit 101",
            "\n".join(json.dumps(item) for item in warning_only),
        )
        yield "missing build-finished", "\n".join(output.splitlines()[:-1])
        for package in ["", "fixture"]:
            event = {"reason": "build-script-executed", "package_id": package}
            if package:
                yield "truncated after script", json.dumps(event)
            else:
                yield "empty build-script package", json.dumps(event) + "\n" + output
        for name, value in [
            ("package_id", "unmapped"),
            ("package_id", ""),
            ("target/name", "foreign"),
            ("target/kind", ["other"]),
        ]:
            modified = copy.deepcopy(events)
            change(modified[index], name, value)
            yield name, "\n".join(json.dumps(item) for item in modified)
        dependency = copy.deepcopy(events)
        dependency[index]["package_id"] = "external"
        dependency[index]["target"]["src_path"] = "/external/src/main.rs"
        yield "external diagnostic", "\n".join(json.dumps(item) for item in dependency)
        for path, value in [
            ("code/code", "E0425"),
            ("level", "note"),
            ("spans", []),
            ("spans/0/line_start", 9999),
            ("spans/0/line_end", 9999),
            ("code/code", "Ebad!"),
            ("code/code", "E9"),
            ("spans/0/byte_start", 1000000),
            ("spans/0/file_name", "/tmp/foreign.rs"),
        ]:
            modified = copy.deepcopy(events)
            change(modified[index]["message"], path, value)
            yield path, "\n".join(json.dumps(item) for item in modified)
    elif engine == "import-linter":
        if "Only model BROKEN" in output:
            for label, before, after in [
                (
                    "malformed heading",
                    "Illegal imports of protected package",
                    "Protected module",
                ),
                (
                    "wrong owner",
                    "protected package orders.shared:",
                    "protected package orders.model:",
                ),
                (
                    "target mismatch",
                    "orders.data -> orders.shared",
                    "orders.data -> orders.adapter",
                ),
                (
                    "allowed caller",
                    "orders.data -> orders.shared",
                    "orders.model.data -> orders.shared",
                ),
                (
                    "internal caller",
                    "orders.data -> orders.shared",
                    "orders.shared.data -> orders.shared",
                ),
                (
                    "indirect route",
                    "orders.data -> orders.shared",
                    "orders.data -> orders.model.data (l.1)\n    orders.model.data -> orders.shared",
                ),
                (
                    "unknown path",
                    "orders.data -> orders.shared",
                    "orders.missing -> orders.shared",
                ),
                (
                    "missing line",
                    "orders.data -> orders.shared (l.1)",
                    "orders.data -> orders.shared (1)",
                ),
                ("invalid location pattern", "(l.1)", "(l.1, l.1)"),
                ("unrelated status", "Only model BROKEN", "Something else KEPT"),
            ]:
                assert before in output
                yield label, output.replace(before, after, 1)
            return
        if "Respect layers BROKEN" in output:
            start = output.index("\nRespect layers\n")
            end = output.index("\nOnly adapters import OS\n", start)
            yield (
                "missing native witness group",
                output[:start] + "\nRespect layers\n" + output[end:],
            )
        else:
            yield "more modules than selected", output.replace("8 files", "10 files", 1)
        for before, after in [
            ("orders.adapter.data -> os (l.1)", "orders.adapter.data -> sys (l.1)"),
            ("Contracts\n", "Bad header\n"),
            ("8 files", "1 files"),
            ("lg_cycles BROKEN", "lg_other BROKEN"),
            ("2 kept", "1 kept"),
            ("Broken contracts", "Other contracts"),
            ("0 dependencies.", ""),
            ("2 dependencies.", "0 dependencies."),
            ("in orders.", "in other."),
            ("1 dependency:", "99 dependencies:"),
            ("1 dependency:", "0 dependencies:"),
            ("lg_5_model_service KEPT", "other KEPT"),
            (".model -> .adapter", ".model -> .other"),
            ("orders.adapter.data (l.1)", "orders.adapter.data/unsafe (l.1)"),
            ("orders.adapter.data -> os (l.1)", "orders.adapter.data -> os.? (l.1)"),
            (
                "orders.model is not allowed to import os:",
                "orders.adapter is not allowed to import os:",
            ),
            (
                "orders.model is not allowed to import orders.service:",
                "orders.service is not allowed to import orders.model:",
            ),
            (".model -> .adapter", ".other -> .adapter"),
            ("1 import)", "0 imports)"),
            ("orders.model.data ->", "orders.other.data ->"),
            ("(l.1)", "(l.0)"),
            ("orders.adapter.data (", "orders.adapter.missing ("),
            ("2 dependencies.", "many dependencies."),
            ("8 files,", "many files,"),
            ("-   orders.model.data", "orders.model.data"),
            ("(l.1)", "invalid"),
            ("- .", "- missing "),
            (" -> .adapter", " -> .model"),
            ("-   orders.model.data -> ", "-   orders.model.data "),
            ("Respect layers BROKEN", "Other layer BROKEN"),
            ("Respect layers BROKEN", "Respect layers"),
            ("Only adapters import OS BROKEN", "Respect layers BROKEN"),
            ("3 dependencies.", "0 dependencies."),
            ("orders.service is not allowed", "other.service is not allowed"),
            ("is not allowed to import os:", "is not allowed to import ../os:"),
            ("is not allowed to import orders.adapter:", "forbids orders.adapter:"),
            ("- orders.service.data", "orders.service.data"),
            (
                "orders.model is not allowed to import os:",
                "orders.model is not allowed to import sys:",
            ),
            ("    orders.service.data ->", "    orders.model.data ->"),
            (
                "    orders.adapter.data -> os (l.1)",
                "    orders.adapter.data -> os (l.42)",
            ),
            ("orders.service.data (l.1)", "orders.service.data (" + "9" * 4097 + ")"),
        ]:
            if before in output:
                yield before, output.replace(before, after, 1)
    else:
        for path, value in CHANGES[engine]:
            data = json.loads(output)
            change(data, path, value)
            yield path, json.dumps(data)
        if engine == "cargo-metadata":
            for key in ["packages", "workspace_members", "resolve/nodes"]:
                data = json.loads(output)
                values = (
                    data["resolve"]["nodes"] if key == "resolve/nodes" else data[key]
                )
                values.append(values[0])
                yield "duplicate " + key, json.dumps(data)
            data = json.loads(output)
            data["workspace_members"].append("unknown")
            yield "unknown package", json.dumps(data)
            data = json.loads(output)
            dependency = copy.deepcopy(data["packages"][0])
            dependency.update(
                id="other",
                name="other",
                source=None,
                manifest_path="/unexpected/Cargo.toml",
            )
            data["packages"].append(dependency)
            data["resolve"]["nodes"].append(
                {"id": "other", "dependencies": [], "deps": [], "features": []}
            )
            yield "unmapped path outside workspace", json.dumps(data)
            data = json.loads(output)
            data["packages"][1]["manifest_path"] = data["packages"][0]["manifest_path"]
            yield "duplicate manifest", json.dumps(data)
            data = json.loads(output)
            data["workspace_members"].pop()
            yield "external local path", json.dumps(data)
            data = json.loads(output)
            node = data["resolve"]["nodes"][0]
            node["dependencies"] = ["unknown"]
            node["deps"][0]["pkg"] = "unknown"
            yield "missing dependency id", json.dumps(data)
        if engine == "dependency-cruiser":
            data = json.loads(output)
            typescript = next(
                tool
                for tool in data["summary"]["environment"]["transpilersFound"]
                if tool["name"] == "typescript"
            )
            typescript["available"] = False
            yield "transpiler unavailable", json.dumps(data)
            data = json.loads(output)
            data["modules"][0].update(coreModule=True, dependencyTypes=["local"])
            yield "spurious core classification", json.dumps(data)
            data = json.loads(output)
            unused = next(
                m for m in data["modules"] if m["source"] == "service/index.ts"
            )
            data["modules"].remove(unused)
            data["summary"]["totalCruised"] -= 1
            yield "orphan omitted", json.dumps(data)
            data = json.loads(output)
            data["modules"].append(
                {
                    "source": "service/index.ts",
                    "coreModule": True,
                    "valid": True,
                    "dependencyTypes": ["core"],
                    "dependencies": [],
                }
            )
            data["summary"]["totalCruised"] += 1
            yield "ambiguous local and builtin module", json.dumps(data)
            data = json.loads(output)
            for module in data["modules"]:
                for edge in module["dependencies"]:
                    for rule in edge.get("rules", []):
                        if rule["name"] == "lg_5_model_adapter":
                            rule["name"] = "lg_7_service_adapter"
            for item in data["summary"]["violations"]:
                if item["rule"]["name"] == "lg_5_model_adapter":
                    item["rule"]["name"] = "lg_7_service_adapter"
            yield "native rule contradicts the actual importer", json.dumps(data)
            for module in data["modules"]:
                for edge in module["dependencies"]:
                    for rule in edge.get("rules", []):
                        if rule["name"] == "lg_7_service_adapter":
                            rule["name"] = "lg_5_model_service"
            for item in data["summary"]["violations"]:
                if item["rule"]["name"] == "lg_7_service_adapter":
                    item["rule"]["name"] = "lg_5_model_service"
            yield "native rule contradicts target", json.dumps(data)
            data = json.loads(output)
            data["summary"].update(error=0, advisedExitCode=0, violations=[])
            yield "summary stripped of all native errors", json.dumps(data)
            data = json.loads(output)
            edge = data["modules"][0]["dependencies"][0]
            edge.update(
                coreModule=True,
                followable=False,
                dependencyTypes=["core"],
                valid=True,
                circular=False,
                rules=[],
            )
            yield "local edge labeled as a built-in", json.dumps(data)
            data = json.loads(output)
            next(v for v in data["summary"]["violations"] if v["type"] == "cycle")[
                "to"
            ] = "service/index.ts"
            yield "bad cycle head", json.dumps(data)
            for key, invalid in [
                ("rule/name", "novel"),
                ("to", "service/index.ts"),
                ("cycle", []),
            ]:
                data = json.loads(output)
                target = next(
                    item
                    for item in data["summary"]["violations"]
                    if item["type"] == ("cycle" if key == "cycle" else "dependency")
                )
                change(target, key, invalid)
                yield key, json.dumps(data)


def verify(cli: Path, directory: Path, temp: Path, envelope: Object) -> Object:
    evidence = temp / "receipt"
    signature = temp / "signature"
    evidence.write_text(json.dumps(envelope))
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
    result = subprocess.run(
        [
            str(cli),
            "check",
            "--root",
            str(directory / "repo"),
            "--base",
            envelope["base"],
            "--candidate",
            envelope["candidate"],
            "--evidence",
            str(evidence),
            "--signature",
            str(signature),
        ],
        capture_output=True,
        check=False,
    )
    report = json.loads(result.stdout)
    assert result.returncode == 2 and report["status"] == "incomplete", (
        result.returncode,
        report["status"],
        report["diagnostics"],
    )
    return report


def damaged_types(original: Object) -> Iterator[tuple[str, Object | None]]:
    report = original["typescript"]
    [project] = report["projects"]
    yield "missing TypeScript inventory", None
    yield "wrong TypeScript backend", {**report, "version": "different"}
    yield "empty TypeScript project list", {**report, "projects": []}
    yield "repeated TypeScript project", {**report, "projects": [project, project]}
    yield "too many projects", {**report, "projects": [project] * 18}
    for key in ["candidate", "base"]:
        yield f"truncated {key}", {**report, "projects": [{**project, key: "{"}]}
    data = json.loads(project["candidate"])
    for label, change in [
        ("type checking disabled", {"compilerOptions": {"noCheck": True}}),
        ("empty files", {"files": []}),
        ("invalid project file", {"files": ["../outside.ts"]}),
        ("unsafe project file", {"files": ["./../outside.ts"]}),
        ("duplicate project file", {"files": data["files"] * 2}),
        ("missing planned file", {"files": data["files"][:-1]}),
        ("missing project", {"references": [{"path": "./tsconfig.app.json"}]}),
        ("root references itself", {"references": [{"path": "./tsconfig.json"}]}),
        (
            "reference leaves project",
            {"references": [{"path": "../tsconfig.app.json"}]},
        ),
        ("invalid project suffix", {"references": [{"path": "./tsconfig.bad.js"}]}),
        ("invalid project stem", {"references": [{"path": "./app.json"}]}),
        (
            "reference is outside root",
            {"references": [{"path": "./tsconfig.a/b.json"}]},
        ),
        ("repeated project", {"references": [{"path": "./tsconfig.app.json"}] * 2}),
        ("too many references", {"references": [{"path": "./tsconfig.app.json"}] * 17}),
    ]:
        text = json.dumps({**data, **change})
        yield (
            label,
            {**report, "projects": [{**project, "base": text, "candidate": text}]},
        )
    for label, change in [
        ("compiler configuration", {"compilerOptions": {"strict": False}}),
        ("included roots", {"include": ["src"]}),
        ("project references", {"references": [{"path": "./tsconfig.app.json"}]}),
    ]:
        yield (
            label,
            {
                **report,
                "projects": [{**project, "candidate": json.dumps({**data, **change})}],
            },
        )
    text = json.dumps({**data, "references": [{"path": "./tsconfig.app.json"}]})
    parent = {**project, "base": text, "candidate": text}
    child = {**parent, "config": "tsconfig.app.json"}
    yield "nested references", {**report, "projects": [parent, child]}
    duplicate = {**project, "config": "tsconfig.app.json"}
    yield (
        "two projects own one selected root",
        {**report, "projects": [parent, duplicate]},
    )


def cases(original: Object) -> Iterator[tuple[str, str, str | int | Object | None]]:
    if original["engine"] == "oxlint":
        for tag, broken in damaged_types(original):
            yield tag, "typescript", broken
    if original["engine"] == "ruff":
        yield (
            "unrequested type inventory",
            "typescript",
            {"version": "1", "projects": []},
        )

    output = original["stdout"]
    if original["engine"] == "clippy":
        field = "cargo_inventory"
        yield "empty inventory", field, ""
        yield "truncated inventory", field, original[field][:-3]
        for name, value in [
            ("version", 2),
            ("workspace_root", "/unrelated"),
            ("workspace_members", []),
            ("packages/0/id", "new"),
            ("packages/0/id", ""),
            ("packages", []),
            ("packages/0/targets/0/src_path", "src/lib.rs"),
            ("packages/0/manifest_path", "/other/Cargo.toml"),
            ("packages/0/manifest_path", original["workspace"] + "/Cargo.lock"),
            ("packages/0/targets", []),
            ("packages/0/targets/0/src_path", "/other/file.rs"),
            ("packages/0/targets/0/name", ""),
            ("packages/0/targets/0/kind", []),
        ]:
            inventory = json.loads(original[field])
            change(inventory, name, value)
            yield name, field, json.dumps(inventory)
        inventory = json.loads(original[field])
        inventory["workspace_members"].append(inventory["workspace_members"][0])
        yield "duplicate member", field, json.dumps(inventory)
        inventory = json.loads(original[field])
        inventory["packages"][0]["targets"].append(
            inventory["packages"][0]["targets"][0]
        )
        yield "duplicate target", field, json.dumps(inventory)
        inventory = json.loads(original[field])
        unexpected = copy.deepcopy(inventory["packages"][0]["targets"][0])
        unexpected["name"] = "not-built"
        inventory["packages"][0]["targets"].append(unexpected)
        yield "unobserved target", field, json.dumps(inventory)
    if original["engine"] == "ruff":
        yield "unrequested target inventory", "cargo_inventory", "{}"
    for name, value in damaged(original["engine"], output):
        yield name, "stdout", value
    for name, value in [
        ("exit_code", 73),
        ("elapsed_ms", 2**32),
        ("version", "untrusted"),
        ("workspace", "/a/../b"),
    ]:
        yield name, name, value


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument(
        "--clean-fixture",
        type=Path,
        required=True,
        help="clean/ from qualify.py --work",
    )
    args = parser.parse_args()
    folder = args.clean_fixture.resolve()
    count = run_cases(args.cli.resolve(), folder)
    count += run_cases(args.cli.resolve(), folder.parent / "native-python", named=True)
    count += run_cases(
        args.cli.resolve(), folder.parent / "native-protected", named=True
    )
    missing_root(args.cli.resolve(), folder.parent / "clippy-root")
    print("verified incomplete outcomes", count + 1, flush=True)


def missing_root(cli: Path, folder: Path) -> None:
    """An incomplete target inventory cannot turn a real package into a virtual root."""
    envelope = json.loads((folder / "evidence.json").read_bytes())
    [run] = envelope["runs"]
    inventory = json.loads(run["cargo_inventory"])
    [owner] = [pkg for pkg in inventory["packages"] if pkg["name"] == "owner"]
    inventory["packages"].remove(owner)
    inventory["workspace_members"].remove(owner["id"])
    run["cargo_inventory"] = json.dumps(inventory)
    with tempfile.TemporaryDirectory() as temp:
        report = verify(cli, folder, Path(temp), envelope)
    assert report["engines"][0]["status"] == "incomplete"
    assert any("Cargo omitted rust/Cargo.toml" in s for s in report["diagnostics"])


def run_cases(cli: Path, folder: Path, *, named: bool = False) -> int:
    envelope = json.loads((folder / "evidence.json").read_bytes())
    count = 0
    with tempfile.TemporaryDirectory() as temp:
        for index, original in enumerate(envelope["runs"]):
            engine = original["engine"]
            if named and engine != "import-linter":
                continue
            for label, key, value in cases(original):
                test = copy.deepcopy(envelope)
                test["runs"][index][key] = value
                try:
                    report = verify(cli, folder, Path(temp), test)
                    assert any(
                        job["id"] == original["id"] and job["status"] == "incomplete"
                        for job in report["engines"]
                    ), report["diagnostics"]
                    assert any(
                        str(x).startswith(original["id"] + ":")
                        for x in report["diagnostics"]
                    )
                    count += 1
                except AssertionError as error:
                    raise AssertionError((engine, label, error)) from error
            print(folder.name, engine, count, flush=True)
    return count


if __name__ == "__main__":
    main()
