//! Sizes and offsets from the C headers, measured with clang: twain.h 2.x for
//! the Windows targets, Apple's TWAIN.framework `TWAIN.h` for macOS.
//!
//! The checks sit in `const` blocks, so compiling the tests already evaluates
//! them: `scripts/check-windows.sh` verifies both Windows layouts from any OS.

use std::mem::{offset_of, size_of};

use super::*;

/// Pointer size: 8 on 64-bit targets, 4 on 32-bit Windows.
const P: usize = size_of::<MemRef>();

#[test]
fn version() {
    const {
        assert!(size_of::<Fix32>() == 4);
        assert!(size_of::<Version>() == 42);
        assert!(offset_of!(Version, info) == 8);
    }
}

#[test]
fn status_and_memory_setup() {
    const {
        assert!(size_of::<Status>() == 4);
        assert!(size_of::<SetupMemXfer>() == 12);
        assert!(offset_of!(SetupMemXfer, preferred) == 8);
    }
}

#[test]
fn image_info() {
    const {
        assert!(offset_of!(ImageInfo, image_width) == 8);
        assert!(offset_of!(ImageInfo, image_length) == 12);
        assert!(offset_of!(ImageInfo, samples_per_pixel) == 16);
        assert!(offset_of!(ImageInfo, bits_per_sample) == 18);
        assert!(offset_of!(ImageInfo, bits_per_pixel) == 34);
        assert!(offset_of!(ImageInfo, planar) == 36);
        assert!(offset_of!(ImageInfo, pixel_type) == 38);
        assert!(offset_of!(ImageInfo, compression) == 40);
    }
}

#[test]
fn pointer_fields_follow_the_pointer_size() {
    const {
        assert!(offset_of!(Memory, the_mem) == 8);
        assert!(size_of::<Memory>() == 8 + P);
    }
}

#[cfg(windows)]
mod windows {
    use super::*;

    #[test]
    fn identity() {
        const {
            assert!(size_of::<Identity>() == 156);
            assert!(offset_of!(Identity, version) == 4);
            assert!(offset_of!(Identity, protocol_major) == 46);
            assert!(offset_of!(Identity, protocol_minor) == 48);
            assert!(offset_of!(Identity, supported_groups) == 50);
            assert!(offset_of!(Identity, manufacturer) == 54);
            assert!(offset_of!(Identity, product_family) == 88);
            assert!(offset_of!(Identity, product_name) == 122);
        }
    }

    #[test]
    fn containers() {
        const {
            assert!(size_of::<OneValue>() == 6);
            assert!(offset_of!(OneValue, item) == 2);
            assert!(size_of::<Enumeration>() == 14);
            assert!(offset_of!(Enumeration, num_items) == 2);
            assert!(offset_of!(Enumeration, current_index) == 6);
            assert!(offset_of!(Enumeration, default_index) == 10);
            assert!(size_of::<Capability>() == 4 + P);
            assert!(offset_of!(Capability, h_container) == 4);
        }
    }

    #[test]
    fn user_interface_and_events() {
        const {
            assert!(size_of::<UserInterface>() == 4 + P);
            assert!(offset_of!(UserInterface, h_parent) == 4);
            assert!(size_of::<Event>() == P + 2);
            assert!(offset_of!(Event, tw_message) == P);
        }
    }

    #[test]
    fn transfers() {
        const {
            assert!(size_of::<ImageInfo>() == 42);
            assert!(size_of::<ImageMemXfer>() == 34 + P);
            assert!(offset_of!(ImageMemXfer, bytes_per_row) == 2);
            assert!(offset_of!(ImageMemXfer, bytes_written) == 22);
            assert!(offset_of!(ImageMemXfer, memory) == 26);
            assert!(size_of::<PendingXfers>() == 6);
            assert!(offset_of!(PendingXfers, eoj) == 2);
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    #[test]
    fn identity() {
        const {
            assert!(size_of::<Identity>() == 168);
            assert!(offset_of!(Identity, version) == 8);
            assert!(offset_of!(Identity, protocol_major) == 50);
            assert!(offset_of!(Identity, protocol_minor) == 52);
            assert!(offset_of!(Identity, supported_groups) == 56);
            assert!(offset_of!(Identity, manufacturer) == 60);
            assert!(offset_of!(Identity, product_family) == 94);
            assert!(offset_of!(Identity, product_name) == 128);
        }
    }

    #[test]
    fn containers() {
        const {
            assert!(size_of::<OneValue>() == 8);
            assert!(offset_of!(OneValue, item) == 4);
            assert!(size_of::<Enumeration>() == 16);
            assert!(offset_of!(Enumeration, num_items) == 4);
            assert!(offset_of!(Enumeration, current_index) == 8);
            assert!(offset_of!(Enumeration, default_index) == 12);
            assert!(size_of::<Capability>() == 16);
            assert!(offset_of!(Capability, h_container) == 8);
        }
    }

    #[test]
    fn user_interface_and_events() {
        const {
            assert!(size_of::<UserInterface>() == 16);
            assert!(offset_of!(UserInterface, h_parent) == 8);
            assert!(size_of::<Callback>() == 24);
            assert!(offset_of!(Callback, ref_con) == 8);
            assert!(offset_of!(Callback, message) == 16);
        }
    }

    #[test]
    fn transfers() {
        const {
            assert!(size_of::<ImageInfo>() == 44);
            assert!(size_of::<ImageMemXfer>() == 48);
            assert!(offset_of!(ImageMemXfer, bytes_per_row) == 4);
            assert!(offset_of!(ImageMemXfer, bytes_written) == 24);
            assert!(offset_of!(ImageMemXfer, memory) == 32);
            assert!(size_of::<PendingXfers>() == 8);
            assert!(offset_of!(PendingXfers, eoj) == 4);
        }
    }
}
