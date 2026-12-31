//! The lines an item's socketed runes grant, PoB's `UpdateRunes`: each rune's lines for the
//! item's augment types, the lines of one stat combined, in stat order.
//!
//! Behaviour reference: Classes/Item.lua ItemClass:UpdateRunes (lines 2299-2371),
//! ItemClass:GetSocketedAugmentTypes (lines 2542-2558), ItemClass:ParseRaw § socketed augment
//! types (lines 1298, 1324-1325, 1382-1386) @ 868135ae

// Behaviour reference: Classes/Item.lua ItemClass:ParseRaw § socketed augment types
// (lines 1350-1364) @ 60e8e7c4

use std::collections::{BTreeMap, BTreeSet};

use tc_core::calc::pob_math::lua::tostring;
use tc_data::{ItemBase, Rune, RuneLines};

pub(crate) mod infer;

/// The runes and soul cores, by name.
#[derive(Clone, Debug, Default)]
pub struct RuneCatalog<'a> {
    by_name: BTreeMap<&'a str, &'a Rune>,
}

impl<'a> RuneCatalog<'a> {
    /// Indexes `runes` by name.
    #[must_use]
    pub fn new(runes: &'a [Rune]) -> Self {
        Self {
            by_name: runes.iter().map(|rune| (&*rune.name, rune)).collect(),
        }
    }

    /// The rune named `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&'a Rune> {
        self.by_name.get(name).copied()
    }

    /// Whether every one of `runes` is `None` or a rune the catalog knows.
    pub(crate) fn knows_all(&self, runes: &[Box<str>]) -> bool {
        runes
            .iter()
            .all(|name| &**name == "None" || self.by_name.contains_key(&**name))
    }
}

/// The slot types an item's runes grant their lines for.
#[derive(Debug, Default)]
pub(crate) struct AugmentTypes {
    /// `weapon`, `armour` or `caster`, if the base is one.
    broad: Option<&'static str>,
    /// The base's own type, such as `helmet`, `buckler` or `quarterstaff`.
    specific: String,
    /// The types a soul core also grants its lines for.
    soul_cores: BTreeSet<String>,
}

/// What the item's lines say of its augment types, as they are read: the last type it gains
/// bonuses as, and the types its soul cores also count as.
#[derive(Debug, Default)]
pub(crate) struct AugmentOverrides {
    specific: Option<String>,
    soul_cores: BTreeSet<String>,
}

const TOWER_SHIELD: &str = "tower shield";

impl AugmentOverrides {
    /// Notes what the line `line` says of the item's augment types, if anything.
    pub(crate) fn read(&mut self, line: &str, base: Option<&ItemBase>) {
        let line = line.to_lowercase();
        if let Some(kind) = as_though(
            &line,
            "this item gains bonuses from socketed items as though it was ",
        ) {
            match &*kind {
                "shield" if base.is_some_and(|base| &*base.kind == "Shield") => {}
                "shield" => self.specific = Some(TOWER_SHIELD.to_owned()),
                _ => self.specific = Some(kind),
            }
        } else if let Some(kind) = as_though(
            &line,
            "this item gains bonuses from socketed soul cores as though it was also ",
        ) {
            match &*kind {
                "shield" if base.is_some_and(|base| base.has_tag("shield")) => {}
                "shield" => {
                    self.soul_cores.insert(TOWER_SHIELD.to_owned());
                }
                _ => {
                    self.soul_cores.insert(kind);
                }
            }
        }
    }
}

impl AugmentTypes {
    /// The types of `base`, changed by what the item's lines said as they were read.
    pub(crate) fn of(base: &ItemBase, overrides: &AugmentOverrides) -> Self {
        let soul_cores = overrides.soul_cores.clone();
        if let Some(specific) = overrides.specific.clone() {
            return Self {
                broad: Some("armour"),
                specific,
                soul_cores,
            };
        }
        let broad = if base.weapon.is_some() {
            Some("weapon")
        } else if base.armour.is_some() {
            Some("armour")
        } else if ["wand", "staff", "sceptre"]
            .iter()
            .any(|tag| base.has_tag(tag))
        {
            Some("caster")
        } else {
            None
        };
        let kind = base.kind.to_lowercase();
        let sub = base.sub_type.as_deref().map(str::to_lowercase);
        let specific = match (kind.as_str(), sub.as_deref()) {
            (_, Some("warstaff")) => "quarterstaff".to_owned(),
            ("shield", Some("armour")) => "tower shield".to_owned(),
            ("shield", Some("evasion")) => "buckler".to_owned(),
            ("shield", Some("armour/evasion")) => "targe".to_owned(),
            ("shield", Some("armour/energy shield")) => "crest shield".to_owned(),
            _ => kind,
        };
        Self {
            broad,
            specific,
            soul_cores,
        }
    }
}

impl AugmentTypes {
    /// How many types the item's soul cores also count as.
    pub(crate) fn soul_core_count(&self) -> usize {
        self.soul_cores.len()
    }

