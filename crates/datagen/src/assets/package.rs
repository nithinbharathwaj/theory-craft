//! The asset package (ADR-0004 §5, `docs/design/ui/asset-package.md`): the passive tree's sprite atlases and
//! connector images, the gem icons and PoB's UI images, as content-addressed WebP files with
//! `assets-manifest.json` and `NOTICE-ASSETS.md`.
//!
//! Every input is named by its path in the Path of Building checkout. [`Sources::new`] reads the
//! generated image tables and lists the other inputs; [`build`] turns them into the package's
//! files.

use std::collections::BTreeMap;

use image::RgbaImage;
use image_webp::ColorType;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::lua::read_literal;
use super::raster::{decode_png, decode_webp, half, lossless, lossy, pack_grid};
use super::texture::{TextureArray, TextureShape, decompress};
use crate::Error;

/// The manifest's file name.
pub const MANIFEST: &str = "assets-manifest.json";
/// The notice's file name.
pub const NOTICE: &str = "NOTICE-ASSETS.md";
const SCHEMA: &str = "assets-manifest.v1";
const CREDIT: &str = "Art © Grinding Gear Games";
const SKILL_ASSETS: &str = "src/Data/Skills/SkillAssets.lua";
const UI_DIR: &str = "src/Assets/";
const GEM_ICONS: &str = "gem-icons_";
/// The widest gem atlas, in pixels.
const GEM_ATLAS_WIDTH: u32 = 4096;
const PAGE_SIDE: u32 = 4096;
const DISABLED_SKILLS: &str = "skills-disabled_";
/// WebP quality of every re-encoded tree and gem image.
const QUALITY: u8 = 85;

/// The Path of Building commit and tree version the package is built from.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    /// The repository, `owner/name` on GitHub.
    pub repo: String,
    /// The 40-hex commit.
    pub commit: String,
    /// The passive tree version, such as `1_0`.
    pub tree_version: String,
}

/// A sprite's rectangle in its atlas, in full-scale pixels.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Sprite {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl Sprite {
    fn fits(&self, width: u32, height: u32) -> bool {
        let inside =
            |start: u32, len: u32, side: u32| start.checked_add(len).is_some_and(|end| end <= side);
        inside(self.x, self.w, width) && inside(self.y, self.h, height)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
enum Placement {
    Layer(u32),
    Rect([u32; 5]),
}

impl Placement {
    fn layer(self) -> u32 {
        match self {
            Self::Layer(layer) | Self::Rect([.., layer]) => layer,
        }
    }

    fn rect(self, width: u32, height: u32) -> Option<Sprite> {
        let sprite = match self {
            Self::Layer(_) => Sprite {
                x: 0,
                y: 0,
                w: width,
                h: height,
            },
            Self::Rect([x, y, w, h, _]) => Sprite { x, y, w, h },
        };
        sprite.fits(width, height).then_some(sprite)
    }
}

/// What `tree.lua` names: atlases with their sprites, and the connector images by asset name.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TreeTables {
    #[serde(default)]
    sprite_coords: BTreeMap<String, BTreeMap<String, Sprite>>,
    assets: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    dds_coords: BTreeMap<String, BTreeMap<String, Placement>>,
}

/// The package's inputs, read from the generated tables.
#[derive(Debug)]
pub struct Sources {
    tree_dir: String,
    tree: TreeTables,
    /// Each gem icon array's file name, with its icons' 1-based layers by name.
    gems: BTreeMap<String, BTreeMap<String, u32>>,
    /// The UI images' file names in `src/Assets/`.
    ui: Vec<String>,
}

impl Sources {
    /// Reads `tree_lua` (`src/TreeData/<tree_version>/tree.lua`) and `skill_assets_lua`
    /// (`src/Data/Skills/SkillAssets.lua`); `ui_images` are the PNG file names of `src/Assets/`.
    ///
    /// # Errors
    ///
    /// [`Error::Lua`] when a table file holds more than literals, and [`Error::Tables`] when the
    /// tables are not of the shape the package reads.
    pub fn new(
        tree_version: &str,
        tree_lua: &str,
        skill_assets_lua: &str,
        ui_images: &[String],
    ) -> Result<Self, Error> {
        let mut tree: TreeTables =
            serde_json::from_value(read_literal(tree_lua)?).map_err(|e| Error::Tables {
                file: "tree.lua",
                source: e,
            })?;
        tree.dds_coords
            .retain(|file, _| !file.starts_with(DISABLED_SKILLS));
        if tree.assets.values().any(|files| files.len() != 1) {
            return Err(Error::ConnectorFiles);
        }
        Ok(Self {
            tree_dir: format!("src/TreeData/{tree_version}/"),
            tree,
            gems: gem_arrays(skill_assets_lua)?,
            ui: ui_images
                .iter()
                .filter(|name| name.ends_with(".png"))
                .cloned()
                .collect(),
        })
    }

