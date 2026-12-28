//! Turns the strips of a TWAIN memory transfer into a PNG file.
//!
//! The source describes the image with `DAT_IMAGEINFO`, then sends it in
//! strips (`DAT_IMAGEMEMXFER`), each a rectangle of rows at an offset. Every
//! size and offset comes from a driver, so each one is checked before use.

use finn_twain_sys::{
    ImageInfo, MemStrip,
    consts::{TWCP_NONE, TWON_DONTCARE16, TWPT_BW, TWPT_GRAY, TWPT_RGB},
};

/// The largest uncompressed image accepted, in bytes. A letter page at 600 dpi
/// in 48-bit color is about 200 MB.
const MAX_IMAGE_BYTES: u64 = 1 << 30;

/// Why an image could not be converted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConvertError {
    /// The image is in a format FINN does not convert.
    Unsupported,
    /// The source described or sent the image inconsistently.
    Malformed(&'static str),
}

/// The pixel formats FINN converts. All are uncompressed and interleaved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    /// One bit per pixel. `zero_is_black` follows `ICAP_PIXELFLAVOR`:
    /// true for `TWPF_CHOCOLATE`, false for `TWPF_VANILLA`.
    Bw {
        zero_is_black: bool,
    },
    Gray8,
    Gray16,
    Rgb8,
    Rgb16,
}

impl Format {
    /// The format of `info`, assuming chocolate black and white until the
    /// caller knows the pixel flavor.
    pub(crate) fn of(info: &ImageInfo) -> Result<Self, ConvertError> {
        if info.compression != TWCP_NONE || (info.planar && info.samples_per_pixel > 1) {
            return Err(ConvertError::Unsupported);
        }
        match (info.pixel_type, info.bits_per_pixel, info.samples_per_pixel) {
            (TWPT_BW, 1, 1) => Ok(Self::Bw {
                zero_is_black: true,
            }),
            (TWPT_GRAY, 8, 1) => Ok(Self::Gray8),
            (TWPT_GRAY, 16, 1) => Ok(Self::Gray16),
            (TWPT_RGB, 24, 3) => Ok(Self::Rgb8),
            (TWPT_RGB, 48, 3) => Ok(Self::Rgb16),
            _ => Err(ConvertError::Unsupported),
        }
    }

    fn bits_per_pixel(self) -> u64 {
        match self {
            Self::Bw { .. } => 1,
            Self::Gray8 => 8,
            Self::Gray16 => 16,
            Self::Rgb8 => 24,
            Self::Rgb16 => 48,
        }
    }

    fn png_layout(self) -> (png::ColorType, png::BitDepth) {
        use png::{BitDepth, ColorType};
        match self {
            Self::Bw { .. } => (ColorType::Grayscale, BitDepth::One),
            Self::Gray8 => (ColorType::Grayscale, BitDepth::Eight),
            Self::Gray16 => (ColorType::Grayscale, BitDepth::Sixteen),
            Self::Rgb8 => (ColorType::Rgb, BitDepth::Eight),
            Self::Rgb16 => (ColorType::Rgb, BitDepth::Sixteen),
        }
    }
}

/// A PNG file and the size of its image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Png {
    pub(crate) data: Vec<u8>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// The image being assembled from strips, in PNG's row layout.
#[derive(Debug)]
pub(crate) struct Canvas {
    format: Format,
    width: u32,
    /// The height `DAT_IMAGEINFO` gave, if it knew.
    declared_height: Option<u32>,
    /// One past the lowest row a strip has filled.
    filled_height: u32,
    row_bytes: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    /// An empty image of the size `info` gives. If the height is unknown
    /// (-1), the image grows with the strips.
    pub(crate) fn new(format: Format, info: &ImageInfo) -> Result<Self, ConvertError> {
        let width = u32::try_from(info.width)
            .ok()
            .filter(|&width| width > 0)
            .ok_or(ConvertError::Unsupported)?;
        let declared_height = u32::try_from(info.length).ok().filter(|&rows| rows > 0);
        let row_bytes = (u64::from(width) * format.bits_per_pixel()).div_ceil(8);
        let mut canvas = Self {
            format,
            width,
            declared_height,
            filled_height: 0,
            row_bytes: to_usize(row_bytes)?,
            pixels: Vec::new(),
        };
        if let Some(rows) = declared_height {
            canvas.grow_to(rows)?;
        }
        Ok(canvas)
    }

