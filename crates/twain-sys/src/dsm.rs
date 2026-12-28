//! The data source manager: loading it, opening it and listing sources.

use std::{marker::PhantomData, ptr};

use libloading::Library;

use crate::{
    Error, SourceInfo,
    consts::{
        DAT_IDENTITY, DAT_PARENT, DAT_STATUS, DG_CONTROL, DG_IMAGE, MSG_CLOSEDSM, MSG_GET,
        MSG_GETFIRST, MSG_GETNEXT, MSG_OPENDS, MSG_OPENDSM, TWCC_BUMMER, TWCY_USA, TWLG_USA,
        TWON_PROTOCOLMAJOR, TWON_PROTOCOLMINOR, TWRC_ENDOFLIST, TWRC_SUCCESS,
    },
    platform::{LIBRARIES, Platform},
    raw::{DsmEntry, Identity, MemRef, Status},
    source::Source,
    strings::{from_str32, to_str32},
};

/// An open TWAIN data source manager.
///
/// It must stay on the thread that opened it, so it is neither `Send` nor
/// `Sync`. On macOS that must be the main thread. Dropping it closes the
/// manager.
#[derive(Debug)]
pub struct Dsm {
    pub(crate) manager: Manager,
    pub(crate) platform: Platform,
    // Declared last so the library is unloaded after everything that calls it.
    _library: Library,
    _not_send: PhantomData<*const ()>,
}

/// The manager's entry point and this application's identity.
#[derive(Debug)]
pub(crate) struct Manager {
    entry: DsmEntry,
    /// Boxed so its address stays the same: the manager fills in its `Id` and
    /// may keep a pointer to it.
    app: Box<Identity>,
}

impl Manager {
    /// Calls `DSM_Entry` with this application as the origin.
    ///
    /// # Safety
    /// `data` must point to the structure the triplet `group`, `data_type`,
    /// `message` reads or writes, valid for the call. `destination` must be
    /// null (the manager) or the identity of a source this manager opened.
    #[expect(clippy::too_many_arguments, reason = "the six parameters of DSM_Entry")]
    pub(crate) unsafe fn call(
        &mut self,
        destination: *mut Identity,
        group: u32,
        data_type: u16,
        message: u16,
        data: MemRef,
    ) -> u16 {
        // SAFETY: `entry` is `DSM_Entry` of the loaded manager, which stays
        // loaded while `Dsm` exists, `app` is a valid identity, and the caller
        // vouches for `destination` and `data`.
        unsafe {
            (self.entry)(
                ptr::from_mut(&mut *self.app),
                destination,
                group,
                data_type,
                message,
                data,
            )
        }
    }

    /// The error for return code `code`, with the condition code that
    /// `DAT_STATUS` reports for `destination`.
    pub(crate) fn error(&mut self, code: u16, destination: *mut Identity) -> Error {
        let mut status = Status::default();
        // SAFETY: `DAT_STATUS`/`MSG_GET` fills a `TW_STATUS`; the caller's
        // `destination` is the one it just used for a call.
        let read = unsafe {
            self.call(
                destination,
                DG_CONTROL,
                DAT_STATUS,
                MSG_GET,
                ptr::from_mut(&mut status).cast(),
            )
        };
        Error::Call {
            return_code: code,
            condition_code: if read == TWRC_SUCCESS {
                status.condition_code
            } else {
                TWCC_BUMMER
            },
        }
    }
}

impl Dsm {
    /// Loads and opens the data source manager.
    ///
    /// # Errors
    /// [`Error::DsmNotFound`] if TWAIN is not installed, [`Error::NotMainThread`]
    /// if called off the main thread on macOS (checked before anything is
    /// loaded), or the manager's refusal.
    pub fn open() -> Result<Self, Error> {
        // The platform comes first: on macOS it refuses to run off the main
        // thread, and that must happen before any TWAIN code is loaded.
        let mut platform = Platform::new()?;
        let (library, entry) = load()?;
        let mut manager = Manager {
            entry,
            app: Box::new(app_identity()),
        };
        let parent = platform.manager_parent();
        // SAFETY: `MSG_OPENDSM` takes the parent window as its data.
        let code =
            unsafe { manager.call(ptr::null_mut(), DG_CONTROL, DAT_PARENT, MSG_OPENDSM, parent) };
        if code != TWRC_SUCCESS {
            return Err(manager.error(code, ptr::null_mut()));
        }
        Ok(Self {
            manager,
            platform,
            _library: library,
            _not_send: PhantomData,
        })
    }

    /// The first source installed (`DAT_IDENTITY`/`MSG_GETFIRST`), or `None`
    /// if there are none.
    ///
    /// # Errors
    /// If the manager fails.
    pub fn first_source(&mut self) -> Result<Option<SourceInfo>, Error> {
        self.source_identity(MSG_GETFIRST)
    }

    /// The source after the one last returned (`DAT_IDENTITY`/`MSG_GETNEXT`),
    /// or `None` at the end of the list.
    ///
    /// # Errors
    /// If the manager fails, for example when [`Dsm::first_source`] was not
    /// called first.
    pub fn next_source(&mut self) -> Result<Option<SourceInfo>, Error> {
        self.source_identity(MSG_GETNEXT)
    }

