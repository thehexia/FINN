use std::collections::VecDeque;

use finn_twain_sys::{
    Error, MemStrip, MemXferSetup, SourceMessage,
    consts::{
        ICAP_PIXELFLAVOR, ICAP_XFERMECH, TWPF_VANILLA, TWPT_BW, TWPT_PALETTE, TWRC_CANCEL,
        TWSX_MEMORY,
    },
};

use super::{
    Call, ErrorCode, FakeTwain, Response, Script, assert_cleaned_up, decode, failure, gray,
    run_scan, scan, script, strip,
};
use crate::session::buffer_size;

#[test]
fn scan_returns_the_image() {
    let (response, calls) = run_scan(script());
    assert_eq!(decode(&response), (2, 1, vec![10, 20]));
    assert_eq!(
        calls,
        [
            Call::OpenDsm,
            Call::SourceNames,
            Call::OpenSource(1),
            Call::SetCapability(ICAP_XFERMECH, TWSX_MEMORY),
            Call::EnableWithUi,
            Call::NextMessage,
            Call::NextMessage,
            Call::ImageInfo,
            Call::SetupMemXfer,
            Call::ImageMemXfer(256),
            Call::EndXfer,
            Call::Disable,
            Call::CloseSource,
            Call::CloseDsm,
        ]
    );
}

#[test]
fn scan_reads_every_strip() {
    let (response, calls) = run_scan(Script {
        image_info: Ok(gray(2, 3)),
        strips: VecDeque::from([
            Ok(strip(vec![1, 2, 3, 4], 2, 2, 0, false)),
            Ok(strip(vec![5, 6], 2, 1, 2, true)),
        ]),
        ..script()
    });
    assert_eq!(decode(&response), (2, 3, vec![1, 2, 3, 4, 5, 6]));
    assert_cleaned_up(&calls);
}

#[test]
fn scan_with_no_sources_is_no_sources() {
    let (response, calls) = run_scan(Script {
        names: Ok(Vec::new()),
        ..script()
    });
    assert_eq!(response, Response::Error(ErrorCode::NoSources));
    assert_eq!(calls, [Call::OpenDsm, Call::SourceNames, Call::CloseDsm]);
}

#[test]
fn scan_of_an_unlisted_name_is_unknown_source() {
    for name in ["Scanner", "scanner a", "Scanner A ", "../Scanner A", ""] {
        let mut twain = FakeTwain::new(script());
        assert_eq!(
            scan(&mut twain, name),
            Response::Error(ErrorCode::UnknownSource)
        );
        assert_eq!(
            twain.calls(),
            [Call::OpenDsm, Call::SourceNames, Call::CloseDsm]
        );
    }
}

#[test]
fn closing_the_window_before_a_transfer_is_cancelled() {
    for message in [SourceMessage::CloseDsReq, SourceMessage::CloseDsOk] {
        let (response, calls) = run_scan(Script {
            messages: VecDeque::from([Ok(Some(message))]),
            ..script()
        });
        assert_eq!(response, Response::Error(ErrorCode::Cancelled));
        assert!(!calls.contains(&Call::ImageInfo));
        assert!(!calls.contains(&Call::EndXfer));
        assert_cleaned_up(&calls);
    }
}

#[test]
fn cancelling_during_the_transfer_is_cancelled() {
    let cancel = Error::Call {
        return_code: TWRC_CANCEL,
        condition_code: 0,
    };
    let (response, calls) = run_scan(Script {
        image_info: Ok(gray(2, 2)),
        strips: VecDeque::from([Ok(strip(vec![1, 2], 2, 1, 0, false)), Err(cancel)]),
        ..script()
    });
    assert_eq!(response, Response::Error(ErrorCode::Cancelled));
    assert!(calls.contains(&Call::EndXfer));
    assert_cleaned_up(&calls);
}

#[test]
fn a_refused_window_is_ui_refused_and_never_retried() {
    let (response, calls) = run_scan(Script {
        enable: Err(failure()),
        ..script()
    });
    assert_eq!(response, Response::Error(ErrorCode::UiRefused));
    assert_eq!(
        calls
            .iter()
            .filter(|&&call| call == Call::EnableWithUi)
            .count(),
        1
    );
    assert!(!calls.contains(&Call::Disable));
    assert!(calls.ends_with(&[Call::EnableWithUi, Call::CloseSource, Call::CloseDsm]));
}

#[test]
fn every_scan_enables_the_source_with_its_window_once() {
    let (_, calls) = run_scan(script());
    assert_eq!(
        calls
            .iter()
            .filter(|&&call| call == Call::EnableWithUi)
            .count(),
        1
    );
}

#[test]
fn pages_after_the_first_are_reset() {
    let (response, calls) = run_scan(Script {
        pending: VecDeque::from([Ok(2)]),
        ..script()
    });
    assert_eq!(decode(&response), (2, 1, vec![10, 20]));
    assert_eq!(
        calls
            .iter()
            .filter(|&&call| call == Call::ImageMemXfer(256))
            .count(),
        1
    );
    assert!(calls.ends_with(&[
        Call::EndXfer,
        Call::ResetPending,
        Call::Disable,
        Call::CloseSource,
        Call::CloseDsm,
    ]));
}

