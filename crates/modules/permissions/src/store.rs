use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::PathBuf,
};

use anyhow::Context;

/// Origin to the names of the capabilities it has been granted.
pub(crate) type Grants = BTreeMap<String, BTreeSet<String>>;

pub(crate) struct Store {
    path: PathBuf,
}

impl Store {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub(crate) fn load(&self) -> anyhow::Result<Grants> {
        match fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("{} is not valid", self.path.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Grants::new()),
            Err(error) => {
                Err(error).with_context(|| format!("could not read {}", self.path.display()))
            }
        }
    }

    pub(crate) fn save(&self, grants: &Grants) -> anyhow::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Write then rename, so a crash cannot leave a half-written file.
        let temporary = self.path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(grants)?)?;
        fs::rename(&temporary, &self.path)?;
        Ok(())
    }
}
