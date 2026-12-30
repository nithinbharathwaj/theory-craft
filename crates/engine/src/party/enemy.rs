// Behaviour reference: src/Classes/PartyTab.lua PartyTabClass:ParseBuffs § EnemyConditions and
// EnemyMods (lines 719-760), PartyTabClass:Load (lines 536-541) @ 868135ae

use tc_build::{Party, PartyList};
use tc_core::model::{
    HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, Source,
};

use super::Unreadable;
use super::formatted::{FlagNames, FormattedMod};
use super::text::lua_fields;

/// The party's enemy list: its mods in PoB's order, and whether a line read as a mod the model
/// cannot hold was left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct EnemyList {
    pub(crate) mods: Vec<Modifier>,
    pub(crate) untyped: bool,
}

impl EnemyList {
    /// The enemy conditions and enemy mods of `party`, each list in document order.
    pub(crate) fn read(party: &Party, flags: FlagNames<'_>) -> Result<Self, Unreadable> {
        let mut list = Self::default();
        for import in &party.imports {
            match import.list {
                PartyList::EnemyConditions => list.conditions(&import.text),
                PartyList::EnemyMods => list.enemy_mods(&import.text, flags)?,
                _ => {}
            }
        }
        Ok(list)
    }

    /// `NewMod(line:gsub("Condition:", "Condition:Party:"), "FLAG", true, "Party")` per line.
    fn conditions(&mut self, text: &str) {
        for line in lua_fields(text, '\n').filter(|line| !line.is_empty()) {
            let name = line.replace("Condition:", "Condition:Party:");
            self.mods.push(Modifier {
                name: ModName::from_pob(&name),
                kind: ModKind::Flag,
                value: ModValue::Bool(true),
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                source: Some(Source::new("Party")),
                tags: Box::default(),
                hidden_tags: HiddenTags::default(),
                source_slot: None,
            });
        }
    }

    /// A line without `|` names the mods after it; a mod line gets source `Party<source>`.
    /// PoB's label raises on a mod line before any name line.
    fn enemy_mods(&mut self, text: &str, flags: FlagNames<'_>) -> Result<(), Unreadable> {
        let mut named = false;
        for line in lua_fields(text, '\n') {
            if !line.contains('|') {
                named = !line.is_empty();
                continue;
            }
            let Some(mut read) = FormattedMod::read(line, flags) else {
                continue;
            };
            if !named {
                return Err(Unreadable);
            }
            read.source = read.source.map(|source| format!("Party{source}"));
            match read.typed() {
                Ok(modifier) => self.mods.push(modifier),
                Err(_) => self.untyped = true,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tc_build::PartyImport;
    use tc_core::canon::{self, CanonValue};

    use super::*;

    fn party(lists: &[(PartyList, &str)]) -> Party {
        let imports = lists.iter().map(|(list, text)| PartyImport {
            list: *list,
            text: (*text).to_owned(),
        });
        Party {
            imports: imports.collect(),
        }
    }

    fn encoded(list: &EnemyList) -> Vec<String> {
        let encode = |m: &Modifier| canon::encode(&CanonValue::from(m));
        list.mods.iter().map(encode).collect()
    }

    fn read(lists: &[(PartyList, &str)]) -> Result<EnemyList, Unreadable> {
        let enums = canon::decode(br#"{"KeywordFlag":{"Aura":1},"ModFlag":{"Hit":4}}"#).unwrap();
        EnemyList::read(&party(lists), FlagNames::new(&enums))
    }

    #[test]
    fn read_keeps_document_order_across_conditions_and_mods() {
        let list = read(&[
            (
                PartyList::EnemyMods,
                "Exposure\n-10|Skill:X|FireResist|BASE|-|-|-",
            ),
            (PartyList::Auras, "ignored"),
            (
                PartyList::EnemyConditions,
                "Condition:Intimidated\n\nCondition:A,Condition:B",
            ),
        ])
        .unwrap();
        assert_eq!(
            encoded(&list),
            [
                r#"{"flags":0,"keywordFlags":0,"name":"FireResist","source":"PartySkill:X","type":"BASE","value":-10}"#,
                r#"{"flags":0,"keywordFlags":0,"name":"Condition:Party:Intimidated","source":"Party","type":"FLAG","value":true}"#,
                r#"{"flags":0,"keywordFlags":0,"name":"Condition:Party:A,Condition:Party:B","source":"Party","type":"FLAG","value":true}"#,
            ]
        );
        assert!(!list.untyped);
    }

    #[test]
    fn read_skips_short_lines_and_flags_untyped_mods() {
        let list = read(&[(
            PartyList::EnemyMods,
            "N\n1|a|b\n1|s|Life|NOPE\n1|s|Life|BASE",
        )])
        .unwrap();
        assert_eq!(list.mods.len(), 1);
        assert!(list.untyped);
    }

    #[test]
    fn read_fails_on_a_mod_line_before_any_name() {
        for text in ["1|s|Life|BASE", "\n1|s|Life|BASE", "N\n\n1|s|Life|BASE"] {
            assert_eq!(
                read(&[(PartyList::EnemyMods, text)]),
                Err(Unreadable),
                "{text:?}"
            );
        }
        assert!(read(&[(PartyList::EnemyMods, "1|s")]).is_ok());
    }
}