    /// Every input [`build`] reads, by path in the checkout, the table files included.
    pub fn inputs(&self) -> Vec<String> {
        let tree = self
            .tree
            .sprite_coords
            .keys()
            .chain(self.tree.dds_coords.keys())
            .chain(self.tree.assets.values().flat_map(|files| files.first()));
        let mut paths: Vec<String> = tree
            .map(|file| format!("{}{file}", self.tree_dir))
            .collect();
        paths.push(format!("{}tree.lua", self.tree_dir));
        paths.push(SKILL_ASSETS.to_owned());
        paths.extend(
            self.gems
                .keys()
                .map(|file| format!("src/Data/Skills/{file}")),
        );
        paths.extend(self.ui.iter().map(|file| format!("{UI_DIR}{file}")));
        paths.sort();
        paths.dedup();
        paths
    }
}

/// The gem icon arrays of `SkillAssets.lua` `ddsCoords`, each icon by name with its layer.
fn gem_arrays(source: &str) -> Result<BTreeMap<String, BTreeMap<String, u32>>, Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SkillAssets {
        dds_coords: BTreeMap<String, Value>,
    }
    let tables: SkillAssets =
        serde_json::from_value(read_literal(source)?).map_err(|e| Error::Tables {
            file: "SkillAssets.lua",
            source: e,
        })?;
    tables
        .dds_coords
        .into_iter()
        .filter(|(file, _)| file.starts_with(GEM_ICONS))
        .map(|(file, icons)| {
            let icons = serde_json::from_value(icons).map_err(|e| Error::Tables {
                file: "SkillAssets.lua",
                source: e,
            })?;
            Ok((file, icons))
        })
        .collect()
}

/// One WebP file of the package at one scale.
#[derive(Debug, Serialize)]
struct Scales {
    width: u32,
    height: u32,
    full: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    half: Option<String>,
}

#[derive(Debug, Serialize)]
struct Atlas {
    #[serde(flatten)]
    scales: Scales,
    sprites: BTreeMap<String, Sprite>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest<'a> {
    schema: &'static str,
    pob: &'a Pin,
    credit: &'static str,
    atlases: BTreeMap<String, Atlas>,
    images: BTreeMap<String, Scales>,
    tree_assets: BTreeMap<String, String>,
    sources: BTreeMap<String, String>,
}

/// The package's files being collected, by name.
#[derive(Default)]
struct Files(BTreeMap<String, Vec<u8>>);

impl Files {
    /// Adds `bytes` as `<stem>.<sha256 first 16 hex>.webp` and returns the name.
    fn add(&mut self, stem: &str, bytes: Vec<u8>) -> String {
        let hash = sha256_hex(&bytes);
        let name = format!("{stem}.{}.webp", hash.get(..16).unwrap_or(&hash));
        self.0.insert(name.clone(), bytes);
        name
    }

    /// Adds `image` lossy at full and half scale.
    fn add_scaled(&mut self, stem: &str, image: &RgbaImage) -> Result<Scales, Error> {
        let small = half(image);
        Ok(Scales {
            width: image.width(),
            height: image.height(),
            full: self.add(stem, encode(image)?),
            half: Some(self.add(&format!("{stem}-half"), encode(&small)?)),
        })
    }
}

fn encode(image: &RgbaImage) -> Result<Vec<u8>, Error> {
    lossy(
        image.as_raw(),
        image.width(),
        image.height(),
        ColorType::Rgba8,
        QUALITY,
    )
}

/// The lower-case hex sha256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A file name stem of `group` and `name`: lower-case ASCII letters, digits, `_` and `-`.
fn stem(group: &str, name: &str) -> String {
    let name = name.split('.').next().unwrap_or(name);
    let clean: String = name
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '_' | '-' => c,
            'A'..='Z' => c.to_ascii_lowercase(),
            _ => '-',
        })
        .collect();
    format!("{group}-{clean}")
}

