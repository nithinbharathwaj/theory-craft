//! The parser tables, loaded from the parser files of the manifest (design note 0007 §3.2).

use std::collections::BTreeMap;

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::Modifier;

use crate::error::{Counted, Error, RecordProblem};
use crate::game_data::{in_record, records, single_record};
use crate::manifest::{FileName, Manifest};
use crate::parser::fragment::{only_fields, split};
use crate::parser::{FlagType, Form, Fragment, NameEntry, PatternList};
use crate::read::{At, Problem};

/// A pattern table: its entries ascending by pattern bytes, each pattern once.
#[derive(Clone, Debug, PartialEq)]
pub struct PatternTable<V> {
    entries: Vec<(Box<str>, V)>,
}

impl<V> PatternTable<V> {
    /// The entries, ascending by pattern bytes.
    #[must_use]
    pub fn entries(&self) -> &[(Box<str>, V)] {
        &self.entries
    }

    /// The value of `pattern`, if the table has it.
    #[must_use]
    pub fn get(&self, pattern: &str) -> Option<&V> {
        self.entries
            .binary_search_by(|(key, _)| key.as_bytes().cmp(pattern.as_bytes()))
            .ok()
            .and_then(|index| self.entries.get(index))
            .map(|(_, value)| value)
    }

    /// The number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<V> Default for PatternTable<V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

/// The value of an entry of a table whose entries may be functions.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry<V> {
    /// A value PoB uses as it is.
    Static(V),
    /// A function PoB calls with the pattern's captures.
    Function(HandlerRef),
}

/// A function of the parser tables, as the functions file records it.
#[derive(Clone, Debug, PartialEq)]
pub struct HandlerRef {
    /// The function's key, `parser:<list>/<pattern>[/<path>]`.
    pub key: Box<str>,
    /// Where it is defined, `Modules/ModParser.lua:<line>`.
    pub site: Box<str>,
    /// The last line of its source.
    pub last_line: u32,
    /// The first 16 hex digits of the sha256 of its whitespace-normalised source.
    pub source_digest: Box<str>,
    /// Its upvalues, in index order.
    pub upvalues: Box<[Upvalue]>,
}

/// An upvalue of a [`HandlerRef`].
#[derive(Clone, Debug, PartialEq)]
pub struct Upvalue {
    /// Its name in ModParser.lua.
    pub name: Box<str>,
    /// What the function captured.
    pub value: Captured,
}

/// The value of an [`Upvalue`].
#[derive(Clone, Debug, PartialEq)]
pub enum Captured {
    /// A string, number, boolean or captured table, or the marker of a Lua function's own record
    /// in the functions file: `local:<name>` for a helper the parser's functions share, or
    /// `<key>/upvalue:<name>` for a closure of this function's own.
    Value(CanonValue),
    /// `nil`.
    Nil,
    /// A module local, a pattern table, a dumped list or a C function, named only.
    Named,
}

/// A radius jewel function of `jewelFuncList` (M5-20).
#[derive(Clone, Debug, PartialEq)]
pub struct JewelFunc {
    /// Its `type`, such as `Other`.
    pub kind: Box<str>,
    /// The function.
    pub func: HandlerRef,
}

/// An entry of `conquerorList`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conqueror {
    /// Its `id`.
    pub id: u32,
    /// Its `type`, such as `abyss`.
    pub kind: Box<str>,
}

/// A table from name to name, such as `gemIdLookup`.
pub type Lookup = BTreeMap<Box<str>, Box<str>>;

/// One of PoB's `data.affinities`: the affinity's mod tag and its bonus lines, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Affinity {
    /// Its `tag`, such as `energy_shield`.
    pub tag: Box<str>,
    /// Its lines: bonus `i` needs `i` equipped items with a mod of the tag.
    pub lines: Box<[Box<str>]>,
}

/// PoB's `ModFlag`, `KeywordFlag` and `SkillType` globals: table name to constant name to value.
pub type Enums = BTreeMap<Box<str>, BTreeMap<Box<str>, u64>>;

