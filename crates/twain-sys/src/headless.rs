//! Scanning without the source's window, for the unattended scan check. Not
//! compiled into release builds.

use crate::{
    Error, Source,
    consts::{DAT_USERINTERFACE, DG_CONTROL, MSG_ENABLEDS, TWRC_CHECKSTATUS, TWRC_SUCCESS},
    source::ptr_to,
};

impl Source<'_> {
    /// Enables the source with `ShowUI` false, so it scans with its current
    /// settings and nobody has to click.
    ///
    /// # Errors
    /// If the source cannot be enabled.
    pub fn enable_without_ui(&mut self) -> Result<(), Error> {
        self.dsm.platform.before_ui();
        let mut data = self.user_interface();
        data.show_ui = 0;
        // SAFETY: `MSG_ENABLEDS` reads a `TW_USERINTERFACE`.
        let code = unsafe {
            self.call(
                DG_CONTROL,
                DAT_USERINTERFACE,
                MSG_ENABLEDS,
                ptr_to(&mut data),
            )
        };
        self.check(code, &[TWRC_SUCCESS, TWRC_CHECKSTATUS])?;
        self.enabled = true;
        Ok(())
    }
}
