//! Loading a whole data directory from bytes.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use tc_core::canon::{self, CanonKey, CanonValue, TypedPath};

use crate::ailment::AilmentTables;
use crate::class::{self, Class};
use crate::config::ConfigDefaults;
use crate::config_option::ConfigEntry;
use crate::cost::Cost;
use crate::error::{Counted, Error, RecordProblem};
use crate::geometry::{Layout, NodeLinks, TreeGeometry};
use crate::item::{ItemBase, ItemMod, RareTemplate, Rune, UniqueItem};
use crate::manifest::{FileName, Manifest};
use crate::minion::Minion;
use crate::node::{Node, NodeId};
use crate::oracle::OracleModSource;
use crate::read::{At, Problem};
use crate::scalability::ModScalability;
use crate::skill::{EmbeddedFunction, Gem, Skill};
use crate::stat_map::StatMap;
use crate::weapon::{DefaultAttacks, UnarmedWeapon, WeaponType};

/// The game data of one PoB pin, loaded and checked against its manifest.
#[derive(Clone, Debug)]
pub struct GameData {
    manifest: Manifest,
    constants: CanonValue,
    enums: CanonValue,
    high_precision_mods: CanonValue,
    mod_scalability: ModScalability,
    tree: CanonValue,
    classes: Box<[Class]>,
    default_class: u32,
    tables: ConstantTables,
    config_defaults: ConfigDefaults,
    config_options: Box<[ConfigEntry]>,
    nodes: Box<[Node]>,
    geometry: TreeGeometry,
    oracle: OracleModSource,
    item_bases: Box<[ItemBase]>,
    uniques: Box<[UniqueItem]>,
    rares: Box<[RareTemplate]>,
    item_mods: Box<[ItemMod]>,
    runes: Box<[Rune]>,
    skills: Box<[SkillRecord]>,
    gems: Box<[Gem]>,
    gems_by_game_id: Box<[usize]>,
    skill_stat_map: StatMap,
    minions: Box<[Minion]>,
    functions: Box<[EmbeddedFunction]>,
}

