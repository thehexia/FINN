//! The order of TWAIN calls for listing sources and scanning one image.
//!
//! The calls go through [`Twain`], [`Manager`] and [`Source`], which mirror
//! the operations of `finn-twain-sys`. The helper uses the real ones; tests
//! use a fake, so no driver is ever loaded by them.

use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use finn_twain_sys::{
    Error, ImageInfo, MemStrip, MemXferSetup, SourceMessage,
    consts::{
        ICAP_PIXELFLAVOR, ICAP_XFERMECH, TWON_DONTCARE32, TWPF_VANILLA, TWRC_CANCEL, TWSX_MEMORY,
    },
};

use crate::{
    convert::{Canvas, ConvertError, Format},
    wire::{ErrorCode, Response, ScannedImage},
};

/// How long one wait for a source message lasts. The helper waits as long as
/// the user keeps the source's window open; FINN decides when to give up.
const MESSAGE_WAIT: Duration = Duration::from_secs(1);

/// The transfer buffer size used when the source has no preference.
const DEFAULT_BUFFER: u32 = 64 * 1024;

/// Opens the data source manager.
pub(crate) trait Twain {
    type Manager: Manager;

    fn open_dsm(&mut self) -> Result<Self::Manager, Error>;
}

/// An open data source manager.
pub(crate) trait Manager {
    type Source<'a>: Source
    where
        Self: 'a;

    /// The product names of all sources, in the manager's order.
    fn source_names(&mut self) -> Result<Vec<String>, Error>;

    /// Opens the source at `index` in the last [`Manager::source_names`].
    fn open_source(&mut self, index: usize) -> Result<Self::Source<'_>, Error>;

    /// Closes the manager (`MSG_CLOSEDSM`).
    fn close(self);
}

/// An open data source.
pub(crate) trait Source {
    fn set_capability_u16(&mut self, capability: u16, value: u16) -> Result<(), Error>;
    fn current_capability_u16(&mut self, capability: u16) -> Result<u16, Error>;
    /// Enables the source with `ShowUI` true. There is no other way.
    fn enable_with_ui(&mut self) -> Result<(), Error>;
    fn disable(&mut self) -> Result<(), Error>;
    fn next_message(&mut self, timeout: Duration) -> Result<Option<SourceMessage>, Error>;
    fn image_info(&mut self) -> Result<ImageInfo, Error>;
    fn setup_mem_xfer(&mut self) -> Result<MemXferSetup, Error>;
    fn image_mem_xfer(&mut self, buffer_size: u32) -> Result<MemStrip, Error>;
    /// Ends the transfer and returns how many images are still pending.
    fn end_xfer(&mut self) -> Result<u16, Error>;
    fn reset_pending(&mut self) -> Result<(), Error>;
    /// Closes the source (`MSG_CLOSEDS`).
    fn close(self);
}

/// Lists the installed sources, without duplicate names. No sources is an
/// empty list, not an error.
pub(crate) fn list(twain: &mut impl Twain) -> Response {
    let mut manager = match twain.open_dsm() {
        Ok(manager) => manager,
        Err(error) => return Response::Error(open_error(&error)),
    };
    let names = manager.source_names();
    manager.close();
    match names {
        Ok(names) => {
            let mut unique: Vec<String> = Vec::with_capacity(names.len());
            for name in names {
                if !unique.contains(&name) {
                    unique.push(name);
                }
            }
            Response::Sources(unique)
        }
        Err(error) => Response::Error(driver_error("list sources", &error)),
    }
}

/// Scans one image from the source named exactly `name`, always through the
/// source's own window.
pub(crate) fn scan(twain: &mut impl Twain, name: &str) -> Response {
    let mut manager = match twain.open_dsm() {
        Ok(manager) => manager,
        Err(error) => return Response::Error(open_error(&error)),
    };
    let result = scan_with(&mut manager, name);
    manager.close();
    match result {
        Ok(image) => Response::Image(image),
        Err(code) => Response::Error(code),
    }
}

fn scan_with<M: Manager>(manager: &mut M, name: &str) -> Result<ScannedImage, ErrorCode> {
    let names = manager
        .source_names()
        .map_err(|error| driver_error("list sources", &error))?;
    if names.is_empty() {
        return Err(ErrorCode::NoSources);
    }
    let index = names
        .iter()
        .position(|candidate| candidate == name)
        .ok_or(ErrorCode::UnknownSource)?;
    let mut source = manager
        .open_source(index)
        .map_err(|error| driver_error("open the source", &error))?;
    let result = scan_source(&mut source);
    source.close();
    result
}

