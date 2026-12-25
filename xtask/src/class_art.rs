//! `cargo xtask class-art [--check]`: turns the class and ascendancy art that Path of Building
//! publishes at the pin into the card and medallion WebPs of `apps/web/public/art/pob-<sha8>/`
//! (`docs/design/ui/class-art.md`, The pipeline §2). The art is never committed: its inputs are
//! fetched into `.cache/pob-art/<sha8>/` and checked against `apps/web/art.lock.json`.
//!
//! The art pin is independent of the data pin: the list of classes and ascendancies comes from the
//! locked `tree.json` itself, never from `data/pob-<sha8>/`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tc_datagen::assets::{
    ASCENDANCY_ARRAY, Focus, Kind, TextureArray, Variant, decompress, render,
};

use crate::data::{drift, read_dir};
use crate::sha256_hex;

/// The art lock, relative to the repository root.
pub const LOCK: &str = "apps/web/art.lock.json";
const CACHE: &str = ".cache/pob-art";
const OUT: &str = "apps/web/public/art";
const TREE: &str = "tree.json";
const ARRAY: &str = "ascendancy-background_1500_1500_BC7.dds.zst";
const MANIFEST: &str = "manifest.json";
const RAW: &str = "https://raw.githubusercontent.com";
const NOTICE: &str = "NOTICE-ASSETS.md";
const CREDIT: &str = "Art © Grinding Gear Games";

/// Byte limits of the shipped WebPs (class-art.md, Budget).
const TOTAL_LIMIT: usize = 2_000_000;
const CARD_480_LIMIT: usize = 64_000;
const MEDALLION_192_LIMIT: usize = 16_000;
const CLASS_CARDS_480_LIMIT: usize = 300_000;

/// Runs `cargo xtask class-art`, or with `--check` fails unless the built directory is exactly
/// what the inputs give.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let check = match args {
        [] => false,
        ["--check"] => true,
        _ => bail!("usage: cargo xtask class-art [--check]"),
    };
    let (name, files) = build(root)?;
    let dir = root.join(OUT).join(&name);
    for (name, bytes) in &files {
        println!("{}  {name}", sha256_hex(bytes));
    }
    if check {
        check_dir(&dir, &files)?;
    } else {
        if dir.exists() {
            fs::remove_dir_all(&dir).with_context(|| format!("removing {}", dir.display()))?;
        }
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        for (name, bytes) in &files {
            fs::write(dir.join(name), bytes).with_context(|| format!("writing {name}"))?;
        }
    }
    let bytes: usize = files.values().map(Vec::len).sum();
    let verb = if check { "matches" } else { "written" };
    println!(
        "class-art: {OUT}/{name}: {} files, {bytes} bytes, {verb}",
        files.len()
    );
    Ok(())
}

/// Fails unless `dir` holds exactly `files`.
fn check_dir(dir: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    ensure!(
        dir.is_dir(),
        "{} is missing; run `cargo xtask class-art`",
        dir.display()
    );
    let drift = drift(&read_dir(dir)?, files);
    for line in &drift {
        eprintln!("class-art check: {line}");
    }
    ensure!(
        drift.is_empty(),
        "{} differs from what the inputs give",
        dir.display()
    );
    Ok(())
}

