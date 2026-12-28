use std::collections::VecDeque;

use base64::{Engine, engine::general_purpose::STANDARD};
use finn_twain_sys::{
    Error, ImageInfo, MemStrip, MemXferSetup, SourceMessage,
    consts::{TWCP_NONE, TWPT_GRAY},
};

use super::{
    fake::{Call, FakeTwain, Script, failure},
    list, scan,
};

mod scan;
use crate::wire::{ErrorCode, Response};

const NAME: &str = "Scanner A";

fn gray(width: i32, length: i32) -> ImageInfo {
    ImageInfo {
        x_resolution: 300.0,
        y_resolution: 300.0,
        width,
        length,
        samples_per_pixel: 1,
        bits_per_sample: [8, 0, 0, 0, 0, 0, 0, 0],
        bits_per_pixel: 8,
        planar: false,
        pixel_type: TWPT_GRAY,
        compression: TWCP_NONE,
    }
}

fn strip(data: Vec<u8>, columns: u32, rows: u32, y_offset: u32, last: bool) -> MemStrip {
    MemStrip {
        data,
        compression: TWCP_NONE,
        bytes_per_row: columns,
        columns,
        rows,
        x_offset: 0,
        y_offset,
        last,
    }
}

/// A source named [`NAME`] that scans one 2x1 gray image.
fn script() -> Script {
    Script {
        open_dsm: Ok(()),
        names: Ok(vec!["Other".to_owned(), NAME.to_owned()]),
        open_source: Ok(()),
        set_capability: Ok(()),
        enable: Ok(()),
        messages: VecDeque::from([Ok(None), Ok(Some(SourceMessage::XferReady))]),
        image_info: Ok(gray(2, 1)),
        pixel_flavor: Ok(0),
        setup: Ok(MemXferSetup {
            min_buf_size: 16,
            max_buf_size: 1024,
            preferred: 256,
        }),
        strips: VecDeque::from([Ok(strip(vec![10, 20], 2, 1, 0, true))]),
        pending: VecDeque::new(),
    }
}

fn run_scan(script: Script) -> (Response, Vec<Call>) {
    let mut twain = FakeTwain::new(script);
    let response = scan(&mut twain, NAME);
    (response, twain.calls())
}

fn decode(response: &Response) -> (u32, u32, Vec<u8>) {
    let Response::Image(image) = response else {
        panic!("not an image: {response:?}");
    };
    let png = STANDARD.decode(&image.png).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    pixels.truncate(frame.buffer_size());
    assert_eq!((frame.width, frame.height), (image.width, image.height));
    (image.width, image.height, pixels)
}

/// Asserts that the source was disabled (if it had been enabled), then
/// closed, and that the manager was closed last.
fn assert_cleaned_up(calls: &[Call]) {
    let enabled = calls.contains(&Call::EnableWithUi);
    let tail: &[Call] = if enabled {
        &[Call::Disable, Call::CloseSource, Call::CloseDsm]
    } else {
        &[Call::CloseSource, Call::CloseDsm]
    };
    assert!(calls.ends_with(tail), "{calls:?}");
    for call in [Call::Disable, Call::CloseSource, Call::CloseDsm] {
        assert!(
            calls.iter().filter(|&&made| made == call).count() <= 1,
            "{calls:?}"
        );
    }
}

#[test]
fn list_returns_the_product_names_without_duplicates() {
    let mut twain = FakeTwain::new(Script {
        names: Ok(vec!["B".to_owned(), "A".to_owned(), "B".to_owned()]),
        ..script()
    });
    let response = list(&mut twain);
    assert_eq!(
        response,
        Response::Sources(vec!["B".to_owned(), "A".to_owned()])
    );
    assert_eq!(
        twain.calls(),
        [Call::OpenDsm, Call::SourceNames, Call::CloseDsm]
    );
}

#[test]
fn list_with_no_sources_is_an_empty_success() {
    let mut twain = FakeTwain::new(Script {
        names: Ok(Vec::new()),
        ..script()
    });
    assert_eq!(list(&mut twain), Response::Sources(Vec::new()));
    assert_eq!(twain.calls().last(), Some(&Call::CloseDsm));
}

#[test]
fn list_failures_close_the_manager() {
    let mut twain = FakeTwain::new(Script {
        names: Err(failure()),
        ..script()
    });
    assert_eq!(list(&mut twain), Response::Error(ErrorCode::DriverError));
    assert_eq!(twain.calls().last(), Some(&Call::CloseDsm));
}

#[test]
fn manager_open_errors_map_to_codes() {
    let cases = [
        (Error::Unsupported, ErrorCode::NotSupported),
        (Error::DsmNotFound, ErrorCode::TwainMissing),
        (Error::NotMainThread, ErrorCode::DriverError),
        (failure(), ErrorCode::DriverError),
    ];
    for (error, code) in cases {
        let mut twain = FakeTwain::new(Script {
            open_dsm: Err(error.clone()),
            ..script()
        });
        assert_eq!(list(&mut twain), Response::Error(code));
        assert_eq!(scan(&mut twain, NAME), Response::Error(code));
        assert_eq!(twain.calls(), [Call::OpenDsm, Call::OpenDsm]);
    }
}