/// Builds the package's files from `inputs`, which hold every path of [`Sources::inputs`].
///
/// # Errors
///
/// [`Error::MissingInput`] when an input is absent, and [`Error::Input`] naming an input that
/// does not decode, encode or have the size its table declares.
pub fn build(
    pin: &Pin,
    sources: &Sources,
    inputs: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, Vec<u8>>, Error> {
    let input = |path: &str| {
        inputs
            .get(path)
            .map(Vec::as_slice)
            .ok_or_else(|| Error::MissingInput {
                path: path.to_owned(),
            })
    };
    let mut files = Files::default();
    let mut manifest = Manifest {
        schema: SCHEMA,
        pob: pin,
        credit: CREDIT,
        atlases: BTreeMap::new(),
        images: BTreeMap::new(),
        tree_assets: BTreeMap::new(),
        sources: BTreeMap::new(),
    };
    for path in sources.inputs() {
        manifest
            .sources
            .insert(path.clone(), sha256_hex(input(&path)?));
    }
    tree_atlases(sources, &input, &mut files, &mut manifest)?;
    tree_arrays(sources, &input, &mut files, &mut manifest)?;
    tree_connectors(sources, &input, &mut files, &mut manifest)?;
    gem_atlases(sources, &input, &mut files, &mut manifest)?;
    ui_images(sources, &input, &mut files, &mut manifest)?;
    let mut json = serde_json::to_string_pretty(&manifest).map_err(|e| Error::Tables {
        file: MANIFEST,
        source: e,
    })?;
    json.push('\n');
    let mut out = files.0;
    out.insert(MANIFEST.to_owned(), json.into_bytes());
    out.insert(NOTICE.to_owned(), notice(pin).into_bytes());
    Ok(out)
}

type Input<'a> = dyn Fn(&str) -> Result<&'a [u8], Error> + 'a;

/// Wraps an error about the input at `path`.
fn at(path: &str) -> impl Fn(Error) -> Error + '_ {
    move |source| Error::Input {
        path: path.to_owned(),
        source: Box::new(source),
    }
}

/// The tree's WebP atlases: the source bytes at full scale, re-encoded at half scale.
fn tree_atlases(
    sources: &Sources,
    input: &Input<'_>,
    files: &mut Files,
    manifest: &mut Manifest<'_>,
) -> Result<(), Error> {
    for (file, sprites) in &sources.tree.sprite_coords {
        let path = format!("{}{file}", sources.tree_dir);
        let bytes = input(&path)?;
        let image = decode_webp(bytes).map_err(at(&path))?;
        let fits = sprites
            .values()
            .all(|s| s.fits(image.width(), image.height()));
        if !fits {
            return Err(at(&path)(Error::ImageSize));
        }
        let stem = stem("tree", file);
        let small = encode(&half(&image)).map_err(at(&path))?;
        let scales = Scales {
            width: image.width(),
            height: image.height(),
            full: files.add(&stem, bytes.to_vec()),
            half: Some(files.add(&format!("{stem}-half"), small)),
        };
        let key = format!("tree/{}", file.trim_end_matches(".webp"));
        let sprites = sprites.clone();
        manifest.atlases.insert(key, Atlas { scales, sprites });
    }
    Ok(())
}

fn tree_arrays(
    sources: &Sources,
    input: &Input<'_>,
    files: &mut Files,
    manifest: &mut Manifest<'_>,
) -> Result<(), Error> {
    for (file, placements) in &sources.tree.dds_coords {
        let path = format!("{}{file}", sources.tree_dir);
        let dds = decompress(input(&path)?).map_err(at(&path))?;
        let array = TextureArray::parse(&dds).map_err(at(&path))?;
        let pages = pack_layers(&array, placements).map_err(at(&path))?;
        let name = file.trim_end_matches(".dds.zst");
        let count = pages.len();
        for (number, Page { image, sprites }) in (1..).zip(pages) {
            let name = match count {
                1 => name.to_owned(),
                _ => format!("{name}-{number}"),
            };
            let scales = files
                .add_scaled(&stem("tree", &name), &image)
                .map_err(at(&path))?;
            manifest
                .atlases
                .insert(format!("tree/{name}"), Atlas { scales, sprites });
        }
    }
    Ok(())
}

#[derive(Debug)]
struct Page {
    image: RgbaImage,
    sprites: BTreeMap<String, Sprite>,
}

