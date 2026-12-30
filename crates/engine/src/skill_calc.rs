//! An active skill's calculation state: its flags, its open data table and the cfgs offence
//! queries with (docs/design/notes/0010-offence-framework.md §7.3).

// Behaviour reference: Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList § skillCfg,
// weapon1Cfg, weapon2Cfg (lines 704-725); Modules/CalcOffence.lua calcs.offence § configure
// damage passes (lines 2677, 2707) @ 868135ae

use std::collections::BTreeMap;

use tc_core::model::{ModValue, OutputName, VarId};
use tc_data::Colour;
use tc_moddb::QueryCfg;

use crate::ids::{by_hand, by_hand_mut};
use crate::{Hand, SkillFlags, SkillRef};

/// PoB's `skillData`: a value per name, each a number, a boolean or a string.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkillData(BTreeMap<Box<str>, ModValue>);

impl SkillData {
    /// The value of `key`, if set.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&ModValue> {
        self.0.get(key)
    }

    /// The value of `key` when it is a number.
    #[must_use]
    pub fn number(&self, key: &str) -> Option<f64> {
        match self.0.get(key) {
            Some(ModValue::Number(number)) => Some(*number),
            _ => None,
        }
    }

    /// Whether `key` holds a Lua truthy value: set and not `false`.
    #[must_use]
    pub fn truthy(&self, key: &str) -> bool {
        !matches!(self.0.get(key), None | Some(ModValue::Bool(false)))
    }

    /// Every key and its value, ascending by key.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &ModValue)> {
        self.0.iter().map(|(key, value)| (&**key, value))
    }

    /// Sets `key` to `value`, returning `value` back when it is not a number, a boolean or a
    /// string.
    pub(crate) fn set(&mut self, key: &str, value: ModValue) -> Result<(), ModValue> {
        if !scalar(&value) {
            return Err(value);
        }
        match self.0.get_mut(key) {
            Some(held) => *held = value,
            None => {
                self.0.insert(key.into(), value);
            }
        }
        Ok(())
    }

    /// Clears `key`.
    pub(crate) fn remove(&mut self, key: &str) {
        self.0.remove(key);
    }

    /// The bytes the table holds on the heap.
    pub(crate) fn heap_bytes(&self) -> usize {
        self.0
            .iter()
            .map(|(key, value)| entry_bytes(key, value))
            .sum()
    }
}

impl TryFrom<BTreeMap<Box<str>, ModValue>> for SkillData {
    type Error = Box<str>;

    /// The data holding `entries`.
    ///
    /// # Errors
    ///
    /// The first key whose value is not a number, a boolean or a string.
    fn try_from(entries: BTreeMap<Box<str>, ModValue>) -> Result<Self, Box<str>> {
        match entries.iter().find(|(_, value)| !scalar(value)) {
            Some((key, _)) => Err(key.clone()),
            None => Ok(Self(entries)),
        }
    }
}

/// Whether `value` may be skill data: a number, a boolean or a string.
fn scalar(value: &ModValue) -> bool {
    matches!(
        value,
        ModValue::Number(_) | ModValue::Bool(_) | ModValue::Str(_)
    )
}

/// The heap bytes one `skillData` entry holds: its node, its key and a string value.
pub(crate) fn entry_bytes(key: &str, value: &ModValue) -> usize {
    let text = match value {
        ModValue::Str(text) => text.len(),
        _ => 0,
    };
    std::mem::size_of::<(Box<str>, ModValue)>() + key.len() + text
}