    /// The types the item's soul cores also count as, in name order.
    pub(crate) fn soul_core_types(&self) -> impl Iterator<Item = &str> {
        self.soul_cores.iter().map(String::as_str)
    }

    /// Whether a rune's slot of `slot_type` and augment `kind` applies to the item.
    fn takes(&self, slot_type: &str, kind: &str) -> bool {
        self.broad == Some(slot_type)
            || self.specific == slot_type
            || (kind == "SoulCore" && self.soul_cores.contains(slot_type))
    }
}

/// The rest of `line` after `prefix` and Lua's `a? ?(.+)$`, which backtracks the optional `a`
/// and space to leave a capture.
fn as_though(line: &str, prefix: &str) -> Option<String> {
    let rest = line.strip_prefix(prefix)?;
    let a = rest.strip_prefix('a');
    [
        a.and_then(|r| r.strip_prefix(' ')),
        a,
        rest.strip_prefix(' '),
        Some(rest),
    ]
    .into_iter()
    .flatten()
    .find(|capture| !capture.is_empty())
    .map(str::to_owned)
}

/// One line the socketed runes grant.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RuneLine {
    /// The line as shown, `Bonded: ` first for a bonded line.
    pub display: String,
    /// The stat order it sorts and combines by.
    pub order: f64,
    /// Whether it is a bonded line.
    pub bonded: bool,
    /// The kind of augment that grants it, such as `Rune` or `SoulCore`.
    pub kind: Box<str>,
}

impl RuneLine {
    /// The text the mod parser reads: the line without `Bonded: `.
    pub(crate) fn parse_text(&self) -> &str {
        if self.bonded {
            self.display
                .strip_prefix("Bonded:")
                .map_or(&*self.display, str::trim_start)
        } else {
            &self.display
        }
    }
}

/// Two lines of one stat that PoB combines hold different numbers of values, which PoB fails on.
#[derive(Debug, PartialEq)]
pub(crate) struct UnevenValues;

/// The lines of the first `sockets` of `runes` for `types`, those of one kind, bondedness and
/// stat order combined by adding their values, in stat order.
pub(crate) fn rune_lines(
    catalog: &RuneCatalog<'_>,
    runes: &[Box<str>],
    sockets: usize,
    types: &AugmentTypes,
) -> Result<Vec<RuneLine>, UnevenValues> {
    let order: Vec<&str> = types.soul_cores.iter().map(String::as_str).collect();
    gather(catalog, runes, sockets, types, &order)
}

/// [`rune_lines`] with the soul core types gathered in `soul_core_order`.
fn gather(
    catalog: &RuneCatalog<'_>,
    runes: &[Box<str>],
    sockets: usize,
    types: &AugmentTypes,
    soul_core_order: &[&str],
) -> Result<Vec<RuneLine>, UnevenValues> {
    let mut lines: Vec<RuneLine> = Vec::new();
    for name in runes.iter().take(sockets) {
        let Some(rune) = catalog.by_name.get(&**name) else {
            continue;
        };
        let slot = |key: &str| rune.slots.get(key);
        let soul_cores = soul_core_order
            .iter()
            .filter_map(|kind| slot(kind))
            .filter(|slot| &*slot.kind == "SoulCore");
        let gathered = types
            .broad
            .and_then(slot)
            .into_iter()
            .chain(slot(&types.specific))
            .chain(soul_cores);
        for slot in gathered {
            let mut add = |lines_of: &RuneLines, bonded: bool| {
                for (at, line) in lines_of.lines.iter().enumerate() {
                    let order = lines_of.stat_order.get(at).copied().unwrap_or(0.0);
                    add_line(&mut lines, line, order, bonded, &slot.kind)?;
                }
                Ok(())
            };
            add(&slot.lines, false)?;
            if let Some(bonded) = &slot.bonded {
                add(bonded, true)?;
            }
        }
    }
    Ok(lines)
}

/// The most soul core types whose orders [`soul_core_order_shows`] tries, 24 orders; past it,
/// the order is taken to show.
const MAX_ORDERED_TYPES: usize = 4;

/// Whether the order PoB gathers soul core types in, its hash order, can change the lines of
/// [`rune_lines`]: whether some order of the types a socketed soul core has lines for gives
/// other lines than this crate's order.
pub(crate) fn soul_core_order_shows(
    catalog: &RuneCatalog<'_>,
    runes: &[Box<str>],
    sockets: usize,
    types: &AugmentTypes,
) -> bool {
    let shared = runes
        .iter()
        .take(sockets)
        .filter_map(|name| catalog.by_name.get(&**name))
        .any(|rune| {
            let own = types.soul_cores.iter().filter(|kind| {
                rune.slots
                    .get(kind.as_str())
                    .is_some_and(|slot| &*slot.kind == "SoulCore")
            });
            own.count() > 1
        });
    if !shared {
        return false;
    }
    let mut order: Vec<&str> = types.soul_cores.iter().map(String::as_str).collect();
    if order.len() > MAX_ORDERED_TYPES {
        return true;
    }
    let ours = rune_lines(catalog, runes, sockets, types);
    permutations(&mut order, &mut |order| {
        gather(catalog, runes, sockets, types, order) != ours
    })
}