impl GameData {
    /// Loads a data directory: the bytes of its `manifest.json`, and `file`, which gives the
    /// bytes of each file the manifest lists by its path, or `None` if it has none.
    ///
    /// Every file must have the sha256 and record count the manifest lists, the tree must be of
    /// the manifest's tree version, the nodes must ascend by id, the oracle parse lines by bytes,
    /// and everything the manifest counts must number what it counts.
    ///
    /// # Errors
    ///
    /// [`Error::ManifestSyntax`] and [`Error::Manifest`] for the manifest,
    /// [`Error::MissingFile`] when `file` gives no bytes, [`Error::Digest`] and
    /// [`Error::Records`] when the bytes do not match the manifest, [`Error::Record`] for a
    /// record that does not hold what its file must, [`Error::TreeVersion`] and
    /// [`Error::Count`].
    pub fn load<'a>(
        manifest: &[u8],
        file: impl Fn(&str) -> Option<&'a [u8]>,
    ) -> Result<Self, Error> {
        let manifest = Manifest::parse(manifest)?;
        let single = |name| single_record(&manifest, name, &file);
        let (constants, enums) = (single(FileName::Constants)?, single(FileName::Enums)?);
        let high_precision_mods = single(FileName::HighPrecisionMods)?;
        let mod_scalability = read_scalability(&high_precision_mods)?;
        let tree = single(FileName::Tree)?;
        check_tree_version(&tree, &manifest.tree_version)?;
        let classes = Class::read_all(&At::root(&single(FileName::Classes)?))
            .map_err(in_record(FileName::Classes, 1))?;
        let default_class = class::read_default_class(&At::root(&tree), &classes)
            .map_err(in_record(FileName::Tree, 1))?;
        let tables = ConstantTables::read(&constants)?;
        let config_defaults = ConfigDefaults::read(&At::root(&single(FileName::ConfigDefaults)?))
            .map_err(in_record(FileName::ConfigDefaults, 1))?;
        let config_options =
            read_all(&manifest, FileName::ConfigOptions, &file, ConfigEntry::read)?;
        let layout = Layout::read(&At::root(&tree)).map_err(in_record(FileName::Tree, 1))?;
        let (nodes, geometry) = read_nodes(&records(&manifest, FileName::Nodes, &file)?, &layout)?;
        let oracle =
            OracleModSource::from_records(&records(&manifest, FileName::OracleParse, &file)?)?;
        let item_bases: Box<[ItemBase]> = identities(&manifest, FileName::Bases, &file)?;
        let uniques: Box<[UniqueItem]> = identities(&manifest, FileName::Uniques, &file)?;
        let rares: Box<[RareTemplate]> = identities(&manifest, FileName::Rares, &file)?;
        let item_mods: Box<[ItemMod]> = identities(&manifest, FileName::ItemMods, &file)?;
        let runes: Box<[Rune]> = identities(&manifest, FileName::Runes, &file)?;
        let skills = read_skills(&lines(&manifest, FileName::Skills, &file)?)?;
        let gems = read_keyed(&manifest, FileName::Gems, &file, Gem::read, |g| &g.id)?;
        let gems_by_game_id = index_by_game_id(&gems)?;
        let skill_stat_map = StatMap::from_sorted(read_keyed(
            &manifest,
            FileName::SkillStatMap,
            &file,
            StatMap::read_record,
            |(stat, _)| &**stat,
        )?);
        let minions = read_keyed(&manifest, FileName::Minions, &file, Minion::read, |m| &m.id)?;
        let functions: Box<[EmbeddedFunction]> = identities(&manifest, FileName::Functions, &file)?;
        let data = Self {
            manifest,
            constants,
            enums,
            high_precision_mods,
            mod_scalability,
            tree,
            classes,
            default_class,
            tables,
            config_defaults,
            config_options,
            nodes,
            geometry,
            oracle,
            item_bases,
            uniques,
            rares,
            item_mods,
            runes,
            skills,
            gems: gems.into_boxed_slice(),
            gems_by_game_id,
            skill_stat_map,
            minions: minions.into_boxed_slice(),
            functions,
        };
        data.check_counts()?;
        Ok(data)
    }

    /// Checks that the data holds what the manifest counts.
    fn check_counts(&self) -> Result<(), Error> {
        let listed = self.manifest.counts;
        check_counts([
            (Counted::Classes, self.classes.len(), listed.classes),
            (Counted::Nodes, self.nodes.len(), listed.nodes),
            (Counted::Bases, self.item_bases.len(), listed.bases),
            (Counted::Uniques, self.uniques.len(), listed.uniques),
            (Counted::Rares, self.rares.len(), listed.rares),
            (Counted::ItemMods, self.item_mods.len(), listed.item_mods),
            (Counted::Runes, self.runes.len(), listed.runes),
            (Counted::Skills, self.skills.len(), listed.skills),
            (Counted::Gems, self.gems.len(), listed.gems),
            (
                Counted::SkillStatMap,
                self.skill_stat_map.len(),
                listed.skill_stat_map,
            ),
            (Counted::Minions, self.minions.len(), listed.minions),
            (Counted::Functions, self.functions.len(), listed.functions),
            (
                Counted::ConfigOptions,
                self.config_options.len(),
                listed.config_options,
            ),
        ])
    }

    /// The manifest the data was checked against.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// `data.misc` and the other tables of PoB's `Data/Misc.lua`, as dumped.
    #[must_use]
    pub fn constants(&self) -> &CanonValue {
        &self.constants
    }

    /// PoB's `ModFlag`, `KeywordFlag` and `SkillType` tables, as dumped.
    #[must_use]
    pub fn enums(&self) -> &CanonValue {
        &self.enums
    }

    /// PoB's `highPrecisionMods`, `defaultHighPrecision` and `modScalability`, as dumped.
    #[must_use]
    pub fn high_precision_mods(&self) -> &CanonValue {
        &self.high_precision_mods
    }

    /// PoB's `modScalability`: the value rules of item mod lines.
    #[must_use]
    pub fn mod_scalability(&self) -> &ModScalability {
        &self.mod_scalability
    }

    /// The passive tree's bounds, constants, groups and jewel slots, as dumped.
    #[must_use]
    pub fn tree(&self) -> &CanonValue {
        &self.tree
    }

    /// The config tab of a new build.
    #[must_use]
    pub fn config_defaults(&self) -> &ConfigDefaults {
        &self.config_defaults
    }

    /// The config tab's option list, in PoB's order: its sections, labels and options.
    #[must_use]
    pub fn config_options(&self) -> &[ConfigEntry] {
        &self.config_options
    }

    /// Every class, in id order.
    #[must_use]
    pub fn classes(&self) -> &[Class] {
        &self.classes
    }

    /// The `integerId` of the class a new build starts as, the tree's
    /// `constants.classes.DexClass`; one of [`classes`](Self::classes) has it.
    #[must_use]
    pub fn default_class_id(&self) -> u32 {
        self.default_class
    }

    /// Every weapon type, PoB's `data.weaponTypeInfo`, ascending by name.
    #[must_use]
    pub fn weapon_types(&self) -> &[WeaponType] {
        &self.tables.weapon_types
    }

    /// The weapon type named `name`.
    #[must_use]
    pub fn weapon_type(&self, name: &str) -> Option<&WeaponType> {
        let types = &self.tables.weapon_types;
        let index = types.binary_search_by(|t| (*t.name).cmp(name)).ok()?;
        types.get(index)
    }

    /// The weapon the class with `integerId` `class` holds when it has none, PoB's
    /// `data.unarmedWeaponData[class]`.
    #[must_use]
    pub fn unarmed_weapon(&self, class: u32) -> Option<&UnarmedWeapon> {
        let weapons = &self.tables.unarmed_weapons;
        let index = weapons.binary_search_by_key(&class, |w| w.class).ok()?;
        weapons.get(index)
    }

    /// The default attacks of a main-hand and an off-hand weapon class, PoB's
    /// `data.characterMeleeSkills[main_hand][off_hand]`.
    #[must_use]
    pub fn default_attacks(&self, main_hand: &str, off_hand: &str) -> Option<&DefaultAttacks> {
        let all = &self.tables.default_attacks;
        let index = all
            .binary_search_by(|d| (&*d.main_hand, &*d.off_hand).cmp(&(main_hand, off_hand)))
            .ok()?;
        all.get(index)
    }

    /// Every resource a skill can cost, PoB's `data.costs`, in its order.
    #[must_use]
    pub fn costs(&self) -> &[Cost] {
        &self.tables.costs
    }

    /// The cost of the resource `resource`, such as `Mana`, as PoB's `data.costs[resource]`
    /// finds it.
    #[must_use]
    pub fn cost(&self, resource: &str) -> Option<&Cost> {
        self.tables
            .costs
            .iter()
            .find(|cost| &*cost.resource == resource)
    }

    /// PoB's ailment tables.
    #[must_use]
    pub fn ailments(&self) -> &AilmentTables {
        &self.tables.ailments
    }

    /// The base life of a monster of level `level`, PoB's `data.monsterLifeTable[level]`.
    #[must_use]
    pub fn monster_life(&self, level: u32) -> Option<f64> {
        let index = usize::try_from(level).ok()?.checked_sub(1)?;
        self.tables.monster_life.get(index).copied()
    }

    /// Every passive tree node, ascending by id.
    #[must_use]
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    /// The node with id `id`.
    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        let index = self.nodes.binary_search_by_key(&id, |node| node.id).ok()?;
        self.nodes.get(index)
    }

    /// Where PoB places each node of the tree, and the edges it draws between them.
    #[must_use]
    pub fn tree_geometry(&self) -> &TreeGeometry {
        &self.geometry
    }

    /// The oracle parse table: PoB's answer for every mod line the data covers.
    #[must_use]
    pub fn oracle(&self) -> &OracleModSource {
        &self.oracle
    }

    /// Every item base, ascending by id.
    #[must_use]
    pub fn item_bases(&self) -> &[ItemBase] {
        &self.item_bases
    }

    /// Every unique item text, by list name, then in PoB's list order.
    #[must_use]
    pub fn uniques(&self) -> &[UniqueItem] {
        &self.uniques
    }

    /// Every rare item template, in PoB's order.
    #[must_use]
    pub fn rares(&self) -> &[RareTemplate] {
        &self.rares
    }

    /// Every item mod but the runes, by set, then id.
    #[must_use]
    pub fn item_mods(&self) -> &[ItemMod] {
        &self.item_mods
    }

    /// Every rune and soul core, ascending by name.
    #[must_use]
    pub fn runes(&self) -> &[Rune] {
        &self.runes
    }

    /// The id of every skill, ascending.
    pub fn skill_ids(&self) -> impl Iterator<Item = &str> {
        self.skills.iter().map(|skill| &*skill.id)
    }

    /// The skill with id `id`, if there is one, read from its record now: a skill is checked
    /// in full only when it is read, which keeps loading the data cheap (design note 0008 §2).
    ///
    /// # Errors
    ///
    /// [`Error::Record`] when the skill's record does not hold a skill.
    pub fn skill(&self, id: &str) -> Result<Option<Skill>, Error> {
        let Ok(index) = self.skills.binary_search_by(|skill| (*skill.id).cmp(id)) else {
            return Ok(None);
        };
        let Some(skill) = self.skills.get(index) else {
            return Ok(None);
        };
        let in_skills = in_record(FileName::Skills, index.saturating_add(1));
        let record = canon::decode(&skill.line).map_err(|err| {
            in_skills(Problem {
                path: TypedPath::default(),
                problem: RecordProblem::Canon(err.into()),
            })
        })?;
        let in_skills = in_record(FileName::Skills, index.saturating_add(1));
        Skill::read(&At::root(&record), &self.skill_stat_map)
            .map(Some)
            .map_err(in_skills)
    }

    /// The length in bytes of the record of the skill with id `id`, if there is one: a measure
    /// of what [`skill`](Self::skill) allocates to read it.
    #[must_use]
    pub fn skill_record_len(&self, id: &str) -> Option<usize> {
        let index = self
            .skills
            .binary_search_by(|skill| (*skill.id).cmp(id))
            .ok()?;
        self.skills.get(index).map(|skill| skill.line.len())
    }

    /// The gem with id `id`.
    #[must_use]
    pub fn gem(&self, id: &str) -> Option<&Gem> {
        let index = self.gems.binary_search_by(|gem| (*gem.id).cmp(id)).ok()?;
        self.gems.get(index)
    }

    /// The gem whose item has the game id `game_id`, PoB's `data.gemsByGameId[game_id]`: no
    /// two gems share a game id.
    #[must_use]
    pub fn gem_by_game_id(&self, game_id: &str) -> Option<&Gem> {
        let game_id_at = |index: usize| self.gems.get(index).map(|gem| &*gem.game_id);
        let found = self
            .gems_by_game_id
            .binary_search_by(|&index| game_id_at(index).cmp(&Some(game_id)))
            .ok()?;
        self.gems.get(*self.gems_by_game_id.get(found)?)
    }

    /// Every gem, ascending by id.
    #[must_use]
    pub fn gems(&self) -> &[Gem] {
        &self.gems
    }

    /// PoB's skill stat map: the stats any skill shares.
    #[must_use]
    pub fn skill_stat_map(&self) -> &StatMap {
        &self.skill_stat_map
    }

    /// Every minion, the spectres included, ascending by id.
    #[must_use]
    pub fn minions(&self) -> &[Minion] {
        &self.minions
    }

    /// The minion or spectre with id `id`, PoB's `data.minions[id]`.
    #[must_use]
    pub fn minion(&self, id: &str) -> Option<&Minion> {
        let index = self.minions.binary_search_by(|m| (*m.id).cmp(id)).ok()?;
        self.minions.get(index)
    }

    /// Every function the data embeds, ascending by key: each needs an implementation in the
    /// engine (ADR-0002 §4).
    #[must_use]
    pub fn functions(&self) -> &[EmbeddedFunction] {
        &self.functions
    }
}