#[test]
fn a_failed_end_of_transfer_resets_and_keeps_the_image() {
    let (response, calls) = run_scan(Script {
        pending: VecDeque::from([Err(failure())]),
        ..script()
    });
    assert_eq!(decode(&response), (2, 1, vec![10, 20]));
    assert!(calls.contains(&Call::ResetPending));
    assert_cleaned_up(&calls);
}

#[test]
fn driver_errors_mid_transfer_end_the_transfer_and_clean_up() {
    let scripts = [
        Script {
            image_info: Err(failure()),
            ..script()
        },
        Script {
            setup: Err(failure()),
            ..script()
        },
        Script {
            image_info: Ok(gray(2, 2)),
            strips: VecDeque::from([Ok(strip(vec![1, 2], 2, 1, 0, false)), Err(failure())]),
            ..script()
        },
        // A strip outside the image.
        Script {
            strips: VecDeque::from([Ok(strip(vec![1, 2], 2, 1, 5, true))]),
            ..script()
        },
        // No data at all.
        Script {
            strips: VecDeque::from([Ok(strip(Vec::new(), 0, 0, 0, true))]),
            ..script()
        },
    ];
    for script in scripts {
        let (response, calls) = run_scan(script);
        assert_eq!(
            response,
            Response::Error(ErrorCode::DriverError),
            "{calls:?}"
        );
        assert!(calls.contains(&Call::EndXfer), "{calls:?}");
        assert_cleaned_up(&calls);
    }
}

#[test]
fn errors_before_the_transfer_clean_up() {
    let set_memory = Call::SetCapability(ICAP_XFERMECH, TWSX_MEMORY);
    let cases = [
        (
            Script {
                names: Err(failure()),
                ..script()
            },
            vec![Call::SourceNames, Call::CloseDsm],
        ),
        (
            Script {
                open_source: Err(failure()),
                ..script()
            },
            vec![Call::OpenSource(1), Call::CloseDsm],
        ),
        (
            Script {
                set_capability: Err(failure()),
                ..script()
            },
            vec![set_memory, Call::CloseSource, Call::CloseDsm],
        ),
        (
            Script {
                messages: VecDeque::from([Err(failure())]),
                ..script()
            },
            vec![
                Call::NextMessage,
                Call::Disable,
                Call::CloseSource,
                Call::CloseDsm,
            ],
        ),
    ];
    for (script, tail) in cases {
        let (response, calls) = run_scan(script);
        assert_eq!(response, Response::Error(ErrorCode::DriverError));
        assert!(calls.ends_with(&tail), "{calls:?}");
        assert!(!calls.contains(&Call::EnableWithUi) || calls.contains(&Call::Disable));
    }
}

#[test]
fn unsupported_images_are_reported_and_cleaned_up() {
    let mut palette = gray(2, 1);
    palette.pixel_type = TWPT_PALETTE;
    let (response, calls) = run_scan(Script {
        image_info: Ok(palette),
        ..script()
    });
    assert_eq!(response, Response::Error(ErrorCode::UnsupportedImage));
    assert!(!calls.contains(&Call::SetupMemXfer));
    assert!(calls.contains(&Call::EndXfer));
    assert_cleaned_up(&calls);
}

#[test]
fn black_and_white_follows_the_pixel_flavor() {
    let mut bw = gray(8, 1);
    (bw.pixel_type, bw.bits_per_pixel, bw.bits_per_sample[0]) = (TWPT_BW, 1, 1);
    let flavors = [
        (Ok(0), 0b1100_0000),
        (Ok(TWPF_VANILLA), 0b0011_1111),
        (Err(failure()), 0b1100_0000),
    ];
    for (flavor, expected) in flavors {
        let (response, calls) = run_scan(Script {
            image_info: Ok(bw),
            pixel_flavor: flavor,
            strips: VecDeque::from([Ok(MemStrip {
                bytes_per_row: 1,
                ..strip(vec![0b1100_0000], 8, 1, 0, true)
            })]),
            ..script()
        });
        assert_eq!(decode(&response), (8, 1, vec![expected]));
        assert!(calls.contains(&Call::CurrentCapability(ICAP_PIXELFLAVOR)));
    }
}

#[test]
fn buffer_size_follows_the_source_within_its_limits() {
    let setup = |min_buf_size, max_buf_size, preferred| MemXferSetup {
        min_buf_size,
        max_buf_size,
        preferred,
    };
    assert_eq!(buffer_size(setup(16, 1024, 256)), 256);
    assert_eq!(buffer_size(setup(0, 0, 0)), 64 * 1024);
    assert_eq!(buffer_size(setup(u32::MAX, u32::MAX, u32::MAX)), 64 * 1024);
    assert_eq!(buffer_size(setup(128 * 1024, 0, 0)), 128 * 1024);
    assert_eq!(buffer_size(setup(0, 1000, 0)), 1000);
}