/// The cfg a query of offence runs with.
#[derive(Clone, Copy, Debug)]
pub enum CfgSel<'a> {
    /// PoB's `nil` cfg.
    Nil,
    /// The skill's cfg, `skillCfg`.
    Skill(&'a SkillRef),
    /// A hand's cfg, `weapon1Cfg` or `weapon2Cfg`.
    Hand(&'a SkillRef, Hand),
    /// A cfg the stage built itself.
    Given(&'a QueryCfg),
}

/// A hand's cfg, its `skillCond` materialised: the hand's own conditions and the skill cfg's
/// that it does not shadow.
#[derive(Clone, Debug)]
struct HandCfg {
    cfg: QueryCfg,
    own: Vec<VarId>,
    attached: bool,
}

/// An active skill's flags, data and cfgs, as offence reads and changes them.
#[derive(Clone, Debug)]
pub struct SkillCalc {
    /// The skill's flags, `skillFlags`.
    pub flags: SkillFlags,
    /// The skill's data, `skillData`.
    pub data: SkillData,
    /// The level of the skill's active effect, `activeEffect.level`, once setup sets it.
    pub level: Option<u32>,
    /// The supports the skill takes, `activeSkill.supportList`, in its order.
    pub supports: Box<[SupportGem]>,
    cfg: QueryCfg,
    hands: [Option<HandCfg>; 2],
    base_multiplier: Option<f64>,
}

/// A support an active skill takes, as offence reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct SupportGem {
    /// The support's granted effect id, `grantedEffect.id`.
    pub skill: Box<str>,
    /// The colour of the support's gem, `gemData.grantedEffect.color`; none without gem data.
    pub colour: Option<Colour>,
    /// The support's level.
    pub level: f64,
    /// The support's quality, if it has one.
    pub quality: Option<f64>,
}

impl SkillCalc {
    /// The state of a skill with `cfg` and a cfg per hand that has one. A hand cfg's conditions
    /// are its own; it inherits every condition of `cfg` it does not hold.
    #[must_use]
    pub fn new(
        flags: SkillFlags,
        data: SkillData,
        cfg: QueryCfg,
        hand_cfgs: [Option<QueryCfg>; 2],
    ) -> Self {
        let hands = hand_cfgs.map(|hand| {
            hand.map(|mut hand| {
                let own: Vec<VarId> = hand.skill_conditions().map(|(var, _)| *var).collect();
                for (var, value) in cfg.skill_conditions() {
                    if !own.contains(var) {
                        hand.set_skill_condition(*var, value);
                    }
                }
                HandCfg {
                    cfg: hand,
                    own,
                    attached: false,
                }
            })
        });
        Self {
            flags,
            data,
            level: None,
            supports: Box::default(),
            cfg,
            hands,
            base_multiplier: None,
        }
    }

    /// The state with the active effect's granted level `baseMultiplier`.
    #[must_use]
    pub fn with_base_multiplier(mut self, base_multiplier: Option<f64>) -> Self {
        self.base_multiplier = base_multiplier;
        self
    }

    /// The active effect's granted level `baseMultiplier`, if it has one.
    #[must_use]
    pub fn base_multiplier(&self) -> Option<f64> {
        self.base_multiplier
    }

    /// The skill cfg.
    #[must_use]
    pub fn cfg(&self) -> &QueryCfg {
        &self.cfg
    }

    /// The cfg of `hand`, if the skill has one.
    #[must_use]
    pub fn hand_cfg(&self, hand: Hand) -> Option<&QueryCfg> {
        self.hand(hand).map(|hand| &hand.cfg)
    }

    /// The conditions `hand`'s cfg holds as its own, not inherited, with their values; none
    /// for a hand without a cfg.
    pub fn own_conditions(&self, hand: Hand) -> impl Iterator<Item = (VarId, bool)> {
        let hand = self.hand(hand);
        let own = hand.map_or(&[][..], |hand| &hand.own);
        own.iter().filter_map(move |var| {
            let cfg = &hand?.cfg;
            let value = cfg.skill_conditions().find(|(held, _)| *held == var)?.1;
            Some((*var, value))
        })
    }

    /// Whether `hand`'s cfg is attached: its skill stats are the hand's output table.
    #[must_use]
    pub fn attached(&self, hand: Hand) -> bool {
        self.hand(hand).is_some_and(|hand| hand.attached)
    }

    /// Sets condition `var` of the skill cfg (`hand` `None`), which every hand cfg without its
    /// own entry inherits, or of `hand`'s cfg as its own. A hand without a cfg is skipped.
    pub(crate) fn set_condition(&mut self, hand: Option<Hand>, var: VarId, value: bool) {
        let Some(hand) = hand else {
            self.cfg.set_skill_condition(var, value);
            for hand in self.hands.iter_mut().flatten() {
                if !hand.own.contains(&var) {
                    hand.cfg.set_skill_condition(var, value);
                }
            }
            return;
        };
        if let Some(hand) = self.hand_mut(hand) {
            if !hand.own.contains(&var) {
                hand.own.push(var);
            }
            hand.cfg.set_skill_condition(var, value);
        }
    }

    /// Points `hand`'s skill stats at a new, empty output table: earlier mirrors are dropped and
    /// later [`mirror`](Self::mirror)s land. Returns whether the hand has a cfg.
    pub(crate) fn attach(&mut self, hand: Hand) -> bool {
        let Some(hand) = self.hand_mut(hand) else {
            return false;
        };
        hand.cfg.clear_skill_stats();
        hand.attached = true;
        true
    }

    /// Mirrors a write of `stat` to `hand`'s output table into its cfg's skill stats, once the
    /// hand is attached.
    pub(crate) fn mirror(&mut self, hand: Hand, stat: OutputName, value: f64) {
        if let Some(hand) = self.hand_mut(hand)
            && hand.attached
        {
            hand.cfg.set_skill_stat(stat, value);
        }
    }

    /// The bytes the state holds on the heap, roughly: its flags, data and conditions.
    pub(crate) fn heap_bytes(&self) -> usize {
        let flags: usize = self.flags.iter().map(|name| name.len() + 32).sum();
        let conditions = |cfg: &QueryCfg| cfg.skill_conditions().count() * 32;
        let hands: usize = self
            .hands
            .iter()
            .flatten()
            .map(|hand| conditions(&hand.cfg) + std::mem::size_of_val(&*hand.own))
            .sum();
        flags + self.data.heap_bytes() + conditions(&self.cfg) + hands
    }

    fn hand(&self, hand: Hand) -> Option<&HandCfg> {
        by_hand(&self.hands, hand).as_ref()
    }

    fn hand_mut(&mut self, hand: Hand) -> Option<&mut HandCfg> {
        by_hand_mut(&mut self.hands, hand).as_mut()
    }
}

#[cfg(test)]
mod tests {
    use tc_core::budget::RequestBudget;
    use tc_core::model::{ModKind, ModName, Modifier};
    use tc_moddb::{Precision, StoreClass, World};

    use super::*;

    fn var(name: &str) -> VarId {
        VarId::from_pob(name)
    }

    fn with_conditions(conditions: &[(&str, bool)]) -> QueryCfg {
        let mut cfg = QueryCfg::table();
        for (name, value) in conditions {
            cfg.set_skill_condition(var(name), *value);
        }
        cfg
    }

    fn calc(skill: &[(&str, bool)], main: Option<&[(&str, bool)]>) -> SkillCalc {
        SkillCalc::new(
            SkillFlags::default(),
            SkillData::default(),
            with_conditions(skill),
            [main.map(with_conditions), None],
        )
    }

    fn held(cfg: &QueryCfg) -> Vec<(&'static str, bool)> {
        let mut held: Vec<_> = cfg
            .skill_conditions()
            .map(|(var, value)| (var.pob_name(), value))
            .collect();
        held.sort_unstable();
        held
    }

    fn own(calc: &SkillCalc, hand: Hand) -> Vec<(&'static str, bool)> {
        let mut own: Vec<_> = calc
            .own_conditions(hand)
            .map(|(var, value)| (var.pob_name(), value))
            .collect();
        own.sort_unstable();
        own
    }

    #[test]
    fn skill_data_keeps_scalars_and_refuses_tables() {
        let mut data = SkillData::default();
        data.set("CritChance", ModValue::Str("100".into())).unwrap();
        data.set("on", ModValue::Bool(false)).unwrap();
        data.set("n", ModValue::Number(2.0)).unwrap();
        let table = ModValue::Table(tc_core::model::LuaTable::default());
        assert_eq!(data.set("t", table.clone()), Err(table));
        assert_eq!(data.get("CritChance"), Some(&ModValue::Str("100".into())));
        assert_eq!(data.number("CritChance"), None);
        assert_eq!(data.number("n"), Some(2.0));
        assert!(data.truthy("n") && data.truthy("CritChance"));
        assert!(!data.truthy("on") && !data.truthy("missing"));
        assert_eq!(
            data.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            ["CritChance", "n", "on"]
        );
        data.set("n", ModValue::Number(3.0)).unwrap();
        assert_eq!(data.number("n"), Some(3.0));
        let bytes = data.heap_bytes();
        data.remove("n");
        assert_eq!(data.get("n"), None);
        assert!(data.heap_bytes() < bytes);
    }

    #[test]
    fn a_hand_cfg_inherits_the_skill_conditions_it_does_not_shadow() {
        let calc = calc(
            &[("A", true), ("B", true)],
            Some(&[("MainHandAttack", true), ("B", false)]),
        );
        let main = calc.hand_cfg(Hand::MainHand).unwrap();
        assert_eq!(
            held(main),
            [("A", true), ("B", false), ("MainHandAttack", true)]
        );
        assert_eq!(
            own(&calc, Hand::MainHand),
            [("B", false), ("MainHandAttack", true)]
        );
        assert!(calc.hand_cfg(Hand::OffHand).is_none());
        assert!(own(&calc, Hand::OffHand).is_empty());
    }

    #[test]
    fn a_skill_condition_write_reaches_hands_without_their_own_entry() {
        let mut calc = calc(&[], Some(&[("B", false)]));
        calc.set_condition(None, var("A"), true);
        calc.set_condition(None, var("B"), true);
        assert_eq!(held(calc.cfg()), [("A", true), ("B", true)]);
        let main = calc.hand_cfg(Hand::MainHand).unwrap();
        assert_eq!(held(main), [("A", true), ("B", false)]);
    }

    #[test]
    fn a_crit_toggle_on_a_hand_leaves_the_skill_cfg_alone() {
        let mut calc = calc(&[("CriticalStrike", false)], Some(&[]));
        calc.set_condition(Some(Hand::MainHand), var("CriticalStrike"), true);
        assert_eq!(held(calc.cfg()), [("CriticalStrike", false)]);
        calc.set_condition(None, var("CriticalStrike"), true);
        calc.set_condition(Some(Hand::MainHand), var("CriticalStrike"), false);
        assert_eq!(held(calc.cfg()), [("CriticalStrike", true)]);
        let main = calc.hand_cfg(Hand::MainHand).unwrap();
        assert_eq!(held(main), [("CriticalStrike", false)]);
        assert_eq!(own(&calc, Hand::MainHand), [("CriticalStrike", false)]);
        calc.set_condition(Some(Hand::OffHand), var("CriticalStrike"), true);
        assert!(calc.hand_cfg(Hand::OffHand).is_none());
    }

    /// The `Speed` a `PerStat` tag on the hand's skill stats scales a mod by.
    fn per_speed(calc: &SkillCalc) -> f64 {
        let mut budget = RequestBudget::default();
        let mut world = World::new(Precision::new(2).unwrap());
        let actor = world.add_actor(&mut budget).unwrap();
        let store = world
            .add_store(actor, StoreClass::ModDb, &mut budget)
            .unwrap();
        world.set_mod_db(actor, store).unwrap();
        let json = r##"{"#1":{"type":"PerStat","stat":"Speed"},"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":1}"##;
        let tagged = tc_core::canon::decode(json.as_bytes()).unwrap();
        world
            .add_mod(store, Modifier::try_from(&tagged).unwrap(), &mut budget)
            .unwrap();
        let cfg = calc.hand_cfg(Hand::MainHand).unwrap();
        let names = [ModName::from_pob("Life")];
        world
            .sum(store, ModKind::Base, cfg, &names, &mut budget)
            .unwrap()
    }

    #[test]
    fn a_mirror_lands_only_after_attach_and_reattach_clears_it() {
        let speed = OutputName::from_pob("Speed");
        let mut calc = calc(&[], Some(&[]));
        calc.mirror(Hand::MainHand, speed, 2.0);
        assert_eq!(per_speed(&calc), 0.0);
        assert!(calc.attach(Hand::MainHand));
        calc.mirror(Hand::MainHand, speed, 2.0);
        assert_eq!(per_speed(&calc), 2.0);
        assert!(calc.attach(Hand::MainHand));
        assert_eq!(per_speed(&calc), 0.0);
        assert!(!calc.attach(Hand::OffHand));
        calc.mirror(Hand::OffHand, speed, 2.0);
    }
}