/// Places a record problem in record `record` (one-based) of `file`.
pub(crate) fn in_record(file: FileName, record: usize) -> impl FnOnce(Problem) -> Error {
    move |Problem { path, problem }| Error::Record {
        file,
        record,
        path,
        problem,
    }
}

/// The records of `name`, after its bytes match the manifest's sha256 and record count.
pub(crate) fn records<'a>(
    manifest: &Manifest,
    name: FileName,
    file: &impl Fn(&str) -> Option<&'a [u8]>,
) -> Result<Vec<CanonValue>, Error> {
    (1..)
        .zip(lines(manifest, name, file)?)
        .map(|(record, line)| {
            canon::decode(line).map_err(|err| Error::Record {
                file: name,
                record,
                path: TypedPath::default(),
                problem: RecordProblem::Canon(err.into()),
            })
        })
        .collect()
}

/// Each record of `name`, read by `read`, in file order.
fn read_all<'a, T>(
    manifest: &Manifest,
    name: FileName,
    file: &impl Fn(&str) -> Option<&'a [u8]>,
    read: impl Fn(&At<'_>) -> Result<T, Problem>,
) -> Result<Box<[T]>, Error> {
    (1..)
        .zip(&records(manifest, name, file)?)
        .map(|(record, value)| read(&At::root(value)).map_err(in_record(name, record)))
        .collect()
}

/// The identity of each record of `name`, read straight from its JSON, after the file's bytes
/// match the manifest's sha256 and record count.
fn identities<'a, T: DeserializeOwned>(
    manifest: &Manifest,
    name: FileName,
    file: &impl Fn(&str) -> Option<&'a [u8]>,
) -> Result<Box<[T]>, Error> {
    (1..)
        .zip(lines(manifest, name, file)?)
        .map(|(record, line)| {
            serde_json::from_slice(line).map_err(|err| Error::Record {
                file: name,
                record,
                path: TypedPath::default(),
                problem: RecordProblem::Shape(err),
            })
        })
        .collect()
}

/// The lines of `name`, after its bytes match the manifest's sha256 and record count.
fn lines<'a>(
    manifest: &Manifest,
    name: FileName,
    file: &impl Fn(&str) -> Option<&'a [u8]>,
) -> Result<Vec<&'a [u8]>, Error> {
    let entry = manifest
        .file(name)
        .ok_or(Error::MissingFile { file: name })?;
    let bytes = file(&entry.path).ok_or(Error::MissingFile { file: name })?;
    if !entry.matches(bytes) {
        return Err(Error::Digest { file: name });
    }
    let body = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let lines: Vec<&[u8]> = if body.is_empty() {
        Vec::new()
    } else {
        body.split(|byte| *byte == b'\n').collect()
    };
    if lines.len() != entry.records {
        return Err(Error::Records {
            file: name,
            found: lines.len(),
            listed: entry.records,
        });
    }
    Ok(lines)
}

