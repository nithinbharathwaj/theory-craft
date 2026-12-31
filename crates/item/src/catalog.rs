//! Item bases by name, in the order PoB prefers them.
//!
//! Behaviour reference: Modules/Data.lua data.itemBasesByName, data.getItemBase,
//! data.renamedBases (lines 1174-1199, 1277-1279) @ 868135ae

use std::collections::BTreeMap;

use tc_data::ItemBase;

const RENAMED_ALIAS: &str = "Blessed Claymore";
const RENAMED_TARGET: &str = "Vampiric Longsword";

/// The item bases, grouped by name.
#[derive(Clone, Debug, Default)]
pub struct BaseCatalog<'a> {
    by_name: BTreeMap<&'a str, Vec<&'a ItemBase>>,
    by_id: BTreeMap<&'a str, &'a ItemBase>,
}

impl<'a> BaseCatalog<'a> {
    /// Groups `bases` by name. Within a name, visible bases come before hidden ones, then lower
    /// level requirements first, then ids in byte order. A name a base had before 1.0 names its
    /// group too, as PoB's `data.renamedBases` makes it.
    #[must_use]
    pub fn new(bases: &'a [ItemBase]) -> Self {
        let mut by_name: BTreeMap<&str, Vec<&ItemBase>> = BTreeMap::new();
        let mut by_id = BTreeMap::new();
        for base in bases {
            by_name.entry(&base.name).or_default().push(base);
            by_id.insert(&*base.id, base);
        }
        for list in by_name.values_mut() {
            list.sort_by(|a, b| {
                (a.hidden, a.req.level.unwrap_or(1), &a.id).cmp(&(
                    b.hidden,
                    b.req.level.unwrap_or(1),
                    &b.id,
                ))
            });
        }
        let renamed: Vec<(&str, Vec<&ItemBase>)> = by_name
            .values()
            .filter_map(|list| Some((list.first()?, list)))
            .flat_map(|(first, list)| {
                first
                    .renamed_from
                    .iter()
                    .map(move |old| (&**old, list.clone()))
            })
            .collect();
        by_name.extend(renamed);
        if let Some(list) = by_name.get(RENAMED_TARGET).cloned() {
            by_name.insert(RENAMED_ALIAS, list);
        }
        Self { by_name, by_id }
    }

    /// The number of distinct base names.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Whether the catalog has no bases.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// The bases named `name`, preferred first.
    #[must_use]
    pub fn named(&self, name: &str) -> Option<&[&'a ItemBase]> {
        self.by_name.get(name).map(Vec::as_slice)
    }

    /// The base whose id is `id`.
    #[must_use]
    pub fn by_id(&self, id: &str) -> Option<&'a ItemBase> {
        self.by_id.get(id).copied()
    }

    /// The preferred base named `name`, or named `name` without a trailing ` (…)`.
    pub(crate) fn lookup(&self, name: &str) -> Option<&'a ItemBase> {
        let list = self
            .named(name)
            .or_else(|| self.named(without_suffix(name)?))?;
        list.first().copied()
    }

    /// The longest base name inside `name`, with where it starts; the first in byte order among
    /// equally long ones.
    pub(crate) fn longest_within(&self, name: &str) -> Option<(&'a str, usize)> {
        let mut best: Option<(&str, usize)> = None;
        for &base in self.by_name.keys() {
            if best.is_some_and(|(found, _)| found.len() >= base.len()) {
                continue;
            }
            if let Some(start) = name.find(base) {
                best = Some((base, start));
            }
        }
        best
    }
}

/// `name` without a trailing ` (…)` (Lua's `gsub(" %(.+%)$", "")`), if it has one.
pub(crate) fn without_suffix(name: &str) -> Option<&str> {
    let start = name.find(" (")?;
    (name.ends_with(')') && name.len() > start + 3).then(|| name.get(..start))?
}

/// `name` without its first ` (…)`, which runs to the last `)` (Lua's `gsub(" %(.+%)", "")`).
pub(crate) fn without_parenthesis(name: &str) -> String {
    let span = name
        .find(" (")
        .zip(name.rfind(')'))
        .filter(|&(start, end)| end > start + 2);
    match span {
        Some((start, end)) => {
            let (head, tail) = (name.get(..start), name.get(end + 1..));
            format!("{}{}", head.unwrap_or_default(), tail.unwrap_or_default())
        }
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(id: &str, name: &str, hidden: bool, level: Option<u32>) -> ItemBase {
        let level = level.map_or(String::new(), |l| format!(r#""level":{l}"#));
        serde_json::from_str(&format!(
            r#"{{"id":"{id}","name":"{name}","hidden":{hidden},"req":{{{level}}},"type":"Helmet"}}"#
        ))
        .unwrap()
    }

    #[test]
    fn named_puts_visible_then_low_level_then_low_id_first() {
        let bases = [
            base("c", "Cap", true, None),
            base("b", "Cap", false, Some(5)),
            base("z", "Cap", false, None),
            base("a", "Cap", false, Some(5)),
        ];
        let catalog = BaseCatalog::new(&bases);
        let ids: Vec<&str> = catalog
            .named("Cap")
            .unwrap()
            .iter()
            .map(|b| &*b.id)
            .collect();
        assert_eq!(ids, ["z", "a", "b", "c"]);
        assert_eq!((catalog.len(), catalog.is_empty()), (1, false));
    }

    #[test]
    fn named_blessed_claymore_gives_the_vampiric_longsword_bases() {
        let bases = [base("v", "Vampiric Longsword", false, None)];
        let catalog = BaseCatalog::new(&bases);
        let ids = |name| {
            catalog
                .named(name)
                .map(|list| list.iter().map(|b| &*b.id).collect::<Vec<_>>())
        };
        assert_eq!(ids("Blessed Claymore"), Some(vec!["v"]));
        assert_eq!(BaseCatalog::new(&[]).named("Blessed Claymore"), None);
    }

    #[test]
    fn by_id_finds_each_base_by_its_id_alone() {
        let bases = [base("a", "Cap", false, None), base("b", "Cap", true, None)];
        let catalog = BaseCatalog::new(&bases);
        assert_eq!(catalog.by_id("b").map(|b| b.hidden), Some(true));
        assert!(catalog.by_id("Cap").is_none());
    }

    #[test]
    fn lookup_falls_back_to_the_name_without_a_suffix() {
        let bases = [base("a", "Iron Hat", false, None)];
        let catalog = BaseCatalog::new(&bases);
        assert_eq!(&*catalog.lookup("Iron Hat (Old)").unwrap().id, "a");
        assert!(catalog.lookup("Iron Hats").is_none());
    }

    #[test]
    fn longest_within_prefers_the_longest_name() {
        let bases = [
            base("a", "Hat", false, None),
            base("b", "Iron Hat", false, None),
        ];
        let catalog = BaseCatalog::new(&bases);
        assert_eq!(
            catalog.longest_within("Sturdy Iron Hat of Life"),
            Some(("Iron Hat", 7))
        );
        assert_eq!(catalog.longest_within("Boots"), None);
    }

    #[test]
    fn suffixes_and_parentheses_are_removed_as_lua_patterns_remove_them() {
        assert_eq!(without_suffix("Sceptre (Purity)"), Some("Sceptre"));
        assert_eq!(without_suffix("Sceptre ()"), None);
        assert_eq!(without_suffix("Sceptre (a) b"), None);
        assert_eq!(without_parenthesis("Hat (a) x (b) y"), "Hat y");
        assert_eq!(without_parenthesis("Hat ()"), "Hat ()");
    }
}
