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
use super::raster::{decode_png, half, lossless, lossy, pack_grid};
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
const SKILLS_DIR: &str = "src/Data/Skills/";
const GEM_ICONS: &str = "gem-icons_";
/// The disabled node icons: every name in them is also in the `skills_*` array of the same size,
/// which wins the lookup by name, so none of them could be found.
const DISABLED_ICONS: &str = "skills-disabled_";
/// The widest and tallest atlas, in pixels, unless one layer is larger.
const ATLAS_SIDE: u32 = 4096;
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

/// Where a `ddsCoords` name sits, layers counted from 1: a whole layer, or an `[x, y, w, h, layer]`
/// rectangle of one.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
enum Place {
    Layer(u32),
    Rect([u32; 5]),
}

impl Place {
    fn layer(self) -> u32 {
        match self {
            Self::Layer(layer) | Self::Rect([.., layer]) => layer,
        }
    }

    fn rect(self, width: u32, height: u32) -> Option<Sprite> {
        let (x, y, w, h) = match self {
            Self::Layer(_) => (0, 0, width, height),
            Self::Rect([x, y, w, h, _]) => (x, y, w, h),
        };
        let inside =
            |start: u32, len: u32, side: u32| start.checked_add(len).is_some_and(|end| end <= side);
        (inside(x, w, width) && inside(y, h, height)).then_some(Sprite { x, y, w, h })
    }
}

/// A `ddsCoords` table: each array's file name, and the place of each name in it.
type ArrayTables = BTreeMap<String, BTreeMap<String, Place>>;

/// What `tree.lua` names: texture arrays with their names, and the connector images by asset name.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TreeTables {
    assets: BTreeMap<String, Vec<String>>,
    dds_coords: ArrayTables,
    #[serde(default)]
    sprite_coords: BTreeMap<String, Value>,
}

/// One texture array to pack, in the manifest `group` `tree` or `gems`; `name` is its file name
/// without `.dds.zst`, `path` its path in the checkout.
#[derive(Debug)]
struct ArraySource {
    group: &'static str,
    name: String,
    path: String,
    places: BTreeMap<String, Place>,
}

impl ArraySource {
    fn all(group: &'static str, dir: &str, tables: ArrayTables) -> impl Iterator<Item = Self> {
        tables.into_iter().map(move |(file, places)| Self {
            group,
            name: file.trim_end_matches(".dds.zst").to_owned(),
            path: format!("{dir}{file}"),
            places,
        })
    }
}

/// The package's inputs, read from the generated tables.
#[derive(Debug)]
pub struct Sources {
    tree_dir: String,
    arrays: Vec<ArraySource>,
    connectors: BTreeMap<String, String>,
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
        if !tree.sprite_coords.is_empty() {
            return Err(Error::WebpTree);
        }
        tree.dds_coords
            .retain(|file, _| !file.starts_with(DISABLED_ICONS));
        let connectors = tree
            .assets
            .into_iter()
            .map(|(name, files)| match <[String; 1]>::try_from(files) {
                Ok([file]) => Ok((name, file)),
                Err(_) => Err(Error::ConnectorFiles),
            })
            .collect::<Result<_, _>>()?;
        let tree_dir = format!("src/TreeData/{tree_version}/");
        let arrays = ArraySource::all("tree", &tree_dir, tree.dds_coords)
            .chain(ArraySource::all(
                "gems",
                SKILLS_DIR,
                gem_arrays(skill_assets_lua)?,
            ))
            .collect();
        Ok(Self {
            tree_dir,
            arrays,
            connectors,
            ui: ui_images
                .iter()
                .filter(|name| name.ends_with(".png"))
                .cloned()
                .collect(),
        })
    }

    /// Every input [`build`] reads, by path in the checkout, the table files included.
    pub fn inputs(&self) -> Vec<String> {
        let mut paths: Vec<String> = self.arrays.iter().map(|a| a.path.clone()).collect();
        paths.extend(
            self.connectors
                .values()
                .map(|file| format!("{}{file}", self.tree_dir)),
        );
        paths.push(format!("{}tree.lua", self.tree_dir));
        paths.push(SKILL_ASSETS.to_owned());
        paths.extend(self.ui.iter().map(|file| format!("{UI_DIR}{file}")));
        paths.sort();
        paths.dedup();
        paths
    }
}