fn scan_source(source: &mut impl Source) -> Result<ScannedImage, ErrorCode> {
    source
        .set_capability_u16(ICAP_XFERMECH, TWSX_MEMORY)
        .map_err(|error| driver_error("choose memory transfers", &error))?;
    if let Err(error) = source.enable_with_ui() {
        tracing::warn!(%error, "the source refused to show its window");
        return Err(ErrorCode::UiRefused);
    }
    let result = wait_and_transfer(source);
    if let Err(error) = source.disable() {
        tracing::warn!(%error, "could not disable the source");
    }
    result
}

fn wait_and_transfer(source: &mut impl Source) -> Result<ScannedImage, ErrorCode> {
    loop {
        match source.next_message(MESSAGE_WAIT) {
            Ok(Some(SourceMessage::XferReady)) => break,
            Ok(Some(SourceMessage::CloseDsReq | SourceMessage::CloseDsOk)) => {
                tracing::info!("the user closed the source's window");
                return Err(ErrorCode::Cancelled);
            }
            Ok(None) => {}
            Err(error) => return Err(driver_error("wait for the source", &error)),
        }
    }
    let result = transfer(source);
    end_transfer(source);
    result
}

/// Transfers the first image and converts it to PNG.
fn transfer(source: &mut impl Source) -> Result<ScannedImage, ErrorCode> {
    let info = source
        .image_info()
        .map_err(|error| driver_error("describe the image", &error))?;
    let mut format = Format::of(&info).map_err(|error| convert_error(&info, error))?;
    if let Format::Bw { .. } = format {
        let flavor = source
            .current_capability_u16(ICAP_PIXELFLAVOR)
            .unwrap_or_else(|error| {
                tracing::info!(%error, "no pixel flavor; assuming 0 is black");
                0
            });
        format = Format::Bw {
            zero_is_black: flavor != TWPF_VANILLA,
        };
    }
    let mut canvas = Canvas::new(format, &info).map_err(|error| convert_error(&info, error))?;
    let setup = source
        .setup_mem_xfer()
        .map_err(|error| driver_error("set up the transfer", &error))?;
    let buffer = buffer_size(setup);
    loop {
        let strip = source.image_mem_xfer(buffer).map_err(|error| {
            if is_cancel(&error) {
                tracing::info!("the scan was cancelled during the transfer");
                ErrorCode::Cancelled
            } else {
                driver_error("transfer the image", &error)
            }
        })?;
        canvas
            .add(&strip)
            .map_err(|error| convert_error(&info, error))?;
        if strip.last {
            break;
        }
    }
    let png = canvas
        .finish()
        .map_err(|error| convert_error(&info, error))?;
    Ok(ScannedImage {
        png: STANDARD.encode(&png.data),
        width: png.width,
        height: png.height,
    })
}

/// Ends the transfer and drops any further pages, so only the first is kept.
fn end_transfer(source: &mut impl Source) {
    match source.end_xfer() {
        Ok(0) => return,
        Ok(pending) => tracing::info!(pending, "dropping the pages after the first"),
        Err(error) => tracing::warn!(%error, "could not end the transfer"),
    }
    if let Err(error) = source.reset_pending() {
        tracing::warn!(%error, "could not drop the pending pages");
    }
}

/// The source's preferred buffer size, kept within its limits. Unknown sizes
/// are `TWON_DONTCARE32` or 0.
fn buffer_size(setup: MemXferSetup) -> u32 {
    let known = |size: u32| (size != 0 && size != TWON_DONTCARE32).then_some(size);
    let mut size = known(setup.preferred).unwrap_or(DEFAULT_BUFFER);
    if let Some(min) = known(setup.min_buf_size) {
        size = size.max(min);
    }
    if let Some(max) = known(setup.max_buf_size) {
        size = size.min(max);
    }
    size
}

fn is_cancel(error: &Error) -> bool {
    matches!(error, Error::Call { return_code, .. } if *return_code == TWRC_CANCEL)
}

fn open_error(error: &Error) -> ErrorCode {
    match error {
        Error::Unsupported => ErrorCode::NotSupported,
        Error::DsmNotFound => ErrorCode::TwainMissing,
        Error::NotMainThread | Error::Call { .. } | Error::Platform(_) | Error::InvalidData(_) => {
            driver_error("open the data source manager", error)
        }
    }
}

fn driver_error(action: &str, error: &Error) -> ErrorCode {
    tracing::warn!(%error, "could not {action}");
    ErrorCode::DriverError
}

fn convert_error(info: &ImageInfo, error: ConvertError) -> ErrorCode {
    match error {
        ConvertError::Unsupported => {
            tracing::warn!(?info, "the image format is not supported");
            ErrorCode::UnsupportedImage
        }
        ConvertError::Malformed(reason) => {
            tracing::warn!(?info, reason, "the source sent a malformed image");
            ErrorCode::DriverError
        }
    }
}

#[cfg(test)]
mod fake;
#[cfg(test)]
mod tests;
