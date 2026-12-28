//! The session traits, implemented by `finn-twain-sys`. Using them loads the
//! data source manager and drivers.

use std::time::Duration;

use finn_twain_sys::{Dsm, Error, ImageInfo, MemStrip, MemXferSetup, SourceInfo, SourceMessage};

use crate::session::{Manager, Source, Twain};

#[derive(Debug)]
pub(crate) struct RealTwain;

impl Twain for RealTwain {
    type Manager = RealManager;

    fn open_dsm(&mut self) -> Result<RealManager, Error> {
        Ok(RealManager {
            dsm: Dsm::open()?,
            sources: Vec::new(),
        })
    }
}

#[derive(Debug)]
pub(crate) struct RealManager {
    dsm: Dsm,
    /// The sources from the last enumeration, so one can be opened by index.
    sources: Vec<SourceInfo>,
}

impl Manager for RealManager {
    type Source<'a> = finn_twain_sys::Source<'a>;

    fn source_names(&mut self) -> Result<Vec<String>, Error> {
        self.sources.clear();
        let mut next = self.dsm.first_source()?;
        while let Some(source) = next {
            self.sources.push(source);
            next = self.dsm.next_source()?;
        }
        Ok(self
            .sources
            .iter()
            .map(|source| source.product_name().to_owned())
            .collect())
    }

    fn open_source(&mut self, index: usize) -> Result<Self::Source<'_>, Error> {
        let source = self
            .sources
            .get(index)
            .ok_or(Error::InvalidData("no such source"))?;
        self.dsm.open_source(source)
    }

    fn close(self) {
        // Dropping the manager closes it.
        drop(self.dsm);
    }
}

impl Source for finn_twain_sys::Source<'_> {
    fn set_capability_u16(&mut self, capability: u16, value: u16) -> Result<(), Error> {
        Self::set_capability_u16(self, capability, value)
    }

    fn current_capability_u16(&mut self, capability: u16) -> Result<u16, Error> {
        Self::current_capability_u16(self, capability)
    }

    fn enable_with_ui(&mut self) -> Result<(), Error> {
        // The unattended scan check cannot click the window. Release builds
        // always show it.
        #[cfg(debug_assertions)]
        if hide_window(std::env::var_os("FINN_SCAN_HIDE_WINDOW").as_deref()) {
            return Self::enable_without_ui(self);
        }
        Self::enable_with_ui(self)
    }

    fn disable(&mut self) -> Result<(), Error> {
        Self::disable(self)
    }

    fn next_message(&mut self, timeout: Duration) -> Result<Option<SourceMessage>, Error> {
        Self::next_message(self, timeout)
    }

    fn image_info(&mut self) -> Result<ImageInfo, Error> {
        Self::image_info(self)
    }

    fn setup_mem_xfer(&mut self) -> Result<MemXferSetup, Error> {
        Self::setup_mem_xfer(self)
    }

    fn image_mem_xfer(&mut self, buffer_size: u32) -> Result<MemStrip, Error> {
        Self::image_mem_xfer(self, buffer_size)
    }

    fn end_xfer(&mut self) -> Result<u16, Error> {
        Self::end_xfer(self)
    }

    fn reset_pending(&mut self) -> Result<(), Error> {
        Self::reset_pending(self)
    }

    fn close(self) {
        // Dropping the source closes it.
        drop(self);
    }
}

/// Only exactly `1` hides the source's window.
#[cfg(debug_assertions)]
fn hide_window(setting: Option<&std::ffi::OsStr>) -> bool {
    setting.is_some_and(|value| value == "1")
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use std::ffi::OsStr;

    use super::hide_window;

    #[test]
    fn the_window_is_hidden_only_when_asked_for() {
        assert!(hide_window(Some(OsStr::new("1"))));
        for setting in [None, Some(""), Some("0"), Some("true")] {
            assert!(!hide_window(setting.map(OsStr::new)));
        }
    }
}
