//! Texture arrays as Path of Building publishes them: zstd over a DX10 DDS file whose layers are
//! BC1, BC7 or RGBA8, each with a full mip chain.

use std::io::{self, Read};

use image::RgbaImage;

use crate::Error;

const HEADER_BYTES: usize = 148;
const RESOURCE_DIMENSION_TEXTURE2D: u32 = 3;

/// Decompresses a zstd stream.
///
/// # Errors
///
/// [`Error::Decompress`] when `zst` is not a valid zstd stream.
pub fn decompress(zst: &[u8]) -> Result<Vec<u8>, Error> {
    let mut source = zst;
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(&mut source)
        .map_err(|e| Error::Decompress(io::Error::other(e)))?;
    let mut out = Vec::new();
    decoder.read_to_end(&mut out).map_err(Error::Decompress)?;
    Ok(out)
}

/// The pixel format of a texture array's layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFormat {
    /// `BC1_UNORM`: 8 bytes per 4×4 block.
    Bc1,
    /// `BC7_UNORM`: 16 bytes per 4×4 block.
    Bc7,
    /// `R8G8B8A8_UNORM`: 4 bytes per pixel.
    Rgba8,
}

impl TextureFormat {
    fn from_dxgi(code: u32) -> Option<Self> {
        match code {
            71 => Some(Self::Bc1),
            98 => Some(Self::Bc7),
            28 => Some(Self::Rgba8),
            _ => None,
        }
    }

    /// The bytes of one `width` × `height` image in this format.
    fn image_bytes(self, width: usize, height: usize) -> Option<usize> {
        let blocks = |side: usize| side.div_ceil(4).max(1);
        match self {
            Self::Bc1 => blocks(width).checked_mul(blocks(height))?.checked_mul(8),
            Self::Bc7 => blocks(width).checked_mul(blocks(height))?.checked_mul(16),
            Self::Rgba8 => width.checked_mul(height)?.checked_mul(4),
        }
    }
}

/// What a texture array's header declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureShape {
    /// The layers' pixel format.
    pub format: TextureFormat,
    /// The width of mip 0, in pixels.
    pub width: u32,
    /// The height of mip 0, in pixels.
    pub height: u32,
    /// The mips of each layer, mip 0 included.
    pub mips: u32,
    /// The layers.
    pub layers: u32,
}

impl TextureShape {
    /// The bytes of one layer's mip chain.
    fn layer_bytes(&self) -> Option<usize> {
        let (mut width, mut height) = (self.width as usize, self.height as usize);
        let mut total = 0usize;
        for _ in 0..self.mips {
            total = total.checked_add(self.format.image_bytes(width, height)?)?;
            width = (width / 2).max(1);
            height = (height / 2).max(1);
        }
        Some(total)
    }
}

/// A DDS texture array whose header and length are consistent.
#[derive(Clone, Copy, Debug)]
pub struct TextureArray<'a> {
    dds: &'a [u8],
    shape: TextureShape,
    layer_bytes: usize,
}

impl<'a> TextureArray<'a> {
    /// Reads the header of `dds` and checks that its length is what the header declares.
    ///
    /// # Errors
    ///
    /// [`Error::TextureHeader`] naming the first field that is not valid.
    pub fn parse(dds: &'a [u8]) -> Result<Self, Error> {
        let shape = read_header(dds)?;
        Self::with_shape(dds, shape)
    }

    /// As [`parse`](Self::parse), and the header must declare exactly `want`.
    ///
    /// # Errors
    ///
    /// [`Error::TextureHeader`] naming the first field that is not as wanted.
    pub fn parse_exact(dds: &'a [u8], want: &TextureShape) -> Result<Self, Error> {
        let got = read_header(dds)?;
        let fields: [(&'static str, bool); 5] = [
            ("dxgiFormat", got.format == want.format),
            ("height", got.height == want.height),
            ("width", got.width == want.width),
            ("mipMapCount", got.mips == want.mips),
            ("arraySize", got.layers == want.layers),
        ];
        if let Some((field, _)) = fields.into_iter().find(|(_, same)| !same) {
            return Err(Error::TextureHeader { field });
        }
        Self::with_shape(dds, got)
    }

    fn with_shape(dds: &'a [u8], shape: TextureShape) -> Result<Self, Error> {
        let length = || Error::TextureHeader {
            field: "file length",
        };
        let layer_bytes = shape.layer_bytes().ok_or_else(length)?;
        let total = layer_bytes
            .checked_mul(shape.layers as usize)
            .and_then(|bytes| bytes.checked_add(HEADER_BYTES))
            .ok_or_else(length)?;
        if dds.len() != total {
            return Err(length());
        }
        Ok(Self {
            dds,
            shape,
            layer_bytes,
        })
    }

    /// What the header declares.
    pub fn shape(&self) -> TextureShape {
        self.shape
    }

    /// The bytes of mip 0 of the 0-based `layer`.
    fn mip0(&self, layer: u32) -> Result<&'a [u8], Error> {
        let TextureShape { width, height, .. } = self.shape;
        let bytes = self
            .shape
            .format
            .image_bytes(width as usize, height as usize);
        let start =
            (layer < self.shape.layers).then(|| HEADER_BYTES + layer as usize * self.layer_bytes);
        start
            .zip(bytes)
            .and_then(|(start, bytes)| self.dds.get(start..start + bytes))
            .ok_or(Error::Layer { layer })
    }

