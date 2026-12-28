//! An open data source: one method per operation a scan needs.

use std::{ptr, time::Duration};

use crate::{
    Error, ImageInfo, MemStrip, MemXferSetup, SourceMessage,
    consts::{
        DAT_CAPABILITY, DAT_IDENTITY, DAT_IMAGEINFO, DAT_IMAGEMEMXFER, DAT_PENDINGXFERS,
        DAT_SETUPMEMXFER, DAT_USERINTERFACE, DG_CONTROL, DG_IMAGE, MSG_CLOSEDS, MSG_DISABLEDS,
        MSG_ENABLEDS, MSG_ENDXFER, MSG_GET, MSG_GETCURRENT, MSG_RESET, MSG_SET, TWMF_APPOWNS,
        TWMF_POINTER, TWON_DONTCARE16, TWON_DONTCARE32, TWON_ONEVALUE, TWRC_CHECKSTATUS,
        TWRC_SUCCESS, TWRC_XFERDONE,
    },
    container::{current_u16, one_value_u16},
    dsm::Dsm,
    platform::Container,
    raw::{self, Capability, Identity, MemRef, PendingXfers, UserInterface},
};

/// An open data source. Dropping it disables it if needed and closes it;
/// end or reset any pending transfer first, or the source may refuse to close.
#[derive(Debug)]
pub struct Source<'dsm> {
    pub(crate) dsm: &'dsm mut Dsm,
    /// Boxed so its address stays the same while the source is open.
    identity: Box<Identity>,
    pub(crate) enabled: bool,
}

impl<'dsm> Source<'dsm> {
    /// Wraps a source the manager has just opened.
    pub(crate) fn opened(dsm: &'dsm mut Dsm, identity: Box<Identity>) -> Self {
        Self {
            dsm,
            identity,
            enabled: false,
        }
    }

    /// Registers the callback sources on macOS report through, instead of
    /// window events (`DAT_CALLBACK`/`MSG_REGISTER_CALLBACK`).
    #[cfg(target_os = "macos")]
    pub(crate) fn register_callback(&mut self) -> Result<(), Error> {
        let mut callback = crate::platform::Platform::callback();
        // SAFETY: `MSG_REGISTER_CALLBACK` reads a `TW_CALLBACK`.
        let code = unsafe {
            self.call(
                DG_CONTROL,
                crate::consts::DAT_CALLBACK,
                crate::consts::MSG_REGISTER_CALLBACK,
                ptr_to(&mut callback),
            )
        };
        self.check(code, &[TWRC_SUCCESS]).map(drop)
    }

    /// Sets a capability to one 16-bit value (`DAT_CAPABILITY`/`MSG_SET` with
    /// a `TW_ONEVALUE`), for example [`ICAP_XFERMECH`](crate::consts::ICAP_XFERMECH)
    /// to [`TWSX_MEMORY`](crate::consts::TWSX_MEMORY).
    ///
    /// # Errors
    /// If the source rejects the value or the capability.
    pub fn set_capability_u16(&mut self, capability: u16, value: u16) -> Result<(), Error> {
        let container = Container::with_bytes(&one_value_u16(value))?;
        let mut data = Capability {
            cap: capability,
            con_type: TWON_ONEVALUE,
            h_container: container.handle(),
        };
        // SAFETY: `MSG_SET` reads a `TW_CAPABILITY` whose container stays
        // allocated until `container` drops after the call.
        let code = unsafe { self.call(DG_CONTROL, DAT_CAPABILITY, MSG_SET, ptr_to(&mut data)) };
        self.check(code, &[TWRC_SUCCESS]).map(drop)
    }

    /// The current value of a 16-bit capability (`DAT_CAPABILITY`/
    /// `MSG_GETCURRENT`), for example [`ICAP_PIXELFLAVOR`](crate::consts::ICAP_PIXELFLAVOR).
    ///
    /// # Errors
    /// If the source does not support the capability or its value is not 16 bits.
    pub fn current_capability_u16(&mut self, capability: u16) -> Result<u16, Error> {
        let mut data = Capability {
            cap: capability,
            con_type: TWON_DONTCARE16,
            h_container: ptr::null_mut(),
        };
        // SAFETY: `MSG_GETCURRENT` fills a `TW_CAPABILITY`.
        let code = unsafe {
            self.call(
                DG_CONTROL,
                DAT_CAPABILITY,
                MSG_GETCURRENT,
                ptr_to(&mut data),
            )
        };
        // The source allocated the container; owning it frees it on every path.
        let container = Container::from_raw(data.h_container);
        self.check(code, &[TWRC_SUCCESS])?;
        let container = container.ok_or(Error::InvalidData("no capability container"))?;
        current_u16(data.con_type, &container.to_vec()?)
    }