/// The gem icon arrays of `SkillAssets.lua` `ddsCoords`.
fn gem_arrays(source: &str) -> Result<ArrayTables, Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SkillAssets {
        dds_coords: ArrayTables,
    }
    let tables: SkillAssets =
        serde_json::from_value(read_literal(source)?).map_err(|e| Error::Tables {
            file: "SkillAssets.lua",
            source: e,
        })?;
    let mut arrays = tables.dds_coords;
    arrays.retain(|file, _| file.starts_with(GEM_ICONS));
    Ok(arrays)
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
    array_atlases(sources, &input, &mut files, &mut manifest)?;
    tree_connectors(sources, &input, &mut files, &mut manifest)?;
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

/// Each texture array's named layers as grid atlases of at most [`ATLAS_SIDE`] square, cells in
/// layer order, at both scales.
fn array_atlases(
    sources: &Sources,
    input: &Input<'_>,
    files: &mut Files,
    manifest: &mut Manifest<'_>,
) -> Result<(), Error> {
    for array in &sources.arrays {
        let dds = decompress(input(&array.path)?).map_err(at(&array.path))?;
        let texture = TextureArray::parse(&dds).map_err(at(&array.path))?;
        let atlases = pack_array(array, &texture, ATLAS_SIDE, files).map_err(at(&array.path))?;
        manifest.atlases.extend(atlases);
    }
    Ok(())
}

/// Packs the named layers into atlases at most `side` square (one layer each if a layer is larger),
/// adding their images to `files`. Keys are `<group>/<name>`, suffixed `-1`, `-2`… if more than one.
fn pack_array(
    array: &ArraySource,
    texture: &TextureArray<'_>,
    side: u32,
    files: &mut Files,
) -> Result<Vec<(String, Atlas)>, Error> {
    let TextureShape { width, height, .. } = texture.shape();
    let columns = (side / width).max(1);
    let per_page = columns.saturating_mul((side / height).max(1));
    let mut layers: Vec<u32> = array.places.values().map(|place| place.layer()).collect();
    layers.sort_unstable();
    layers.dedup();
    let pages: Vec<&[u32]> = layers
        .chunks(usize::try_from(per_page).map_err(|_| Error::ImageSize)?)
        .collect();
    let paged = pages.len() > 1;
    (1..)
        .zip(&pages)
        .map(|(page, &layers)| {
            let cells = layers
                .iter()
                .map(|&layer| texture.decode(layer.checked_sub(1).ok_or(Error::Layer { layer })?))
                .collect::<Result<Vec<_>, _>>()?;
            let atlas = pack_grid(&cells, (width, height), columns)?;
            let sprites = page_sprites(&array.places, layers, (width, height), columns)?;
            let name = if paged {
                format!("{}-{page}", array.name)
            } else {
                array.name.clone()
            };
            let scales = files.add_scaled(&stem(array.group, &name), &atlas)?;
            Ok((format!("{}/{name}", array.group), Atlas { scales, sprites }))
        })
        .collect()
}

/// The atlas rectangle of each name whose layer is among the page's sorted `layers`. Fails with
/// [`Error::ImageSize`] when such a name's rectangle leaves its layer.
fn page_sprites(
    places: &BTreeMap<String, Place>,
    layers: &[u32],
    (width, height): (u32, u32),
    columns: u32,
) -> Result<BTreeMap<String, Sprite>, Error> {
    let mut sprites = BTreeMap::new();
    for (name, place) in places {
        let Ok(index) = layers.binary_search(&place.layer()) else {
            continue;
        };
        let index = u32::try_from(index).map_err(|_| Error::ImageSize)?;
        let rect = place.rect(width, height).ok_or(Error::ImageSize)?;
        let sprite = Sprite {
            x: index % columns * width + rect.x,
            y: index / columns * height + rect.y,
            ..rect
        };
        sprites.insert(name.clone(), sprite);
    }
    Ok(sprites)
}

