//! Reviewed N-API loader for oxc-parser 0.165.1 on Linux x86_64 glibc.
//! Keep all edges and violations. Only the exact absent alternative probes
//! are conditional, and only when both active imports resolve.
use crate::check::digest;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

const LOADER: &str =
    "node_modules/.pnpm/oxc-parser@0.165.1/node_modules/oxc-parser/src-js/bindings.js";
const LOADER_SHA: &str = "ad34b44b8c1f8934f919cda1d84bcce76fe1139b715a148af871c15136d8d9bf";
const NATIVE: &str = "@oxc-parser/binding-linux-x64-gnu";
const BINARY: &str = "node_modules/.pnpm/@oxc-parser+binding-linux-x64-gnu@0.165.1/node_modules/@oxc-parser/binding-linux-x64-gnu/parser.linux-x64-gnu.node";
const BINARY_SHA: &str = "3e4c08c74fc4727fddeb7c56c16a86febce5863bf73e006b8c8ea8291eba6914";
// SHA-256 of sorted, newline-separated specifiers, without a trailing newline.
const ALTERNATIVES: &str = "1846d3af3c75ba3c8ed4b5637108c237039e0efcf4f7c683efd1bc18bf975dc1";

pub(super) fn verified(root: &Path, report: &Value) -> Option<()> {
    let modules = report["modules"].as_array()?;
    let mut leaves = BTreeSet::new();
    let mut probes = BTreeSet::new();
    let mut active = false;
    for module in modules {
        let source = module["source"].as_str()?;
        if module["couldNotResolve"] == true {
            leaves.insert(source);
        }
        let deps = module["dependencies"].as_array()?;
        if source == LOADER {
            active = active_binding(deps);
        }
        record_probes(source, deps, &mut probes)?;
    }
    verify_files(root)?;
    match_probes(active, probes, leaves)
}
fn record_probes<'a>(
    source: &str,
    deps: &'a [Value],
    probes: &mut BTreeSet<&'a str>,
) -> Option<()> {
    for d in deps {
        if d["couldNotResolve"] != true {
            continue;
        }
        if source != LOADER || d["module"] != d["resolved"] {
            return None;
        }
        probes.insert(d["module"].as_str()?);
    }
    Some(())
}
fn match_probes(active: bool, probes: BTreeSet<&str>, leaves: BTreeSet<&str>) -> Option<()> {
    if !active || probes != leaves || probes.len() != 82 {
        return None;
    }
    let names = probes.into_iter().collect::<Vec<_>>().join("\n");
    if digest(names.as_bytes()) != ALTERNATIVES {
        return None;
    }
    Some(())
}
fn verify_files(root: &Path) -> Option<()> {
    for (path, sha) in [(LOADER, LOADER_SHA), (BINARY, BINARY_SHA)] {
        if digest(&std::fs::read(root.join(path)).ok()?) != sha {
            return None;
        }
    }
    Some(())
}

fn active_binding(deps: &[Value]) -> bool {
    let resolved = |name: &str, path: &str| {
        deps.iter()
            .any(|d| d["module"] == name && d["resolved"] == path && d["couldNotResolve"] == false)
    };
    let directory = BINARY.rsplit_once('/').expect("fixed package path").0;
    resolved(NATIVE, BINARY)
        && resolved(
            &format!("{NATIVE}/package.json"),
            &format!("{directory}/package.json"),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn conditional_probes_belong_only_to_the_verified_loader() {
        let edges = [
            json!({"module":"./parser.android-arm64.node","resolved":"./parser.android-arm64.node","couldNotResolve":true}),
        ];
        let mut probes = BTreeSet::new();
        assert!(record_probes("src/main.ts", &edges, &mut probes).is_none());
        assert!(record_probes(LOADER, &edges, &mut probes).is_some());
        assert!(match_probes(true, probes.clone(), probes).is_none());
    }
    #[test]
    fn require_the_native_binary_and_its_manifest() {
        let path = BINARY.rsplit_once('/').unwrap().0;
        let mut edges = [
            json!({"module":NATIVE,"resolved":BINARY,"couldNotResolve":false}),
            json!({"module":format!("{NATIVE}/package.json"),"resolved":format!("{path}/package.json"),"couldNotResolve":false}),
        ];
        assert!(active_binding(&edges));
        assert!(!active_binding(&edges[..1]));
        edges[0]["couldNotResolve"] = json!(true);
        assert!(!active_binding(&edges));
    }
}