    /// Enables the source with its own window shown (`DAT_USERINTERFACE`/
    /// `MSG_ENABLEDS`, `ShowUI` true), so the user controls the scan. Only
    /// debug builds can enable it without its window.
    ///
    /// # Errors
    /// If the source cannot be enabled.
    pub fn enable_with_ui(&mut self) -> Result<(), Error> {
        self.dsm.platform.before_ui();
        let mut data = self.user_interface();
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

    /// Disables the source and closes its window (`MSG_DISABLEDS`).
    ///
    /// # Errors
    /// If the source refuses, for example when it was not enabled.
    pub fn disable(&mut self) -> Result<(), Error> {
        let mut data = self.user_interface();
        // SAFETY: `MSG_DISABLEDS` reads a `TW_USERINTERFACE`.
        let code = unsafe {
            self.call(
                DG_CONTROL,
                DAT_USERINTERFACE,
                MSG_DISABLEDS,
                ptr_to(&mut data),
            )
        };
        self.check(code, &[TWRC_SUCCESS])?;
        self.enabled = false;
        Ok(())
    }

    /// Waits up to `timeout` for the source to send a message, letting its
    /// window work meanwhile. `None` means the time ran out.
    ///
    /// # Errors
    /// None on Windows and macOS; the `Result` matches other platforms.
    pub fn next_message(&mut self, timeout: Duration) -> Result<Option<SourceMessage>, Error> {
        #[cfg(windows)]
        {
            let Dsm {
                manager, platform, ..
            } = &mut *self.dsm;
            let identity = ptr::from_mut(&mut *self.identity);
            Ok(platform.wait(timeout, |event| {
                // SAFETY: `DAT_EVENT`/`MSG_PROCESSEVENT` takes a `TW_EVENT`,
                // and `identity` is this open source.
                unsafe {
                    manager.call(
                        identity,
                        DG_CONTROL,
                        crate::consts::DAT_EVENT,
                        crate::consts::MSG_PROCESSEVENT,
                        ptr::from_mut(event).cast(),
                    )
                }
            }))
        }
        #[cfg(target_os = "macos")]
        Ok(self.dsm.platform.wait(timeout))
    }

    /// Describes the image ready to transfer (`DAT_IMAGEINFO`/`MSG_GET`).
    ///
    /// # Errors
    /// If the source fails.
    pub fn image_info(&mut self) -> Result<ImageInfo, Error> {
        let mut data = raw::ImageInfo::default();
        // SAFETY: `DAT_IMAGEINFO`/`MSG_GET` fills a `TW_IMAGEINFO`.
        let code = unsafe { self.call(DG_IMAGE, DAT_IMAGEINFO, MSG_GET, ptr_to(&mut data)) };
        self.check(code, &[TWRC_SUCCESS])?;
        Ok(ImageInfo::from(data))
    }

    /// The buffer sizes the source accepts (`DAT_SETUPMEMXFER`/`MSG_GET`).
    ///
    /// # Errors
    /// If the source fails.
    pub fn setup_mem_xfer(&mut self) -> Result<MemXferSetup, Error> {
        let mut data = raw::SetupMemXfer::default();
        // SAFETY: `DAT_SETUPMEMXFER`/`MSG_GET` fills a `TW_SETUPMEMXFER`.
        let code = unsafe { self.call(DG_CONTROL, DAT_SETUPMEMXFER, MSG_GET, ptr_to(&mut data)) };
        self.check(code, &[TWRC_SUCCESS])?;
        Ok(MemXferSetup {
            min_buf_size: data.min_buf_size,
            max_buf_size: data.max_buf_size,
            preferred: data.preferred,
        })
    }

    /// Transfers the next block of the image into a buffer of `buffer_size`
    /// bytes (`DAT_IMAGEMEMXFER`/`MSG_GET`).
    ///
    /// # Errors
    /// If the buffer cannot be allocated, or the source fails or cancels
    /// (return code [`TWRC_CANCEL`](crate::consts::TWRC_CANCEL)).
    pub fn image_mem_xfer(&mut self, buffer_size: u32) -> Result<MemStrip, Error> {
        let size = usize::try_from(buffer_size).map_err(|_| Error::Platform("out of memory"))?;
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(size)
            .map_err(|_| Error::Platform("out of memory"))?;
        buffer.resize(size, 0_u8);
        let mut data = raw::ImageMemXfer {
            compression: TWON_DONTCARE16,
            bytes_per_row: TWON_DONTCARE32,
            columns: TWON_DONTCARE32,
            rows: TWON_DONTCARE32,
            x_offset: TWON_DONTCARE32,
            y_offset: TWON_DONTCARE32,
            bytes_written: TWON_DONTCARE32,
            memory: raw::Memory {
                flags: TWMF_APPOWNS | TWMF_POINTER,
                length: buffer_size,
                the_mem: buffer.as_mut_ptr().cast(),
            },
        };
        // SAFETY: `DAT_IMAGEMEMXFER`/`MSG_GET` fills a `TW_IMAGEMEMXFER` and
        // writes up to `length` bytes to `the_mem`, which `buffer` holds.
        let code = unsafe { self.call(DG_IMAGE, DAT_IMAGEMEMXFER, MSG_GET, ptr_to(&mut data)) };
        let code = self.check(code, &[TWRC_SUCCESS, TWRC_XFERDONE])?;
        let written = usize::try_from(data.bytes_written)
            .ok()
            .filter(|&written| written <= size)
            .ok_or(Error::InvalidData(
                "more bytes written than the buffer holds",
            ))?;
        buffer.truncate(written);
        Ok(MemStrip {
            data: buffer,
            compression: data.compression,
            bytes_per_row: data.bytes_per_row,
            columns: data.columns,
            rows: data.rows,
            x_offset: data.x_offset,
            y_offset: data.y_offset,
            last: code == TWRC_XFERDONE,
        })
    }

    /// Ends the current transfer (`DAT_PENDINGXFERS`/`MSG_ENDXFER`) and
    /// returns how many more images the source has (`0xFFFF` if unknown).
    ///
    /// # Errors
    /// If the source fails.
    pub fn end_xfer(&mut self) -> Result<u16, Error> {
        self.pending_xfers(MSG_ENDXFER)
    }

    /// Drops every image still pending (`DAT_PENDINGXFERS`/`MSG_RESET`).
    ///
    /// # Errors
    /// If the source fails.
    pub fn reset_pending(&mut self) -> Result<(), Error> {
        self.pending_xfers(MSG_RESET).map(drop)
    }

    fn pending_xfers(&mut self, message: u16) -> Result<u16, Error> {
        let mut data = PendingXfers::default();
        // SAFETY: `DAT_PENDINGXFERS` with these messages fills a `TW_PENDINGXFERS`.
        let code = unsafe { self.call(DG_CONTROL, DAT_PENDINGXFERS, message, ptr_to(&mut data)) };
        self.check(code, &[TWRC_SUCCESS])?;
        Ok(data.count)
    }

    pub(crate) fn user_interface(&self) -> UserInterface {
        UserInterface {
            show_ui: 1,
            modal_ui: 1,
            h_parent: self.dsm.platform.parent(),
        }
    }

    /// Calls `DSM_Entry` with this source as the destination.
    ///
    /// # Safety
    /// As for [`Manager::call`](crate::dsm::Manager::call).
    pub(crate) unsafe fn call(
        &mut self,
        group: u32,
        data_type: u16,
        message: u16,
        data: MemRef,
    ) -> u16 {
        let identity = ptr::from_mut(&mut *self.identity);
        // SAFETY: `identity` is this open source; the caller vouches for `data`.
        unsafe {
            self.dsm
                .manager
                .call(identity, group, data_type, message, data)
        }
    }

    /// `code` if it is one of `accepted`, or the source's error.
    pub(crate) fn check(&mut self, code: u16, accepted: &[u16]) -> Result<u16, Error> {
        if accepted.contains(&code) {
            Ok(code)
        } else {
            let identity = ptr::from_mut(&mut *self.identity);
            Err(self.dsm.manager.error(code, identity))
        }
    }
}

impl Drop for Source<'_> {
    fn drop(&mut self) {
        if self.enabled {
            let mut data = self.user_interface();
            // SAFETY: as in `disable`.
            unsafe {
                self.call(
                    DG_CONTROL,
                    DAT_USERINTERFACE,
                    MSG_DISABLEDS,
                    ptr_to(&mut data),
                )
            };
        }
        let identity = ptr::from_mut(&mut *self.identity);
        // SAFETY: `MSG_CLOSEDS` takes the identity the source was opened with.
        unsafe {
            self.dsm.manager.call(
                ptr::null_mut(),
                DG_CONTROL,
                DAT_IDENTITY,
                MSG_CLOSEDS,
                identity.cast(),
            )
        };
    }
}

