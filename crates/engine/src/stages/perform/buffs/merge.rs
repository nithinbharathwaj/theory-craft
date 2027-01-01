// Behaviour reference: CalcPerform.lua mergeBuff (lines 42-64) @ 868135ae

use tc_core::model::{ModKind, ModValue, Modifier};

use crate::stages::setup::new_mod::same_params;

#[derive(Debug)]
pub(super) struct Buff {
    pub(super) name: Box<str>,
    pub(super) mods: Vec<Modifier>,
    pub(super) not_buff: bool,
}

#[derive(Debug, Default)]
pub(super) struct BuffSet(Vec<Buff>);

impl BuffSet {
    pub(super) fn merge(&mut self, name: &str, src: Vec<Modifier>) {
        let buff = self.entry(name);
        for modifier in src {
            merge_mod(&mut buff.mods, modifier);
        }
    }

    pub(super) fn mark_not_buff(&mut self, name: &str) {
        self.entry(name).not_buff = true;
    }

    pub(super) fn into_vec(self) -> Vec<Buff> {
        self.0
    }

    fn entry(&mut self, name: &str) -> &mut Buff {
        let at = (self.0.iter().position(|buff| &*buff.name == name)).unwrap_or_else(|| {
            let (name, mods) = (name.into(), Vec::new());
            self.0.push(Buff {
                name,
                mods,
                not_buff: false,
            });
            self.0.len() - 1
        });
        // INVARIANT: `at` indexes an entry found or just pushed.
        #[expect(clippy::indexing_slicing, reason = "at is in bounds, see INVARIANT")]
        let buff = &mut self.0[at];
        buff
    }
}

fn merge_mod(dest: &mut Vec<Modifier>, modifier: Modifier) {
    if modifier.kind != ModKind::List
        && let Some(held) = dest.iter_mut().find(|held| same_params(&modifier, held))
    {
        if let (ModValue::Number(value), ModValue::Number(held_value)) =
            (&modifier.value, &held.value)
            && value > held_value
        {
            *held = modifier;
        }
        return;
    }
    dest.push(modifier);
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn modifier(name: &str, kind: &str, value: &str) -> Modifier {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    #[test]
    fn merge_keeps_the_larger_number_of_each_parameters_and_appends_the_rest() {
        let mut set = BuffSet::default();
        set.merge(
            "Aura",
            vec![modifier("Life", "BASE", "5"), modifier("Mana", "BASE", "4")],
        );
        set.merge("Other", vec![modifier("Life", "BASE", "1")]);
        set.merge(
            "Aura",
            vec![
                modifier("Life", "BASE", "3"),
                modifier("Mana", "BASE", "6"),
                modifier("Life", "INC", "2"),
                modifier("Keystone", "LIST", r#""X""#),
                modifier("Keystone", "LIST", r#""X""#),
            ],
        );
        let buffs = set.into_vec();
        let names: Vec<&str> = buffs.iter().map(|b| &*b.name).collect();
        assert_eq!(names, ["Aura", "Other"]);
        let n = ModValue::Number;
        let list = ModValue::Str("X".into());
        let got = (buffs[0].mods.iter()).map(|m| (m.name.to_pob(), m.value.clone()));
        assert_eq!(
            got.collect::<Vec<_>>(),
            [
                ("Life".to_owned(), n(5.0)),
                ("Mana".to_owned(), n(6.0)),
                ("Life".to_owned(), n(2.0)),
                ("Keystone".to_owned(), list.clone()),
                ("Keystone".to_owned(), list),
            ]
        );
    }

    #[test]
    fn mark_not_buff_marks_only_the_named_buff() {
        let mut set = BuffSet::default();
        set.merge("A", vec![]);
        set.mark_not_buff("B");
        let marks: Vec<_> = (set.into_vec().iter())
            .map(|b| (b.name.to_string(), b.not_buff))
            .collect();
        assert_eq!(marks, [("A".to_owned(), false), ("B".to_owned(), true)]);
    }
}
