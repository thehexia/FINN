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

/// Platforms whose consent dialogs differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Platform {
    MacOs,
    Windows,
    Other,
}

impl Platform {
    const CURRENT: Self = if cfg!(target_os = "macos") {
        Self::MacOs
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Other
    };
}

const DONT_ALLOW: &str = "Don't Allow";
const ALLOW: &str = "Allow";

fn show(text: String) -> bool {
    let result = MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title("FINN permission request")
        .set_description(text)
        .set_buttons(buttons(Platform::CURRENT))
        .show();
    is_allowed(Platform::CURRENT, &result)
}

/// The first button is the default. A site chooses when this dialog appears,
/// so pressing Return mid-typing must not grant access.
fn buttons(platform: Platform) -> MessageButtons {
    match platform {
        // On Windows rfd shows custom labels through the Common Controls v6
        // TaskDialog, enabled by the manifest that build.rs embeds. This relies
        // on rfd 0.17.2 (the version in Cargo.lock, guarded by the test
        // `rfd_is_the_version_whose_windows_dialog_was_checked`),
        // `src/backend/win_cid/message_dialog.rs`, `run` with the
        // `common-controls-v6` feature:
        //
        //     const ID_CUSTOM_OK: i32 = 1000;
        //     const ID_CUSTOM_CANCEL: i32 = 1001;
        //     ...
        //     MessageButtons::OkCancelCustom(ok_text, cancel_text) => (
        //         Default::default(),
        //         vec![
        //             (ID_CUSTOM_OK, str_to_vec_u16(ok_text)),
        //             (ID_CUSTOM_CANCEL, str_to_vec_u16(cancel_text)),
        //         ],
        //     ),
        //     ...
        //     dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT,
        //     dwCommonButtons: system_buttons,   // empty for *Custom
        //     pButtons: p_buttons.as_ptr(),      // [1000 "Don't Allow", 1001 "Allow"]
        //     nDefaultButton: 0,
        //     ...
        //     if ret != 0 {
        //         return MessageDialogResult::Cancel;
        //     }
        //     match pn_button {
        //         IDOK => MessageDialogResult::Ok,
        //         IDYES => MessageDialogResult::Yes,
        //         IDCANCEL => MessageDialogResult::Cancel,
        //         IDNO => MessageDialogResult::No,
        //         custom => match self.opt.buttons {
        //             MessageButtons::OkCancelCustom(ok_text, cancel_text) => match custom {
        //                 ID_CUSTOM_OK => MessageDialogResult::Custom(ok_text),
        //                 ID_CUSTOM_CANCEL => MessageDialogResult::Custom(cancel_text),
        //                 _ => MessageDialogResult::Cancel,
        //             },
        //
        // So: the dialog has exactly two buttons, "Don't Allow" (ID 1000) then
        // "Allow" (ID 1001), and no common buttons. `nDefaultButton: 0`
        // makes TaskDialog default to the first button, "Don't Allow".
        // Neither custom ID is IDCANCEL (2); TDF_ALLOW_DIALOG_CANCELLATION
        // makes Escape, Alt+F4 and the close box return IDCANCEL, which maps
        // to `Cancel`, and a failed TaskDialogIndirect also returns `Cancel`.
        // Only ID 1001 yields `Custom("Allow")`.
        Platform::MacOs | Platform::Windows => {
            MessageButtons::OkCancelCustom(DONT_ALLOW.into(), ALLOW.into())
        }
        // Known gap: the Linux dialog cannot yet default to "No".
        Platform::Other => MessageButtons::YesNo,
    }
}

