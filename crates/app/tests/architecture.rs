//! Keeps the monolith modular: modules may use the kernel, never each other.

use std::{fs, path::Path};

#[test]
fn modules_only_depend_on_the_kernel() {
    let modules = Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules");
    let mut checked = 0;
    for entry in fs::read_dir(modules).unwrap() {
        let manifest = entry.unwrap().path().join("Cargo.toml");
        let Ok(text) = fs::read_to_string(&manifest) else {
            continue;
        };
        for line in text.lines().filter(|line| line.starts_with("finn")) {
            assert!(
                line.starts_with("finn-kernel"),
                "{} must not depend on another module: {line}",
                manifest.display()
            );
        }
        checked += 1;
    }
    assert!(checked > 0, "no modules found");
}
