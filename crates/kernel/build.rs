//! Runs the repository checks. Every module and the app depend on the kernel,
//! so nothing else in FINN builds until these pass.

use std::{env, path::PathBuf, process::Command};

fn main() -> Result<(), String> {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").map_err(|error| error.to_string())?;
    let root = PathBuf::from(manifest_dir).join("../..");
    for watched in ["crates", "Cargo.toml", "rustfmt.toml"] {
        println!("cargo::rerun-if-changed={}", root.join(watched).display());
    }

    let mut violations = finn_lint::check(&root).map_err(|error| error.to_string())?;

    let formatted = Command::new(env::var("CARGO").map_err(|error| error.to_string())?)
        .args(["fmt", "--all", "--check"])
        .current_dir(&root)
        .output()
        .map_err(|error| format!("could not run rustfmt: {error}"))?;
    if !formatted.status.success() {
        violations.push("code is not formatted; run `cargo fmt`".to_owned());
    }

    for violation in &violations {
        println!("cargo::error={violation}");
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err("CONSTITUTION.md checks failed".to_owned())
    }
}