fn pack_layers(
    array: &TextureArray<'_>,
    placements: &BTreeMap<String, Placement>,
) -> Result<Vec<Page>, Error> {
    let TextureShape { width, height, .. } = array.shape();
    let columns = PAGE_SIDE / width;
    let per_page = usize::try_from(columns * (PAGE_SIDE / height)).map_err(|_| Error::ImageSize)?;
    if per_page == 0 {
        return Err(Error::ImageSize);
    }
    let mut layers: Vec<u32> = placements.values().map(|p| p.layer()).collect();
    layers.sort_unstable();
    layers.dedup();
    layers
        .chunks(per_page)
        .map(|page| {
            let cells = page
                .iter()
                .map(|&layer| array.decode(layer.checked_sub(1).ok_or(Error::Layer { layer })?))
                .collect::<Result<Vec<_>, _>>()?;
            let image = pack_grid(&cells, (width, height), columns)?;
            let mut sprites = BTreeMap::new();
            for (name, placement) in placements {
                let Ok(index) = page.binary_search(&placement.layer()) else {
                    continue;
                };
                let index = u32::try_from(index).map_err(|_| Error::ImageSize)?;
                let rect = placement.rect(width, height).ok_or(Error::ImageSize)?;
                let sprite = Sprite {
                    x: index % columns * width + rect.x,
                    y: index / columns * height + rect.y,
                    ..rect
                };
                sprites.insert(name.clone(), sprite);
            }
            Ok(Page { image, sprites })
        })
        .collect()
}

/// The tree's connector PNGs at both scales, and each asset name's image.
fn tree_connectors(
    sources: &Sources,
    input: &Input<'_>,
    files: &mut Files,
    manifest: &mut Manifest<'_>,
) -> Result<(), Error> {
    for (name, file) in &sources.tree.assets {
        let Some(file) = file.first() else { continue };
        let key = format!("tree/{}", file.trim_end_matches(".png"));
        if !manifest.images.contains_key(&key) {
            let path = format!("{}{file}", sources.tree_dir);
            let image = decode_png(input(&path)?).map_err(at(&path))?;
            let scales = files
                .add_scaled(&stem("tree", file), &image)
                .map_err(at(&path))?;
            manifest.images.insert(key.clone(), scales);
        }
        manifest.tree_assets.insert(name.clone(), key);
    }
    Ok(())
}

/// One grid atlas per gem icon array, cells in layer order, at both scales.
fn gem_atlases(
    sources: &Sources,
    input: &Input<'_>,
    files: &mut Files,
    manifest: &mut Manifest<'_>,
) -> Result<(), Error> {
    for (file, icons) in &sources.gems {
        let path = format!("src/Data/Skills/{file}");
        let dds = decompress(input(&path)?).map_err(at(&path))?;
        let array = TextureArray::parse(&dds).map_err(at(&path))?;
        let shape = array.shape();
        if shape.width != shape.height {
            return Err(at(&path)(Error::ImageSize));
        }
        let mut layers: Vec<u32> = icons.values().copied().collect();
        layers.sort_unstable();
        layers.dedup();
        let cells = layers
            .iter()
            .map(|&layer| array.decode(layer.checked_sub(1).ok_or(Error::Layer { layer })?))
            .collect::<Result<Vec<_>, _>>()
            .map_err(at(&path))?;
        let columns = (GEM_ATLAS_WIDTH / shape.width).max(1);
        let side = (shape.width, shape.height);
        let atlas = pack_grid(&cells, side, columns).map_err(at(&path))?;
        let sprites = icons
            .iter()
            .filter_map(|(name, layer)| {
                let index = u32::try_from(layers.binary_search(layer).ok()?).ok()?;
                let (x, y) = (index % columns, index / columns);
                let side = shape.width;
                let sprite = Sprite {
                    x: x * side,
                    y: y * side,
                    w: side,
                    h: side,
                };
                Some((name.clone(), sprite))
            })
            .collect();
        let name = file.trim_end_matches(".dds.zst");
        let scales = files
            .add_scaled(&stem("gems", name), &atlas)
            .map_err(at(&path))?;
        manifest
            .atlases
            .insert(format!("gems/{name}"), Atlas { scales, sprites });
    }
    Ok(())
}

