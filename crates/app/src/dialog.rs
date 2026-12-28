//! Shows consent prompts as native dialogs on the main thread.

use async_trait::async_trait;
use finn_kernel::{Capability, Origin};
use finn_permissions::Prompter;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use tokio::sync::{mpsc, oneshot};

struct Question {
    text: String,
    answer: oneshot::Sender<bool>,
}

pub(crate) struct DialogPrompter(mpsc::Sender<Question>);

pub(crate) struct DialogLoop(mpsc::Receiver<Question>);

pub(crate) fn channel() -> (DialogPrompter, DialogLoop) {
    let (sender, receiver) = mpsc::channel(1);
    (DialogPrompter(sender), DialogLoop(receiver))
}

#[async_trait]
impl Prompter for DialogPrompter {
    async fn ask(&self, origin: &Origin, capability: Capability) -> bool {
        let (answer, answered) = oneshot::channel();
        let text = format!(
            "{origin} wants to:\n\n{}\n\nAllow this site?",
            capability.description
        );
        if self.0.send(Question { text, answer }).await.is_err() {
            return false;
        }
        answered.await.unwrap_or(false)
    }
}

impl DialogLoop {
    /// Blocks the calling thread, which must be the main thread.
    pub(crate) fn run(mut self) {
        while let Some(question) = self.0.blocking_recv() {
            // Closing the dialog counts as a denial.
            // Fails only if the website stopped waiting, so nobody needs the answer.
            question.answer.send(show(question.text)).ok();
        }
    }
}

fn show(text: String) -> bool {
    let dialog = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("FINN permission request")
        .set_description(text);

    // The first button is the default. A site chooses when this dialog appears,
    // so pressing Return mid-typing must not grant access.
    if cfg!(target_os = "macos") {
        let buttons = MessageButtons::OkCancelCustom("Don't Allow".into(), "Allow".into());
        dialog.set_buttons(buttons).show() == MessageDialogResult::Custom("Allow".into())
    } else {
        // TODO: default to No here too. rfd needs extra setup for custom
        // buttons on Windows.
        dialog.set_buttons(MessageButtons::YesNo).show() == MessageDialogResult::Yes
    }
}
