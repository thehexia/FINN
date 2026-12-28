//! macOS: Apple's TWAIN.framework, a callback the source reports through, an
//! `NSApplication` event loop on the main thread so the driver's window works
//! and comes to the front, and Memory Manager handles for capabilities.

use std::{
    collections::VecDeque,
    ffi::{CStr, c_char, c_int, c_long, c_void},
    mem, slice,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use crate::{
    Error, SourceMessage,
    consts::TWRC_SUCCESS,
    raw::{Callback, Handle, Identity, MemRef},
};

pub(crate) const LIBRARIES: &[&str] = &["/System/Library/Frameworks/TWAIN.framework/TWAIN"];

/// How long one turn of the event loop may block before the message queue is
/// checked again.
const SLICE: Duration = Duration::from_millis(50);
/// Messages kept until they are read; a misbehaving source cannot grow it.
const MAX_QUEUED: usize = 16;
/// `NSApplicationActivationPolicyRegular`: a normal app that can come to the front.
const ACTIVATION_POLICY_REGULAR: isize = 0;
/// `NSEventMaskAny`.
const EVENT_MASK_ANY: u64 = u64::MAX;

static MESSAGES: Mutex<VecDeque<u16>> = Mutex::new(VecDeque::new());

type Id = *mut c_void;
type Sel = *mut c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSApp: Id;
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    static NSDefaultRunLoopMode: Id;
}

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn NewHandle(size: c_long) -> Handle;
    fn DisposeHandle(handle: Handle);
    fn GetHandleSize(handle: Handle) -> c_long;
    fn HLock(handle: Handle);
    fn HUnlock(handle: Handle);
}

unsafe extern "C" {
    safe fn pthread_main_np() -> c_int;
}

/// Sends a message without arguments; see [`send`].
///
/// # Safety
/// As for [`send`], with `R` the method's return type.
unsafe fn send0<R>(receiver: Id, selector: &CStr) -> R {
    // SAFETY: as in `send`.
    let method = unsafe {
        mem::transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(Id, Sel) -> R>(objc_msgSend)
    };
    // SAFETY: as in `send`.
    unsafe { method(receiver, sel_registerName(selector.as_ptr())) }
}

/// Sends a message with one argument. `objc_msgSend` has to be called through
/// a pointer of the method's exact type.
///
/// # Safety
/// `receiver` must be an object or class that responds to `selector`, and
/// `A` and `R` must be the method's argument and return types.
unsafe fn send<A, R>(receiver: Id, selector: &CStr, argument: A) -> R {
    // SAFETY: every function pointer has the same size, and the caller
    // promises that this type is the method's real signature.
    let method = unsafe {
        mem::transmute::<unsafe extern "C" fn(), unsafe extern "C" fn(Id, Sel, A) -> R>(
            objc_msgSend,
        )
    };
    // SAFETY: `selector` is NUL-terminated; the call is sound by the caller's
    // promise above.
    unsafe { method(receiver, sel_registerName(selector.as_ptr()), argument) }
}

/// Makes this process a regular app that can show the driver's window.
#[derive(Debug)]
pub(crate) struct Platform {
    app: Id,
}

impl Platform {
    pub(crate) fn new() -> Result<Self, Error> {
        if pthread_main_np() != 1 {
            return Err(Error::NotMainThread);
        }
        // SAFETY: this is the main thread, where AppKit may be used.
        // `sharedApplication` and `NSApp` give the one application object,
        // which responds to the two messages sent here with these types.
        let app = unsafe {
            let class = objc_getClass(c"NSApplication".as_ptr());
            if class.is_null() {
                return Err(Error::Platform("AppKit is not available"));
            }
            send0::<Id>(class, c"sharedApplication");
            let app = NSApp;
            send::<isize, bool>(app, c"setActivationPolicy:", ACTIVATION_POLICY_REGULAR);
            send0::<()>(app, c"finishLaunching");
            app
        };
        Ok(Self { app })
    }

    /// No parent window on macOS.
    #[expect(clippy::unused_self, reason = "matches the Windows version")]
    pub(crate) fn parent(&self) -> Handle {
        std::ptr::null_mut()
    }

    /// The `pData` of `MSG_OPENDSM` and `MSG_CLOSEDSM`, which is unused here.
    #[expect(clippy::unused_self, reason = "matches the Windows version")]
    pub(crate) fn manager_parent(&mut self) -> MemRef {
        std::ptr::null_mut()
    }

    /// Brings this app to the front so the driver's window opens on top.
    pub(crate) fn before_ui(&self) {
        // SAFETY: `app` is the application object, used on the main thread
        // (`Platform` is created there and the manager owning it is not `Send`).
        unsafe { send::<bool, ()>(self.app, c"activateIgnoringOtherApps:", true) };
    }

