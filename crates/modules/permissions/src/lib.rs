//! Records which websites may use which capabilities, asking the user when unknown.

mod store;

use std::{
    collections::HashSet,
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_trait::async_trait;
use finn_kernel::{Authorizer, Capability, Origin};
use store::{Grants, Store};

/// Asks the user a yes/no question. The app supplies the real dialog.
#[async_trait]
pub trait Prompter: Send + Sync {
    async fn ask(&self, origin: &Origin, capability: Capability) -> bool;
}

/// Approvals are saved to disk. Denials last until the app restarts, so a site
/// cannot nag but the user is not locked out of changing their mind.
pub struct Permissions {
    store: Store,
    prompter: Arc<dyn Prompter>,
    decisions: Mutex<Decisions>,
    /// Held while a prompt is open, so only one is ever shown at a time.
    prompting: tokio::sync::Mutex<()>,
}

impl fmt::Debug for Permissions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Permissions").finish_non_exhaustive()
    }
}

struct Decisions {
    granted: Grants,
    denied: HashSet<(String, &'static str)>,
}

impl Permissions {
    /// Fails if `path` exists but cannot be read, rather than discarding grants.
    ///
    /// # Errors
    /// If the file cannot be read or parsed.
    pub fn load(path: PathBuf, prompter: Arc<dyn Prompter>) -> anyhow::Result<Self> {
        let store = Store::new(path);
        let granted = store.load()?;
        Ok(Self {
            store,
            prompter,
            decisions: Mutex::new(Decisions {
                granted,
                denied: HashSet::new(),
            }),
            prompting: tokio::sync::Mutex::new(()),
        })
    }

    fn decisions(&self) -> MutexGuard<'_, Decisions> {
        // Each update is a single insert, so the data stays consistent after a panic.
        self.decisions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn existing_decision(&self, origin: &Origin, capability: Capability) -> Option<bool> {
        let decisions = self.decisions();
        let granted = decisions
            .granted
            .get(origin.as_str())
            .is_some_and(|names| names.contains(capability.name));
        if granted {
            return Some(true);
        }
        decisions
            .denied
            .contains(&(origin.to_string(), capability.name))
            .then_some(false)
    }

    fn record(&self, origin: &Origin, capability: Capability, allowed: bool) {
        let mut decisions = self.decisions();
        if !allowed {
            decisions
                .denied
                .insert((origin.to_string(), capability.name));
            return;
        }
        decisions
            .granted
            .entry(origin.to_string())
            .or_default()
            .insert(capability.name.to_owned());
        if let Err(error) = self.store.save(&decisions.granted) {
            tracing::warn!(%error, "could not save permission; it will last until restart");
        }
    }
}

#[async_trait]
impl Authorizer for Permissions {
    async fn authorize(&self, origin: &Origin, capability: Capability) -> bool {
        if let Some(decision) = self.existing_decision(origin, capability) {
            return decision;
        }

        let _prompting = self.prompting.lock().await;
        // The same question may have been answered while waiting for our turn.
        if let Some(decision) = self.existing_decision(origin, capability) {
            return decision;
        }

        let allowed = self.prompter.ask(origin, capability).await;
        tracing::info!(%origin, capability = capability.name, allowed, "user answered prompt");
        self.record(origin, capability, allowed);
        allowed
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const FILES: Capability = Capability {
        name: "files",
        description: "",
    };
    const CAMERA: Capability = Capability {
        name: "camera",
        description: "",
    };

    struct FakePrompter {
        answer: bool,
        asked: AtomicUsize,
    }

    impl FakePrompter {
        fn new(answer: bool) -> Arc<Self> {
            Arc::new(Self {
                answer,
                asked: AtomicUsize::new(0),
            })
        }

        fn asked(&self) -> usize {
            self.asked.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl Prompter for FakePrompter {
        async fn ask(&self, _: &Origin, _: Capability) -> bool {
            self.asked.fetch_add(1, Ordering::SeqCst);
            tokio::task::yield_now().await;
            self.answer
        }
    }

    fn origin(value: &str) -> Origin {
        Origin::parse(value).unwrap()
    }

    #[tokio::test]
    async fn approval_survives_restart_but_is_scoped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/permissions.json");
        let site = origin("https://example.com");

        let first = Permissions::load(path.clone(), FakePrompter::new(true)).unwrap();
        assert!(first.authorize(&site, FILES).await);

        let prompter = FakePrompter::new(false);
        let second = Permissions::load(path, prompter.clone()).unwrap();
        assert!(second.authorize(&site, FILES).await);
        assert_eq!(prompter.asked(), 0);

        assert!(!second.authorize(&site, CAMERA).await);
        assert!(!second.authorize(&origin("https://other.com"), FILES).await);
        assert_eq!(prompter.asked(), 2);
    }

    #[tokio::test]
    async fn denial_lasts_until_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("permissions.json");
        let site = origin("https://example.com");

        let prompter = FakePrompter::new(false);
        let first = Permissions::load(path.clone(), prompter.clone()).unwrap();
        assert!(!first.authorize(&site, FILES).await);
        assert!(!first.authorize(&site, FILES).await);
        assert_eq!(prompter.asked(), 1);

        let second = Permissions::load(path, FakePrompter::new(true)).unwrap();
        assert!(second.authorize(&site, FILES).await);
    }

    #[tokio::test]
    async fn concurrent_requests_prompt_once() {
        let dir = tempfile::tempdir().unwrap();
        let prompter = FakePrompter::new(true);
        let permissions =
            Permissions::load(dir.path().join("permissions.json"), prompter.clone()).unwrap();
        let site = origin("https://example.com");

        let (a, b) = tokio::join!(
            permissions.authorize(&site, FILES),
            permissions.authorize(&site, FILES)
        );
        assert!(a && b);
        assert_eq!(prompter.asked(), 1);
    }

    #[test]
    fn corrupt_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("permissions.json");
        std::fs::write(&path, "not json").unwrap();
        assert!(Permissions::load(path, FakePrompter::new(true)).is_err());
    }
}