/// The art directory's name, `pob-<sha8>`, and its files by name.
fn build(root: &Path) -> Result<(String, BTreeMap<String, Vec<u8>>)> {
    let lock = ArtLock::load(root)?;
    let sha8 = lock
        .pob
        .commit
        .get(..8)
        .context("lock commit is too short")?;
    let inputs = lock.read_inputs(&root.join(CACHE).join(sha8))?;
    let input = |name: &str| {
        inputs
            .get(name)
            .with_context(|| format!("{LOCK} lists no {name}"))
    };
    let tree = Tree::parse(input(TREE)?)?;
    let layers = tree.layers()?;
    let dds = decompress(input(ARRAY)?)?;
    let dds_name = ARRAY.trim_end_matches(".zst");
    let want = lock.decoded.get(dds_name).context("no decoded hash")?;
    verify(dds_name, &dds, want)?;
    let array = TextureArray::parse_exact(&dds, &ASCENDANCY_ARRAY)?;
    let items = tree.items()?;
    let focus = lock.focus(&items)?;
    let mut images = Vec::new();
    for item in &items {
        let layer = layers
            .get(&item.art)
            .with_context(|| format!("{TREE} has no layer for {}", item.art))?;
        let image = array.decode(*layer)?;
        let at = focus.get(&item.art).copied().unwrap_or(Focus::CENTRE);
        let rendered = render(&image, at).with_context(|| format!("rendering {}", item.key))?;
        for (variant, bytes) in rendered {
            images.push(Image::new(item, variant, bytes));
        }
    }
    budget(&images)?;
    let name = format!("pob-{sha8}");
    let files = files(&name, &lock.pob, images)?;
    Ok((name, files))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArtLock {
    pob: Pin,
    files: Vec<LockedFile>,
    decoded: BTreeMap<String, String>,
    #[serde(default)]
    focus: BTreeMap<String, [u32; 2]>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pin {
    repo: String,
    commit: String,
    tree_version: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LockedFile {
    path: String,
    url: String,
    sha256: String,
}

impl ArtLock {
    fn load(root: &Path) -> Result<Self> {
        let text = fs::read(root.join(LOCK)).with_context(|| format!("reading {LOCK}"))?;
        let lock: Self =
            serde_json::from_slice(&text).with_context(|| format!("parsing {LOCK}"))?;
        let Pin {
            repo,
            commit,
            tree_version,
        } = &lock.pob;
        let hex = commit.bytes().all(|b| b.is_ascii_hexdigit());
        ensure!(
            hex && commit.len() == 40,
            "{LOCK} commit is not a commit id"
        );
        for file in &lock.files {
            let want = format!(
                "{RAW}/{repo}/{commit}/src/TreeData/{tree_version}/{}",
                file.path
            );
            ensure!(
                file.url == want,
                "{LOCK} url of {} is not {want}, the file at the pin",
                file.path
            );
        }
        Ok(lock)
    }

    /// Every locked file from `cache`, by path, each checked against its hash.
    fn read_inputs(&self, cache: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
        self.files
            .iter()
            .map(|file| {
                ensure!(
                    !file.path.contains(['/', '\\']) && !file.path.starts_with('.'),
                    "{LOCK} path {:?} is not a file name",
                    file.path
                );
                let path = cache.join(&file.path);
                let bytes = fs::read(&path).with_context(|| {
                    format!("reading {} (download {} there)", path.display(), file.url)
                })?;
                verify(&file.path, &bytes, &file.sha256)?;
                Ok((file.path.clone(), bytes))
            })
            .collect()
    }

    /// The lock's focal points by art name; each must name an item.
    fn focus(&self, items: &[Item]) -> Result<BTreeMap<String, Focus>> {
        self.focus
            .iter()
            .map(|(art, &[x, y])| {
                ensure!(
                    items.iter().any(|item| item.art == *art),
                    "{LOCK} has a focal point for {art:?}, which is no class or ascendancy"
                );
                Ok((art.clone(), Focus::new(x, y).with_context(|| art.clone())?))
            })
            .collect()
    }
}

fn verify(name: &str, bytes: &[u8], want: &str) -> Result<()> {
    let got = sha256_hex(bytes);
    ensure!(got == want, "{name} has sha256 {got}; {LOCK} pins {want}");
    Ok(())
}

/// What the art build reads of `tree.json`: the classes with their ascendancies, and the art
/// names' texture layers.
#[derive(Debug, Deserialize)]
struct Tree {
    classes: Vec<TreeClass>,
    #[serde(rename = "ddsCoords")]
    coords: BTreeMap<String, Value>,
}

#[derive(Debug, Deserialize)]
struct TreeClass {
    name: String,
    background: Background,
    #[serde(default)]
    ascendancies: Vec<TreeAscendancy>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TreeAscendancy {
    internal_id: String,
    name: String,
    background: Background,
}

#[derive(Debug, Deserialize)]
struct Background {
    image: String,
}

impl Tree {
    fn parse(bytes: &[u8]) -> Result<Self> {
        serde_json::from_slice(bytes).with_context(|| format!("parsing {TREE}"))
    }

    /// The 0-based texture layer of each art name, from the 1-based `ddsCoords`.
    fn layers(&self) -> Result<BTreeMap<String, u32>> {
        let coords = self
            .coords
            .get(ARRAY)
            .with_context(|| format!("{TREE} has no {ARRAY}"))?;
        BTreeMap::<String, u32>::deserialize(coords)
            .with_context(|| format!("parsing the layers of {ARRAY}"))?
            .into_iter()
            .map(|(art, layer)| {
                let layer = layer
                    .checked_sub(1)
                    .with_context(|| format!("{art} has layer 0"))?;
                Ok((art, layer))
            })
            .collect()
    }

    /// Every class and every ascendancy of the tree.
    fn items(&self) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        for class in &self.classes {
            let art = &class.background.image;
            items.push(Item::new(Group::Class, &class.name, &class.name, art)?);
            for ascendancy in &class.ascendancies {
                let (id, name) = (&ascendancy.internal_id, &ascendancy.name);
                let art = &ascendancy.background.image;
                items.push(Item::new(Group::Ascendancy, id, name, art)?);
            }
        }
        ensure!(!items.is_empty(), "{TREE} has no classes");
        Ok(items)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Class,
    Ascendancy,
}

/// A class or ascendancy of the art pin's tree.
#[derive(Debug)]
struct Item {
    group: Group,
    /// `class:<ClassInfo.name>` or `ascendancy:<AscendancyInfo.internalId>`.
    key: String,
    slug: String,
    /// The texture layer's name, `background.image`.
    art: String,
}

impl Item {
    /// The item `id` names in its group, with the file name slug of its display `name`.
    fn new(group: Group, id: &str, name: &str, art: &str) -> Result<Self> {
        let prefix = match group {
            Group::Class => "class",
            Group::Ascendancy => "ascendancy",
        };
        let slug = name
            .chars()
            .map(|c| match c {
                'a'..='z' | '0'..='9' => Ok(c),
                'A'..='Z' => Ok(c.to_ascii_lowercase()),
                ' ' => Ok('-'),
                _ => bail!("{name:?} has a character a file name cannot hold"),
            })
            .collect::<Result<String>>()?;
        Ok(Self {
            group,
            key: format!("{prefix}:{id}"),
            slug,
            art: art.to_owned(),
        })
    }
}

/// One encoded WebP.
#[derive(Debug)]
struct Image {
    group: Group,
    key: String,
    variant: Variant,
    /// `<slug>-<kind>-<width>.<sha256 first 16 hex>.webp`.
    name: String,
    bytes: Vec<u8>,
}

impl Image {
    fn new(item: &Item, variant: Variant, bytes: Vec<u8>) -> Self {
        let hash = sha256_hex(&bytes);
        let name = format!(
            "{}-{}-{}.{}.webp",
            item.slug,
            variant.kind.name(),
            variant.width,
            hash.get(..16).unwrap_or(&hash)
        );
        Self {
            group: item.group,
            key: item.key.clone(),
            variant,
            name,
            bytes,
        }
    }
}

/// Fails with every byte limit `images` exceed.
fn budget(images: &[Image]) -> Result<()> {
    const CARD_480: Variant = Variant {
        kind: Kind::Card,
        width: 480,
    };
    const MEDALLION_192: Variant = Variant {
        kind: Kind::Medallion,
        width: 192,
    };
    let mut over = Vec::new();
    let (mut class_cards, mut total) = (0, 0);
    for image in images {
        let size = image.bytes.len();
        total += size;
        let limit = match image.variant {
            CARD_480 if image.group == Group::Class => {
                class_cards += size;
                CARD_480_LIMIT
            }
            CARD_480 => CARD_480_LIMIT,
            MEDALLION_192 => MEDALLION_192_LIMIT,
            _ => continue,
        };
        if size > limit {
            over.push(format!("{} is {size} bytes, over {limit}", image.name));
        }
    }
    if class_cards > CLASS_CARDS_480_LIMIT {
        over.push(format!(
            "the class cards at 480 are {class_cards} bytes, over {CLASS_CARDS_480_LIMIT}"
        ));
    }
    if total > TOTAL_LIMIT {
        over.push(format!("all art is {total} bytes, over {TOTAL_LIMIT}"));
    }
    ensure!(
        over.is_empty(),
        "class art is over budget: {}",
        over.join("; ")
    );
    Ok(())
}

#[derive(Serialize)]
struct Manifest<'a> {
    pob: &'a str,
    credit: &'a str,
    items: BTreeMap<&'a str, BTreeMap<&'static str, BTreeMap<String, &'a str>>>,
}

/// The directory's files: the images, `manifest.json` and `NOTICE-ASSETS.md`.
fn files(dir: &str, pin: &Pin, images: Vec<Image>) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut manifest = Manifest {
        pob: dir.trim_start_matches("pob-"),
        credit: CREDIT,
        items: BTreeMap::new(),
    };
    for image in &images {
        let kinds = manifest.items.entry(&image.key).or_default();
        let sizes = kinds.entry(image.variant.kind.name()).or_default();
        let width = image.variant.width.to_string();
        ensure!(
            sizes.insert(width, &image.name).is_none(),
            "{} has two {:?} images",
            image.key,
            image.variant
        );
    }
    let mut json = serde_json::to_string_pretty(&manifest)?;
    json.push('\n');
    let notice = format!(
        "# Class and ascendancy art\n\n\
         Path of Exile 2 and its game art are the property of Grinding Gear Games. Game art \
         shown in theory-craft (class and ascendancy art, passive tree, gem and slot images) \
         comes from the files published by Path of Building and is used in a free fan tool. \
         theory-craft is not affiliated with or endorsed by Grinding Gear Games.\n\n\
         Source: https://github.com/{} at commit {}.\n\n\
         These images are not covered by theory-craft's MIT licence.\n",
        pin.repo, pin.commit
    );
    let mut files = BTreeMap::from([
        (MANIFEST.to_owned(), json.into_bytes()),
        (NOTICE.to_owned(), notice.into_bytes()),
    ]);
    files.extend(images.into_iter().map(|image| (image.name, image.bytes)));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "0ed218c5477844352ee8b1465ae895a64245a6e1";
    const REPO: &str = "PathOfBuildingCommunity/PathOfBuilding-PoE2";

    fn lock_json(files: &str, decoded: &str, focus: &str) -> String {
        let pob = format!(r#"{{"repo":"{REPO}","commit":"{COMMIT}","treeVersion":"0_5"}}"#);
        format!(r#"{{"pob":{pob},"files":[{files}],"decoded":{{{decoded}}},"focus":{{{focus}}}}}"#)
    }

    fn lock(files: &str, focus: &str) -> ArtLock {
        serde_json::from_str(&lock_json(files, "", focus)).unwrap()
    }

    fn url(path: &str) -> String {
        format!("{RAW}/{REPO}/{COMMIT}/src/TreeData/0_5/{path}")
    }

    fn locked_at(path: &str, url: &str, bytes: &[u8]) -> String {
        let sha = sha256_hex(bytes);
        format!(r#"{{"path":"{path}","url":"{url}","sha256":"{sha}"}}"#)
    }

    fn locked(path: &str, bytes: &[u8]) -> String {
        locked_at(path, &url(path), bytes)
    }

    /// A tree whose classes are `classes` and whose array layers are `layers`.
    fn tree_json(classes: &str, layers: &str) -> String {
        format!(r#"{{"classes":[{classes}],"ddsCoords":{{"{ARRAY}":{{{layers}}}}}}}"#)
    }

    fn item(group: Group, id: &str, slug: &str) -> Item {
        Item {
            group,
            key: id.to_owned(),
            slug: slug.to_owned(),
            art: format!("Classes{slug}"),
        }
    }

    fn image(group: Group, kind: Kind, width: u32, size: usize) -> Image {
        let variant = Variant { kind, width };
        let bytes = vec![u8::try_from(width % 256).unwrap(); size];
        Image::new(&item(group, "class:A", "a"), variant, bytes)
    }

    #[test]
    fn read_inputs_rejects_a_file_that_differs_from_the_lock() {
        let cache = tempfile::tempdir().unwrap();
        fs::write(cache.path().join("tree.json"), b"tree").unwrap();
        let ok = lock(&locked("tree.json", b"tree"), "");
        assert_eq!(ok.read_inputs(cache.path()).unwrap()["tree.json"], b"tree");
        let download = format!("download {}", url("missing.json"));
        let cases = [
            (locked("tree.json", b"other"), "pins"),
            (locked("missing.json", b""), download.as_str()),
            (locked("../tree.json", b"tree"), "is not a file name"),
        ];
        for (file, want) in cases {
            let err = lock(&file, "").read_inputs(cache.path()).unwrap_err();
            assert!(format!("{err:#}").contains(want), "{want}: {err:#}");
        }
    }

    #[test]
    fn load_rejects_a_lock_file_that_is_not_at_its_pin() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("apps/web")).unwrap();
        let write = |files: &str| {
            let lock = lock_json(files, "", "");
            fs::write(root.path().join(LOCK), lock).unwrap();
        };
        write(&locked(TREE, b"tree"));
        ArtLock::load(root.path()).unwrap();
        let other_pin = url(TREE).replace("/0_5/", "/1_0/");
        for file in [
            locked_at(TREE, "https://example.invalid/tree.json", b"tree"),
            locked_at(TREE, &other_pin, b"tree"),
            locked_at(TREE, &url(ARRAY), b"tree"),
        ] {
            write(&file);
            let err = ArtLock::load(root.path()).unwrap_err();
            assert!(
                format!("{err:#}").contains("the file at the pin"),
                "{err:#}"
            );
        }
    }

    #[test]
    fn layers_are_one_based_in_the_tree_and_zero_based_here() {
        let layers = |tree: &str| Tree::parse(tree.as_bytes()).unwrap().layers();
        let tree = format!(
            r#"{{"classes":[],"ddsCoords":{{"{ARRAY}":{{"ClassesWitch":34,"ClassesA":1}},"x.dds":{{"y":[1]}}}}}}"#
        );
        assert_eq!(
            layers(&tree).unwrap(),
            BTreeMap::from([("ClassesA".to_owned(), 0), ("ClassesWitch".to_owned(), 33)])
        );
        assert!(layers(&tree_json("", r#""ClassesA":0"#)).is_err());
        assert!(layers(r#"{"classes":[],"ddsCoords":{}}"#).is_err());
    }

    #[test]
    fn focus_must_name_an_item_and_lie_inside_the_layer() {
        let items = [item(Group::Class, "class:Witch", "Witch")];
        let got = lock("", r#""ClassesWitch":[700,400]"#)
            .focus(&items)
            .unwrap();
        assert_eq!(got["ClassesWitch"], Focus::new(700, 400).unwrap());
        assert!(lock("", "").focus(&items).unwrap().is_empty());
        for focus in [
            r#""ClassesNobody":[700,400]"#,
            r#""ClassesWitch":[700,1501]"#,
        ] {
            assert!(lock("", focus).focus(&items).is_err(), "{focus}");
        }
    }

    #[test]
    fn files_hold_the_images_a_manifest_naming_them_and_the_notice() {
        let witch = item(Group::Class, "class:Witch", "witch");
        let images: Vec<Image> = Variant::ALL
            .into_iter()
            .map(|variant| {
                Image::new(
                    &witch,
                    variant,
                    vec![u8::try_from(variant.width % 256).unwrap()],
                )
            })
            .collect();
        let names: Vec<String> = images.iter().map(|image| image.name.clone()).collect();
        let hash = sha256_hex(&[224]);
        assert_eq!(names[1], format!("witch-card-480.{}.webp", &hash[..16]));
        let pin = lock("", "").pob;
        let built = files("pob-0ed218c5", &pin, images).unwrap();
        assert_eq!(built.len(), 6);
        let manifest: Value = serde_json::from_slice(&built[MANIFEST]).unwrap();
        let want = serde_json::json!({
            "pob": "0ed218c5",
            "credit": "Art © Grinding Gear Games",
            "items": {"class:Witch": {
                "card": {"320": names[0], "480": names[1]},
                "medallion": {"96": names[2], "192": names[3]},
            }},
        });
        assert_eq!(manifest, want);
        assert_eq!(built[&names[3]], [192]);
        let notice = String::from_utf8(built[NOTICE].clone()).unwrap();
        assert!(notice.contains("not affiliated with or endorsed by Grinding Gear Games"));
        assert!(notice.contains(COMMIT));
        let twice = vec![
            image(Group::Class, Kind::Card, 320, 1),
            image(Group::Class, Kind::Card, 320, 2),
        ];
        assert!(files("pob-0ed218c5", &pin, twice).is_err());
    }

    #[test]
    fn budget_fails_on_each_limit() {
        let card = |group, size| image(group, Kind::Card, 480, size);
        let medallion = |size| image(Group::Ascendancy, Kind::Medallion, 192, size);
        let cases = [
            (vec![card(Group::Class, 64_000), medallion(16_000)], None),
            (vec![card(Group::Ascendancy, 64_001)], Some("over 64000")),
            (vec![medallion(16_001)], Some("over 16000")),
            (
                (0..5).map(|_| card(Group::Class, 60_001)).collect(),
                Some("over 300000"),
            ),
            (
                (0..5).map(|_| card(Group::Ascendancy, 60_001)).collect(),
                None,
            ),
            (
                (0..126).map(|_| medallion(16_000)).collect(),
                Some("over 2000000"),
            ),
        ];
        for (images, want) in cases {
            let got = budget(&images);
            match want {
                None => assert!(got.is_ok(), "{got:?}"),
                Some(want) => assert!(format!("{:#}", got.unwrap_err()).contains(want), "{want}"),
            }
        }
    }

    #[test]
    fn check_dir_fails_on_any_drift() {
        let dir = tempfile::tempdir().unwrap();
        let files = BTreeMap::from([("a.webp".to_owned(), b"a".to_vec())]);
        assert!(check_dir(&dir.path().join("missing"), &files).is_err());
        fs::write(dir.path().join("a.webp"), b"a").unwrap();
        check_dir(dir.path(), &files).unwrap();
        fs::write(dir.path().join("b.webp"), b"b").unwrap();
        assert!(check_dir(dir.path(), &files).is_err());
        fs::remove_file(dir.path().join("b.webp")).unwrap();
        fs::write(dir.path().join("a.webp"), b"x").unwrap();
        assert!(check_dir(dir.path(), &files).is_err());
    }

    #[test]
    fn items_are_every_class_and_ascendancy_of_the_tree() {
        let items = |classes: &str| Tree::parse(tree_json(classes, "").as_bytes())?.items();
        let witch = r#"{"name":"Witch","background":{"image":"ClassesWitch"},"ascendancies":[
            {"id":"Abyssal Lich","internalId":"Witch3b","name":"Abyssal Lich",
             "background":{"image":"ClassesAbyssal Lich"}}]}"#;
        let monk = r#"{"name":"Monk","background":{"image":"ClassesMonk"}}"#;
        let found = items(&format!("{witch},{monk}")).unwrap();
        let got: Vec<_> = found
            .iter()
            .map(|item| (item.group, &*item.key, &*item.slug, &*item.art))
            .collect();
        assert_eq!(
            got,
            [
                (Group::Class, "class:Witch", "witch", "ClassesWitch"),
                (
                    Group::Ascendancy,
                    "ascendancy:Witch3b",
                    "abyssal-lich",
                    "ClassesAbyssal Lich"
                ),
                (Group::Class, "class:Monk", "monk", "ClassesMonk"),
            ]
        );
        assert!(items("").is_err());
        let unnamed = r#"{"name":"Witch","background":{"image":"ClassesWitch"},
            "ascendancies":[{"name":"Lich","background":{"image":"ClassesLich"}}]}"#;
        assert!(items(unnamed).is_err());
        let slash = r#"{"name":"Wi/tch","background":{"image":"ClassesWitch"}}"#;
        assert!(items(slash).is_err());
    }

    /// A repository root with the lock and the cached inputs for two items, and no `data/`: a
    /// texture array whose every BC7 block is opaque mode 0, and a `tree.json` with a class and its
    /// ascendancy on layers 1 and 2.
    fn repo() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let mkdir = |path: &str| {
            let dir = root.path().join(path);
            fs::create_dir_all(&dir).unwrap();
            dir
        };
        let mut dds = vec![0xff; 148 + 35 * 3_004_560];
        dds[..148].fill(0);
        for (offset, value) in [
            (0, u32::from_le_bytes(*b"DDS ")),
            (84, u32::from_le_bytes(*b"DX10")),
            (128, 98),
            (132, 3),
            (12, 1500),
            (16, 1500),
            (28, 11),
            (140, 35),
        ] {
            dds[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        let zst = ruzstd::encoding::compress_to_vec(
            dds.as_slice(),
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        let classes = r#"{"name":"Witch","background":{"image":"ClassesWitch"},"ascendancies":[
            {"internalId":"Witch1","name":"Infernalist","background":{"image":"ClassesInfernalist"}}]}"#;
        let tree = tree_json(classes, r#""ClassesWitch":1,"ClassesInfernalist":2"#);
        let cache = mkdir(".cache/pob-art/0ed218c5");
        fs::write(cache.join(ARRAY), &zst).unwrap();
        fs::write(cache.join(TREE), &tree).unwrap();
        let files = format!("{},{}", locked(TREE, tree.as_bytes()), locked(ARRAY, &zst));
        let decoded = format!(
            r#""{}":"{}""#,
            ARRAY.trim_end_matches(".zst"),
            sha256_hex(&dds)
        );
        let lock = lock_json(&files, &decoded, "");
        fs::write(mkdir("apps/web").join("art.lock.json"), lock).unwrap();
        root
    }

    #[test]
    fn run_builds_the_directory_and_check_fails_once_a_byte_changes() {
        let root = repo();
        run(root.path(), &[]).unwrap();
        run(root.path(), &["--check"]).unwrap();
        let dir = root.path().join(OUT).join("pob-0ed218c5");
        let built = read_dir(&dir).unwrap();
        assert_eq!(built.len(), 10);
        let manifest: Value = serde_json::from_slice(&built[MANIFEST]).unwrap();
        let card = manifest["items"]["ascendancy:Witch1"]["card"]["480"]
            .as_str()
            .unwrap();
        assert!(card.starts_with("infernalist-card-480."), "{card}");
        let mut bytes = built[card].clone();
        bytes[20] ^= 1;
        fs::write(dir.join(card), bytes).unwrap();
        assert!(run(root.path(), &["--check"]).is_err());
    }
}
