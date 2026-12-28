use std::{fs, io, path::Path};

const MAX_LINES: usize = 400;

pub(crate) fn check(root: &Path, dir: &Path, violations: &mut Vec<String>) -> io::Result<()> {
    // The checker has to name the things it forbids.
    if crate::file_name(dir) == "lint" {
        return Ok(());
    }
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(current)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let shown = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                check_file(&shown, &fs::read_to_string(&path)?, violations);
            }
        }
    }
    Ok(())
}

fn check_file(shown: &str, text: &str, violations: &mut Vec<String>) {
    if text.lines().count() > MAX_LINES {
        violations.push(format!("{shown}: over {MAX_LINES} lines; split it up"));
    }
    for (index, line) in text.lines().enumerate() {
        if line.contains("UNSPECIFIED") || line.contains("0.0.0.0") {
            let number = index + 1;
            violations.push(format!("{shown}:{number}: listen on loopback only"));
        }
    }
}