pub(crate) fn ptr_to<T>(data: &mut T) -> MemRef {
    ptr::from_mut(data).cast()
}

impl From<raw::ImageInfo> for ImageInfo {
    fn from(raw: raw::ImageInfo) -> Self {
        let (x, y) = (raw.x_resolution, raw.y_resolution);
        Self {
            x_resolution: f64::from(x.whole) + f64::from(x.frac) / 65536.0,
            y_resolution: f64::from(y.whole) + f64::from(y.frac) / 65536.0,
            width: raw.image_width,
            length: raw.image_length,
            samples_per_pixel: raw.samples_per_pixel,
            bits_per_sample: raw.bits_per_sample,
            bits_per_pixel: raw.bits_per_pixel,
            planar: raw.planar != 0,
            pixel_type: raw.pixel_type,
            compression: raw.compression,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::Fix32;

    #[test]
    fn image_info_converts_fixed_point_and_flags() {
        let info = ImageInfo::from(raw::ImageInfo {
            x_resolution: Fix32 {
                whole: 300,
                frac: 0x8000,
            },
            y_resolution: Fix32 { whole: 75, frac: 0 },
            image_width: 2550,
            image_length: -1,
            samples_per_pixel: 3,
            bits_per_sample: [8, 8, 8, 0, 0, 0, 0, 0],
            bits_per_pixel: 24,
            planar: 1,
            pixel_type: 2,
            compression: 0,
        });
        assert!((info.x_resolution - 300.5).abs() < f64::EPSILON);
        assert!((info.y_resolution - 75.0).abs() < f64::EPSILON);
        assert_eq!((info.width, info.length), (2550, -1));
        assert_eq!(info.bits_per_sample[..3], [8, 8, 8]);
        assert!(info.planar);
    }
}
