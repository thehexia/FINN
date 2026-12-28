//! Embeds a Windows application manifest that enables Common Controls v6. rfd
//! needs it for the consent dialog's "Don't Allow" and "Allow" buttons.

use std::env;
use std::error::Error;
use std::fs;
use std::io::{Write, stdout};
use std::path::PathBuf;

use embed_manifest::{embed_manifest, new_manifest};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = stdout().lock();
    writeln!(out, "cargo:rerun-if-changed=build.rs")?;
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    let manifest = new_manifest("FINN");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Link it into test binaries too, not only `finn.exe`: rfd imports
        // TaskDialogIndirect, so without the manifest they would not start.
        let out_dir = env::var_os("OUT_DIR").ok_or("OUT_DIR is not set")?;
        let path = PathBuf::from(out_dir).join("finn.manifest");
        fs::write(&path, manifest.to_string())?;
        writeln!(out, "cargo:rustc-link-arg=/MANIFEST:EMBED")?;
        writeln!(
            out,
            "cargo:rustc-link-arg=/MANIFESTINPUT:{}",
            path.display()
        )?;
        writeln!(out, "cargo:rustc-link-arg=/MANIFESTUAC:NO")?;
    } else {
        embed_manifest(manifest)?;
    }
    Ok(())
}