/// The one record of `name`.
pub(crate) fn single_record<'a>(
    manifest: &Manifest,
    name: FileName,
    file: &impl Fn(&str) -> Option<&'a [u8]>,
) -> Result<CanonValue, Error> {
    let [record] = <[CanonValue; 1]>::try_from(records(manifest, name, file)?).map_err(|all| {
        Error::Records {
            file: name,
            found: all.len(),
            listed: 1,
        }
    })?;
    Ok(record)
}

/// Reads `modScalability` from the record of the high precision file.
fn read_scalability(record: &CanonValue) -> Result<ModScalability, Error> {
    let table = At::root(record)
        .field("modScalability")
        .map_err(in_record(FileName::HighPrecisionMods, 1))?;
    ModScalability::from_canon(table.value())
}

/// Fails unless the tree record is of the tree version `version`.
fn check_tree_version(tree: &CanonValue, version: &str) -> Result<(), Error> {
    let found = At::root(tree)
        .field("treeVersion")
        .and_then(|found| found.str())
        .map_err(in_record(FileName::Tree, 1))?;
    if found == version {
        Ok(())
    } else {
        Err(Error::TreeVersion)
    }
}

/// The typed tables of the constants record.
#[derive(Clone, Debug)]
struct ConstantTables {
    weapon_types: Box<[WeaponType]>,
    unarmed_weapons: Box<[UnarmedWeapon]>,
    default_attacks: Box<[DefaultAttacks]>,
    costs: Box<[Cost]>,
    ailments: AilmentTables,
    monster_life: Box<[f64]>,
}

impl ConstantTables {
    /// Reads PoB's weapon type, unarmed weapon and default attack tables, `data.costs`, the ailment tables and
    /// `data.monsterLifeTable` from the constants record.
    fn read(constants: &CanonValue) -> Result<Self, Error> {
        let constants = At::root(constants);
        let read = || -> Result<Self, Problem> {
            Ok(Self {
                weapon_types: WeaponType::read_all(&constants)?,
                unarmed_weapons: UnarmedWeapon::read_all(&constants)?,
                default_attacks: DefaultAttacks::read_all(&constants)?,
                costs: Cost::read_all(&constants)?,
                ailments: AilmentTables::read(&constants)?,
                monster_life: constants.field("monsterLifeTable")?.list(At::f64)?,
            })
        };
        read().map_err(in_record(FileName::Constants, 1))
    }
}

/// Checks each `(counted, found, listed)` count, failing on the first that differs.
fn check_counts(counts: impl IntoIterator<Item = (Counted, usize, usize)>) -> Result<(), Error> {
    for (counted, found, listed) in counts {
        if found != listed {
            return Err(Error::Count {
                counted,
                found,
                listed,
            });
        }
    }
    Ok(())
}

/// A skills record: its id, and its bytes until a caller reads the skill.
#[derive(Clone, Debug)]
struct SkillRecord {
    id: Box<str>,
    line: Box<[u8]>,
}

/// The id of a skills record, read straight from its JSON.
#[derive(Deserialize)]
struct SkillId {
    id: Box<str>,
}

/// Reads the id of each skills record, which must ascend by bytes, and keeps the record.
fn read_skills(lines: &[&[u8]]) -> Result<Box<[SkillRecord]>, Error> {
    let mut skills: Vec<SkillRecord> = Vec::with_capacity(lines.len());
    for (record, line) in (1..).zip(lines) {
        let in_skills = in_record(FileName::Skills, record);
        let SkillId { id } = serde_json::from_slice(line).map_err(|err| {
            in_skills(Problem {
                path: TypedPath::default(),
                problem: RecordProblem::Shape(err),
            })
        })?;
        if skills.last().is_some_and(|last| last.id >= id) {
            return Err(in_record(FileName::Skills, record)(Problem {
                path: TypedPath::default(),
                problem: RecordProblem::KeyOrder,
            }));
        }
        skills.push(SkillRecord {
            id,
            line: Box::from(*line),
        });
    }
    Ok(skills.into_boxed_slice())
}

/// Reads each record of `name` with `read`, after the file's bytes match the manifest; the
/// records' `key`s must ascend strictly by bytes.
fn read_keyed<'a, T>(
    manifest: &Manifest,
    name: FileName,
    file: &impl Fn(&str) -> Option<&'a [u8]>,
    read: impl Fn(&At<'_>) -> Result<T, Problem>,
    key: impl Fn(&T) -> &str,
) -> Result<Vec<T>, Error> {
    let records = records(manifest, name, file)?;
    let mut items: Vec<T> = Vec::with_capacity(records.len());
    for (record, value) in (1..).zip(&records) {
        let item = read(&At::root(value)).map_err(in_record(name, record))?;
        if items.last().is_some_and(|last| key(last) >= key(&item)) {
            return Err(in_record(name, record)(Problem {
                path: TypedPath::default(),
                problem: RecordProblem::KeyOrder,
            }));
        }
        items.push(item);
    }
    Ok(items)
}

fn index_by_game_id(gems: &[Gem]) -> Result<Box<[usize]>, Error> {
    let mut by_game_id: Vec<(&str, usize)> =
        gems.iter().map(|gem| &*gem.game_id).zip(0..).collect();
    by_game_id.sort_unstable();
    if let Some([_, (_, repeated)]) = by_game_id.array_windows().find(|[a, b]| a.0 == b.0) {
        return Err(Error::Record {
            file: FileName::Gems,
            record: repeated.saturating_add(1),
            path: TypedPath::default().join(&CanonKey::Str("gameId".to_owned())),
            problem: RecordProblem::RepeatedGameId,
        });
    }
    Ok(by_game_id.into_iter().map(|(_, index)| index).collect())
}

