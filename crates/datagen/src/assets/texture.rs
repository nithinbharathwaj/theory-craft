//! The passive tree's ascendancy background texture array: zstd, a DX10 DDS header and BC7 layers.

use std::io::{self, Read};

use image::RgbaImage;

use crate::Error;

/// The side of every layer, in pixels.
pub const LAYER_SIDE: u32 = 1500;

const HEADER_BYTES: usize = 148;
const LAYERS: u32 = 35;
const MIPS: u32 = 11;
/// The bytes of one layer's full mip chain, 1500 down to 1 pixel, 16 bytes per 4×4 block.
const LAYER_BYTES: usize = 3_004_560;
/// The bytes of a layer's mip 0: 375 × 375 blocks.
const MIP0_BYTES: usize = 2_250_000;
const BLOCK_BYTES: usize = 16;
const DXGI_FORMAT_BC7_UNORM: u32 = 98;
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

/// A DDS file checked to hold 35 layers of 1500×1500 BC7 with 11 mips each.
#[derive(Clone, Copy, Debug)]
pub struct TextureArray<'a> {
    dds: &'a [u8],
}

impl<'a> TextureArray<'a> {
    /// Checks the header and length of `dds`.
    ///
    /// # Errors
    ///
    /// [`Error::TextureHeader`] naming the first field that is not as pinned.
    pub fn parse(dds: &'a [u8]) -> Result<Self, Error> {
        let field = |offset: usize| {
            dds.get(offset..offset + 4)
                .and_then(|b| b.try_into().ok())
                .map(u32::from_le_bytes)
        };
        let expected: [(&'static str, usize, u32); 8] = [
            ("magic", 0, u32::from_le_bytes(*b"DDS ")),
            ("fourCC", 84, u32::from_le_bytes(*b"DX10")),
            ("dxgiFormat", 128, DXGI_FORMAT_BC7_UNORM),
            ("resourceDimension", 132, RESOURCE_DIMENSION_TEXTURE2D),
            ("height", 12, LAYER_SIDE),
            ("width", 16, LAYER_SIDE),
            ("mipMapCount", 28, MIPS),
            ("arraySize", 140, LAYERS),
        ];
        for (name, offset, want) in expected {
            if field(offset) != Some(want) {
                return Err(Error::TextureHeader { field: name });
            }
        }
        if dds.len() != HEADER_BYTES + LAYERS as usize * LAYER_BYTES {
            return Err(Error::TextureHeader {
                field: "file length",
            });
        }
        Ok(Self { dds })
    }

    /// The BC7 blocks of mip 0 of the 0-based `layer`.
    fn mip0(&self, layer: u32) -> Result<&'a [u8], Error> {
        let start = usize::try_from(layer)
            .ok()
            .filter(|_| layer < LAYERS)
            .map(|layer| HEADER_BYTES + layer * LAYER_BYTES);
        start
            .and_then(|start| self.dds.get(start..start + MIP0_BYTES))
            .ok_or(Error::Layer { layer })
    }

    /// Decodes mip 0 of the 0-based `layer` to RGBA8.
    ///
    /// # Errors
    ///
    /// [`Error::Layer`] when the array has no such layer.
    pub fn decode(&self, layer: u32) -> Result<RgbaImage, Error> {
        let side = LAYER_SIDE as usize;
        let pitch = side * 4;
        let mut rgba = vec![0; side * pitch];
        let blocks_per_row = side / 4;
        for (index, block) in self
            .mip0(layer)?
            .as_chunks::<BLOCK_BYTES>()
            .0
            .iter()
            .enumerate()
        {
            let (row, column) = (index / blocks_per_row, index % blocks_per_row);
            let offset = row * 4 * pitch + column * 16;
            let out = rgba.get_mut(offset..).ok_or(Error::Layer { layer })?;
            bcdec_rs::bc7(block, out, pitch);
        }
        RgbaImage::from_raw(LAYER_SIDE, LAYER_SIDE, rgba).ok_or(Error::Layer { layer })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A header that passes every field check.
    fn header() -> Vec<u8> {
        let mut dds = vec![0; HEADER_BYTES];
        let mut put = |offset: usize, value: u32| {
            dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(0, u32::from_le_bytes(*b"DDS "));
        put(84, u32::from_le_bytes(*b"DX10"));
        put(128, 98);
        put(132, 3);
        put(12, 1500);
        put(16, 1500);
        put(28, 11);
        put(140, 35);
        dds
    }

    #[test]
    fn parse_header_with_a_wrong_field_names_it() {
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
            let err = TextureArray::parse(&dds).unwrap_err();
            assert!(
                matches!(err, Error::TextureHeader { field } if field == want),
                "{want}: {err:?}"
            );
        }
        let err = TextureArray::parse(&header()).unwrap_err();
        assert!(matches!(
            err,
            Error::TextureHeader {
                field: "file length"
            }
        ));
        assert!(TextureArray::parse(&[]).is_err());
    }

    #[test]
    fn decode_reads_mip0_of_the_requested_layer_only() {
        let mut dds = header();
        dds.resize(HEADER_BYTES + 35 * LAYER_BYTES, 0);
        // BC7 mode 6 block with both endpoints white and opaque.
        let white = [
            0xc0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x03, 0, 0, 0, 0, 0, 0, 0,
        ];
        let layer2 = HEADER_BYTES + 2 * LAYER_BYTES;
        dds[layer2..layer2 + 16].copy_from_slice(&white);
        let array = TextureArray::parse(&dds).unwrap();
        let image = array.decode(2).unwrap();
        assert_eq!(image.dimensions(), (1500, 1500));
        assert_eq!(image.get_pixel(3, 3).0, [255, 255, 255, 255]);
        assert_eq!(image.get_pixel(4, 0).0[3], 0);
        assert_eq!(array.decode(1).unwrap().get_pixel(0, 0).0[3], 0);
        assert!(matches!(array.decode(35), Err(Error::Layer { layer: 35 })));
    }

    #[test]
    fn decompress_rejects_bytes_that_are_not_zstd() {
        assert!(matches!(decompress(b"not zstd"), Err(Error::Decompress(_))));
    }
}
