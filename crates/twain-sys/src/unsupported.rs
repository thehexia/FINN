//! Platforms without TWAIN: the same interface, and every call returns
//! [`Error::Unsupported`] without loading anything.

use std::{marker::PhantomData, time::Duration};

use crate::{Error, ImageInfo, MemStrip, MemXferSetup, SourceInfo, SourceMessage};

/// The TWAIN data source manager, which this platform does not have.
#[derive(Debug)]
pub struct Dsm {
    _not_send: PhantomData<*const ()>,
}

/// An open data source, which this platform cannot have.
#[derive(Debug)]
pub struct Source<'dsm> {
    _dsm: PhantomData<&'dsm mut Dsm>,
}

#[expect(
    clippy::missing_errors_doc,
    reason = "every method fails with `Unsupported`, as the module docs say"
)]
impl Dsm {
    pub fn open() -> Result<Self, Error> {
        Err(Error::Unsupported)
    }

    pub fn first_source(&mut self) -> Result<Option<SourceInfo>, Error> {
        Err(Error::Unsupported)
    }

    pub fn next_source(&mut self) -> Result<Option<SourceInfo>, Error> {
        Err(Error::Unsupported)
    }

    pub fn open_source(&mut self, _source: &SourceInfo) -> Result<Source<'_>, Error> {
        Err(Error::Unsupported)
    }
}

#[expect(
    clippy::missing_errors_doc,
    reason = "every method fails with `Unsupported`, as the module docs say"
)]
impl Source<'_> {
    pub fn set_capability_u16(&mut self, _capability: u16, _value: u16) -> Result<(), Error> {
        Err(Error::Unsupported)
    }

    pub fn current_capability_u16(&mut self, _capability: u16) -> Result<u16, Error> {
        Err(Error::Unsupported)
    }

    pub fn enable_with_ui(&mut self) -> Result<(), Error> {
        Err(Error::Unsupported)
    }

    pub fn disable(&mut self) -> Result<(), Error> {
        Err(Error::Unsupported)
    }

    pub fn next_message(&mut self, _timeout: Duration) -> Result<Option<SourceMessage>, Error> {
        Err(Error::Unsupported)
    }

    pub fn image_info(&mut self) -> Result<ImageInfo, Error> {
        Err(Error::Unsupported)
    }

    pub fn setup_mem_xfer(&mut self) -> Result<MemXferSetup, Error> {
        Err(Error::Unsupported)
    }

    pub fn image_mem_xfer(&mut self, _buffer_size: u32) -> Result<MemStrip, Error> {
        Err(Error::Unsupported)
    }

    pub fn end_xfer(&mut self) -> Result<u16, Error> {
        Err(Error::Unsupported)
    }

    pub fn reset_pending(&mut self) -> Result<(), Error> {
        Err(Error::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_the_manager_is_unsupported() {
        assert_eq!(Dsm::open().unwrap_err(), Error::Unsupported);
    }

    #[test]
    fn every_manager_call_is_unsupported() {
        let mut dsm = Dsm {
            _not_send: PhantomData,
        };
        let source = SourceInfo {
            manufacturer: String::new(),
            product_family: String::new(),
            product_name: String::new(),
            version_info: String::new(),
        };
        assert_eq!(dsm.first_source().unwrap_err(), Error::Unsupported);
        assert_eq!(dsm.next_source().unwrap_err(), Error::Unsupported);
        assert_eq!(dsm.open_source(&source).unwrap_err(), Error::Unsupported);
    }

    #[test]
    fn every_source_call_is_unsupported() {
        let mut source = Source { _dsm: PhantomData };
        let unsupported = Err::<(), _>(Error::Unsupported);
        assert_eq!(source.set_capability_u16(0, 0), unsupported);
        assert_eq!(source.current_capability_u16(0).map(drop), unsupported);
        assert_eq!(source.enable_with_ui(), unsupported);
        assert_eq!(source.disable(), unsupported);
        let message = source.next_message(Duration::ZERO);
        assert_eq!(message.map(drop), unsupported);
        assert_eq!(source.image_info().map(drop), unsupported);
        assert_eq!(source.setup_mem_xfer().map(drop), unsupported);
        assert_eq!(source.image_mem_xfer(1).map(drop), unsupported);
        assert_eq!(source.end_xfer().map(drop), unsupported);
        assert_eq!(source.reset_pending(), unsupported);
    }
}
