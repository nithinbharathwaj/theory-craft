//! Decoding, scaling, packing and WebP encoding of RGBA images. Every step uses integer
//! arithmetic, so the same input gives the same bytes on every platform.

use std::io::Cursor;

use image::{ImageFormat, RgbaImage, imageops};
use image_webp::{ColorType, EncoderParams, WebPDecoder, WebPEncoder};

use crate::Error;

/// Encodes `data`, `width` × `height` pixels of `color`, as lossy WebP at `quality`.
///
/// # Errors
///
/// [`Error::Encode`] when the encoder fails.
pub fn lossy(
    data: &[u8],
    width: u32,
    height: u32,
    color: ColorType,
    quality: u8,
) -> Result<Vec<u8>, Error> {
    let mut params = EncoderParams::default();
    params.use_lossy = true;
    params.lossy_quality = quality;
    encode(data, width, height, color, params)
}

/// Encodes `image` as lossless WebP.
///
/// # Errors
///
/// [`Error::Encode`] when the encoder fails.
pub fn lossless(image: &RgbaImage) -> Result<Vec<u8>, Error> {
    let (width, height) = image.dimensions();
    encode(
        image.as_raw(),
        width,
        height,
        ColorType::Rgba8,
        EncoderParams::default(),
    )
}

fn encode(
    data: &[u8],
    width: u32,
    height: u32,
    color: ColorType,
    params: EncoderParams,
) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut encoder = WebPEncoder::new(&mut out);
    encoder.set_params(params);
    encoder
        .encode(data, width, height, color)
        .map_err(Error::Encode)?;
    Ok(out)
}

/// Decodes a WebP file to RGBA8.
///
/// # Errors
///
/// [`Error::DecodeWebp`] when `bytes` is not a WebP file the decoder reads.
pub fn decode_webp(bytes: &[u8]) -> Result<RgbaImage, Error> {
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(Error::DecodeWebp)?;
    let (width, height) = decoder.dimensions();
    let size = decoder.output_buffer_size().ok_or(Error::ImageSize)?;
    let mut pixels = vec![0; size];
    decoder.read_image(&mut pixels).map_err(Error::DecodeWebp)?;
    let rgba = if decoder.has_alpha() {
        pixels
    } else {
        pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, u8::MAX])
            .collect()
    };
    RgbaImage::from_raw(width, height, rgba).ok_or(Error::ImageSize)
}

/// Decodes a PNG file to RGBA8.
///
/// # Errors
///
/// [`Error::DecodePng`] when `bytes` is not a PNG file the decoder reads.
pub fn decode_png(bytes: &[u8]) -> Result<RgbaImage, Error> {
    image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map(image::DynamicImage::into_rgba8)
        .map_err(Error::DecodePng)
}

/// Halves `image`: each pixel is the alpha-weighted mean of its 2×2 source block, and the last
/// column or row of an odd side averages the pixels it has.
#[must_use]
pub fn half(image: &RgbaImage) -> RgbaImage {
    let (width, height) = image.dimensions();
    RgbaImage::from_fn(width.div_ceil(2), height.div_ceil(2), |x, y| {
        let mut sums = [0u32; 4];
        let mut count = 0;
        for (sx, sy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            if let Some(pixel) = image.get_pixel_checked(2 * x + sx, 2 * y + sy) {
                let [r, g, b, a] = pixel.0.map(u32::from);
                sums[0] += r * a;
                sums[1] += g * a;
                sums[2] += b * a;
                sums[3] += a;
                count += 1;
            }
        }
        let alpha = sums[3];
        let colour = |sum: u32| match alpha {
            0 => 0,
            _ => byte((sum + alpha / 2) / alpha),
        };
        image::Rgba([
            colour(sums[0]),
            colour(sums[1]),
            colour(sums[2]),
            byte((alpha + count / 2) / count.max(1)),
        ])
    })
}

/// The low byte of `value`, which callers keep in `0..=255`.
fn byte(value: u32) -> u8 {
    value.to_le_bytes()[0]
}