    /// Decodes mip 0 of the 0-based `layer` to RGBA8.
    ///
    /// # Errors
    ///
    /// [`Error::Layer`] when the array has no such layer.
    pub fn decode(&self, layer: u32) -> Result<RgbaImage, Error> {
        let TextureShape {
            format,
            width,
            height,
            ..
        } = self.shape;
        let mip0 = self.mip0(layer)?;
        let rgba = match format {
            TextureFormat::Rgba8 => mip0.to_vec(),
            TextureFormat::Bc1 => decode_blocks::<8>(mip0, width, height, bcdec_rs::bc1),
            TextureFormat::Bc7 => decode_blocks::<16>(mip0, width, height, bcdec_rs::bc7),
        };
        RgbaImage::from_raw(width, height, rgba).ok_or(Error::Layer { layer })
    }
}

/// Decodes 4×4 blocks of `N` bytes into a `width` × `height` RGBA8 buffer, cropping the blocks
/// that run past the right or bottom edge.
fn decode_blocks<const N: usize>(
    blocks: &[u8],
    width: u32,
    height: u32,
    decode: fn(&[u8], &mut [u8], usize),
) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let (columns, rows) = (width.div_ceil(4), height.div_ceil(4));
    let pitch = columns * 16;
    let mut padded = vec![0; rows * 4 * pitch];
    for (index, block) in blocks.as_chunks::<N>().0.iter().enumerate() {
        let (row, column) = (index / columns, index % columns);
        if let Some(out) = padded.get_mut(row * 4 * pitch + column * 16..) {
            decode(block, out, pitch);
        }
    }
    if pitch == width * 4 && rows * 4 == height {
        return padded;
    }
    padded
        .chunks_exact(pitch)
        .take(height)
        .flat_map(|line| line.iter().take(width * 4).copied())
        .collect()
}

