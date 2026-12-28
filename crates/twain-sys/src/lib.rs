//! Safe bindings to TWAIN, the interface scanner drivers offer.
//!
//! This is the only FINN crate allowed to use `unsafe` (CONSTITUTION.md
//! section 4). It wraps one TWAIN operation per method and decides nothing:
//! choosing a source, ordering the steps of a scan and converting the image
//! belong to the `scanner` module.
//!
//! - Windows: loads `TWAINDSM.dll` (32-bit builds fall back to `twain_32.dll`),
//!   parents the driver's window to a hidden window and pumps its messages.
//! - macOS: loads Apple's `TWAIN.framework`, registers a callback for source
//!   messages and runs the `NSApplication` event loop on the main thread.
//! - Elsewhere: every entry point returns [`Error::Unsupported`].
//!
//! The data source manager is loaded at run time, never linked, so FINN runs
//! where TWAIN is not installed. Loading it runs driver code, so callers must
//! do so in a helper process.
//!
//! ```no_run
//! # fn main() -> Result<(), finn_twain_sys::Error> {
//! let mut dsm = finn_twain_sys::Dsm::open()?;
//! let mut next = dsm.first_source()?;
//! while let Some(source) = next {
//!     println!("{}", source.product_name());
//!     next = dsm.next_source()?;
//! }
//! # Ok(())
//! # }
//! ```

pub mod consts;
#[cfg(any(windows, target_os = "macos"))]
mod container;
#[cfg(any(windows, target_os = "macos"))]
mod dsm;
#[cfg(all(debug_assertions, any(windows, target_os = "macos")))]
mod headless;
#[cfg(any(windows, target_os = "macos"))]
mod platform;
#[cfg(any(windows, target_os = "macos"))]
mod raw;
#[cfg(any(windows, target_os = "macos"))]
mod source;
#[cfg(any(windows, target_os = "macos"))]
mod strings;
#[cfg(not(any(windows, target_os = "macos")))]
mod unsupported;

#[cfg(any(windows, target_os = "macos"))]
pub use dsm::Dsm;
#[cfg(any(windows, target_os = "macos"))]
pub use source::Source;
#[cfg(not(any(windows, target_os = "macos")))]
pub use unsupported::{Dsm, Source};

/// Why a TWAIN operation failed. Messages hold no paths or other details of
/// the computer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("TWAIN is not supported on this platform")]
    Unsupported,
    #[error("the TWAIN data source manager is not installed")]
    DsmNotFound,
    #[error("TWAIN must be used from the main thread")]
    NotMainThread,
    /// A TWAIN call returned `return_code` (a `TWRC_` constant), and the
    /// manager or source then reported `condition_code` (a `TWCC_` constant;
    /// `TWCC_BUMMER` if it could not be read).
    #[error("TWAIN call failed with return code {return_code}, condition code {condition_code}")]
    Call {
        return_code: u16,
        condition_code: u16,
    },
    #[error("{0}")]
    Platform(&'static str),
    #[error("the data source returned invalid data: {0}")]
    InvalidData(&'static str),
}

/// A data source (driver) the manager knows about, from `DAT_IDENTITY`.
#[derive(Debug, Clone)]
pub struct SourceInfo {
    #[cfg(any(windows, target_os = "macos"))]
    identity: raw::Identity,
    manufacturer: String,
    product_family: String,
    product_name: String,
    version_info: String,
}

impl SourceInfo {
    /// The name users know the source by.
    pub fn product_name(&self) -> &str {
        &self.product_name
    }

    pub fn product_family(&self) -> &str {
        &self.product_family
    }

    pub fn manufacturer(&self) -> &str {
        &self.manufacturer
    }

    /// The source's own description of its version.
    pub fn version_info(&self) -> &str {
        &self.version_info
    }
}

/// A message a source sends while it is enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceMessage {
    /// `MSG_XFERREADY`: an image is ready to transfer.
    XferReady,
    /// `MSG_CLOSEDSREQ`: the user closed or cancelled the source's window.
    CloseDsReq,
    /// `MSG_CLOSEDSOK`: the user confirmed in a settings-only window.
    CloseDsOk,
}

impl SourceMessage {
    #[cfg(any(windows, target_os = "macos", test))]
    pub(crate) fn from_raw(message: u16) -> Option<Self> {
        match message {
            consts::MSG_XFERREADY => Some(Self::XferReady),
            consts::MSG_CLOSEDSREQ => Some(Self::CloseDsReq),
            consts::MSG_CLOSEDSOK => Some(Self::CloseDsOk),
            _ => None,
        }
    }
}

/// `TW_IMAGEINFO`: the image about to be transferred.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageInfo {
    pub x_resolution: f64,
    pub y_resolution: f64,
    /// Pixels per row; -1 if the source does not know yet.
    pub width: i32,
    /// Rows; -1 if the source does not know yet.
    pub length: i32,
    pub samples_per_pixel: i16,
    pub bits_per_sample: [i16; 8],
    pub bits_per_pixel: i16,
    pub planar: bool,
    /// A `TWPT_` constant.
    pub pixel_type: i16,
    /// A `TWCP_` constant.
    pub compression: u16,
}

/// `TW_SETUPMEMXFER`: the buffer sizes the source accepts, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemXferSetup {
    pub min_buf_size: u32,
    pub max_buf_size: u32,
    pub preferred: u32,
}

/// One block of image data from a memory transfer (`TW_IMAGEMEMXFER`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemStrip {
    /// The bytes the source wrote.
    pub data: Vec<u8>,
    pub compression: u16,
    pub bytes_per_row: u32,
    pub columns: u32,
    pub rows: u32,
    pub x_offset: u32,
    pub y_offset: u32,
    /// True for the image's last block (`TWRC_XFERDONE`).
    pub last: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_messages_map_from_their_codes() {
        assert_eq!(
            SourceMessage::from_raw(consts::MSG_XFERREADY),
            Some(SourceMessage::XferReady)
        );
        assert_eq!(
            SourceMessage::from_raw(consts::MSG_CLOSEDSREQ),
            Some(SourceMessage::CloseDsReq)
        );
        assert_eq!(
            SourceMessage::from_raw(consts::MSG_CLOSEDSOK),
            Some(SourceMessage::CloseDsOk)
        );
        assert_eq!(SourceMessage::from_raw(consts::MSG_DEVICEEVENT), None);
        assert_eq!(SourceMessage::from_raw(0), None);
    }

    #[test]
    fn errors_name_the_codes_and_nothing_else() {
        let error = Error::Call {
            return_code: consts::TWRC_FAILURE,
            condition_code: consts::TWCC_NODS,
        };
        assert_eq!(
            error.to_string(),
            "TWAIN call failed with return code 1, condition code 3"
        );
        assert!(!Error::DsmNotFound.to_string().contains('/'));
    }
}