/// Reads the node records, which must ascend by id, and places them in `layout`.
fn read_nodes(
    records: &[CanonValue],
    layout: &Layout,
) -> Result<(Box<[Node]>, TreeGeometry), Error> {
    let mut nodes: Vec<Node> = Vec::with_capacity(records.len());
    let mut links = Vec::with_capacity(records.len());
    for (record, value) in (1..).zip(records) {
        let at = At::root(value);
        let node = Node::read(&at).map_err(in_record(FileName::Nodes, record))?;
        links.push(NodeLinks::read(&at, layout).map_err(in_record(FileName::Nodes, record))?);
        if nodes.last().is_some_and(|last| last.id >= node.id) {
            return Err(in_record(FileName::Nodes, record)(Problem {
                path: TypedPath::default(),
                problem: RecordProblem::NodeOrder,
            }));
        }
        nodes.push(node);
    }
    let geometry = TreeGeometry::new(layout, &nodes, &links);
    Ok((nodes.into_boxed_slice(), geometry))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::manifest::{Counts, FileEntry, ParserFiles, SCHEMA};

    const CLASSES: &str = r##"{"classes":[{"ascendancies":{"#0":{"name":"None"}},"base_dex":7,"base_int":7,"base_str":15,"integerId":1,"name":"Warrior","startNodeId":1}]}"##;
    const NODES: &str = r#"{"id":1,"linkedId":[2],"modList":{"$t":"empty"},"sd":{"$t":"empty"},"tree":{"name":"Warrior"},"type":"ClassStart"}
{"id":2,"linkedId":[1],"modList":{"$t":"empty"},"sd":["+5 to Strength"],"tree":{"name":"Strength"},"type":"Normal"}"#;
    const TREE: &str = r#"{"constants":{"classes":{"DexClass":1,"StrClass":1},"orbitAnglesByOrbit":[[0]],"orbitRadii":[0]},"groups":{"$t":"empty"},"scaleImage":1,"treeVersion":"0_5"}"#;
    const CONFIG: &str = r#"{"enemy":{"$t":"empty"},"enemyLevel":82,"inputs":{"$t":"empty"},"placeholders":{"$t":"empty"},"player":[{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}]}"#;
    const ORACLE: &str = r#"{"line":"+5 to Strength","mods":[{"flags":0,"keywordFlags":0,"name":"Str","type":"BASE","value":5}],"origin":"tree"}
{"extra":"Rage ","line":"Rage","origin":"forms"}"#;
    const ITEM_MODS: &str = r##"{"id":"Strength1","mod":{"#1":"+5 to Strength","type":"Suffix"},"set":"Item"}
{"id":"Strength2","mod":{"#1":"+9 to Strength","type":"Suffix"},"set":"Item"}"##;

    const CONSTANTS: &str = concat!(
        r##"{"a":1,"ailmentTypeList":["Bleed"],"buildupTypes":{"$t":"empty"},"##,
        r#""characterMeleeSkills":{"One Hand Mace":{"One Hand Mace":["G/MaceMace",false]}},"#,
        r#""costs":[{"Divisor":1,"Resource":"Mana","ResourceString":"{0} Mana","Stat":"base_mana_cost"},"#,
        r#"{"Divisor":60,"Resource":"ManaPerMinute","ResourceString":"{0} Mana per second","Stat":"base_mana_cost_per_minute"}],"#,
        r##""defaultAilmentDamageTypes":{"$t":"empty"},"elementalAilmentTypeList":{"$t":"empty"},"##,
        r##""monsterLifeTable":[15,20],"nonDamagingAilment":{"$t":"empty"},"nonElementalAilmentTypeList":["Bleed"],"##,
        r##""unarmedWeaponData":{"#6":{"AttackRate":1.6499999999999999,"CritChance":5,"PhysicalMax":8,"PhysicalMin":2,"type":"None"}},"##,
        r#""weaponTypeInfo":{"None":{"flag":"Unarmed","melee":true,"oneHand":true}}}"#,
    );
    const MINIONS: &str = concat!(
        r#"{"accuracy":1,"attackRange":9,"attackTime":1.25,"baseDamageIgnoresAttackSpeed":true,"#,
        r#""chaosResist":0,"coldResist":0,"companionChaosResist":0,"companionColdResist":0,"#,
        r#""companionFireResist":0,"companionLightningResist":0,"companionReservation":30,"#,
        r#""critChance":5,"damage":0.75,"damageSpread":0.29999999999999999,"fireResist":0,"#,
        r#""id":"RaisedZombie","life":0.69999999999999996,"lightningResist":0,"#,
        r#""limit":"ActiveZombieLimit","modList":[{"flags":1,"keywordFlags":0,"name":"Speed","#,
        r#""source":"Minion:Raised Zombie","type":"MORE","value":40}],"monsterTags":["undead"],"#,
        r#""name":"Raised Zombie","skillList":["MinionMeleeStep"],"spectreReservation":50}"#,
    );

    struct Fixture {
        files: BTreeMap<FileName, String>,
        counts: Counts,
    }

    impl Fixture {
        fn new() -> Self {
            let files = BTreeMap::from([
                (FileName::Constants, CONSTANTS),
                (FileName::Enums, r#"{"ModFlag":{"Attack":1}}"#),
                (FileName::Classes, CLASSES),
                (
                    FileName::HighPrecisionMods,
                    r#"{"defaultHighPrecision":1,"modScalability":{"~2 Life":[{"isScalable":true}]}}"#,
                ),
                (FileName::Tree, TREE),
                (FileName::ConfigDefaults, CONFIG),
                (
                    FileName::ConfigOptions,
                    r#"{"defaultState":true,"label":"Moving?","type":"check","var":"conditionMoving"}"#,
                ),
                (FileName::Nodes, NODES),
                (FileName::OracleParse, ORACLE),
                (
                    FileName::Bases,
                    r#"{"id":"Metadata/A","name":"Iron Hat","type":"Helmet"}"#,
                ),
                (FileName::Uniques, r#"{"text":"The Anvil","type":"amulet"}"#),
                (FileName::Rares, r#"{"text":"Armour Helmet"}"#),
                (FileName::ItemMods, ITEM_MODS),
                (
                    FileName::Runes,
                    r#"{"name":"Iron Rune","slots":{"armour":{"type":"Rune"}}}"#,
                ),
                (
                    FileName::Skills,
                    r#"{"id":"ArcPlayer","levels":[{"levelRequirement":0}],"name":"Arc","preDamageFunc":{"$fn":"Data/A.lua:3","key":"skill:ArcPlayer/preDamageFunc"},"statMap":{"$t":"empty"},"statSets":{"$t":"empty"}}"#,
                ),
                (
                    FileName::Gems,
                    r#"{"gameId":"Metadata/G","gemType":"Spell","grantedEffectId":"ArcPlayer","grantedEffectIds":["ArcPlayer"],"id":"Metadata/Arc","name":"Arc","naturalMaxLevel":20,"reqDex":0,"reqInt":100,"reqStr":0,"tags":{"spell":true},"variantId":"Arc"}"#,
                ),
                (
                    FileName::SkillStatMap,
                    r#"{"map":{"div":1000},"stat":"base_duration"}"#,
                ),
                (FileName::Minions, MINIONS),
                (
                    FileName::Functions,
                    r#"{"key":"skill:ArcPlayer/preDamageFunc","site":"Data/A.lua:3"}"#,
                ),
            ]);
            Self {
                files: files
                    .into_iter()
                    .map(|(name, text)| (name, text.to_owned()))
                    .collect(),
                counts: Counts {
                    classes: 1,
                    nodes: 2,
                    bases: 1,
                    uniques: 1,
                    rares: 1,
                    item_mods: 2,
                    runes: 1,
                    skills: 1,
                    gems: 1,
                    skill_stat_map: 1,
                    minions: 1,
                    functions: 1,
                    config_options: 1,
                },
            }
        }

        fn edit(mut self, name: FileName, from: &str, to: &str) -> Self {
            let text = self.files.get_mut(&name).unwrap();
            assert!(text.contains(from), "{from} not in {name}");
            *text = text.replacen(from, to, 1);
            self
        }

        fn bytes(&self, name: FileName) -> Vec<u8> {
            format!("{}\n", self.files[&name]).into_bytes()
        }

        fn manifest(&self) -> Manifest {
            let entry =
                |name| FileEntry::new(name, &self.bytes(name), self.files[&name].lines().count());
            Manifest {
                schema: SCHEMA.to_owned(),
                pob_commit: "0ed218c5".to_owned(),
                pob_image: "image@sha256:00".to_owned(),
                tree_version: "0_5".to_owned(),
                counts: self.counts,
                files: FileName::ALL.map(entry).to_vec(),
                parser: ParserFiles {
                    counts: BTreeMap::new(),
                    files: FileName::PARSER
                        .map(|name| FileEntry::new(name, b"", 0))
                        .to_vec(),
                },
            }
        }

        fn load(&self) -> Result<GameData, Error> {
            self.load_with(&self.manifest(), None)
        }

        /// Loads with `manifest`, giving no bytes for the file `missing`.
        fn load_with(
            &self,
            manifest: &Manifest,
            missing: Option<FileName>,
        ) -> Result<GameData, Error> {
            let files: BTreeMap<String, Vec<u8>> = manifest
                .files
                .iter()
                .filter(|entry| Some(entry.name) != missing)
                .map(|entry| (entry.path.clone(), self.bytes(entry.name)))
                .collect();
            GameData::load(manifest.to_json().as_bytes(), |path| {
                files.get(path).map(Vec::as_slice)
            })
        }
    }

    #[test]
    fn load_fixture_gives_every_table() {
        let fixture = Fixture::new();
        let data = fixture.load().unwrap();
        assert_eq!(data.manifest(), &fixture.manifest());
        let [ConfigEntry::Option(moving)] = data.config_options() else {
            panic!("{:?}", data.config_options());
        };
        assert_eq!(&*moving.var, "conditionMoving");
        let ids: Vec<u32> = data.nodes().iter().map(|node| node.id.get()).collect();
        assert_eq!(ids, [1, 2]);
        assert_eq!(
            data.node(NodeId::new(2)).map(|node| &*node.name),
            Some("Strength")
        );
        assert!(data.node(NodeId::new(3)).is_none());
        assert_eq!(data.oracle().len(), 2);
        let rage = data.oracle().lookup("Rage").unwrap();
        assert_eq!(
            (rage.mods.as_ref(), rage.extra.as_deref()),
            (None, Some("Rage "))
        );
        assert_eq!(
            data.oracle()
                .lookup("+5 to Strength")
                .unwrap()
                .mods
                .as_ref()
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(
            data.classes()
                .iter()
                .map(|class| &*class.name)
                .collect::<Vec<_>>(),
            ["Warrior"]
        );
        let tables = [
            (data.constants(), FileName::Constants),
            (data.enums(), FileName::Enums),
            (data.high_precision_mods(), FileName::HighPrecisionMods),
            (data.tree(), FileName::Tree),
        ];
        assert_eq!(&*data.item_bases()[0].id, "Metadata/A");
        assert_eq!(&*data.uniques()[0].list, "amulet");
        assert_eq!(&*data.rares()[0].text, "Armour Helmet");
        let mods: Vec<&str> = data.item_mods().iter().map(|m| &*m.id).collect();
        assert_eq!(mods, ["Strength1", "Strength2"]);
        assert_eq!(&*data.runes()[0].name, "Iron Rune");
        let arc = data.skill("ArcPlayer").unwrap().unwrap();
        let pre_damage = arc.pre_damage.as_ref().map(|f| &*f.key);
        assert_eq!(pre_damage, Some("skill:ArcPlayer/preDamageFunc"));
        assert_eq!(arc.levels.len(), 1);
        assert!(data.skill("Arc").unwrap().is_none());
        assert_eq!(data.skill_ids().collect::<Vec<_>>(), ["ArcPlayer"]);
        let gem = data.gem("Metadata/Arc").unwrap();
        assert_eq!(
            (&*gem.skills, gem.requirements.intelligence),
            (&["ArcPlayer".into()][..], 100)
        );
        assert!(data.gem("Metadata/Fireball").is_none());
        let duration = data.skill_stat_map().get("base_duration").unwrap();
        assert_eq!(duration.scale.div, Some(1000.0));
        assert_eq!(&*data.functions()[0].key, "skill:ArcPlayer/preDamageFunc");
        for (table, name) in tables {
            assert_eq!(
                table,
                &canon::decode(fixture.files[&name].as_bytes()).unwrap(),
                "{name}"
            );
        }
    }

    #[test]
    fn load_fixture_gives_the_minion_cost_ailment_and_monster_life_tables() {
        let data = Fixture::new().load().unwrap();
        let zombie = data.minion("RaisedZombie").unwrap();
        assert_eq!(
            (zombie.limit.as_deref(), zombie.life, zombie.mods.len()),
            (Some("ActiveZombieLimit"), 0.7, 1)
        );
        assert_eq!(data.minions().len(), 1);
        assert!(data.minion("Raised Zombie").is_none());
        let per_minute = data.cost("ManaPerMinute").unwrap();
        assert_eq!(
            (&*per_minute.stat, per_minute.divisor),
            ("base_mana_cost_per_minute", 60.0)
        );
        assert_eq!(data.costs().len(), 2);
        assert!(data.cost("Soul").is_none());
        assert_eq!(&*data.ailments().non_elemental, ["Bleed".into()]);
        let life: Vec<_> = (0..=3).map(|level| data.monster_life(level)).collect();
        assert_eq!(life, [None, Some(15.0), Some(20.0), None]);
        let maces = data
            .default_attacks("One Hand Mace", "One Hand Mace")
            .unwrap();
        assert_eq!(&*maces.gems, [Some("G/MaceMace".into()), None]);
        assert!(data.default_attacks("One Hand Mace", "Unarmed").is_none());
    }

    #[test]
    fn load_reads_no_parser_file() {
        let fixture = Fixture::new();
        let manifest = fixture.manifest();
        let read = std::cell::RefCell::new(Vec::new());
        let files: BTreeMap<String, Vec<u8>> = manifest
            .files
            .iter()
            .map(|entry| (entry.path.clone(), fixture.bytes(entry.name)))
            .collect();
        GameData::load(manifest.to_json().as_bytes(), |path| {
            read.borrow_mut().push(path.to_owned());
            files.get(path).map(Vec::as_slice)
        })
        .unwrap();
        let read = read.into_inner();
        assert_eq!(read.len(), FileName::ALL.len());
        assert!(
            read.iter().all(|path| !path.starts_with("parser/")),
            "{read:?}"
        );
    }

    #[test]
    fn load_file_without_bytes_is_missing() {
        let fixture = Fixture::new();
        let err = fixture
            .load_with(&fixture.manifest(), Some(FileName::Tree))
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::MissingFile {
                    file: FileName::Tree
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn load_bytes_unlike_the_manifest_are_an_error() {
        let fixture = Fixture::new();
        let edited = Fixture::new().edit(FileName::Enums, "1", "2");
        let err = edited.load_with(&fixture.manifest(), None).unwrap_err();
        assert!(
            matches!(
                err,
                Error::Digest {
                    file: FileName::Enums
                }
            ),
            "{err}"
        );
        let mut manifest = fixture.manifest();
        manifest.files[7].records = 3;
        let err = fixture.load_with(&manifest, None).unwrap_err();
        assert!(
            matches!(
                err,
                Error::Records {
                    file: FileName::Nodes,
                    found: 2,
                    listed: 3
                }
            ),
            "{err}"
        );
        let doubled = Fixture::new().edit(FileName::Tree, "\"0_5\"}", "\"0_5\"}\n{\"a\":1}");
        let err = doubled.load().unwrap_err();
        assert!(
            matches!(
                err,
                Error::Records {
                    file: FileName::Tree,
                    found: 2,
                    listed: 1
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn load_records_that_do_not_hold_their_file_are_errors_in_their_record() {
        use FileName::{Classes, Constants, Nodes, OracleParse};
        let cases = [
            (Constants, r#"{"a":1,"#, r#"{"a":[],"#, "1  not canon"),
            (
                Classes,
                r#""base_str":15,"#,
                "",
                "1 /classes/#1/base_str missing field",
            ),
            (
                Nodes,
                r#""id":2,"#,
                r#""id":1,"#,
                "2  node ids are not ascending",
            ),
            (
                Nodes,
                r#""Normal""#,
                r#""Mastery""#,
                "2 /type unknown node type",
            ),
            (
                OracleParse,
                r#""line":"Rage""#,
                r#""line":"+5 to Strength""#,
                "2  oracle lines are not ascending",
            ),
            (
                OracleParse,
                r#""name":"Str","#,
                "",
                "1 /mods/#1 invalid mod",
            ),
            (
                FileName::SkillStatMap,
                r#"{"div":1000}"#,
                r#"{"div":"x"}"#,
                "1 /map/div wrong value type",
            ),
            (
                FileName::ConfigOptions,
                r#""type":"check""#,
                r#""type":"slider""#,
                "1 /type wrong value type",
            ),
            (
                FileName::SkillStatMap,
                r#""stat":"base_duration"}"#,
                "\"stat\":\"base_duration\"}\n{\"map\":{\"$t\":\"empty\"},\"stat\":\"a\"}",
                "2  keys are not ascending",
            ),
            (
                FileName::Skills,
                r#""statSets":{"$t":"empty"}}"#,
                "\"statSets\":{\"$t\":\"empty\"}}\n{\"id\":\"A\"}",
                "2  keys are not ascending",
            ),
            (
                FileName::ItemMods,
                r#"9 to Strength","type":"Suffix"},"set":"Item""#,
                r#"9 to Strength","type":"Suffix"},"set":1"#,
                "2  record does not have the shape of its file",
            ),
        ];
        assert_record_errors(&cases);
    }

    #[test]
    fn load_minion_cost_and_monster_life_records_out_of_shape_are_errors_in_their_record() {
        let cases = [
            (
                FileName::Minions,
                r#""spectreReservation":50}"#,
                "\"spectreReservation\":50}\n{\"id\":\"A\"}",
                "2 /name missing field",
            ),
            (
                FileName::Minions,
                r#""damage":0.75,"#,
                r#""damage":0.75,"hostile":true,"#,
                "1 /hostile unexpected field",
            ),
            (
                FileName::Constants,
                r#""monsterLifeTable":[15,20]"#,
                r#""monsterLifeTable":[15,"x"]"#,
                "1 /monsterLifeTable/#2 wrong value type",
            ),
            (
                FileName::Constants,
                r#"["G/MaceMace",false]"#,
                r#"["G/MaceMace",true]"#,
                "1 /characterMeleeSkills/One Hand Mace/One Hand Mace/#2 wrong value type",
            ),
            (
                FileName::Constants,
                r#""Divisor":60,"#,
                "",
                "1 /costs/#2/Divisor missing field",
            ),
        ];
        assert_record_errors(&cases);
    }

    const ARC_GEM_END: &str = r#""variantId":"Arc"}"#;

    fn zap_gem(game_id: &str) -> String {
        format!(
            "{ARC_GEM_END}\n{}",
            r#"{"gameId":"Metadata/G","gemType":"Spell","grantedEffectId":"ArcPlayer","grantedEffectIds":["ArcPlayer"],"id":"Metadata/Zap","name":"Zap","naturalMaxLevel":20,"reqDex":0,"reqInt":100,"reqStr":0,"tags":{"spell":true},"variantId":"Zap"}"#
                .replace("Metadata/G", game_id)
        )
    }

    #[test]
    fn load_fixture_gives_the_default_class_and_each_gem_by_its_game_id() {
        let mut fixture = Fixture::new().edit(FileName::Gems, ARC_GEM_END, &zap_gem("Metadata/A"));
        fixture.counts.gems = 2;
        let data = fixture.load().unwrap();
        assert_eq!(data.default_class_id(), 1);
        let id = |game_id| data.gem_by_game_id(game_id).map(|gem| &*gem.id);
        assert_eq!(
            [id("Metadata/A"), id("Metadata/G"), id("Metadata/Arc")],
            [Some("Metadata/Zap"), Some("Metadata/Arc"), None]
        );
    }

    #[test]
    fn load_unknown_default_class_or_repeated_game_id_is_an_error_in_its_record() {
        let repeated = zap_gem("Metadata/G");
        let cases = [
            (
                FileName::Tree,
                r#""DexClass":1"#,
                r#""DexClass":5"#,
                "1 /constants/classes/DexClass unknown class",
            ),
            (
                FileName::Tree,
                r#""classes":{"DexClass":1,"StrClass":1},"#,
                "",
                "1 /constants/classes missing field",
            ),
            (
                FileName::Gems,
                ARC_GEM_END,
                &repeated,
                "2 /gameId repeated game id",
            ),
        ];
        assert_record_errors(&cases);
    }

    /// Asserts that each `(file, from, to, want)` edit of the fixture fails to load with an error
    /// in a record of `file` that displays as `want`.
    fn assert_record_errors(cases: &[(FileName, &str, &str, &str)]) {
        for &(name, from, to, want) in cases {
            let err = Fixture::new().edit(name, from, to).load().unwrap_err();
            let Error::Record {
                file,
                record,
                path,
                problem,
            } = &err
            else {
                panic!("{to}: {err}");
            };
            assert_eq!(*file, name, "{to}");
            assert_eq!(format!("{record} {path} {problem}"), want, "{to}");
        }
    }

    #[test]
    fn load_weapon_tables_without_a_field_are_errors_in_the_constants_record() {
        for (from, want) in [
            (
                r#""flag":"Unarmed","#,
                "/weaponTypeInfo/None/flag missing field",
            ),
            (
                r#""PhysicalMin":2,"#,
                "/unarmedWeaponData/#6/PhysicalMin missing field",
            ),
        ] {
            let edited = Fixture::new().edit(FileName::Constants, from, "");
            let err = edited.load().unwrap_err();
            let Error::Record {
                file: FileName::Constants,
                record: 1,
                path,
                problem,
            } = &err
            else {
                panic!("{from}: {err}");
            };
            assert_eq!(format!("{path} {problem}"), want, "{from}");
        }
    }

    #[test]
    fn skill_whose_record_is_no_skill_loads_but_is_an_error_when_read() {
        let fixture = Fixture::new().edit(
            FileName::Skills,
            r#""levelRequirement":0"#,
            r#""levelRequirement":"x""#,
        );
        let data = fixture.load().unwrap();
        let err = data.skill("ArcPlayer").unwrap_err();
        let Error::Record {
            file,
            record,
            path,
            problem,
        } = &err
        else {
            panic!("{err}");
        };
        assert_eq!(
            format!("{file} {record} {path} {problem}"),
            "skills 1 /levels/#1/levelRequirement wrong value type"
        );
    }

    #[test]
    fn load_tree_of_another_version_than_the_manifest_is_an_error() {
        let other = Fixture::new().edit(FileName::Tree, "0_5", "0_4");
        assert!(matches!(other.load(), Err(Error::TreeVersion)));
        let missing = Fixture::new().edit(FileName::Tree, "treeVersion", "version");
        let err = missing.load().unwrap_err();
        let Error::Record { file, path, .. } = &err else {
            panic!("{err}");
        };
        assert_eq!((*file, path.as_str()), (FileName::Tree, "/treeVersion"));
    }

    #[test]
    fn load_counts_unlike_the_manifest_are_an_error() {
        let mut fixture = Fixture::new();
        fixture.counts.nodes = 3;
        let err = fixture.load().unwrap_err();
        assert!(
            matches!(
                err,
                Error::Count {
                    counted: Counted::Nodes,
                    found: 2,
                    listed: 3
                }
            ),
            "{err}"
        );
        fixture.counts.nodes = 2;
        fixture.counts.classes = 0;
        let err = fixture.load().unwrap_err();
        assert!(
            matches!(
                err,
                Error::Count {
                    counted: Counted::Classes,
                    found: 1,
                    listed: 0
                }
            ),
            "{err}"
        );
        fixture.counts.classes = 1;
        fixture.counts.item_mods = 3;
        let err = fixture.load().unwrap_err();
        assert!(
            matches!(
                err,
                Error::Count {
                    counted: Counted::ItemMods,
                    found: 2,
                    listed: 3
                }
            ),
            "{err}"
        );
        fixture.counts.item_mods = 2;
        fixture.counts.functions = 0;
        let err = fixture.load().unwrap_err();
        assert!(
            matches!(
                err,
                Error::Count {
                    counted: Counted::Functions,
                    found: 1,
                    listed: 0
                }
            ),
            "{err}"
        );
        fixture.counts.functions = 1;
        fixture.counts.config_options = 2;
        let err = fixture.load().unwrap_err();
        assert!(
            matches!(
                err,
                Error::Count {
                    counted: Counted::ConfigOptions,
                    found: 1,
                    listed: 2
                }
            ),
            "{err}"
        );
    }
}
