//! Checks the rules in `CONSTITUTION.md` that the compiler and Clippy cannot.
//! The kernel's build script runs them, so they gate every build.

mod manifest;
mod source;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Returns one message per broken rule in the workspace at `root`.
///
/// # Errors
/// If the workspace cannot be read.
pub fn check(root: &Path) -> io::Result<Vec<String>> {
    let mut violations = Vec::new();
    let crates = root.join("crates");

    for dir in subdirectories(&crates)? {
        let name = file_name(&dir);
        if !["app", "kernel", "lint", "modules", "twain-sys"].contains(&name.as_str()) {
            violations.push(format!(
                "crates/{name}: new crates belong in crates/modules/"
            ));
        }
    }

    let mut members: Vec<PathBuf> = ["app", "kernel", "lint", "twain-sys"]
        .into_iter()
        .map(|name| crates.join(name))
        .collect();
    members.extend(subdirectories(&crates.join("modules"))?);

    for dir in members
        .iter()
        .filter(|dir| dir.join("Cargo.toml").is_file())
    {
        manifest::check(root, dir, &mut violations)?;
        source::check(root, dir, &mut violations)?;
    }
    Ok(violations)
}

fn subdirectories(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "[package]\nname = \"finn-a\"\n[lints]\nworkspace = true\n";

    fn violations(files: &[(&str, &str)]) -> Vec<String> {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("crates/modules")).unwrap();
        for (path, text) in files {
            let path = root.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        check(root.path()).unwrap()
    }

    fn assert_one(files: &[(&str, &str)], expected: &str) {
        let found = violations(files);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains(expected), "{found:?}");
    }

    fn module(extra: &str) -> String {
        format!("{GOOD}{extra}")
    }

    #[test]
    fn this_repository_passes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        assert_eq!(check(&root).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_clean_module_passes() {
        let text = module("[dependencies]\nfinn-kernel.workspace = true\n");
        assert!(violations(&[("crates/modules/a/Cargo.toml", &text)]).is_empty());
    }

    #[test]
    fn modules_cannot_depend_on_each_other() {
        for table in [
            "[dependencies]",
            "[dev-dependencies]",
            "[build-dependencies]",
            "[target.'cfg(unix)'.dependencies]",
        ] {
            let text = module(&format!("{table}\nfinn-b.workspace = true\n"));
            assert_one(&[("crates/modules/a/Cargo.toml", &text)], "finn-b");
        }
    }

    #[test]
    fn renaming_a_dependency_does_not_hide_it() {
        let text = module("[dependencies]\nother = { workspace = true, package = \"finn-b\" }\n");
        assert_one(&[("crates/modules/a/Cargo.toml", &text)], "finn-b");
    }

    #[test]
    fn versions_must_come_from_the_workspace() {
        let text = module("[dependencies]\nserde = \"1\"\n");
        assert_one(&[("crates/modules/a/Cargo.toml", &text)], "workspace");
    }

    #[test]
    fn dialogs_belong_to_the_app() {
        let text = module("[dependencies]\nrfd.workspace = true\n");
        assert_one(&[("crates/modules/a/Cargo.toml", &text)], "rfd");
    }

    #[test]
    fn lints_must_be_inherited() {
        let text = "[package]\nname = \"finn-a\"\n";
        assert_one(&[("crates/modules/a/Cargo.toml", text)], "lints");
    }

    #[test]
    fn catch_all_crates_are_rejected() {
        let text = GOOD.replace("finn-a", "finn-utils");
        assert_one(&[("crates/modules/utils/Cargo.toml", &text)], "catch-all");
    }

    #[test]
    fn crates_stay_in_their_place() {
        assert_one(&[("crates/extra/Cargo.toml", GOOD)], "crates/modules/");
    }

    #[test]
    fn listening_on_all_interfaces_is_rejected() {
        for code in ["Ipv4Addr::UNSPECIFIED", "\"0.0.0.0:80\""] {
            assert_one(
                &[
                    ("crates/modules/a/Cargo.toml", GOOD),
                    ("crates/modules/a/src/lib.rs", code),
                ],
                "loopback",
            );
        }
    }

    #[test]
    fn only_the_scanner_may_use_the_native_crate() {
        let text = module("[dependencies]\nfinn-twain-sys.workspace = true\n");
        assert!(violations(&[("crates/modules/scanner/Cargo.toml", &text)]).is_empty());
        assert_one(&[("crates/modules/a/Cargo.toml", &text)], "finn-twain-sys");
        assert_one(&[("crates/app/Cargo.toml", &text)], "finn-twain-sys");
    }

    #[test]
    fn the_native_crate_may_only_relax_the_unsafe_ban() {
        let workspace = "[workspace.lints.rust]\nunsafe_code = \"forbid\"\nunused = \"deny\"\n";
        let package = "[package]\nname = \"finn-twain-sys\"\n";
        let copied = format!("{package}[lints.rust]\nunused = \"deny\"\n");
        let files = |manifest| {
            violations(&[
                ("Cargo.toml", workspace),
                ("crates/twain-sys/Cargo.toml", manifest),
            ])
        };
        assert!(files(&copied).is_empty());
        assert_eq!(files(package).len(), 1);
    }

    #[test]
    fn large_files_are_rejected() {
        let code = "//\n".repeat(401);
        assert_one(
            &[
                ("crates/modules/a/Cargo.toml", GOOD),
                ("crates/modules/a/src/lib.rs", &code),
            ],
            "400",
        );
    }
}
