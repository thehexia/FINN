//! TWAIN structures, laid out as the data source manager expects them.
//!
//! Windows follows twain.h 2.x: `#pragma pack(2)`, a `TW_UINT32` identity id and
//! a `TW_UINT32` callback reference. macOS follows Apple's TWAIN.framework
//! `TWAIN.h`: `#pragma options align = power` (natural alignment on 64-bit
//! targets), a pointer-sized identity id and callback reference, and
//! `char **` handles.
//!
//! Field names follow twain.h in snake case so they can be checked against it.

use std::ffi::c_void;

/// `TW_MEMREF`: a pointer the data source reads or writes.
pub(crate) type MemRef = *mut c_void;
/// `TW_HANDLE`: an `HGLOBAL` on Windows, a Memory Manager `Handle` on macOS.
pub(crate) type Handle = *mut c_void;

/// `TW_STR32`: 33 characters and a terminating NUL.
pub(crate) type Str32 = [u8; 34];

/// `TW_IDENTITY.Id`.
#[cfg(windows)]
pub(crate) type IdentityId = u32;
#[cfg(not(windows))]
pub(crate) type IdentityId = MemRef;

/// `DSM_Entry`. Windows declares it `PASCAL` (stdcall on 32-bit), macOS plain C;
/// `extern "system"` is each of those on its platform.
pub(crate) type DsmEntry =
    unsafe extern "system" fn(*mut Identity, *mut Identity, u32, u16, u16, MemRef) -> u16;

/// `TW_FIX32`.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct Fix32 {
    pub(crate) whole: i16,
    pub(crate) frac: u16,
}

/// `TW_VERSION`.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct Version {
    pub(crate) major_num: u16,
    pub(crate) minor_num: u16,
    pub(crate) language: u16,
    pub(crate) country: u16,
    pub(crate) info: Str32,
}

/// `TW_IDENTITY`.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct Identity {
    pub(crate) id: IdentityId,
    pub(crate) version: Version,
    pub(crate) protocol_major: u16,
    pub(crate) protocol_minor: u16,
    pub(crate) supported_groups: u32,
    pub(crate) manufacturer: Str32,
    pub(crate) product_family: Str32,
    pub(crate) product_name: Str32,
}

impl Identity {
    /// An identity with every field zero, for the manager or a source to fill.
    pub(crate) fn blank() -> Self {
        Self {
            #[cfg(windows)]
            id: 0,
            #[cfg(not(windows))]
            id: std::ptr::null_mut(),
            version: Version {
                major_num: 0,
                minor_num: 0,
                language: 0,
                country: 0,
                info: [0; 34],
            },
            protocol_major: 0,
            protocol_minor: 0,
            supported_groups: 0,
            manufacturer: [0; 34],
            product_family: [0; 34],
            product_name: [0; 34],
        }
    }
}

/// `TW_ONEVALUE`.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct OneValue {
    pub(crate) item_type: u16,
    pub(crate) item: u32,
}

/// `TW_ENUMERATION`, without its variable-length `ItemList`, which starts at
/// `size_of::<Enumeration>()` on Windows and at the next 4-byte boundary
/// (the same offset) on macOS.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct Enumeration {
    pub(crate) item_type: u16,
    pub(crate) num_items: u32,
    pub(crate) current_index: u32,
    pub(crate) default_index: u32,
}

/// `TW_CAPABILITY`.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct Capability {
    pub(crate) cap: u16,
    pub(crate) con_type: u16,
    pub(crate) h_container: Handle,
}

/// `TW_EVENT`, which carries window messages to sources on Windows.
#[cfg(windows)]
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct Event {
    pub(crate) p_event: MemRef,
    pub(crate) tw_message: u16,
}

/// `TW_CALLBACK`, which sources on macOS report through. (On Windows its
/// `RefCon` is a `TW_UINT32`, but FINN does not register callbacks there.)
#[cfg(target_os = "macos")]
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub(crate) struct Callback {
    pub(crate) call_back_proc: MemRef,
    pub(crate) ref_con: MemRef,
    pub(crate) message: i16,
}

/// `TW_USERINTERFACE`.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct UserInterface {
    pub(crate) show_ui: u16,
    pub(crate) modal_ui: u16,
    pub(crate) h_parent: Handle,
}

/// `TW_IMAGEINFO`.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct ImageInfo {
    pub(crate) x_resolution: Fix32,
    pub(crate) y_resolution: Fix32,
    pub(crate) image_width: i32,
    pub(crate) image_length: i32,
    pub(crate) samples_per_pixel: i16,
    pub(crate) bits_per_sample: [i16; 8],
    pub(crate) bits_per_pixel: i16,
    pub(crate) planar: u16,
    pub(crate) pixel_type: i16,
    pub(crate) compression: u16,
}

/// `TW_SETUPMEMXFER`.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct SetupMemXfer {
    pub(crate) min_buf_size: u32,
    pub(crate) max_buf_size: u32,
    pub(crate) preferred: u32,
}

/// `TW_MEMORY`.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct Memory {
    pub(crate) flags: u32,
    pub(crate) length: u32,
    pub(crate) the_mem: MemRef,
}

/// `TW_IMAGEMEMXFER`.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct ImageMemXfer {
    pub(crate) compression: u16,
    pub(crate) bytes_per_row: u32,
    pub(crate) columns: u32,
    pub(crate) rows: u32,
    pub(crate) x_offset: u32,
    pub(crate) y_offset: u32,
    pub(crate) bytes_written: u32,
    pub(crate) memory: Memory,
}

/// `TW_PENDINGXFERS`. Its second field is a union of two `TW_UINT32`s
/// (`EOJ` and `Reserved`), so one `u32` has the same layout.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct PendingXfers {
    pub(crate) count: u16,
    pub(crate) eoj: u32,
}

/// `TW_STATUS`.
#[derive(Debug, Clone, Copy, Default)]
#[cfg_attr(windows, repr(C, packed(2)))]
#[cfg_attr(not(windows), repr(C))]
pub(crate) struct Status {
    pub(crate) condition_code: u16,
    pub(crate) reserved: u16,
}

#[cfg(test)]
mod tests;