/// Only an explicit "Allow" grants access. Closing the dialog, an error or
/// any other result is a denial.
fn is_allowed(platform: Platform, result: &MessageDialogResult) -> bool {
    match platform {
        Platform::MacOs | Platform::Windows => {
            matches!(result, MessageDialogResult::Custom(label) if label == ALLOW)
        }
        Platform::Other => matches!(result, MessageDialogResult::Yes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORMS: [Platform; 3] = [Platform::MacOs, Platform::Windows, Platform::Other];

    fn results() -> Vec<MessageDialogResult> {
        vec![
            MessageDialogResult::Ok,
            MessageDialogResult::Cancel,
            MessageDialogResult::Yes,
            MessageDialogResult::No,
            MessageDialogResult::Custom(ALLOW.into()),
            MessageDialogResult::Custom(DONT_ALLOW.into()),
            MessageDialogResult::Custom("allow".into()),
            MessageDialogResult::Custom(String::new()),
        ]
    }

    #[test]
    fn dont_allow_is_the_default_button_on_macos_and_windows() {
        for platform in [Platform::MacOs, Platform::Windows] {
            assert!(
                matches!(
                    buttons(platform),
                    MessageButtons::OkCancelCustom(first, second)
                        if first == DONT_ALLOW && second == ALLOW
                ),
                "{platform:?}"
            );
        }
    }

    #[test]
    fn other_platforms_ask_yes_or_no() {
        assert!(matches!(buttons(Platform::Other), MessageButtons::YesNo));
    }

    #[test]
    fn only_allow_grants_access_on_macos_and_windows() {
        for platform in [Platform::MacOs, Platform::Windows] {
            for result in results() {
                let expected = result == MessageDialogResult::Custom(ALLOW.into());
                assert_eq!(
                    is_allowed(platform, &result),
                    expected,
                    "{platform:?} {result:?}"
                );
            }
        }
    }

    #[test]
    fn only_yes_grants_access_on_other_platforms() {
        for result in results() {
            let expected = result == MessageDialogResult::Yes;
            assert_eq!(is_allowed(Platform::Other, &result), expected, "{result:?}");
        }
    }

    #[test]
    fn closing_the_dialog_denies_everywhere() {
        // Every backend reports a closed dialog or a failure to show it as
        // `Cancel`; on Windows see `windows_task_dialog_result`.
        for platform in PLATFORMS {
            assert!(
                !is_allowed(platform, &MessageDialogResult::Cancel),
                "{platform:?}"
            );
        }
    }

    /// The comment in `buttons` and the Windows tests below were checked
    /// against this rfd release. If an update changes it, re-read rfd's
    /// `src/backend/win_cid/message_dialog.rs`, then update the quote in
    /// `buttons`, `windows_task_dialog_result` and this version.
    #[test]
    fn rfd_is_the_version_whose_windows_dialog_was_checked() {
        let lock = include_str!("../../../Cargo.lock");
        let rfd = lock
            .split("[[package]]")
            .find(|package| package.contains("\nname = \"rfd\"\n"))
            .expect("rfd is in Cargo.lock");
        assert!(rfd.contains("\nversion = \"0.17.2\"\n"), "{rfd}");
    }

    /// A transcription of how rfd 0.17.2 (quoted in `buttons`) turns the
    /// `TaskDialog`'s pressed button into a result for `OkCancelCustom`.
    /// `None` means `TaskDialogIndirect` failed.
    fn windows_task_dialog_result(
        buttons: MessageButtons,
        pressed: Option<i32>,
    ) -> MessageDialogResult {
        const IDOK: i32 = 1;
        const IDYES: i32 = 6;
        const IDNO: i32 = 7;
        let MessageButtons::OkCancelCustom(first, second) = buttons else {
            return MessageDialogResult::Cancel;
        };
        match pressed {
            Some(IDOK) => MessageDialogResult::Ok,
            Some(IDYES) => MessageDialogResult::Yes,
            Some(IDNO) => MessageDialogResult::No,
            Some(1000) => MessageDialogResult::Custom(first),
            Some(1001) => MessageDialogResult::Custom(second),
            // IDCANCEL (2), any other ID, or a failure.
            Some(_) | None => MessageDialogResult::Cancel,
        }
    }

    #[test]
    fn on_windows_only_the_allow_button_grants_access() {
        let result = |pressed| windows_task_dialog_result(buttons(Platform::Windows), pressed);
        // The first custom button (ID 1000) is the default, so Return lands here.
        assert!(!is_allowed(Platform::Windows, &result(Some(1000))));
        assert_eq!(
            result(Some(1000)),
            MessageDialogResult::Custom(DONT_ALLOW.into())
        );
        // Escape, Alt+F4 and the close box return IDCANCEL.
        assert!(!is_allowed(Platform::Windows, &result(Some(2))));
        // TaskDialogIndirect failed, for example without Common Controls v6.
        assert!(!is_allowed(Platform::Windows, &result(None)));
        assert!(is_allowed(Platform::Windows, &result(Some(1001))));
    }

    #[test]
    fn current_platform_matches_the_build_target() {
        let expected = if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Other
        };
        assert_eq!(Platform::CURRENT, expected);
    }
}