/// The shape a DX10 DDS header declares.
fn read_header(dds: &[u8]) -> Result<TextureShape, Error> {
    let field = |name: &'static str, offset: usize| {
        dds.get(offset..offset + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or(Error::TextureHeader { field: name })
    };
    let expect = |name: &'static str, offset: usize, want: u32| {
        if field(name, offset)? == want {
            Ok(())
        } else {
            Err(Error::TextureHeader { field: name })
        }
    };
    let nonzero = |name: &'static str, offset: usize| match field(name, offset)? {
        0 => Err(Error::TextureHeader { field: name }),
        value => Ok(value),
    };
    expect("magic", 0, u32::from_le_bytes(*b"DDS "))?;
    expect("fourCC", 84, u32::from_le_bytes(*b"DX10"))?;
    let format =
        TextureFormat::from_dxgi(field("dxgiFormat", 128)?).ok_or(Error::TextureHeader {
            field: "dxgiFormat",
        })?;
    expect("resourceDimension", 132, RESOURCE_DIMENSION_TEXTURE2D)?;
    Ok(TextureShape {
        format,
        height: nonzero("height", 12)?,
        width: nonzero("width", 16)?,
        mips: nonzero("mipMapCount", 28)?,
        layers: nonzero("arraySize", 140)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: TextureShape = TextureShape {
        format: TextureFormat::Bc7,
        width: 1500,
        height: 1500,
        mips: 11,
        layers: 35,
    };

    /// A header of `format` (its DXGI code), `side` × `side`, `mips` and `layers`.
    fn header_of(format: u32, side: u32, mips: u32, layers: u32) -> Vec<u8> {
        let mut dds = vec![0; HEADER_BYTES];
        let mut put = |offset: usize, value: u32| {
            dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(0, u32::from_le_bytes(*b"DDS "));
        put(84, u32::from_le_bytes(*b"DX10"));
        put(128, format);
        put(132, 3);
        put(12, side);
        put(16, side);
        put(28, mips);
        put(140, layers);
        dds
    }

    fn header() -> Vec<u8> {
        header_of(98, 1500, 11, 35)
    }

    #[test]
    fn parse_exact_with_a_wrong_field_names_it() {
        let cases = [
            (0, "magic"),
            (84, "fourCC"),
            (128, "dxgiFormat"),
            (132, "resourceDimension"),
            (12, "height"),
            (16, "width"),
            (28, "mipMapCount"),
            (140, "arraySize"),
        ];
        for (offset, want) in cases {
            let mut dds = header();
            dds[offset] ^= 1;
            let err = TextureArray::parse_exact(&dds, &SHAPE).unwrap_err();
            assert!(
                matches!(err, Error::TextureHeader { field } if field == want),
                "{want}: {err:?}"
            );
        }
        let err = TextureArray::parse_exact(&header(), &SHAPE).unwrap_err();
        assert!(matches!(
            err,
            Error::TextureHeader {
                field: "file length"
            }
        ));
        assert!(TextureArray::parse(&[]).is_err());
    }

    #[test]
    fn parse_accepts_each_format_at_the_length_its_mip_chain_needs() {
        // 64×64 with 7 mips: 256 + 64 + 16 + 4 + 1 + 1 + 1 blocks; 108×108 RGBA: 15,524 pixels.
        let cases = [
            (71, 64, 7, 343 * 8),
            (98, 64, 7, 343 * 16),
            (28, 108, 7, 15_524 * 4),
        ];
        for (format, side, mips, layer) in cases {
            let mut dds = header_of(format, side, mips, 3);
            dds.resize(HEADER_BYTES + 3 * layer, 0);
            let shape = TextureArray::parse(&dds).unwrap().shape();
            assert_eq!((shape.width, shape.layers), (side, 3), "{format}");
            dds.push(0);
            assert!(TextureArray::parse(&dds).is_err(), "{format}");
        }
        for (format, side, want) in [(99, 64, "dxgiFormat"), (71, 0, "height")] {
            let err = TextureArray::parse(&header_of(format, side, 1, 1)).unwrap_err();
            assert!(matches!(err, Error::TextureHeader { field } if field == want));
        }
    }

    #[test]
    fn decode_reads_mip0_of_the_requested_layer_only() {
        let layer_bytes = SHAPE.layer_bytes().unwrap();
        assert_eq!(layer_bytes, 3_004_560);
        let mut dds = header();
        dds.resize(HEADER_BYTES + 35 * layer_bytes, 0);
        // BC7 mode 6 block with both endpoints white and opaque.
        let white = [
            0xc0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x03, 0, 0, 0, 0, 0, 0, 0,
        ];
        let layer2 = HEADER_BYTES + 2 * layer_bytes;
        dds[layer2..layer2 + 16].copy_from_slice(&white);
        let array = TextureArray::parse_exact(&dds, &SHAPE).unwrap();
        let image = array.decode(2).unwrap();
        assert_eq!(image.dimensions(), (1500, 1500));
        assert_eq!(image.get_pixel(3, 3).0, [255, 255, 255, 255]);
        assert_eq!(image.get_pixel(4, 0).0[3], 0);
        assert_eq!(array.decode(1).unwrap().get_pixel(0, 0).0[3], 0);
        assert!(matches!(array.decode(35), Err(Error::Layer { layer: 35 })));
    }

    #[test]
    fn decode_crops_blocks_past_the_edge_and_copies_rgba() {
        // A 6×6 BC1 layer is 2×2 blocks with one mip; colour 0 is white and every index is 0.
        let mut dds = header_of(71, 6, 1, 1);
        for _ in 0..4 {
            dds.extend_from_slice(&[0xff, 0xff, 0, 0, 0, 0, 0, 0]);
        }
        let image = TextureArray::parse(&dds).unwrap().decode(0).unwrap();
        assert_eq!(image.dimensions(), (6, 6));
        assert!(image.pixels().all(|p| p.0 == [255, 255, 255, 255]));
        let mut rgba = header_of(28, 2, 1, 1);
        rgba.extend(1..=16u8);
        let image = TextureArray::parse(&rgba).unwrap().decode(0).unwrap();
        assert_eq!(image.get_pixel(1, 1).0, [13, 14, 15, 16]);
    }

    #[test]
    fn decompress_rejects_bytes_that_are_not_zstd() {
        assert!(matches!(decompress(b"not zstd"), Err(Error::Decompress(_))));
    }
}