/// Every pattern table of PoB's mod parser, and the module locals and `data` fields its
/// functions read, typed (design note 0007 §3.2).
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct ParserTables {
    /// `baseCostTypes`.
    pub base_costs: PatternTable<NameEntry>,
    /// `costTypes`.
    pub costs: PatternTable<NameEntry>,
    /// `degenTypes`.
    pub degens: PatternTable<NameEntry>,
    /// `dmgTypes`.
    pub damage_types: PatternTable<Box<str>>,
    /// `flagTypes`.
    pub flag_types: PatternTable<FlagType>,
    /// `formList`.
    pub forms: PatternTable<Form>,
    /// `jewelFuncList`.
    pub jewel_funcs: PatternTable<JewelFunc>,
    /// `modFlagList`.
    pub mod_flags: PatternTable<Fragment>,
    /// `modNameList`.
    pub mod_names: PatternTable<NameEntry>,
    /// `modTagList`.
    pub mod_tags: PatternTable<Entry<Fragment>>,
    /// `penTypes`.
    pub penetrations: PatternTable<NameEntry>,
    /// `preFlagList`.
    pub pre_flags: PatternTable<Entry<Fragment>>,
    /// `preSkillNameList`.
    pub pre_skill_names: PatternTable<Fragment>,
    /// `regenTypes`.
    pub regens: PatternTable<NameEntry>,
    /// `skillNameList`.
    pub skill_names: PatternTable<Fragment>,
    /// `specialModList`.
    pub specials: PatternTable<Entry<Box<[Modifier]>>>,
    /// `statusToEffectMap`.
    pub status_effects: PatternTable<Box<str>>,
    /// `suffixTypes`.
    pub suffixes: PatternTable<Box<str>>,
    /// `unsupportedModList`.
    pub unsupported: PatternTable<bool>,
    /// The local `gemIdLookup`: lowercase gem name to skill id.
    pub gem_id_lookup: Lookup,
    /// The local `triggeredGemIdLookup`: lowercase name to the skill id of a unique's triggered
    /// skill.
    pub triggered_gem_id_lookup: Lookup,
    /// The local `conquerorList`, by lowercase name.
    pub conquerors: BTreeMap<Box<str>, Conqueror>,
    /// The local `itemSkillByName`: an item-granted skill's name to its skill id, for names
    /// exactly one such skill has.
    pub item_skill_by_name: Lookup,
    /// `data.gemForBaseName`, at the `<skill name> support` names the parser reads: name to gem
    /// id.
    pub gem_for_base_name: Lookup,
    /// `data.nonDamagingAilmentTypeList`.
    pub non_damaging_ailment_types: Box<[Box<str>]>,
    /// `data.gemForSkill`: skill id to the id of the gem that grants it.
    pub gem_for_skill: Lookup,
    /// `data.affinities`, by lowercase name.
    pub affinities: BTreeMap<Box<str>, Affinity>,
    /// The `label` of each of `data.jewelRadius`, in PoB's order.
    pub jewel_radius_labels: Box<[Box<str>]>,
    /// The parser's records of the functions file, by key: the functions of its tables, the
    /// closures they capture (`<owner key>/upvalue:<name>`) and the helpers they share
    /// (`local:<name>`). Every function upvalue of a record names another record here.
    pub functions: BTreeMap<Box<str>, HandlerRef>,
    /// PoB's `ModFlag`, `KeywordFlag` and `SkillType` globals, which the functions read.
    pub enums: Enums,
}

/// Pushes `(pattern, value)` onto `table`, whose patterns must stay ascending.
fn push<V>(table: &mut PatternTable<V>, pattern: &str, value: V) -> Result<(), RecordProblem> {
    if table
        .entries
        .last()
        .is_some_and(|(last, _)| last.as_bytes() >= pattern.as_bytes())
    {
        return Err(RecordProblem::PatternOrder);
    }
    table.entries.push((pattern.into(), value));
    Ok(())
}

