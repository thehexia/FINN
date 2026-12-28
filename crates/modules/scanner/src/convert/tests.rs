use finn_twain_sys::consts::{TWPT_PALETTE, TWPT_RGB};

use super::*;

const CMYK: i16 = 5;

fn info(pixel_type: i16, bits_per_pixel: i16, samples: i16, width: i32, length: i32) -> ImageInfo {
    ImageInfo {
        x_resolution: 100.0,
        y_resolution: 100.0,
        width,
        length,
        samples_per_pixel: samples,
        bits_per_sample: [0; 8],
        bits_per_pixel,
        planar: false,
        pixel_type,
        compression: TWCP_NONE,
    }
}

fn strip(data: Vec<u8>, bytes_per_row: u32, columns: u32, rows: u32, y_offset: u32) -> MemStrip {
    MemStrip {
        data,
        compression: TWCP_NONE,
        bytes_per_row,
        columns,
        rows,
        x_offset: 0,
        y_offset,
        last: false,
    }
}

/// Converts `strips` and decodes the PNG back: width, height, color type,
/// bit depth and the raw (packed, big-endian) pixel rows.
fn convert(
    format: Format,
    info: &ImageInfo,
    strips: &[MemStrip],
) -> (u32, u32, png::ColorType, png::BitDepth, Vec<u8>) {
    let mut canvas = Canvas::new(format, info).unwrap();
    for strip in strips {
        canvas.add(strip).unwrap();
    }
    let png = canvas.finish().unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(png.data))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (png.width, png.height));
    pixels.truncate(frame.buffer_size());
    (
        frame.width,
        frame.height,
        frame.color_type,
        frame.bit_depth,
        pixels,
    )
}

fn native_u16s(values: &[u16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_ne_bytes())
        .collect()
}

fn big_endian_u16s(values: &[u16]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_be_bytes())
        .collect()
}

#[test]
fn formats_are_recognized() {
    let cases = [
        (
            TWPT_BW,
            1,
            1,
            Format::Bw {
                zero_is_black: true,
            },
        ),
        (TWPT_GRAY, 8, 1, Format::Gray8),
        (TWPT_GRAY, 16, 1, Format::Gray16),
        (TWPT_RGB, 24, 3, Format::Rgb8),
        (TWPT_RGB, 48, 3, Format::Rgb16),
    ];
    for (pixel_type, bits, samples, format) in cases {
        assert_eq!(
            Format::of(&info(pixel_type, bits, samples, 1, 1)),
            Ok(format)
        );
    }
}

#[test]
fn other_formats_are_unsupported() {
    let cases = [
        (TWPT_PALETTE, 8, 1),
        (CMYK, 32, 4),
        (TWPT_GRAY, 4, 1),
        (TWPT_RGB, 32, 4),
        (TWPT_BW, 8, 1),
    ];
    for (pixel_type, bits, samples) in cases {
        let image = info(pixel_type, bits, samples, 1, 1);
        assert_eq!(Format::of(&image), Err(ConvertError::Unsupported));
    }
    let mut compressed = info(TWPT_GRAY, 8, 1, 1, 1);
    compressed.compression = 2;
    assert_eq!(Format::of(&compressed), Err(ConvertError::Unsupported));
    let mut planar = info(TWPT_RGB, 24, 3, 1, 1);
    planar.planar = true;
    assert_eq!(Format::of(&planar), Err(ConvertError::Unsupported));
}

#[test]
fn chocolate_black_and_white_keeps_zero_black() {
    // 10 pixels per row, padded to 4 bytes per row.
    let data = vec![
        0b1010_0000,
        0b0100_0000,
        0xAA,
        0xAA,
        0xFF,
        0b1100_0000,
        0,
        0,
    ];
    let format = Format::Bw {
        zero_is_black: true,
    };
    let (width, height, color, depth, pixels) = convert(
        format,
        &info(TWPT_BW, 1, 1, 10, 2),
        &[strip(data, 4, 10, 2, 0)],
    );
    assert_eq!((width, height), (10, 2));
    assert_eq!(
        (color, depth),
        (png::ColorType::Grayscale, png::BitDepth::One)
    );
    assert_eq!(pixels, [0b1010_0000, 0b0100_0000, 0xFF, 0b1100_0000]);
}

