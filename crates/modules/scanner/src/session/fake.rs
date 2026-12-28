//! A scripted TWAIN that records every call and loads nothing.

use std::{cell::RefCell, collections::VecDeque, rc::Rc, time::Duration};

use finn_twain_sys::{Error, ImageInfo, MemStrip, MemXferSetup, SourceMessage};

use super::{Manager, Source, Twain};

/// One call the session made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Call {
    OpenDsm,
    SourceNames,
    OpenSource(usize),
    SetCapability(u16, u16),
    CurrentCapability(u16),
    EnableWithUi,
    Disable,
    NextMessage,
    ImageInfo,
    SetupMemXfer,
    ImageMemXfer(u32),
    EndXfer,
    ResetPending,
    CloseSource,
    CloseDsm,
}

/// What each call returns. Queued answers are used in order; an empty queue
/// fails the call.
#[derive(Debug, Clone)]
pub(super) struct Script {
    pub(super) open_dsm: Result<(), Error>,
    pub(super) names: Result<Vec<String>, Error>,
    pub(super) open_source: Result<(), Error>,
    pub(super) set_capability: Result<(), Error>,
    pub(super) enable: Result<(), Error>,
    pub(super) messages: VecDeque<Result<Option<SourceMessage>, Error>>,
    pub(super) image_info: Result<ImageInfo, Error>,
    pub(super) pixel_flavor: Result<u16, Error>,
    pub(super) setup: Result<MemXferSetup, Error>,
    pub(super) strips: VecDeque<Result<MemStrip, Error>>,
    /// Answers to `end_xfer`, one per call.
    pub(super) pending: VecDeque<Result<u16, Error>>,
}

#[derive(Debug)]
struct State {
    script: Script,
    calls: Vec<Call>,
}

/// The fake manager, source and the log they share.
#[derive(Debug, Clone)]
pub(super) struct FakeTwain {
    state: Rc<RefCell<State>>,
}

#[derive(Debug)]
pub(super) struct FakeManager {
    state: Rc<RefCell<State>>,
}

#[derive(Debug)]
pub(super) struct FakeSource {
    state: Rc<RefCell<State>>,
}

pub(super) fn failure() -> Error {
    Error::Call {
        return_code: 1,
        condition_code: 1,
    }
}

impl FakeTwain {
    pub(super) fn new(script: Script) -> Self {
        Self {
            state: Rc::new(RefCell::new(State {
                script,
                calls: Vec::new(),
            })),
        }
    }

    pub(super) fn calls(&self) -> Vec<Call> {
        self.state.borrow().calls.clone()
    }
}

/// Logs `call` and returns what `answer` picks from the script.
fn record<T>(state: &Rc<RefCell<State>>, call: Call, answer: impl FnOnce(&mut Script) -> T) -> T {
    let mut state = state.borrow_mut();
    state.calls.push(call);
    answer(&mut state.script)
}

impl Twain for FakeTwain {
    type Manager = FakeManager;

    fn open_dsm(&mut self) -> Result<FakeManager, Error> {
        record(&self.state, Call::OpenDsm, |script| script.open_dsm.clone())?;
        Ok(FakeManager {
            state: Rc::clone(&self.state),
        })
    }
}

impl Manager for FakeManager {
    type Source<'a> = FakeSource;

    fn source_names(&mut self) -> Result<Vec<String>, Error> {
        record(&self.state, Call::SourceNames, |script| {
            script.names.clone()
        })
    }

    fn open_source(&mut self, index: usize) -> Result<FakeSource, Error> {
        record(&self.state, Call::OpenSource(index), |script| {
            script.open_source.clone()
        })?;
        Ok(FakeSource {
            state: Rc::clone(&self.state),
        })
    }

    fn close(self) {
        record(&self.state, Call::CloseDsm, |_| ());
    }
}

impl Source for FakeSource {
    fn set_capability_u16(&mut self, capability: u16, value: u16) -> Result<(), Error> {
        record(
            &self.state,
            Call::SetCapability(capability, value),
            |script| script.set_capability.clone(),
        )
    }

    fn current_capability_u16(&mut self, capability: u16) -> Result<u16, Error> {
        record(&self.state, Call::CurrentCapability(capability), |script| {
            script.pixel_flavor.clone()
        })
    }

    fn enable_with_ui(&mut self) -> Result<(), Error> {
        record(&self.state, Call::EnableWithUi, |script| {
            script.enable.clone()
        })
    }

    fn disable(&mut self) -> Result<(), Error> {
        record(&self.state, Call::Disable, |_| Ok(()))
    }

    fn next_message(&mut self, _timeout: Duration) -> Result<Option<SourceMessage>, Error> {
        record(&self.state, Call::NextMessage, |script| {
            script
                .messages
                .pop_front()
                .unwrap_or_else(|| Err(failure()))
        })
    }

    fn image_info(&mut self) -> Result<ImageInfo, Error> {
        record(&self.state, Call::ImageInfo, |script| {
            script.image_info.clone()
        })
    }

    fn setup_mem_xfer(&mut self) -> Result<MemXferSetup, Error> {
        record(&self.state, Call::SetupMemXfer, |script| {
            script.setup.clone()
        })
    }

    fn image_mem_xfer(&mut self, buffer_size: u32) -> Result<MemStrip, Error> {
        record(&self.state, Call::ImageMemXfer(buffer_size), |script| {
            script.strips.pop_front().unwrap_or_else(|| Err(failure()))
        })
    }

    fn end_xfer(&mut self) -> Result<u16, Error> {
        record(&self.state, Call::EndXfer, |script| {
            script.pending.pop_front().unwrap_or(Ok(0))
        })
    }

    fn reset_pending(&mut self) -> Result<(), Error> {
        record(&self.state, Call::ResetPending, |_| Ok(()))
    }

    fn close(self) {
        record(&self.state, Call::CloseSource, |_| ());
    }
}