impl ParserTables {
    /// Loads the parser files listed in `manifest`, and the parser's records of the functions
    /// file; `file` gives a file's bytes by its manifest path.
    ///
    /// # Errors
    ///
    /// [`Error::MissingFile`], [`Error::Digest`] or [`Error::Records`] when a file is missing or
    /// is not the one the manifest lists; [`Error::Record`] at the first value that does not
    /// decode into its table's type (a fragment key `parseMod` does not read included), a
    /// function marker without a record, or a pattern not above the previous one of its table;
    /// [`Error::Count`] when a table has another number of entries than the manifest counts.
    pub fn load<'a>(
        manifest: &Manifest,
        file: impl Fn(&str) -> Option<&'a [u8]>,
    ) -> Result<Self, Error> {
        let handlers = handlers(manifest, &file)?;
        let mut tables = Self::default();
        let name = FileName::ParserPatterns;
        let mut counts = BTreeMap::new();
        for (record, value) in (1..).zip(records(manifest, name, &file)?) {
            let list = tables
                .add(&At::root(&value), &handlers)
                .map_err(in_record(name, record))?;
            *counts.entry(list).or_insert(0) += 1;
        }
        for list in PatternList::ALL {
            let found = counts.get(&list).copied().unwrap_or(0);
            let listed = manifest.parser.counts.get(&list).copied().unwrap_or(0);
            if found != listed {
                return Err(Error::Count {
                    counted: Counted::ParserEntries(list),
                    found,
                    listed,
                });
            }
        }
        let locals = single_record(manifest, FileName::ParserLocals, &file)?;
        tables
            .read_locals(&At::root(&locals))
            .map_err(in_record(FileName::ParserLocals, 1))?;
        let globals = single_record(manifest, FileName::ParserGlobals, &file)?;
        tables
            .read_globals(&At::root(&globals))
            .map_err(in_record(FileName::ParserGlobals, 1))?;
        let enums = single_record(manifest, FileName::Enums, &file)?;
        tables.enums = read_enums(&At::root(&enums)).map_err(in_record(FileName::Enums, 1))?;
        tables.functions = handlers;
        Ok(tables)
    }

    /// Adds the patterns file record `at` to its table; returns the table.
    fn add(
        &mut self,
        at: &At<'_>,
        handlers: &BTreeMap<Box<str>, HandlerRef>,
    ) -> Result<PatternList, Problem> {
        let list_at = at.field("list")?;
        let list = PatternList::from_pob(list_at.str()?)
            .map_or_else(|| list_at.fail(RecordProblem::WrongType), Ok)?;
        let pattern_at = at.field("pattern")?;
        let pattern = pattern_at.str()?;
        let value = at.field("value")?;
        let handler = |func: &At<'_>| match func.value() {
            CanonValue::Function { key, .. } => handlers
                .get(key.as_str())
                .cloned()
                .map_or_else(|| func.fail(RecordProblem::NoFunctionRecord), Ok),
            _ => func.fail(RecordProblem::WrongType),
        };
        let entry = |decode: fn(&At<'_>) -> Result<Fragment, Problem>| match value.value() {
            CanonValue::Function { .. } => handler(&value).map(Entry::Function),
            _ => decode(&value).map(Entry::Static),
        };
        let pushed = match list {
            PatternList::BaseCost => {
                push(&mut self.base_costs, pattern, NameEntry::decode(&value)?)
            }
            PatternList::Cost => push(&mut self.costs, pattern, NameEntry::decode(&value)?),
            PatternList::Degen => push(&mut self.degens, pattern, NameEntry::decode(&value)?),
            PatternList::DamageType => push(&mut self.damage_types, pattern, value.text()?),
            PatternList::Flag => push(&mut self.flag_types, pattern, FlagType::decode(&value)?),
            PatternList::Form => push(&mut self.forms, pattern, Form::decode(&value)?),
            PatternList::JewelFunc => {
                only_fields(&value, &["func", "type"])?;
                let jewel = JewelFunc {
                    kind: value.field("type")?.text()?,
                    func: handler(&value.field("func")?)?,
                };
                push(&mut self.jewel_funcs, pattern, jewel)
            }
            PatternList::ModFlag => push(&mut self.mod_flags, pattern, Fragment::decode(&value)?),
            PatternList::ModName => push(&mut self.mod_names, pattern, NameEntry::decode(&value)?),
            PatternList::ModTag => push(&mut self.mod_tags, pattern, entry(Fragment::decode)?),
            PatternList::Penetration => {
                push(&mut self.penetrations, pattern, NameEntry::decode(&value)?)
            }
            PatternList::PreFlag => push(&mut self.pre_flags, pattern, entry(Fragment::decode)?),
            PatternList::PreSkillName => push(
                &mut self.pre_skill_names,
                pattern,
                Fragment::decode(&value)?,
            ),
            PatternList::Regen => push(&mut self.regens, pattern, NameEntry::decode(&value)?),
            PatternList::SkillName => {
                push(&mut self.skill_names, pattern, Fragment::decode(&value)?)
            }
            PatternList::Special => push(&mut self.specials, pattern, special(&value, handler)?),
            PatternList::StatusEffect => push(&mut self.status_effects, pattern, value.text()?),
            PatternList::Suffix => push(&mut self.suffixes, pattern, value.text()?),
            PatternList::Unsupported => push(&mut self.unsupported, pattern, value.bool()?),
        };
        pushed.or_else(|problem| pattern_at.fail(problem))?;
        Ok(list)
    }

    /// Reads `locals.json`: exactly the module locals the functions read.
    fn read_locals(&mut self, at: &At<'_>) -> Result<(), Problem> {
        only_fields(
            at,
            &[
                "conquerorList",
                "gemIdLookup",
                "itemSkillByName",
                "triggeredGemIdLookup",
            ],
        )?;
        self.gem_id_lookup = lookup(&at.field("gemIdLookup")?)?;
        self.triggered_gem_id_lookup = lookup(&at.field("triggeredGemIdLookup")?)?;
        if let Some(names) = at.opt_field("itemSkillByName")? {
            self.item_skill_by_name = unique_names(&names)?;
        }
        for (key, conqueror) in at.field("conquerorList")?.entries()? {
            let CanonKey::Str(name) = key else {
                return conqueror.fail(RecordProblem::UnexpectedField);
            };
            only_fields(&conqueror, &["id", "type"])?;
            let entry = Conqueror {
                id: conqueror.field("id")?.u32()?,
                kind: conqueror.field("type")?.text()?,
            };
            self.conquerors.insert(name.as_str().into(), entry);
        }
        Ok(())
    }

    /// Reads `globals.json`: exactly the `data` fields the functions read that the data dump
    /// does not hold.
    fn read_globals(&mut self, at: &At<'_>) -> Result<(), Problem> {
        only_fields(at, &["data", "reads"])?;
        let data = at.field("data")?;
        only_fields(
            &data,
            &[
                "affinities",
                "gemForBaseName",
                "gemForSkill",
                "jewelRadius",
                "nonDamagingAilmentTypeList",
            ],
        )?;
        self.gem_for_base_name = lookup(&data.field("gemForBaseName")?)?;
        self.non_damaging_ailment_types =
            data.field("nonDamagingAilmentTypeList")?.list(At::text)?;
        if let Some(gems) = data.opt_field("gemForSkill")? {
            self.gem_for_skill = lookup(&gems)?;
        }
        if let Some(affinities) = data.opt_field("affinities")? {
            self.affinities = named(&affinities, affinity)?;
        }
        if let Some(radii) = data.opt_field("jewelRadius")? {
            self.jewel_radius_labels = radii.list(|radius| radius.field("label")?.text())?;
        }
        Ok(())
    }
}