#[test]
fn vanilla_black_and_white_is_inverted() {
    let data = vec![0b1010_0000, 0b0100_0000];
    let format = Format::Bw {
        zero_is_black: false,
    };
    let (.., pixels) = convert(
        format,
        &info(TWPT_BW, 1, 1, 10, 1),
        &[strip(data, 2, 10, 1, 0)],
    );
    assert_eq!(pixels, [0b0101_1111, 0b1000_0000]);
}

#[test]
fn black_and_white_strips_at_unaligned_columns() {
    let format = Format::Bw {
        zero_is_black: true,
    };
    let mut right = strip(vec![0b1110_0000], 1, 3, 1, 0);
    right.x_offset = 5;
    let left = strip(vec![0b1000_0000], 1, 5, 1, 0);
    let (.., pixels) = convert(format, &info(TWPT_BW, 1, 1, 8, 1), &[left, right]);
    assert_eq!(pixels, [0b1000_0111]);
}

#[test]
fn gray8_skips_row_padding() {
    let data = vec![1, 2, 3, 0xEE, 4, 5, 6, 0xEE];
    let (width, height, color, depth, pixels) = convert(
        Format::Gray8,
        &info(TWPT_GRAY, 8, 1, 3, 2),
        &[strip(data, 4, 3, 2, 0)],
    );
    assert_eq!((width, height), (3, 2));
    assert_eq!(
        (color, depth),
        (png::ColorType::Grayscale, png::BitDepth::Eight)
    );
    assert_eq!(pixels, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn gray16_is_written_big_endian() {
    let data = native_u16s(&[0x0102, 0xA0B0, 0xFFFE]);
    let (.., color, depth, pixels) = convert(
        Format::Gray16,
        &info(TWPT_GRAY, 16, 1, 3, 1),
        &[strip(data, 6, 3, 1, 0)],
    );
    assert_eq!(
        (color, depth),
        (png::ColorType::Grayscale, png::BitDepth::Sixteen)
    );
    assert_eq!(pixels, big_endian_u16s(&[0x0102, 0xA0B0, 0xFFFE]));
}

#[test]
fn rgb24_arrives_in_several_strips() {
    let image = info(TWPT_RGB, 24, 3, 2, 3);
    let first = strip(
        vec![1, 2, 3, 4, 5, 6, 0, 0, 7, 8, 9, 10, 11, 12, 0, 0],
        8,
        2,
        2,
        0,
    );
    let second = strip(vec![13, 14, 15, 16, 17, 18, 0, 0], 8, 2, 1, 2);
    let (width, height, color, depth, pixels) = convert(Format::Rgb8, &image, &[first, second]);
    assert_eq!((width, height), (2, 3));
    assert_eq!((color, depth), (png::ColorType::Rgb, png::BitDepth::Eight));
    assert_eq!(pixels, (1..=18).collect::<Vec<u8>>());
}

#[test]
fn rgb24_tiles_side_by_side() {
    let image = info(TWPT_RGB, 24, 3, 2, 1);
    let left = strip(vec![1, 2, 3], 3, 1, 1, 0);
    let mut right = strip(vec![4, 5, 6], 3, 1, 1, 0);
    right.x_offset = 1;
    let (.., pixels) = convert(Format::Rgb8, &image, &[right, left]);
    assert_eq!(pixels, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn rgb48_is_written_big_endian_with_padding() {
    let mut data = native_u16s(&[0x1122, 0x3344, 0x5566]);
    data.extend([0xEE, 0xEE]);
    data.extend(native_u16s(&[0x7788, 0x99AA, 0xBBCC]));
    let (width, height, color, depth, pixels) = convert(
        Format::Rgb16,
        &info(TWPT_RGB, 48, 3, 1, 2),
        &[strip(data, 8, 1, 2, 0)],
    );
    assert_eq!((width, height), (1, 2));
    assert_eq!(
        (color, depth),
        (png::ColorType::Rgb, png::BitDepth::Sixteen)
    );
    assert_eq!(
        pixels,
        big_endian_u16s(&[0x1122, 0x3344, 0x5566, 0x7788, 0x99AA, 0xBBCC])
    );
}

#[test]
fn unknown_height_comes_from_the_strips() {
    let image = info(TWPT_GRAY, 8, 1, 2, -1);
    let strips = [
        strip(vec![1, 2], 2, 2, 1, 0),
        strip(vec![3, 4, 5, 6], 2, 2, 2, 1),
    ];
    let (width, height, .., pixels) = convert(Format::Gray8, &image, &strips);
    assert_eq!((width, height), (2, 3));
    assert_eq!(pixels, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn empty_strips_are_skipped() {
    let image = info(TWPT_GRAY, 8, 1, 1, 1);
    let strips = [strip(vec![9], 1, 1, 1, 0), strip(Vec::new(), 0, 0, 0, 0)];
    let (.., pixels) = convert(Format::Gray8, &image, &strips);
    assert_eq!(pixels, [9]);
}

fn add_error(format: Format, image: &ImageInfo, strip: &MemStrip) -> ConvertError {
    let mut canvas = Canvas::new(format, image).unwrap();
    canvas.add(strip).unwrap_err()
}

#[test]
fn malformed_strips_are_errors() {
    let image = info(TWPT_GRAY, 8, 1, 4, 2);
    let mut cases = vec![
        // Wider than the image.
        strip(vec![0; 5], 5, 5, 1, 0),
        // Below the image.
        strip(vec![0; 4], 4, 4, 1, 2),
        // Rows shorter than their pixels.
        strip(vec![0; 8], 2, 4, 2, 0),
        // Fewer bytes than the rows need.
        strip(vec![0; 7], 4, 4, 2, 0),
        // Offsets that overflow.
        strip(vec![0; 4], 4, 4, 1, u32::MAX),
        strip(vec![0; 4], u32::MAX, 4, 2, 0),
    ];
    let mut overflowing = strip(vec![0; 4], 4, 4, 1, 0);
    overflowing.x_offset = u32::MAX;
    cases.push(overflowing);
    for bad in cases {
        let error = add_error(Format::Gray8, &image, &bad);
        assert!(matches!(error, ConvertError::Malformed(_)), "{bad:?}");
    }
}

#[test]
fn malformed_black_and_white_strips_are_errors() {
    let image = info(TWPT_BW, 1, 1, 9, 1);
    let format = Format::Bw {
        zero_is_black: true,
    };
    let short = strip(vec![0xFF], 1, 9, 1, 0);
    assert!(matches!(
        add_error(format, &image, &short),
        ConvertError::Malformed(_)
    ));
}

#[test]
fn compressed_strips_are_unsupported() {
    let image = info(TWPT_GRAY, 8, 1, 1, 1);
    let mut compressed = strip(vec![0], 1, 1, 1, 0);
    compressed.compression = 2;
    assert_eq!(
        add_error(Format::Gray8, &image, &compressed),
        ConvertError::Unsupported
    );
}

#[test]
fn bad_image_sizes_are_rejected() {
    for width in [0, -1] {
        let image = info(TWPT_GRAY, 8, 1, width, 1);
        assert_eq!(
            Canvas::new(Format::Gray8, &image).unwrap_err(),
            ConvertError::Unsupported
        );
    }
    let huge = info(TWPT_RGB, 48, 3, i32::MAX, i32::MAX);
    assert!(matches!(
        Canvas::new(Format::Rgb16, &huge),
        Err(ConvertError::Malformed(_))
    ));
    let mut growing = Canvas::new(Format::Rgb16, &info(TWPT_RGB, 48, 3, 100_000, -1)).unwrap();
    let tall = strip(vec![0; 600_000], 600_000, 100_000, 1, 1_000_000);
    assert!(matches!(
        growing.add(&tall),
        Err(ConvertError::Malformed(_))
    ));
}

#[test]
fn an_image_without_data_is_an_error() {
    let canvas = Canvas::new(Format::Gray8, &info(TWPT_GRAY, 8, 1, 1, 1)).unwrap();
    assert!(matches!(canvas.finish(), Err(ConvertError::Malformed(_))));
}