    /// The `TW_CALLBACK` to register with a source, after clearing messages
    /// left from an earlier one.
    pub(crate) fn callback() -> Callback {
        lock_messages().clear();
        Callback {
            #[expect(
                clippy::as_conversions,
                reason = "TW_CALLBACK stores the callback as a TW_MEMREF"
            )]
            call_back_proc: on_source_message as MemRef,
            ref_con: std::ptr::null_mut(),
            message: 0,
        }
    }

    /// Runs the event loop until the source sends a message through the
    /// callback or the timeout passes.
    pub(crate) fn wait(&self, timeout: Duration) -> Option<SourceMessage> {
        let deadline = super::deadline(timeout);
        loop {
            while let Some(raw) = lock_messages().pop_front() {
                if let Some(message) = SourceMessage::from_raw(raw) {
                    return Some(message);
                }
            }
            let left = super::remaining(deadline);
            if left.is_zero() {
                return None;
            }
            self.run_events(left.min(SLICE));
        }
    }

    /// Handles the window events that arrive within `limit`.
    fn run_events(&self, limit: Duration) {
        // SAFETY: on the main thread (see `before_ui`), `NSDate` and the
        // application object get messages with their real signatures, and the
        // autorelease pool frees the objects they return before the next turn.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let date_class = objc_getClass(c"NSDate".as_ptr());
            let until: Id = send(
                date_class,
                c"dateWithTimeIntervalSinceNow:",
                limit.as_secs_f64(),
            );
            let event = next_event(self.app, until);
            if !event.is_null() {
                send::<Id, ()>(self.app, c"sendEvent:", event);
            }
            objc_autoreleasePoolPop(pool);
        }
    }
}

/// `-[NSApplication nextEventMatchingMask:untilDate:inMode:dequeue:]`.
///
/// # Safety
/// Must run on the main thread, with `app` the application object and `until`
/// an `NSDate`.
unsafe fn next_event(app: Id, until: Id) -> Id {
    // SAFETY: the method takes these four arguments; see `send`.
    let method = unsafe {
        mem::transmute::<
            unsafe extern "C" fn(),
            unsafe extern "C" fn(Id, Sel, u64, Id, Id, bool) -> Id,
        >(objc_msgSend)
    };
    // SAFETY: the caller's promises, and `NSDefaultRunLoopMode` is a constant
    // string that AppKit defines.
    unsafe {
        let selector =
            sel_registerName(c"nextEventMatchingMask:untilDate:inMode:dequeue:".as_ptr());
        method(
            app,
            selector,
            EVENT_MASK_ANY,
            until,
            NSDefaultRunLoopMode,
            true,
        )
    }
}

fn lock_messages() -> std::sync::MutexGuard<'static, VecDeque<u16>> {
    MESSAGES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the source sends `MSG_XFERREADY`, `MSG_CLOSEDSREQ` and the like. It
/// may be called on any thread, so it only queues the message.
extern "C" fn on_source_message(
    _origin: *mut Identity,
    _destination: *mut Identity,
    _group: u32,
    _data_type: u16,
    message: u16,
    _data: MemRef,
) -> u16 {
    let mut messages = lock_messages();
    if messages.len() < MAX_QUEUED {
        messages.push_back(message);
    }
    TWRC_SUCCESS
}

/// A Memory Manager `Handle`, disposed of on drop.
#[derive(Debug)]
pub(crate) struct Container {
    handle: Handle,
}

impl Container {
    /// A new handle holding a copy of `bytes`.
    pub(crate) fn with_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let size = c_long::try_from(bytes.len()).map_err(|_| Error::Platform("out of memory"))?;
        // SAFETY: `NewHandle` has no preconditions; a null result is checked.
        let handle = unsafe { NewHandle(size) };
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
        // SAFETY: `handle` is a live `Handle` owned by this container.
        let size = usize::try_from(unsafe { GetHandleSize(self.handle) }).unwrap_or(0);
        // SAFETY: as above. A `Handle` points to the master pointer of its
        // block, which `HLock` keeps in place until `HUnlock`.
        let memory = unsafe {
            HLock(self.handle);
            *self.handle.cast::<*mut u8>()
        };
        let result = if memory.is_null() {
            Err(Error::Platform("could not lock memory"))
        } else {
            // SAFETY: a locked handle's block is `size` readable and writable
            // bytes, and nothing else refers to them while `f` runs.
            Ok(f(unsafe { slice::from_raw_parts_mut(memory, size) }))
        };
        // SAFETY: balances the `HLock` above.
        unsafe { HUnlock(self.handle) };
        result
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        // SAFETY: this container owns the handle and disposes of it only here.
        unsafe { DisposeHandle(self.handle) };
    }
}