/// Packs `cells`, each `cell` (width, height) pixels, row by row into a grid `columns` wide. Cell
/// `i` is at column `i % columns`, row `i / columns`.
///
/// # Errors
///
/// [`Error::ImageSize`] when a cell is not `cell` in size, or `columns` is 0.
pub fn pack_grid(
    cells: &[RgbaImage],
    (width, height): (u32, u32),
    columns: u32,
) -> Result<RgbaImage, Error> {
    let count = u32::try_from(cells.len()).map_err(|_| Error::ImageSize)?;
    if columns == 0 {
        return Err(Error::ImageSize);
    }
    let atlas_width = width
        .checked_mul(columns.min(count))
        .ok_or(Error::ImageSize)?;
    let atlas_height = height
        .checked_mul(count.div_ceil(columns))
        .ok_or(Error::ImageSize)?;
    let mut atlas = RgbaImage::new(atlas_width, atlas_height);
    for (index, image) in (0..).zip(cells) {
        if image.dimensions() != (width, height) {
            return Err(Error::ImageSize);
        }
        let (x, y) = (index % columns * width, index / columns * height);
        imageops::replace(&mut atlas, image, i64::from(x), i64::from(y));
    }
    Ok(atlas)
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    #[test]
    fn half_weights_colour_by_alpha_and_keeps_odd_edges() {
        let mut image = RgbaImage::from_pixel(3, 3, Rgba([0, 0, 0, 0]));
        image.put_pixel(0, 0, Rgba([200, 100, 0, 255]));
        image.put_pixel(1, 0, Rgba([0, 0, 255, 85]));
        image.put_pixel(2, 2, Rgba([10, 20, 30, 40]));
        let half = half(&image);
        assert_eq!(half.dimensions(), (2, 2));
        // (200·255 + 0·85) / 340 = 150; alpha (255 + 85) / 4 = 85.
        assert_eq!(half.get_pixel(0, 0).0, [150, 75, 64, 85]);
        assert_eq!(half.get_pixel(1, 1).0, [10, 20, 30, 40]);
        assert_eq!(half.get_pixel(1, 0).0, [0, 0, 0, 0]);
    }

    #[test]
    fn pack_grid_places_cells_row_by_row() {
        let cells: Vec<RgbaImage> = (1..=3u8)
            .map(|v| RgbaImage::from_pixel(2, 3, Rgba([v, v, v, 255])))
            .collect();
        let atlas = pack_grid(&cells, (2, 3), 2).unwrap();
        assert_eq!(atlas.dimensions(), (4, 6));
        assert_eq!(atlas.get_pixel(3, 2).0[0], 2);
        assert_eq!(atlas.get_pixel(1, 3).0[0], 3);
        assert_eq!(atlas.get_pixel(1, 2).0[0], 1);
        assert_eq!(atlas.get_pixel(3, 5).0[3], 0);
        assert_eq!(pack_grid(&cells, (2, 3), 8).unwrap().dimensions(), (6, 3));
        assert!(matches!(
            pack_grid(&cells, (3, 3), 2),
            Err(Error::ImageSize)
        ));
        assert!(matches!(
            pack_grid(&cells, (2, 2), 2),
            Err(Error::ImageSize)
        ));
        assert!(matches!(
            pack_grid(&cells, (2, 3), 0),
            Err(Error::ImageSize)
        ));
    }

    #[test]
    fn encoded_webp_decodes_to_its_size_and_is_stable() {
        let image = RgbaImage::from_fn(9, 5, |x, y| Rgba([byte(x * 20), byte(y * 40), 7, 255]));
        let exact = lossless(&image).unwrap();
        assert_eq!(decode_webp(&exact).unwrap(), image);
        let rgb: Vec<u8> = image
            .pixels()
            .flat_map(|p| [p.0[0], p.0[1], p.0[2]])
            .collect();
        let small = lossy(&rgb, 9, 5, ColorType::Rgb8, 80).unwrap();
        assert_eq!(small, lossy(&rgb, 9, 5, ColorType::Rgb8, 80).unwrap());
        let decoded = decode_webp(&small).unwrap();
        assert_eq!(decoded.dimensions(), (9, 5));
        assert!(decoded.pixels().all(|p| p.0[3] == 255));
        assert!(matches!(decode_webp(b"RIFF"), Err(Error::DecodeWebp(_))));
        assert!(matches!(decode_png(b"\x89PNG"), Err(Error::DecodePng(_))));
    }
}