    /// Copies one strip into the image.
    pub(crate) fn add(&mut self, strip: &MemStrip) -> Result<(), ConvertError> {
        if strip.rows == 0 || strip.columns == 0 {
            return Ok(());
        }
        if strip.compression != TWCP_NONE && strip.compression != TWON_DONTCARE16 {
            return Err(ConvertError::Unsupported);
        }
        let x_end = strip.x_offset.checked_add(strip.columns);
        if x_end.is_none_or(|end| end > self.width) {
            return Err(ConvertError::Malformed("strip is wider than the image"));
        }
        let y_end = strip
            .y_offset
            .checked_add(strip.rows)
            .ok_or(ConvertError::Malformed("strip is below the image"))?;
        match self.declared_height {
            Some(height) if y_end > height => {
                return Err(ConvertError::Malformed("strip is below the image"));
            }
            Some(_) => {}
            None => self.grow_to(y_end)?,
        }

        let bits = self.format.bits_per_pixel();
        let strip_row_bytes = to_usize((u64::from(strip.columns) * bits).div_ceil(8))?;
        let stride = to_usize(u64::from(strip.bytes_per_row))?;
        if stride < strip_row_bytes {
            return Err(ConvertError::Malformed(
                "rows are shorter than their pixels",
            ));
        }
        let needed = (u64::from(strip.rows - 1) * u64::from(strip.bytes_per_row))
            .checked_add(u64::try_from(strip_row_bytes).map_err(|_| too_large())?)
            .ok_or_else(too_large)?;
        if needed > u64::try_from(strip.data.len()).map_err(|_| too_large())? {
            return Err(ConvertError::Malformed(
                "strip has fewer bytes than its rows",
            ));
        }

        for row in 0..strip.rows {
            let start = to_usize(u64::from(row) * u64::from(strip.bytes_per_row))?;
            let source =
                strip
                    .data
                    .get(start..start + strip_row_bytes)
                    .ok_or(ConvertError::Malformed(
                        "strip has fewer bytes than its rows",
                    ))?;
            self.copy_row(source, strip.x_offset, strip.y_offset + row, strip.columns)?;
        }
        self.filled_height = self.filled_height.max(y_end);
        Ok(())
    }

    /// Encodes the image as PNG.
    pub(crate) fn finish(self) -> Result<Png, ConvertError> {
        let height = self.declared_height.unwrap_or(self.filled_height);
        if self.filled_height == 0 || height == 0 {
            return Err(ConvertError::Malformed("the source sent no image data"));
        }
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, self.width, height);
        let (color, depth) = self.format.png_layout();
        encoder.set_color(color);
        encoder.set_depth(depth);
        let mut writer = encoder
            .write_header()
            .map_err(|_| ConvertError::Malformed("image cannot be encoded"))?;
        writer
            .write_image_data(&self.pixels)
            .map_err(|_| ConvertError::Malformed("image cannot be encoded"))?;
        writer
            .finish()
            .map_err(|_| ConvertError::Malformed("image cannot be encoded"))?;
        Ok(Png {
            data,
            width: self.width,
            height,
        })
    }

    /// Makes room for `rows` rows, keeping what is there.
    fn grow_to(&mut self, rows: u32) -> Result<(), ConvertError> {
        let bytes = u64::try_from(self.row_bytes)
            .ok()
            .and_then(|row_bytes| row_bytes.checked_mul(u64::from(rows)))
            .filter(|&bytes| bytes <= MAX_IMAGE_BYTES)
            .ok_or_else(too_large)?;
        let bytes = to_usize(bytes)?;
        if bytes > self.pixels.len() {
            self.pixels
                .try_reserve_exact(bytes - self.pixels.len())
                .map_err(|_| too_large())?;
            self.pixels.resize(bytes, 0);
        }
        Ok(())
    }

    /// Copies `columns` pixels from `source` to row `y`, starting at column `x`.
    fn copy_row(
        &mut self,
        source: &[u8],
        x: u32,
        y: u32,
        columns: u32,
    ) -> Result<(), ConvertError> {
        let row_start = to_usize(u64::from(y))? * self.row_bytes;
        let row = self
            .pixels
            .get_mut(row_start..row_start + self.row_bytes)
            .ok_or(ConvertError::Malformed("strip is below the image"))?;
        if let Format::Bw { zero_is_black } = self.format {
            return copy_bits(source, row, x, columns, !zero_is_black);
        }
        let start = to_usize(u64::from(x) * self.format.bits_per_pixel() / 8)?;
        let target = row
            .get_mut(start..start + source.len())
            .ok_or(ConvertError::Malformed("strip is wider than the image"))?;
        target.copy_from_slice(source);
        if matches!(self.format, Format::Gray16 | Format::Rgb16) {
            for sample in target.chunks_exact_mut(2) {
                if let [first, second] = sample {
                    // TWAIN sends samples in this machine's byte order; PNG
                    // wants big-endian.
                    let [high, low] = u16::from_ne_bytes([*first, *second]).to_be_bytes();
                    (*first, *second) = (high, low);
                }
            }
        }
        Ok(())
    }
}

/// Copies `columns` 1-bit pixels from the start of `source` to `row` at column
/// `x`, most significant bit first, inverting them if `invert`.
fn copy_bits(
    source: &[u8],
    row: &mut [u8],
    x: u32,
    columns: u32,
    invert: bool,
) -> Result<(), ConvertError> {
    for column in 0..columns {
        let from = to_usize(u64::from(column))?;
        let to = to_usize(u64::from(x + column))?;
        let byte = source.get(from / 8).ok_or(ConvertError::Malformed(
            "strip has fewer bytes than its rows",
        ))?;
        let bit = (byte >> (7 - from % 8)) & 1 == 1;
        let target = row
            .get_mut(to / 8)
            .ok_or(ConvertError::Malformed("strip is wider than the image"))?;
        let mask = 0x80_u8 >> (to % 8);
        if bit == invert {
            *target &= !mask;
        } else {
            *target |= mask;
        }
    }
    Ok(())
}

fn to_usize(value: u64) -> Result<usize, ConvertError> {
    usize::try_from(value).map_err(|_| too_large())
}

fn too_large() -> ConvertError {
    ConvertError::Malformed("image is too large")
}

#[cfg(test)]
mod tests;
