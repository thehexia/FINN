//! Windows: a hidden parent window, a message pump that lets the source see
//! its window messages, and `HGLOBAL` capability containers.

use std::{ptr, slice, time::Duration};

use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    System::Memory::{GHND, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, MsgWaitForMultipleObjects,
        PM_REMOVE, PeekMessageW, QS_ALLINPUT, TranslateMessage, WS_POPUP,
    },
};

use crate::{
    Error, SourceMessage,
    consts::TWRC_DSEVENT,
    raw::{Event, Handle, MemRef},
};

// `TWAINDSM.dll` is the TWAIN 2 manager for both bitnesses. 32-bit Windows also
// ships the older `twain_32.dll`, which older 32-bit drivers may still need.
#[cfg(target_pointer_width = "32")]
pub(crate) const LIBRARIES: &[&str] = &["TWAINDSM.dll", "twain_32.dll"];
#[cfg(not(target_pointer_width = "32"))]
pub(crate) const LIBRARIES: &[&str] = &["TWAINDSM.dll"];

/// Owns the hidden window that parents the driver's window.
#[derive(Debug)]
pub(crate) struct Platform {
    window: HWND,
}

impl Platform {
    pub(crate) fn new() -> Result<Self, Error> {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // SAFETY: `class` is a NUL-terminated UTF-16 string naming a system
        // window class, and it outlives the call. A null name, parent, menu,
        // instance and parameter are all allowed. Without `WS_VISIBLE` the
        // window stays hidden.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if window.is_null() {
            return Err(Error::Platform("could not create the parent window"));
        }
        Ok(Self { window })
    }

    /// `TW_USERINTERFACE.hParent`.
    pub(crate) fn parent(&self) -> Handle {
        self.window
    }

    /// The `pData` of `MSG_OPENDSM` and `MSG_CLOSEDSM`: a pointer to the window.
    pub(crate) fn manager_parent(&mut self) -> MemRef {
        (&raw mut self.window).cast()
    }

    /// Nothing to do: the source parents its window to ours.
    #[expect(
        clippy::unused_self,
        reason = "matches the macOS version, which activates the app"
    )]
    pub(crate) fn before_ui(&self) {}

    /// Pumps window messages until the source sends one of its own or the
    /// timeout passes. Each message first goes to `process`, which hands it to
    /// the source with `DAT_EVENT`/`MSG_PROCESSEVENT` and returns the return
    /// code; messages the source does not claim are dispatched as usual.
    #[expect(
        clippy::unused_self,
        reason = "the pump serves this thread, which owns the window"
    )]
    pub(crate) fn wait(
        &self,
        timeout: Duration,
        mut process: impl FnMut(&mut Event) -> u16,
    ) -> Option<SourceMessage> {
        let deadline = super::deadline(timeout);
        loop {
            let mut message = MSG::default();
            // SAFETY: `message` is a valid `MSG` to write to; a null window
            // reads every message for this thread.
            while unsafe { PeekMessageW(&raw mut message, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                let mut event = Event {
                    p_event: (&raw mut message).cast(),
                    tw_message: 0,
                };
                if process(&mut event) == TWRC_DSEVENT {
                    if let Some(found) = SourceMessage::from_raw(event.tw_message) {
                        return Some(found);
                    }
                } else {
                    // SAFETY: `message` was filled in by `PeekMessageW`.
                    unsafe {
                        TranslateMessage(&raw const message);
                        DispatchMessageW(&raw const message);
                    }
                }
            }
            let left = super::remaining(deadline);
            if left.is_zero() {
                return None;
            }
            // `INFINITE` is `u32::MAX`; stop just short of it.
            let millis = u32::try_from(left.as_millis()).unwrap_or(u32::MAX - 1);
            // SAFETY: no handles are passed, so the null array is never read.
            unsafe { MsgWaitForMultipleObjects(0, ptr::null(), 0, millis, QS_ALLINPUT) };
        }
    }
}

impl Drop for Platform {
    fn drop(&mut self) {
        // SAFETY: the window was created on this thread (`Platform` is never
        // sent to another one, as the manager that owns it is not `Send`) and
        // is destroyed only here.
        unsafe { DestroyWindow(self.window) };
    }
}

/// An `HGLOBAL`, freed on drop.
#[derive(Debug)]
pub(crate) struct Container {
    handle: HGLOBAL,
}

impl Container {
    /// A new handle holding a copy of `bytes`.
    pub(crate) fn with_bytes(bytes: &[u8]) -> Result<Self, Error> {
        // SAFETY: `GlobalAlloc` has no preconditions; a null result is checked.
        let handle = unsafe { GlobalAlloc(GHND, bytes.len()) };
        if handle.is_null() {
            return Err(Error::Platform("out of memory"));
        }
        let container = Self { handle };
        container.with_memory(|memory| {
            if let Some(target) = memory.get_mut(..bytes.len()) {
                target.copy_from_slice(bytes);
            }
        })?;
        Ok(container)
    }

    /// Takes ownership of a handle the source allocated.
    pub(crate) fn from_raw(handle: Handle) -> Option<Self> {
        (!handle.is_null()).then_some(Self { handle })
    }

    pub(crate) fn handle(&self) -> Handle {
        self.handle
    }

    /// A copy of the bytes in the handle.
    pub(crate) fn to_vec(&self) -> Result<Vec<u8>, Error> {
        self.with_memory(|memory| memory.to_vec())
    }

    /// Locks the handle and runs `f` on its whole allocation.
    fn with_memory<R>(&self, f: impl FnOnce(&mut [u8]) -> R) -> Result<R, Error> {
        // SAFETY: `handle` is a live `HGLOBAL` owned by this container.
        let size = unsafe { GlobalSize(self.handle) };
        // SAFETY: as above; a null result is checked.
        let memory = unsafe { GlobalLock(self.handle) };
        if memory.is_null() {
            return Err(Error::Platform("could not lock memory"));
        }
        // SAFETY: a locked `HGLOBAL` is `size` readable and writable bytes
        // that stay in place until it is unlocked below, and nothing else
        // refers to them meanwhile.
        let result = f(unsafe { slice::from_raw_parts_mut(memory.cast::<u8>(), size) });
        // SAFETY: balances the `GlobalLock` above.
        unsafe { GlobalUnlock(self.handle) };
        Ok(result)
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        // SAFETY: this container owns the handle and frees it only here.
        unsafe { GlobalFree(self.handle) };
    }
}
