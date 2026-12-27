//! The buffs the loop gathers by name, merged as PoB's `mergeBuff` merges them, and the guard
//! slots.

// Behaviour reference: CalcPerform.lua mergeBuff (lines 42-64), calcs.perform § guard buffs
// (lines 3340-3363) @ 868135ae

use tc_core::model::{ModKind, ModValue, Modifier};

use crate::stages::setup::new_mod::same_params;

/// One buff's mods under its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Merged {
    pub(super) name: Box<str>,
    pub(super) mods: Vec<Modifier>,
    /// `notBuff`: the buff does not count towards `BuffOnSelf`.
    pub(super) not_buff: bool,
}

/// Buffs by name, in the order each name first appears.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct BuffSet(Vec<Merged>);

impl BuffSet {
    /// `mergeBuff(src, set, name)`: each mod of `src` that is not a `LIST` replaces the first mod
    /// of the buff with the same parameters when its number is larger, and is dropped when it is
    /// not; any other mod is appended.
    pub(super) fn merge(&mut self, name: &str, src: Vec<Modifier>) {
        let at = self.0.iter().position(|buff| &*buff.name == name);
        if at.is_none() {
            self.0.push(Merged {
                name: name.into(),
                ..Merged::default()
            });
        }
        let buff = match at {
            Some(at) => self.0.get_mut(at),
            None => self.0.last_mut(),
        };
        if let Some(buff) = buff {
            for modifier in src {
                merge_mod(&mut buff.mods, modifier);
            }
        }
    }

    /// Marks the buff `name`, if there is one, `notBuff`.
    pub(super) fn mark_not_buff(&mut self, name: &str) {
        if let Some(buff) = self.0.iter_mut().find(|buff| &*buff.name == name) {
            buff.not_buff = true;
        }
    }

    pub(super) fn into_vec(self) -> Vec<Merged> {
        self.0
    }
}

fn merge_mod(dest: &mut Vec<Modifier>, modifier: Modifier) {
    if modifier.kind != ModKind::List
        && let Some(held) = dest.iter_mut().find(|held| same_params(held, &modifier))
    {
        if let (ModValue::Number(new), ModValue::Number(old)) = (&modifier.value, &held.value)
            && new > old
        {
            *held = modifier;
        }
        return;
    }
    dest.push(modifier);
}

/// The guards that apply, and whether one of them is not a Vaal guard: Vaal Molten Shell alone
/// if it is among them, else every Vaal guard and the first other one.
///
/// PoB visits the guards with `pairs`, whose order varies per process, so the first other guard
/// is only certain when there is one; `ambiguous` says there were more.
#[derive(Debug, PartialEq)]
pub(super) struct GuardSlots {
    pub(super) slots: Vec<Merged>,
    pub(super) non_vaal: bool,
    pub(super) ambiguous: bool,
}

impl GuardSlots {
    pub(super) fn of(guards: BuffSet) -> Self {
        let guards = guards.into_vec();
        if let Some(shell) = guards.iter().find(|g| &*g.name == "Vaal Molten Shell") {
            return Self {
                slots: vec![shell.clone()],
                non_vaal: false,
                ambiguous: false,
            };
        }
        let others = guards
            .iter()
            .filter(|g| !g.name.starts_with("Vaal"))
            .count();
        let mut non_vaal = false;
        let mut slots = Vec::with_capacity(guards.len());
        for guard in guards {
            if guard.name.starts_with("Vaal") {
                slots.push(guard);
            } else if !non_vaal {
                slots.push(guard);
                non_vaal = true;
            }
        }
        Self {
            slots,
            non_vaal,
            ambiguous: others > 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn modifier(kind: &str, value: &str) -> Modifier {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"Life","type":"{kind}","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    fn guard(name: &str) -> BuffSet {
        let mut set = BuffSet::default();
        set.merge(name, vec![modifier("BASE", "1")]);
        set
    }

    fn guards(names: &[&str]) -> BuffSet {
        let mut set = BuffSet::default();
        for name in names {
            set.merge(name, vec![modifier("BASE", "1")]);
        }
        set
    }

    fn names(slots: &GuardSlots) -> Vec<&str> {
        slots.slots.iter().map(|g| &*g.name).collect()
    }

    #[test]
    fn buff_set_merge_keeps_the_larger_number_and_appends_lists_and_new_mods() {
        let mut set = BuffSet::default();
        set.merge("A", vec![modifier("BASE", "5"), modifier("LIST", "1")]);
        set.merge("A", vec![modifier("BASE", "3"), modifier("LIST", "1")]);
        set.merge("A", vec![modifier("BASE", "7"), modifier("MORE", "2")]);
        set.merge("B", vec![modifier("BASE", "1")]);
        let buffs = set.into_vec();
        let got: Vec<_> = buffs
            .iter()
            .map(|b| {
                let mods: Vec<_> = b.mods.iter().map(|m| (m.kind, m.value.clone())).collect();
                (&*b.name, mods)
            })
            .collect();
        let n = ModValue::Number;
        assert_eq!(
            got,
            [
                (
                    "A",
                    vec![
                        (ModKind::Base, n(7.0)),
                        (ModKind::List, n(1.0)),
                        (ModKind::List, n(1.0)),
                        (ModKind::More, n(2.0)),
                    ]
                ),
                ("B", vec![(ModKind::Base, n(1.0))]),
            ]
        );
    }

    #[test]
    fn buff_set_merge_never_replaces_a_flag() {
        let mut set = BuffSet::default();
        set.merge("A", vec![modifier("FLAG", "false")]);
        set.merge("A", vec![modifier("FLAG", "true")]);
        let mods: Vec<_> = set.into_vec().into_iter().flat_map(|b| b.mods).collect();
        assert_eq!(mods, [modifier("FLAG", "false")]);
    }

    #[test]
    fn guard_slots_of_one_guard_take_it() {
        let slots = GuardSlots::of(guard("Molten Shell"));
        assert_eq!(names(&slots), ["Molten Shell"]);
        assert!(slots.non_vaal && !slots.ambiguous);
    }

    #[test]
    fn guard_slots_with_vaal_molten_shell_take_it_alone() {
        let slots = GuardSlots::of(guards(&["Molten Shell", "Vaal Molten Shell", "Vaal X"]));
        assert_eq!(names(&slots), ["Vaal Molten Shell"]);
        assert!(!slots.non_vaal && !slots.ambiguous);
    }

    #[test]
    fn guard_slots_take_every_vaal_guard_and_one_other_flagging_two_others() {
        let slots = GuardSlots::of(guards(&["Vaal X", "Steelskin", "Vaal Y", "Molten Shell"]));
        assert_eq!(names(&slots), ["Vaal X", "Steelskin", "Vaal Y"]);
        assert!(slots.non_vaal && slots.ambiguous);
    }

    #[test]
    fn guard_slots_of_no_guard_are_empty() {
        let slots = GuardSlots::of(BuffSet::default());
        assert!(slots.slots.is_empty() && !slots.non_vaal && !slots.ambiguous);
    }
}