/// A special entry: a function or a list of mods.
fn special(
    value: &At<'_>,
    handler: impl Fn(&At<'_>) -> Result<HandlerRef, Problem>,
) -> Result<Entry<Box<[Modifier]>>, Problem> {
    if let CanonValue::Function { .. } = value.value() {
        return handler(value).map(Entry::Function);
    }
    let mods: Result<Box<[Modifier]>, Problem> = value.items()?.iter().map(At::modifier).collect();
    mods.map(Entry::Static)
}

/// A table of strings by string key.
fn lookup(at: &At<'_>) -> Result<Lookup, Problem> {
    named(at, At::text)
}

/// A table of strings by string key in which `false` marks a key several values claim; those
/// keys are left out.
fn unique_names(at: &At<'_>) -> Result<Lookup, Problem> {
    let names = named(at, |value| match value.value() {
        CanonValue::Bool(false) => Ok(None),
        _ => value.text().map(Some),
    })?;
    Ok(names
        .into_iter()
        .filter_map(|(name, id)| Some((name, id?)))
        .collect())
}

/// An entry of `data.affinities`: its lines `1..n` and its `tag`.
fn affinity(at: &At<'_>) -> Result<Affinity, Problem> {
    let (items, fields) = split(at)?;
    if let Some((_, extra)) = fields.iter().find(|(name, _)| *name != "tag") {
        return extra.fail(RecordProblem::UnexpectedField);
    }
    Ok(Affinity {
        tag: at.field("tag")?.text()?,
        lines: items.iter().map(At::text).collect::<Result<_, _>>()?,
    })
}

/// The `ModFlag`, `KeywordFlag` and `SkillType` tables, each of integer values by name.
fn read_enums(at: &At<'_>) -> Result<Enums, Problem> {
    only_fields(at, &["KeywordFlag", "ModFlag", "SkillType"])?;
    named(at, |table| named(table, At::bits))
}

/// The string-keyed entries of the table at `at`, each value read by `read`.
fn named<'a, T>(
    at: &At<'a>,
    read: impl Fn(&At<'a>) -> Result<T, Problem>,
) -> Result<BTreeMap<Box<str>, T>, Problem> {
    at.entries()?
        .into_iter()
        .map(|(key, value)| match key {
            CanonKey::Str(name) => Ok((name.as_str().into(), read(&value)?)),
            CanonKey::Int(_) => value.fail(RecordProblem::UnexpectedField),
        })
        .collect()
}

/// The parser's function records of the functions file, by key: those of its tables, the
/// closures they capture and the helpers they share (keyed `local:`). Each function upvalue must
/// be bound to a record.
fn handlers<'a>(
    manifest: &Manifest,
    file: &impl Fn(&str) -> Option<&'a [u8]>,
) -> Result<BTreeMap<Box<str>, HandlerRef>, Error> {
    let name = FileName::Functions;
    let values = records(manifest, name, file)?;
    let mut handlers = BTreeMap::new();
    for (record, value) in (1..).zip(&values) {
        let at = At::root(value);
        let read = || -> Result<Option<HandlerRef>, Problem> {
            let key = at.field("key")?.text()?;
            if !key.starts_with("parser:") && !key.starts_with("local:") {
                return Ok(None);
            }
            handler_ref(&at, key).map(Some)
        };
        if let Some(handler) = read().map_err(in_record(name, record))? {
            handlers.insert(handler.key.clone(), handler);
        }
    }
    for (record, value) in (1..).zip(&values) {
        let at = At::root(value);
        let key = at.field("key").and_then(|key| key.text());
        if key.is_ok_and(|key| handlers.contains_key(&key)) {
            bound(&at, &handlers).map_err(in_record(name, record))?;
        }
    }
    Ok(handlers)
}

