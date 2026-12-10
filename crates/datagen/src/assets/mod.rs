//! Game art decoded from the files Path of Building publishes (`docs/design/ui/class-art.md`).

mod art;
mod texture;

pub use art::{Focus, Kind, Rect, Variant, render};
pub use texture::{LAYER_SIDE, TextureArray, decompress};
