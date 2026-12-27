//! Class and ascendancy art: one texture layer cropped around its focal point and encoded as
//! card and medallion WebPs (`docs/design/ui/class-art.md`, What the build makes).

use image::imageops::{self, FilterType};
use image::{DynamicImage, GenericImageView, RgbaImage};
use image_webp::ColorType;

use super::raster;
use super::texture::{TextureFormat, TextureShape};
use crate::Error;

/// The side of every layer of the ascendancy background array, in pixels.
pub const LAYER_SIDE: u32 = 1500;

/// The pinned shape of the ascendancy background array the class art is cut from.
pub const ASCENDANCY_ARRAY: TextureShape = TextureShape {
    format: TextureFormat::Bc7,
    width: LAYER_SIDE,
    height: LAYER_SIDE,
    mips: 11,
    layers: 35,
};

const CARD_CROP: (u32, u32) = (900, 1080);
const MEDALLION_CROP: u32 = 760;
/// How far above the focal point the medallion is centred, so it frames the upper body.
const MEDALLION_RAISE: u32 = 90;
/// The lowest alpha a card crop may hold. BC7 leaves alpha 254 inside the illustrations; a crop
/// that leaves the round illustration reaches its anti-aliased edge and then 0.
const CARD_MIN_ALPHA: u8 = 250;
const CARD_QUALITY: u8 = 76;
const MEDALLION_QUALITY: u8 = 80;

/// The point of a layer an item's crops are centred on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Focus {
    x: u32,
    y: u32,
}

impl Focus {
    /// The centre of the layer, which frames every illustration at the pin.
    pub const CENTRE: Self = Self {
        x: LAYER_SIDE / 2,
        y: LAYER_SIDE / 2,
    };

    /// A focal point inside the layer.
    ///
    /// # Errors
    ///
    /// [`Error::Focus`] when `x` or `y` is beyond the layer's side.
    pub fn new(x: u32, y: u32) -> Result<Self, Error> {
        if x > LAYER_SIDE || y > LAYER_SIDE {
            return Err(Error::Focus { x, y });
        }
        Ok(Self { x, y })
    }
}

/// What an exported image is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// The 5:6 class or ascendancy card.
    Card,
    /// The round medallion.
    Medallion,
}

impl Kind {
    /// The kind's name in file names and the manifest.
    pub fn name(self) -> &'static str {
        match self {
            Self::Card => "card",
            Self::Medallion => "medallion",
        }
    }
}

/// One exported size of one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Variant {
    /// What the image is for.
    pub kind: Kind,
    /// Its width in pixels.
    pub width: u32,
}

impl Variant {
    /// Every exported variant.
    pub const ALL: [Self; 4] = [
        Self::card(320),
        Self::card(480),
        Self::medallion(96),
        Self::medallion(192),
    ];

    const fn card(width: u32) -> Self {
        Self {
            kind: Kind::Card,
            width,
        }
    }

    const fn medallion(width: u32) -> Self {
        Self {
            kind: Kind::Medallion,
            width,
        }
    }

    /// Its height in pixels: 6/5 of the width for a card, the width for a medallion.
    pub fn height(self) -> u32 {
        match self.kind {
            Kind::Card => self.width * 6 / 5,
            Kind::Medallion => self.width,
        }
    }
}

/// A rectangle of a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl Rect {
    /// The `width` × `height` rectangle centred on (`x`, `y`), moved inside the layer when it
    /// would cross an edge.
    fn centred(x: u32, y: u32, width: u32, height: u32) -> Self {
        let start = |centre: u32, len: u32| centre.saturating_sub(len / 2).min(LAYER_SIDE - len);
        Self {
            x: start(x, width),
            y: start(y, height),
            width,
            height,
        }
    }

    /// The part of the layer `kind` is cut from.
    pub fn crop(kind: Kind, focus: Focus) -> Self {
        match kind {
            Kind::Card => Self::centred(focus.x, focus.y, CARD_CROP.0, CARD_CROP.1),
            Kind::Medallion => Self::centred(
                focus.x,
                focus.y.saturating_sub(MEDALLION_RAISE),
                MEDALLION_CROP,
                MEDALLION_CROP,
            ),
        }
    }
}

/// Encodes every [`Variant`] of `layer`, cropped around `focus`, as WebP, in [`Variant::ALL`]
/// order.
///
/// # Errors
///
/// [`Error::CardNotOpaque`] when the card crop has a pixel that is not opaque, and
/// [`Error::Encode`] when the WebP encoder fails.
pub fn render(layer: &RgbaImage, focus: Focus) -> Result<Vec<(Variant, Vec<u8>)>, Error> {
    Variant::ALL
        .into_iter()
        .map(|variant| {
            let rect = Rect::crop(variant.kind, focus);
            let crop = imageops::crop_imm(layer, rect.x, rect.y, rect.width, rect.height);
            if variant.kind == Kind::Card
                && crop
                    .pixels()
                    .any(|(_, _, pixel)| pixel.0[3] < CARD_MIN_ALPHA)
            {
                return Err(Error::CardNotOpaque {
                    x: focus.x,
                    y: focus.y,
                });
            }
            let mut image = imageops::resize(
                &*crop,
                variant.width,
                variant.height(),
                FilterType::Lanczos3,
            );
            let bytes = match variant.kind {
                Kind::Card => {
                    let rgb = DynamicImage::ImageRgba8(image).into_rgb8();
                    webp(&rgb, variant, ColorType::Rgb8, CARD_QUALITY)?
                }
                Kind::Medallion => {
                    mask_circle(&mut image);
                    webp(&image, variant, ColorType::Rgba8, MEDALLION_QUALITY)?
                }
            };
            Ok((variant, bytes))
        })
        .collect()
}