    /// Opens `source` (`DAT_IDENTITY`/`MSG_OPENDS`). This loads its driver.
    /// One source can be open at a time; dropping it closes it.
    ///
    /// # Errors
    /// If the manager or the source refuses, for example because the source is
    /// no longer installed or is busy.
    pub fn open_source(&mut self, source: &SourceInfo) -> Result<Source<'_>, Error> {
        let mut identity = Box::new(source.identity);
        // SAFETY: `MSG_OPENDS` takes the source's identity and fills in its
        // `Id`. The box keeps it at one address until the source is closed.
        let code = unsafe {
            self.manager.call(
                ptr::null_mut(),
                DG_CONTROL,
                DAT_IDENTITY,
                MSG_OPENDS,
                ptr::from_mut(&mut *identity).cast(),
            )
        };
        if code != TWRC_SUCCESS {
            return Err(self.manager.error(code, ptr::null_mut()));
        }
        #[cfg_attr(
            windows,
            expect(unused_mut, reason = "only macOS registers a callback")
        )]
        let mut source = Source::opened(self, identity);
        #[cfg(target_os = "macos")]
        source.register_callback()?;
        Ok(source)
    }

    fn source_identity(&mut self, message: u16) -> Result<Option<SourceInfo>, Error> {
        let mut identity = Identity::blank();
        // SAFETY: `MSG_GETFIRST` and `MSG_GETNEXT` fill a `TW_IDENTITY`.
        let code = unsafe {
            self.manager.call(
                ptr::null_mut(),
                DG_CONTROL,
                DAT_IDENTITY,
                message,
                ptr::from_mut(&mut identity).cast(),
            )
        };
        match code {
            TWRC_SUCCESS => Ok(Some(SourceInfo::from_identity(identity))),
            TWRC_ENDOFLIST => Ok(None),
            _ => Err(self.manager.error(code, ptr::null_mut())),
        }
    }
}

impl Drop for Dsm {
    fn drop(&mut self) {
        let parent = self.platform.manager_parent();
        // SAFETY: `MSG_CLOSEDSM` takes the same parent as `MSG_OPENDSM`. No
        // source is open: an open `Source` borrows the manager.
        unsafe {
            self.manager.call(
                ptr::null_mut(),
                DG_CONTROL,
                DAT_PARENT,
                MSG_CLOSEDSM,
                parent,
            )
        };
    }
}

impl SourceInfo {
    fn from_identity(identity: Identity) -> Self {
        let version = identity.version;
        Self {
            manufacturer: from_str32(&identity.manufacturer),
            product_family: from_str32(&identity.product_family),
            product_name: from_str32(&identity.product_name),
            version_info: from_str32(&version.info),
            identity,
        }
    }
}

/// Loads the first data source manager found and finds its `DSM_Entry`.
fn load() -> Result<(Library, DsmEntry), Error> {
    for name in LIBRARIES {
        // SAFETY: loading a library runs its initialisers. These are the
        // operating system's TWAIN managers, which every TWAIN application
        // loads; nothing else is required of the caller.
        let Ok(library) = (unsafe { Library::new(name) }) else {
            continue;
        };
        // SAFETY: `DSM_Entry` has the `DsmEntry` signature in twain.h and in
        // Apple's TWAIN.h. The copied pointer is used only while `Dsm` keeps
        // the library loaded.
        let entry = unsafe { library.get::<DsmEntry>(b"DSM_Entry\0") }.map(|symbol| *symbol);
        if let Ok(entry) = entry {
            return Ok((library, entry));
        }
    }
    Err(Error::DsmNotFound)
}

/// How FINN introduces itself to the manager and sources. It does not set
/// `DF_APP2`, so TWAIN 2 managers use the classic event and memory handling.
fn app_identity() -> Identity {
    let mut identity = Identity::blank();
    identity.version.major_num = env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap_or(0);
    identity.version.minor_num = env!("CARGO_PKG_VERSION_MINOR").parse().unwrap_or(0);
    identity.version.language = TWLG_USA;
    identity.version.country = TWCY_USA;
    identity.version.info = to_str32(env!("CARGO_PKG_VERSION"));
    identity.protocol_major = TWON_PROTOCOLMAJOR;
    identity.protocol_minor = TWON_PROTOCOLMINOR;
    identity.supported_groups = DG_CONTROL | DG_IMAGE;
    identity.manufacturer = to_str32("FINN");
    identity.product_family = to_str32("FINN");
    identity.product_name = to_str32("FINN");
    identity
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_identity_names_finn_and_images() {
        let identity = app_identity();
        assert_eq!(from_str32(&identity.product_name), "FINN");
        let groups = identity.supported_groups;
        assert_eq!(groups, DG_CONTROL | DG_IMAGE);
        let major = identity.protocol_major;
        assert_eq!(major, 2);
    }

    #[test]
    fn source_info_reads_the_identity_strings() {
        let mut identity = Identity::blank();
        identity.product_name = to_str32("Scanner");
        identity.manufacturer = to_str32("Maker");
        identity.version.info = to_str32("1.2");
        let info = SourceInfo::from_identity(identity);
        assert_eq!(info.product_name(), "Scanner");
        assert_eq!(info.manufacturer(), "Maker");
        assert_eq!(info.product_family(), "");
        assert_eq!(info.version_info(), "1.2");
    }
}
