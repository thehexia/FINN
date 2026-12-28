use std::{fs, io, path::Path};

use toml::{Table, Value};

/// Crates that show UI or talk to the desktop, which only the app may use.
const APP_ONLY: &[&str] = &["rfd"];
const CATCH_ALL: &[&str] = &["common", "utils", "util", "shared", "helpers", "misc"];

pub(crate) fn check(root: &Path, dir: &Path, violations: &mut Vec<String>) -> io::Result<()> {
    let path = dir.join("Cargo.toml");
    let shown = path
        .strip_prefix(root)
        .unwrap_or(&path)
        .display()
        .to_string();
    let manifest: Table = fs::read_to_string(&path)?
        .parse()
        .map_err(io::Error::other)?;
    let mut report = |message: String| violations.push(format!("{shown}: {message}"));

    let crate_name = crate::file_name(dir);
    if CATCH_ALL.contains(&crate_name.as_str()) {
        report(format!(
            "`{crate_name}` is a catch-all crate; name a feature"
        ));
    }

    let inherits = manifest
        .get("lints")
        .and_then(|lints| lints.get("workspace"))
        .and_then(Value::as_bool);
    if inherits != Some(true) {
        report("must inherit workspace lints (`[lints] workspace = true`)".to_owned());
    }

    for (key, spec) in dependencies(&manifest) {
        if spec.get("workspace").and_then(Value::as_bool) != Some(true) {
            report(format!("`{key}` must use `workspace = true`"));
        }
        // A renamed dependency is judged by the crate it really is.
        let name = spec.get("package").and_then(Value::as_str).unwrap_or(key);
        if crate_name != "app" && !allowed(&crate_name, name) {
            report(format!("`{name}` is not allowed here"));
        }
    }
    Ok(())
}

fn allowed(crate_name: &str, dependency: &str) -> bool {
    if APP_ONLY.contains(&dependency) {
        return false;
    }
    match dependency.strip_prefix("finn-") {
        None => true,
        Some(internal) => match crate_name {
            "kernel" => internal == "lint",
            "lint" => false,
            _ => internal == "kernel",
        },
    }
}

/// Every dependency in every table, including platform-specific ones.
fn dependencies(manifest: &Table) -> Vec<(&str, &Value)> {
    let targets = manifest
        .get("target")
        .and_then(Value::as_table)
        .into_iter()
        .flat_map(Table::values)
        .filter_map(Value::as_table);

    std::iter::once(manifest)
        .chain(targets)
        .flat_map(|scope| {
            ["dependencies", "dev-dependencies", "build-dependencies"]
                .into_iter()
                .filter_map(|table| scope.get(table)?.as_table())
        })
        .flatten()
        .map(|(key, value)| (key.as_str(), value))
        .collect()
}