/// Whether `test` holds for some order of `items`, by Heap's algorithm.
fn permutations(items: &mut [&str], test: &mut impl FnMut(&[&str]) -> bool) -> bool {
    fn heap(k: usize, items: &mut [&str], test: &mut impl FnMut(&[&str]) -> bool) -> bool {
        if k <= 1 {
            return test(items);
        }
        for i in 0..k {
            if heap(k - 1, items, test) {
                return true;
            }
            let swap = if k.is_multiple_of(2) { i } else { 0 };
            items.swap(swap, k - 1);
        }
        false
    }
    heap(items.len(), items, test)
}

/// Adds `line` to `lines`: into the line of the same kind, bondedness and order by adding
/// values, else before the first line of a higher order.
fn add_line(
    lines: &mut Vec<RuneLine>,
    line: &str,
    order: f64,
    bonded: bool,
    kind: &str,
) -> Result<(), UnevenValues> {
    let display = if bonded {
        format!("Bonded: {line}")
    } else {
        line.to_owned()
    };
    let same = |other: &&mut RuneLine| {
        &*other.kind == kind && other.bonded == bonded && other.order.to_bits() == order.to_bits()
    };
    if let Some(existing) = lines.iter_mut().find(same) {
        existing.display = combine(&existing.display, &display)?;
        return Ok(());
    }
    let at = lines
        .iter()
        .position(|other| other.order > order)
        .unwrap_or(lines.len());
    lines.insert(
        at,
        RuneLine {
            display,
            order,
            bonded,
            kind: kind.into(),
        },
    );
    Ok(())
}

/// `line` with each of its numbers (`%d%.?%d*`) plus the matching number of `other`.
fn combine(line: &str, other: &str) -> Result<String, UnevenValues> {
    let mut others = numbers(other).map(|(_, text)| text);
    let mut out = String::with_capacity(line.len());
    let mut last = 0;
    for (at, text) in numbers(line) {
        let add = others.next().ok_or(UnevenValues)?;
        let sum = lua_number(text) + lua_number(add);
        out.push_str(line.get(last..at).unwrap_or_default());
        out.push_str(&tostring(sum));
        last = at + text.len();
    }
    out.push_str(line.get(last..).unwrap_or_default());
    Ok(out)
}

/// Each run of `%d%.?%d*` in `text`, with its byte offset.
fn numbers(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let bytes = text.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + bytes.get(at..)?.iter().position(u8::is_ascii_digit)?;
        let mut end = start + 1;
        if bytes.get(end) == Some(&b'.') {
            end += 1;
        }
        end += bytes.get(end..).map_or(0, |rest| {
            rest.iter().take_while(|b| b.is_ascii_digit()).count()
        });
        at = end;
        Some((start, text.get(start..end)?))
    })
}

/// Lua's `tonumber` on a run of `numbers`, which always reads.
fn lua_number(text: &str) -> f64 {
    text.trim_end_matches('.').parse().unwrap_or(0.0)
}

/// `line` with its numbers (`%d%.?%d*`) as `#`: PoB's key for matching rune lines.
pub(crate) fn stripped(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut last = 0;
    for (at, text) in numbers(line) {
        out.push_str(line.get(last..at).unwrap_or_default());
        out.push('#');
        last = at + text.len();
    }
    out.push_str(line.get(last..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_combine_in_order_and_format_as_lua_does() {
        assert_eq!(
            combine("Adds 6 to 1.5 Damage", "Adds 1 to 2.25 Damage"),
            Ok("Adds 7 to 3.75 Damage".to_owned())
        );
        assert_eq!(
            stripped("10.5"),
            "#.#",
            "a dot only follows a number's first digit"
        );
        assert_eq!(combine("+20 to x", "x"), Err(UnevenValues));
        assert_eq!(stripped("Bonded: +1.5% to 20 x"), "Bonded: +#% to # x");
    }

    #[test]
    fn as_though_drops_lua_s_optional_a_and_space() {
        let prefix = "as though it was ";
        assert_eq!(
            as_though("as though it was a helmet", prefix).as_deref(),
            Some("helmet")
        );
        assert_eq!(
            as_though("as though it was an amulet", prefix).as_deref(),
            Some("n amulet")
        );
        assert_eq!(
            as_though("as though it was boots", prefix).as_deref(),
            Some("boots")
        );
        assert_eq!(
            as_though("as though it was a", prefix).as_deref(),
            Some("a")
        );
        assert_eq!(as_though("as though it was ", prefix), None);
    }
}