/// Multiplies the alpha of `image` by the coverage of each pixel by the inscribed circle.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the rounded product of a coverage in 0..=1 and an alpha is in 0..=255"
)]
fn mask_circle(image: &mut RgbaImage) {
    let radius = f64::from(image.width()) / 2.0;
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let dx = f64::from(x) + 0.5 - radius;
        let dy = f64::from(y) + 0.5 - radius;
        let coverage = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
        pixel.0[3] = (coverage * f64::from(pixel.0[3])).round() as u8;
    }
}

fn webp(data: &[u8], variant: Variant, color: ColorType, quality: u8) -> Result<Vec<u8>, Error> {
    raster::lossy(data, variant.width, variant.height(), color, quality)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image_webp::WebPDecoder;

    use super::*;

    fn rect(x: u32, y: u32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn crop_at_the_centre_is_centred_and_the_medallion_raised() {
        assert_eq!(
            Rect::crop(Kind::Card, Focus::CENTRE),
            rect(300, 210, 900, 1080)
        );
        assert_eq!(
            Rect::crop(Kind::Medallion, Focus::CENTRE),
            rect(370, 280, 760, 760)
        );
    }

    #[test]
    fn crop_near_an_edge_moves_inside_the_layer() {
        let cases = [
            ((0, 0), rect(0, 0, 900, 1080), rect(0, 0, 760, 760)),
            (
                (1500, 1500),
                rect(600, 420, 900, 1080),
                rect(740, 740, 760, 760),
            ),
            ((449, 89), rect(0, 0, 900, 1080), rect(69, 0, 760, 760)),
            ((451, 541), rect(1, 1, 900, 1080), rect(71, 71, 760, 760)),
        ];
        for ((x, y), card, medallion) in cases {
            let focus = Focus::new(x, y).unwrap();
            assert_eq!(Rect::crop(Kind::Card, focus), card, "({x}, {y})");
            assert_eq!(Rect::crop(Kind::Medallion, focus), medallion, "({x}, {y})");
        }
    }

    #[test]
    fn focus_outside_the_layer_is_an_error() {
        assert!(Focus::new(1500, 1500).is_ok());
        for (x, y) in [(1501, 0), (0, 1501)] {
            assert!(matches!(Focus::new(x, y), Err(Error::Focus { .. })));
        }
    }

    #[test]
    fn render_card_crop_with_a_translucent_pixel_is_an_error() {
        let mut layer = RgbaImage::from_pixel(LAYER_SIDE, LAYER_SIDE, image::Rgba([9, 9, 9, 255]));
        layer.put_pixel(0, 0, image::Rgba([9, 9, 9, CARD_MIN_ALPHA - 1]));
        layer.put_pixel(750, 750, image::Rgba([9, 9, 9, 254]));
        let corner = Focus::new(0, 0).unwrap();
        let err = render(&layer, corner).unwrap_err();
        assert!(
            matches!(err, Error::CardNotOpaque { x: 0, y: 0 }),
            "{err:?}"
        );
        assert!(render(&layer, Focus::CENTRE).is_ok());
    }

    #[test]
    fn render_encodes_every_variant_at_its_size_and_rounds_the_medallion() {
        let layer = RgbaImage::from_fn(LAYER_SIDE, LAYER_SIDE, |x, y| {
            image::Rgba([x.to_le_bytes()[0], y.to_le_bytes()[0], 128, 255])
        });
        let rendered = render(&layer, Focus::CENTRE).unwrap();
        assert_eq!(rendered, render(&layer, Focus::CENTRE).unwrap());
        let got: Vec<Variant> = rendered.iter().map(|(variant, _)| *variant).collect();
        assert_eq!(got, Variant::ALL);
        for (variant, bytes) in &rendered {
            let mut decoder = WebPDecoder::new(Cursor::new(bytes)).unwrap();
            let size = (variant.width, variant.height());
            assert_eq!(decoder.dimensions(), size, "{variant:?}");
            let round = variant.kind == Kind::Medallion;
            assert_eq!(decoder.has_alpha(), round, "{variant:?}");
            if round {
                let mut rgba = vec![0; decoder.output_buffer_size().unwrap()];
                decoder.read_image(&mut rgba).unwrap();
                let alpha = |x: u32, y: u32| rgba[((y * size.0 + x) * 4 + 3) as usize];
                let mid = size.0 / 2;
                assert_eq!((alpha(0, 0), alpha(mid, mid)), (0, 255), "{variant:?}");
                assert!(alpha(mid, 0) > 0, "{variant:?}");
            }
        }
    }
}