/// Checks that each function upvalue of the function record `at` is bound to one of `handlers`.
fn bound(at: &At<'_>, handlers: &BTreeMap<Box<str>, HandlerRef>) -> Result<(), Problem> {
    for upvalue in at.field("upvalues")?.items()? {
        if let Some(func) = upvalue.opt_field("value")?
            && let CanonValue::Function { key, .. } = func.value()
            && !handlers.contains_key(key.as_str())
        {
            return func.fail(RecordProblem::NoFunctionRecord);
        }
    }
    Ok(())
}

/// The function record `at`, keyed `key`.
fn handler_ref(at: &At<'_>, key: Box<str>) -> Result<HandlerRef, Problem> {
    let fields = ["key", "last_line", "site", "source_digest", "upvalues"];
    only_fields(at, &fields)?;
    let upvalues = at.field("upvalues")?.list(|upvalue| {
        only_fields(upvalue, &["name", "nil", "value"])?;
        let nil = upvalue
            .opt_field("nil")?
            .map(|nil| nil.bool())
            .transpose()?;
        let value = match (upvalue.opt_field("value")?, nil) {
            (Some(value), None) => Captured::Value(value.value().clone()),
            (None, Some(true)) => Captured::Nil,
            (None, None) => Captured::Named,
            (_, Some(_)) => return upvalue.fail(RecordProblem::UnexpectedField),
        };
        Ok(Upvalue {
            name: upvalue.field("name")?.text()?,
            value,
        })
    })?;
    Ok(HandlerRef {
        key,
        site: at.field("site")?.text()?,
        last_line: at.field("last_line")?.u32()?,
        source_digest: at.field("source_digest")?.text()?,
        upvalues,
    })
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const FUNC: &str = r#"{"$fn":"Modules/ModParser.lua:9","key":"parser:specialModList/^x$"}"#;

    fn handler() -> HandlerRef {
        HandlerRef {
            key: "parser:specialModList/^x$".into(),
            site: "Modules/ModParser.lua:9".into(),
            last_line: 11,
            source_digest: "0123456789abcdef".into(),
            upvalues: Box::from([Upvalue {
                name: "skillName".into(),
                value: Captured::Value(CanonValue::Str("Arc".into())),
            }]),
        }
    }

    /// Adds each `(list, pattern, value)` record in turn; the first problem as `path problem`.
    fn add_all(tables: &mut ParserTables, records: &[(&str, &str, &str)]) -> Result<(), String> {
        let bound = handler();
        let handlers = BTreeMap::from([(bound.key.clone(), bound)]);
        for (list, pattern, value) in records {
            let text = format!(r#"{{"list":"{list}","pattern":"{pattern}","value":{value}}}"#);
            let record = canon::decode(text.as_bytes()).unwrap();
            tables
                .add(&At::root(&record), &handlers)
                .map_err(|Problem { path, problem }| format!("{path} {problem}"))?;
        }
        Ok(())
    }

    #[test]
    fn add_puts_each_entry_in_its_table_and_binds_its_function() {
        const GAPPED: &str = r##"[{"#2":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"A","type":"BASE","value":1}]"##;
        let one = &GAPPED[1..GAPPED.len() - 1];
        let twice_gapped = format!("[{one},{one}]");
        let mut tables = ParserTables::default();
        let records = [
            ("formList", "^(%d+)%% increased", r#""INC""#),
            (
                "modTagList",
                " on hit",
                r#"{"tag":{"type":"Condition","var":"Hit"}}"#,
            ),
            ("specialModList", "^a$", r#"{"$t":"empty"}"#),
            ("specialModList", "^tornado$", GAPPED),
            ("specialModList", "^twice gapped$", twice_gapped.as_str()),
            ("specialModList", "^x$", FUNC),
        ];
        add_all(&mut tables, &records).unwrap();
        assert_eq!(tables.forms.get("^(%d+)%% increased"), Some(&Form::Inc));
        assert_eq!(tables.forms.get("^(%d+)%% more"), None);
        assert!(matches!(
            tables.mod_tags.get(" on hit"),
            Some(Entry::Static(_))
        ));
        assert_eq!(
            tables.specials.get("^a$"),
            Some(&Entry::Static(Box::default()))
        );
        let gapped = |pattern| match tables.specials.get(pattern) {
            Some(Entry::Static(mods)) => mods
                .iter()
                .map(|modifier| modifier.slots().map(|slot| slot.is_some()).collect())
                .collect::<Vec<Vec<bool>>>(),
            other => panic!("{pattern}: {other:?}"),
        };
        assert_eq!(gapped("^tornado$"), [[false, true]]);
        assert_eq!(gapped("^twice gapped$"), [[false, true], [false, true]]);
        assert_eq!(
            tables.specials.get("^x$"),
            Some(&Entry::Function(handler()))
        );
        assert_eq!(tables.specials.len(), 4);
    }

    #[test]
    fn function_records_read_each_upvalue_and_bind_its_functions() {
        let record = |upvalues: &str| {
            let text = format!(
                r#"{{"key":"parser:x","last_line":2,"site":"Modules/ModParser.lua:1","source_digest":"0123456789abcdef","upvalues":{upvalues}}}"#
            );
            canon::decode(text.as_bytes()).unwrap()
        };
        let helper = r#"{"$fn":"Data/Global.lua:1","key":"local:and2"}"#;
        let value = record(&format!(
            r#"[{{"name":"f","value":{helper}}},{{"name":"factor","nil":true}},{{"name":"mod"}}]"#
        ));
        let read = handler_ref(&At::root(&value), "parser:x".into()).unwrap();
        let captured: Vec<&Captured> = read.upvalues.iter().map(|u| &u.value).collect();
        assert!(matches!(
            captured[..],
            [
                Captured::Value(CanonValue::Function { .. }),
                Captured::Nil,
                Captured::Named
            ]
        ));
        let named = |key: &str| (Box::from(key), read.clone());
        let fail = |found: &Result<(), Problem>| {
            found
                .as_ref()
                .map_err(|Problem { path, problem }| format!("{path} {problem}"))
                .err()
        };
        let handlers = BTreeMap::from([named("parser:x"), named("local:and2")]);
        assert_eq!(fail(&bound(&At::root(&value), &handlers)), None);
        let handlers = BTreeMap::from([named("parser:x")]);
        assert_eq!(
            fail(&bound(&At::root(&value), &handlers)).as_deref(),
            Some("/upvalues/#1/value function has no record")
        );
        for bad in [
            r#"[{"name":"f","nil":false}]"#,
            r#"[{"name":"f","nil":true,"value":1}]"#,
        ] {
            let value = record(bad);
            assert!(
                handler_ref(&At::root(&value), "parser:x".into()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn add_fails_closed_at_the_path_of_the_first_problem() {
        let unbound = r#"{"$fn":"Modules/ModParser.lua:9","key":"parser:specialModList/^y$"}"#;
        let cases = [
            (
                vec![("formlist", "^a", r#""INC""#)],
                "/list wrong value type",
            ),
            (vec![("formList", "^a", FUNC)], "/value wrong value type"),
            (
                vec![(
                    "specialModList",
                    "^tornado$",
                    r##"[{"#2":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"A","type":"BASE","value":1},{"name":"Life"}]"##,
                )],
                "/value/#2 invalid mod",
            ),
            (
                vec![("specialModList", "^y$", unbound)],
                "/value function has no record",
            ),
            (
                vec![("modFlagList", "x", r#"{"flag":1}"#)],
                "/value/flag unexpected field",
            ),
            (
                vec![("jewelFuncList", "x", r#"{"func":1,"type":"Other"}"#)],
                "/value/func wrong value type",
            ),
            (
                vec![
                    ("dmgTypes", "fire", r#""Fire""#),
                    ("dmgTypes", "cold", r#""Cold""#),
                ],
                "/pattern patterns are not ascending",
            ),
            (
                vec![
                    ("dmgTypes", "fire", r#""Fire""#),
                    ("dmgTypes", "fire", r#""Fire""#),
                ],
                "/pattern patterns are not ascending",
            ),
        ];
        for (records, want) in cases {
            let got = add_all(&mut ParserTables::default(), &records).unwrap_err();
            assert_eq!(got, want, "{records:?}");
        }
    }

    const LOCALS: &str = r#"{"conquerorList":{"amanamu":{"id":1,"type":"abyss"}},"gemIdLookup":{"arc":"ArcPlayer"},"triggeredGemIdLookup":{"$t":"empty"}}"#;
    const GLOBALS: &str = r#"{"data":{"gemForBaseName":{"arc support":"G"},"nonDamagingAilmentTypeList":["Chill"]},"reads":{"skills":"data_dump"}}"#;

    fn read(text: &str, globals: bool) -> Result<ParserTables, String> {
        let value = canon::decode(text.as_bytes()).unwrap();
        let mut tables = ParserTables::default();
        let at = At::root(&value);
        let result = if globals {
            tables.read_globals(&at)
        } else {
            tables.read_locals(&at)
        };
        result
            .map(|()| tables)
            .map_err(|Problem { path, problem }| format!("{path} {problem}"))
    }

    #[test]
    fn locals_and_globals_read_the_optional_fields_when_present() {
        assert!(read(LOCALS, false).unwrap().item_skill_by_name.is_empty());
        let locals = LOCALS.replace(
            r#""triggeredGemIdLookup""#,
            r#""itemSkillByName":{"Arc":"ArcPlayer","Twin":false},"triggeredGemIdLookup""#,
        );
        assert_eq!(
            read(&locals, false).unwrap().item_skill_by_name,
            Lookup::from([("Arc".into(), "ArcPlayer".into())])
        );
        let tables = read(GLOBALS, true).unwrap();
        assert!(tables.gem_for_skill.is_empty() && tables.affinities.is_empty());
        let globals = GLOBALS.replace(
            r#""nonDamagingAilmentTypeList""#,
            r##""affinities":{"aegis affinity":{"#1":"+1 to Armour","#2":"","tag":"defences"}},"gemForSkill":{"ArcPlayer":"G"},"jewelRadius":[{"inner":0,"label":"Small"}],"nonDamagingAilmentTypeList""##,
        );
        let tables = read(&globals, true).unwrap();
        let aegis = Affinity {
            tag: "defences".into(),
            lines: ["+1 to Armour".into(), "".into()].into(),
        };
        assert_eq!(
            tables.affinities,
            BTreeMap::from([("aegis affinity".into(), aegis)])
        );
        assert_eq!(
            tables.gem_for_skill,
            Lookup::from([("ArcPlayer".into(), "G".into())])
        );
        assert_eq!(*tables.jewel_radius_labels, [Box::from("Small")]);
        assert_eq!(
            read(
                &globals.replace(r#""tag":"defences""#, r#""tag":"defences","x":1"#),
                true
            )
            .unwrap_err(),
            "/data/affinities/aegis affinity/x unexpected field"
        );
    }

    #[test]
    fn locals_and_globals_read_exactly_the_fields_the_functions_read() {
        let tables = read(LOCALS, false).unwrap();
        assert_eq!(
            tables.gem_id_lookup,
            Lookup::from([("arc".into(), "ArcPlayer".into())])
        );
        assert!(tables.triggered_gem_id_lookup.is_empty());
        let abyss = Conqueror {
            id: 1,
            kind: "abyss".into(),
        };
        assert_eq!(
            tables.conquerors,
            BTreeMap::from([("amanamu".into(), abyss)])
        );
        let tables = read(GLOBALS, true).unwrap();
        assert_eq!(tables.gem_for_base_name.len(), 1);
        assert_eq!(*tables.non_damaging_ailment_types, [Box::from("Chill")]);
        let fails = [
            (
                LOCALS.replace("conquerorList", "conquerors"),
                false,
                "/conquerors unexpected field",
            ),
            (
                LOCALS.replace(r#""id":1"#, r#""id":-1"#),
                false,
                "/conquerorList/amanamu/id wrong value type",
            ),
            (
                LOCALS.replace(r#""ArcPlayer""#, "1"),
                false,
                "/gemIdLookup/arc wrong value type",
            ),
            (
                GLOBALS.replace(r#""Chill""#, "1"),
                true,
                "/data/nonDamagingAilmentTypeList/#1 wrong value type",
            ),
            (
                GLOBALS.replace("gemForBaseName", "costs"),
                true,
                "/data/costs unexpected field",
            ),
        ];
        for (text, globals, want) in fails {
            assert_eq!(read(&text, globals).unwrap_err(), want, "{text}");
        }
    }
}