/// The tree's connector PNGs at both scales, and each asset name's image.
fn tree_connectors(
    sources: &Sources,
    input: &Input<'_>,
    files: &mut Files,
    manifest: &mut Manifest<'_>,
) -> Result<(), Error> {
    for (name, file) in &sources.connectors {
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
    use crate::assets::raster::decode_webp;

    const TREE: &str = r#"return {
        assets={ OrbitNormal={ [1]="orbit.png" }, OrbitAlso={ [1]="orbit.png" } },
        ddsCoords={
            ["skills_4_4_RGBA.dds.zst"]={
                ["Art/a.dds"]=2, Frame={ [1]=1, [2]=2, [3]=3, [4]=2, [5]=1 },
            },
            ["skills-disabled_4_4_RGBA.dds.zst"]={ ["Art/a.dds"]=1 },
        },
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

    /// A `width` × `height` RGBA8 array of `layers` single-mip layers, layer `n` filled with
    /// `n + 1`.
    fn array((width, height): (u32, u32), layers: u8) -> Vec<u8> {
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
        for layer in 1..=layers {
            dds.extend(std::iter::repeat_n(
                layer,
                usize::try_from(4 * width * height).unwrap(),
            ));
        }
        compress_to_vec(dds.as_slice(), CompressionLevel::Fastest)
    }

    fn sources() -> Sources {
        let ui = ["icon_amulet.png".to_owned(), "monster.dds.zst".to_owned()];
        Sources::new("1_0", TREE, SKILLS, &ui).unwrap()
    }

    fn inputs() -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([
            (
                "src/TreeData/1_0/tree.lua".to_owned(),
                TREE.as_bytes().to_vec(),
            ),
            (
                "src/TreeData/1_0/skills_4_4_RGBA.dds.zst".to_owned(),
                array((4, 4), 2),
            ),
            ("src/TreeData/1_0/orbit.png".to_owned(), png(6, 6)),
            (SKILL_ASSETS.to_owned(), SKILLS.as_bytes().to_vec()),
            (
                "src/Data/Skills/gem-icons_4_4_RGBA.dds.zst".to_owned(),
                array((4, 4), 2),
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
            "src/TreeData/1_0/skills_4_4_RGBA.dds.zst",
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
        let skills = &manifest["atlases"]["tree/skills_4_4_RGBA"];
        assert_eq!(
            (skills["width"].as_u64(), skills["height"].as_u64()),
            (Some(8), Some(4))
        );
        assert_eq!(
            skills["sprites"]["Art/a.dds"],
            serde_json::json!({"x": 4, "y": 0, "w": 4, "h": 4})
        );
        assert_eq!(
            skills["sprites"]["Frame"],
            serde_json::json!({"x": 1, "y": 2, "w": 3, "h": 2})
        );
        let full = skills["full"].as_str().unwrap();
        assert_eq!(decode_webp(&files[full]).unwrap().dimensions(), (8, 4));
        let hash = sha256_hex(&files[full]);
        assert_eq!(full, format!("tree-skills_4_4_rgba.{}.webp", &hash[..16]));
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
        inputs.insert(
            "src/TreeData/1_0/skills_4_4_RGBA.dds.zst".to_owned(),
            array((4, 4), 1),
        );
        let err = build(&pin(), &sources(), &inputs).unwrap_err();
        assert!(matches!(
            err,
            Error::Input { path, source }
                if path.ends_with("skills_4_4_RGBA.dds.zst")
                    && matches!(*source, Error::Layer { layer: 1 })
        ));
    }

    #[test]
    fn build_rejects_a_rectangle_outside_its_layer_or_layer_zero() {
        let cause = |tree: String| {
            let sources = Sources::new("1_0", &tree, SKILLS, &[]).unwrap();
            match build(&pin(), &sources, &inputs()) {
                Err(Error::Input { source, .. }) => *source,
                other => panic!("{other:?}"),
            }
        };
        let wide = cause(TREE.replace("[3]=3, [4]=2", "[3]=4, [4]=2"));
        assert!(matches!(wide, Error::ImageSize));
        let zero = cause(TREE.replace("[\"Art/a.dds\"]=2", "[\"Art/a.dds\"]=0"));
        assert!(matches!(zero, Error::Layer { layer: 0 }));
    }

    fn array_source(places: BTreeMap<String, Place>) -> ArraySource {
        ArraySource {
            group: "tree",
            name: "x".to_owned(),
            path: "x.dds.zst".to_owned(),
            places,
        }
    }

    #[test]
    fn pack_array_places_tall_layers_by_their_width_and_height() {
        let mut places: BTreeMap<String, Place> = (1..=9)
            .map(|layer| (format!("n{layer}"), Place::Layer(layer)))
            .collect();
        places.insert("r6".to_owned(), Place::Rect([1, 2, 3, 6, 6]));
        let dds = decompress(&array((4, 8), 9)).unwrap();
        let texture = TextureArray::parse(&dds).unwrap();
        let mut files = Files::default();
        let atlases = pack_array(&array_source(places), &texture, 16, &mut files).unwrap();
        let keys: Vec<&str> = atlases.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["tree/x-1", "tree/x-2"]);
        let first = &atlases[0].1;
        assert_eq!((first.scales.width, first.scales.height), (16, 16));
        let sprite = |x, y, w, h| Sprite { x, y, w, h };
        assert_eq!(first.sprites["n4"], sprite(12, 0, 4, 8));
        assert_eq!(first.sprites["n5"], sprite(0, 8, 4, 8));
        assert_eq!(first.sprites["r6"], sprite(5, 10, 3, 6));
        assert_eq!(atlases[1].1.sprites["n9"], sprite(0, 0, 4, 8));
    }

    #[test]
    fn pack_array_splits_layers_into_pages_of_the_atlas_side() {
        let places = (1..=5).map(|layer| (format!("n{layer}"), Place::Layer(layer)));
        let source = array_source(places.collect());
        let dds = decompress(&array((4, 4), 5)).unwrap();
        let texture = TextureArray::parse(&dds).unwrap();
        let mut files = Files::default();
        let atlases = pack_array(&source, &texture, 8, &mut files).unwrap();
        let keys: Vec<&str> = atlases.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["tree/x-1", "tree/x-2"]);
        let (first, second) = (&atlases[0].1, &atlases[1].1);
        assert_eq!((first.scales.width, first.scales.height), (8, 8));
        assert_eq!(first.sprites.len(), 4);
        assert_eq!(
            first.sprites["n4"],
            Sprite {
                x: 4,
                y: 4,
                w: 4,
                h: 4
            }
        );
        assert_eq!((second.scales.width, second.scales.height), (4, 4));
        assert_eq!(second.sprites.keys().collect::<Vec<_>>(), ["n5"]);
        assert_eq!(
            second.sprites["n5"],
            Sprite {
                x: 0,
                y: 0,
                w: 4,
                h: 4
            }
        );
        assert!(
            files
                .0
                .keys()
                .any(|file| file.starts_with("tree-x-2-half."))
        );
    }

    #[test]
    fn sources_reject_tables_the_package_cannot_read() {
        let webp_tree = TREE.replace(
            "ddsCoords=",
            "spriteCoords={ [\"s.webp\"]={ a={ h=1, w=1, x=0, y=0 } } }, ddsCoords=",
        );
        let two_files = TREE.replace(
            "[1]=\"orbit.png\" }, OrbitAlso",
            "\"a.png\", \"b.png\" }, OrbitAlso",
        );
        let cases = [
            Sources::new("1_0", &webp_tree, SKILLS, &[]),
            Sources::new("1_0", &two_files, SKILLS, &[]),
            Sources::new("1_0", "return { assets={} }", SKILLS, &[]),
            Sources::new(
                "1_0",
                TREE,
                "return { ddsCoords={ [\"gem-icons_1.dds.zst\"]={ a=\"x\" } } }",
                &[],
            ),
        ];
        assert!(matches!(cases[0], Err(Error::WebpTree)));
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