/// PoB's UI images, lossless at full scale only.
fn ui_images(
    sources: &Sources,
    input: &Input<'_>,
    files: &mut Files,
    manifest: &mut Manifest<'_>,
) -> Result<(), Error> {
    for file in &sources.ui {
        let path = format!("{UI_DIR}{file}");
        let image = decode_png(input(&path)?).map_err(at(&path))?;
        let bytes = lossless(&image).map_err(at(&path))?;
        let scales = Scales {
            width: image.width(),
            height: image.height(),
            full: files.add(&stem("ui", file), bytes),
            half: None,
        };
        manifest
            .images
            .insert(format!("ui/{}", file.trim_end_matches(".png")), scales);
    }
    Ok(())
}

/// Path of Building's licence notice (`LICENSE.md` at the pin), which must travel with the files
/// redistributed from its repository.
const POB_LICENCE: &str = "Copyright (c) 2016 David Gowor

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the \"Software\"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
";

/// `NOTICE-ASSETS.md`: the credit, the disclaimer of ADR-0004 §5, the source and Path of
/// Building's licence notice.
fn notice(pin: &Pin) -> String {
    format!(
        "# theory-craft asset package\n\n\
         Path of Exile 2 and its game art are the property of Grinding Gear Games. The images in \
         this package (passive tree art, gem icons and user interface images) come from the files \
         published by Path of Building and are used in a free fan tool. theory-craft is a \
         fan-made tool, not affiliated with or endorsed by Grinding Gear Games.\n\n\
         Source: https://github.com/{} at commit {}, passive tree {}.\n\n\
         These images are not covered by theory-craft's MIT licence.\n\n\
         ## Path of Building\n\n\
         The passive tree atlases are redistributed from the Path of Building Community \
         repository, which is released under the MIT licence:\n\n```text\n{POB_LICENCE}```\n",
        pin.repo, pin.commit, pin.tree_version
    )
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{ImageFormat, Rgba};
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    use super::*;

    const TREE: &str = r#"return {
        assets={ OrbitNormal={ [1]="orbit.png" }, OrbitAlso={ [1]="orbit.png" } },
        ddsCoords={},
        spriteCoords={ ["skills.webp"]={ ["Art/a.png"]={ h=2, w=3, x=1, y=0 } } },
    }"#;
    const SKILLS: &str = r#"return { ddsCoords={
        ["gem-icons_4_4_RGBA.dds.zst"]={ ["Art/b.dds"]=2, ["Art/c.dds"]=1 },
        ["gem-backgrounds_8_8_BC7.dds.zst"]={ X={ [1]=0, [2]=0, [3]=7, [4]=7, [5]=1 } },
    } }"#;

    fn pin() -> Pin {
        Pin {
            repo: "o/r".to_owned(),
            commit: "a".repeat(40),
            tree_version: "1_0".to_owned(),
        }
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = RgbaImage::from_fn(width, height, |x, y| {
            Rgba([x.to_le_bytes()[0], y.to_le_bytes()[0], 9, 200])
        });
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn rgba_array(width: u32, height: u32, layers: u8) -> Vec<u8> {
        let mut dds = vec![0; 148];
        for (offset, value) in [
            (12, height),
            (16, width),
            (28, 1),
            (128, 28),
            (132, 3),
            (140, u32::from(layers)),
        ] {
            dds[offset..offset + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        dds[..4].copy_from_slice(b"DDS ");
        dds[84..88].copy_from_slice(b"DX10");
        let layer_bytes = usize::try_from(width * height * 4).unwrap();
        for layer in 1..=layers {
            dds.extend(std::iter::repeat_n(layer, layer_bytes));
        }
        dds
    }

    /// A 4×4 RGBA8 array of `layers` single-mip layers, layer `n` filled with `n + 1`.
    fn gem_array(layers: u8) -> Vec<u8> {
        compress_to_vec(
            rgba_array(4, 4, layers).as_slice(),
            CompressionLevel::Fastest,
        )
    }

    fn placements(entries: &[(&str, Placement)]) -> BTreeMap<String, Placement> {
        entries
            .iter()
            .map(|&(name, placement)| (name.to_owned(), placement))
            .collect()
    }

    fn sprite(x: u32, y: u32, w: u32, h: u32) -> Sprite {
        Sprite { x, y, w, h }
    }

    fn sources() -> Sources {
        let ui = ["icon_amulet.png".to_owned(), "monster.dds.zst".to_owned()];
        Sources::new("1_0", TREE, SKILLS, &ui).unwrap()
    }

    fn inputs() -> BTreeMap<String, Vec<u8>> {
        let atlas = lossless(&RgbaImage::from_pixel(5, 3, Rgba([1, 2, 3, 255]))).unwrap();
        BTreeMap::from([
            (
                "src/TreeData/1_0/tree.lua".to_owned(),
                TREE.as_bytes().to_vec(),
            ),
            ("src/TreeData/1_0/skills.webp".to_owned(), atlas),
            ("src/TreeData/1_0/orbit.png".to_owned(), png(6, 6)),
            (SKILL_ASSETS.to_owned(), SKILLS.as_bytes().to_vec()),
            (
                "src/Data/Skills/gem-icons_4_4_RGBA.dds.zst".to_owned(),
                gem_array(2),
            ),
            ("src/Assets/icon_amulet.png".to_owned(), png(3, 5)),
        ])
    }

    #[test]
    fn inputs_are_the_tables_and_every_image_they_name() {
        let want: Vec<&str> = vec![
            "src/Assets/icon_amulet.png",
            "src/Data/Skills/SkillAssets.lua",
            "src/Data/Skills/gem-icons_4_4_RGBA.dds.zst",
            "src/TreeData/1_0/orbit.png",
            "src/TreeData/1_0/skills.webp",
            "src/TreeData/1_0/tree.lua",
        ];
        assert_eq!(sources().inputs(), want);
        let inputs: Vec<String> = inputs().into_keys().collect();
        assert_eq!(sources().inputs(), inputs);
    }

    #[test]
    fn build_writes_content_addressed_images_a_manifest_and_the_notice() {
        let files = build(&pin(), &sources(), &inputs()).unwrap();
        assert_eq!(files, build(&pin(), &sources(), &inputs()).unwrap());
        let manifest: Value = serde_json::from_slice(&files[MANIFEST]).unwrap();
        assert_eq!(manifest["schema"], SCHEMA);
        assert_eq!(manifest["pob"]["treeVersion"], "1_0");
        let skills = &manifest["atlases"]["tree/skills"];
        assert_eq!(
            (skills["width"].as_u64(), skills["height"].as_u64()),
            (Some(5), Some(3))
        );
        assert_eq!(
            skills["sprites"]["Art/a.png"],
            serde_json::json!({"x": 1, "y": 0, "w": 3, "h": 2})
        );
        let full = skills["full"].as_str().unwrap();
        assert_eq!(files[full], inputs()["src/TreeData/1_0/skills.webp"]);
        let hash = sha256_hex(&files[full]);
        assert_eq!(full, format!("tree-skills.{}.webp", &hash[..16]));
        let gems = &manifest["atlases"]["gems/gem-icons_4_4_RGBA"];
        assert_eq!(
            gems["sprites"]["Art/c.dds"],
            serde_json::json!({"x": 0, "y": 0, "w": 4, "h": 4})
        );
        assert_eq!(
            gems["sprites"]["Art/b.dds"],
            serde_json::json!({"x": 4, "y": 0, "w": 4, "h": 4})
        );
        let half = decode_webp(&files[gems["half"].as_str().unwrap()]).unwrap();
        assert_eq!(half.dimensions(), (4, 2));
        assert_eq!(manifest["treeAssets"]["OrbitAlso"], "tree/orbit");
        assert_eq!(manifest["treeAssets"]["OrbitNormal"], "tree/orbit");
        let amulet = &manifest["images"]["ui/icon_amulet"];
        assert!(amulet.get("half").is_none());
        let decoded = decode_webp(&files[amulet["full"].as_str().unwrap()]).unwrap();
        assert_eq!(decoded, decode_png(&png(3, 5)).unwrap());
        assert_eq!(manifest["sources"].as_object().unwrap().len(), 6);
        let notice = String::from_utf8(files[NOTICE].clone()).unwrap();
        assert!(notice.contains("not affiliated with or endorsed by Grinding Gear Games."));
        assert!(notice.contains("https://github.com/o/r at commit aaaa"));
        assert!(notice.contains("not covered by theory-craft's MIT licence"));
        assert!(notice.contains("Copyright (c) 2016 David Gowor"));
        assert!(notice.contains("shall be included in all\ncopies"));
        // 2 tree atlas scales, 2 connector scales, 2 gem scales, 1 UI image, manifest, notice.
        assert_eq!(files.len(), 9);
    }

    #[test]
    fn build_names_the_input_that_is_missing_or_does_not_fit() {
        let mut inputs = inputs();
        inputs.remove("src/TreeData/1_0/orbit.png");
        let err = build(&pin(), &sources(), &inputs).unwrap_err();
        assert!(matches!(err, Error::MissingInput { path } if path.ends_with("orbit.png")));
        let mut inputs = self::inputs();
        let small = lossless(&RgbaImage::new(3, 3)).unwrap();
        inputs.insert("src/TreeData/1_0/skills.webp".to_owned(), small);
        let err = build(&pin(), &sources(), &inputs).unwrap_err();
        assert!(matches!(err, Error::Input { path, .. } if path.ends_with("skills.webp")));
    }

    #[test]
    fn build_packs_the_named_layers_of_tree_arrays_and_skips_disabled_icons() {
        let tree = TREE.replace(
            "ddsCoords={}",
            r#"ddsCoords={
                ["skills_4_4_RGBA.dds.zst"]={
                    ["Art/a.dds"]=2, Frame={ [1]=1, [2]=0, [3]=2, [4]=3, [5]=3 },
                },
                ["skills-disabled_4_4_RGBA.dds.zst"]={ ["Art/a.dds"]=2 },
            }"#,
        );
        let tree = tree.replace(
            r#"spriteCoords={ ["skills.webp"]={ ["Art/a.png"]={ h=2, w=3, x=1, y=0 } } },"#,
            "",
        );
        let sources = Sources::new("1_0", &tree, SKILLS, &[]).unwrap();
        let array = "src/TreeData/1_0/skills_4_4_RGBA.dds.zst";
        let mut inputs = inputs();
        inputs.remove("src/TreeData/1_0/skills.webp");
        inputs.remove("src/Assets/icon_amulet.png");
        inputs.insert("src/TreeData/1_0/tree.lua".to_owned(), tree.into_bytes());
        inputs.insert(array.to_owned(), gem_array(3));
        let paths: Vec<String> = inputs.keys().cloned().collect();
        assert_eq!(sources.inputs(), paths);
        let files = build(&pin(), &sources, &inputs).unwrap();
        let manifest: Value = serde_json::from_slice(&files[MANIFEST]).unwrap();
        let atlases: Vec<&String> = manifest["atlases"].as_object().unwrap().keys().collect();
        assert_eq!(atlases, ["gems/gem-icons_4_4_RGBA", "tree/skills_4_4_RGBA"]);
        let skills = &manifest["atlases"]["tree/skills_4_4_RGBA"];
        assert_eq!(
            skills["sprites"],
            serde_json::json!({
                "Art/a.dds": {"x": 0, "y": 0, "w": 4, "h": 4},
                "Frame": {"x": 5, "y": 0, "w": 2, "h": 3},
            })
        );
        let full = decode_webp(&files[skills["full"].as_str().unwrap()]).unwrap();
        let half = decode_webp(&files[skills["half"].as_str().unwrap()]).unwrap();
        assert_eq!((full.dimensions(), half.dimensions()), ((8, 4), (4, 2)));
        assert!(
            skills["full"]
                .as_str()
                .unwrap()
                .starts_with("tree-skills_4_4_rgba.")
        );
    }

    #[test]
    fn pack_layers_places_named_layers_in_order_and_offsets_rectangles() {
        let dds = rgba_array(4, 4, 3);
        let array = TextureArray::parse(&dds).unwrap();
        let named = placements(&[
            ("b", Placement::Layer(3)),
            ("a", Placement::Rect([1, 0, 2, 3, 1])),
        ]);
        let pages = pack_layers(&array, &named).unwrap();
        assert_eq!(pages.len(), 1);
        let Page { image, sprites } = &pages[0];
        assert_eq!(image.dimensions(), (8, 4));
        assert_eq!(
            (image.get_pixel(0, 0).0, image.get_pixel(7, 3).0),
            ([1; 4], [3; 4])
        );
        let want = BTreeMap::from([
            ("a".to_owned(), sprite(1, 0, 2, 3)),
            ("b".to_owned(), sprite(4, 0, 4, 4)),
        ]);
        assert_eq!(sprites, &want);
    }

    #[test]
    fn pack_layers_non_square_cells_over_several_rows_offset_by_width_and_height() {
        let dds = rgba_array(1366, 2, 5);
        let array = TextureArray::parse(&dds).unwrap();
        let named = placements(&[
            ("first", Placement::Layer(1)),
            ("second", Placement::Layer(2)),
            ("third", Placement::Layer(3)),
            ("fourth", Placement::Layer(4)),
            ("fifth", Placement::Rect([1, 1, 3, 1, 5])),
        ]);
        let pages = pack_layers(&array, &named).unwrap();
        assert_eq!(pages.len(), 1);
        let Page { image, sprites } = &pages[0];
        assert_eq!(image.dimensions(), (2732, 6));
        let want = BTreeMap::from([
            ("fifth".to_owned(), sprite(1, 5, 3, 1)),
            ("first".to_owned(), sprite(0, 0, 1366, 2)),
            ("fourth".to_owned(), sprite(1366, 2, 1366, 2)),
            ("second".to_owned(), sprite(1366, 0, 1366, 2)),
            ("third".to_owned(), sprite(0, 2, 1366, 2)),
        ]);
        assert_eq!(sprites, &want);
        let pixels = [image.get_pixel(1367, 3).0, image.get_pixel(2, 5).0];
        assert_eq!(pixels, [[4; 4], [5; 4]]);
    }

    #[test]
    fn pack_layers_past_one_page_continues_on_the_next() {
        let dds = rgba_array(2049, 2049, 2);
        let array = TextureArray::parse(&dds).unwrap();
        let named = placements(&[("x", Placement::Layer(1)), ("y", Placement::Layer(2))]);
        let pages = pack_layers(&array, &named).unwrap();
        let got: Vec<_> = pages
            .iter()
            .map(|page| {
                let corner = page.image.get_pixel(2048, 2048).0;
                (page.image.dimensions(), corner, &page.sprites)
            })
            .collect();
        let whole = sprite(0, 0, 2049, 2049);
        let page1 = BTreeMap::from([("x".to_owned(), whole)]);
        let page2 = BTreeMap::from([("y".to_owned(), whole)]);
        assert_eq!(
            got,
            [
                ((2049, 2049), [1; 4], &page1),
                ((2049, 2049), [2; 4], &page2)
            ]
        );
    }

    #[test]
    fn pack_layers_rejects_what_does_not_fit_its_array() {
        let dds = rgba_array(4, 4, 3);
        let array = TextureArray::parse(&dds).unwrap();
        let cases = [
            (
                Placement::Rect([3, 0, 2, 1, 1]),
                "rectangle past the right edge",
            ),
            (
                Placement::Rect([0, 1, 1, 4, 1]),
                "rectangle past the bottom edge",
            ),
            (
                Placement::Rect([u32::MAX, 0, 1, 1, 1]),
                "rectangle end overflows",
            ),
        ];
        for (placement, case) in cases {
            let err = pack_layers(&array, &placements(&[("a", placement)])).unwrap_err();
            assert!(matches!(err, Error::ImageSize), "{case}: {err:?}");
        }
        for (layer, want) in [(0, 0), (4, 3)] {
            let err = pack_layers(&array, &placements(&[("a", Placement::Layer(layer))]));
            assert!(
                matches!(err, Err(Error::Layer { layer }) if layer == want),
                "layer {layer}: {err:?}"
            );
        }
        let tall = rgba_array(1, 4097, 1);
        let tall = TextureArray::parse(&tall).unwrap();
        let err = pack_layers(&tall, &placements(&[("a", Placement::Layer(1))])).unwrap_err();
        assert!(matches!(err, Error::ImageSize), "{err:?}");
    }

    #[test]
    fn sources_reject_tables_the_package_cannot_read() {
        let dds_tree = TREE.replace(
            "ddsCoords={}",
            "ddsCoords={ [\"x.dds.zst\"]={ a={ [1]=1 } } }",
        );
        let two_files = TREE.replace(
            "[1]=\"orbit.png\" }, OrbitAlso",
            "\"a.png\", \"b.png\" }, OrbitAlso",
        );
        let cases = [
            Sources::new("1_0", &dds_tree, SKILLS, &[]),
            Sources::new("1_0", &two_files, SKILLS, &[]),
            Sources::new("1_0", "return { spriteCoords={} }", SKILLS, &[]),
            Sources::new(
                "1_0",
                TREE,
                "return { ddsCoords={ [\"gem-icons_1.dds.zst\"]={ a=\"x\" } } }",
                &[],
            ),
        ];
        assert!(matches!(
            cases[0],
            Err(Error::Tables {
                file: "tree.lua",
                ..
            })
        ));
        assert!(matches!(cases[1], Err(Error::ConnectorFiles)));
        assert!(matches!(
            cases[2],
            Err(Error::Tables {
                file: "tree.lua",
                ..
            })
        ));
        assert!(matches!(
            cases[3],
            Err(Error::Tables {
                file: "SkillAssets.lua",
                ..
            })
        ));
    }
}
