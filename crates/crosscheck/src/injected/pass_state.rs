//! The offence locals and env inputs of a `trace.v2` capture (design note 0010 §7.3, §7.8):
//! the pass list with each hand's source, the number locals and the env inputs offence reads.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § configure damage passes
// (lines 2666-2750) @ 868135ae

use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::VarId;
use tc_engine::offence::{AttackHands, PassList};
use tc_engine::testkit::{ConfigValue, EnvCheckpoint, OffenceCheckpoint};
use tc_engine::{Hand, SkillFlags};

use super::{skill_state, table};
use crate::Error;

/// A pass's `label`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Label {
    Hand(Hand),
    Skill,
}

impl Label {
    fn of(pass: &CanonValue) -> Result<Self, Error> {
        match table(pass).get(&key("label")) {
            Some(CanonValue::Str(label)) if label == "Main Hand" => Ok(Self::Hand(Hand::MainHand)),
            Some(CanonValue::Str(label)) if label == "Off Hand" => Ok(Self::Hand(Hand::OffHand)),
            Some(CanonValue::Str(label)) if label == "Skill" => Ok(Self::Skill),
            other => Err(Error::invalid("pass label", &format!("{other:?}"))),
        }
    }
}

/// The offence call of the pass list `passes` of a skill with `flags`: an attack's hand passes,
/// main hand first, each with its source; a non-attack's one `Skill` pass.
pub(super) fn offence(passes: &CanonValue, flags: &SkillFlags) -> Result<OffenceCheckpoint, Error> {
    let mut sources = [None, None];
    let mut labels = Vec::new();
    for pass in table(passes).values() {
        let label = Label::of(pass)?;
        if let Label::Hand(hand) = label {
            let source = table(pass)
                .remove(&key("source"))
                .ok_or_else(|| Error::invalid("pass source", hand.pob_name()))?;
            sources[usize::from(hand == Hand::OffHand)] = Some(skill_state::weapon(&source)?);
        }
        labels.push(label);
    }
    let attack = flags.contains("attack");
    let passes = match (attack, labels.as_slice()) {
        (false, [Label::Skill]) => PassList::NonAttack,
        (true, []) => PassList::Attack(AttackHands::Neither),
        (true, [Label::Hand(Hand::MainHand)]) => PassList::Attack(AttackHands::MainHand),
        (true, [Label::Hand(Hand::OffHand)]) => PassList::Attack(AttackHands::OffHand),
        (true, [Label::Hand(Hand::MainHand), Label::Hand(Hand::OffHand)]) => {
            PassList::Attack(AttackHands::Both)
        }
        _ => return Err(Error::invalid("pass list", &format!("{labels:?}"))),
    };
    Ok(OffenceCheckpoint { passes, sources })
}

/// Checks that the current pass `pass` is the pass of `hand`.
pub(super) fn check_pass(pass: &CanonValue, hand: Option<&str>) -> Result<(), Error> {
    let label = Label::of(pass)?;
    let matches = match (label, hand) {
        (Label::Skill, None) => true,
        (Label::Hand(held), Some(hand)) => held.pob_name() == hand,
        _ => false,
    };
    if matches {
        Ok(())
    } else {
        Err(Error::invalid("pass label", hand.unwrap_or("-")))
    }
}

/// The number locals of `locals`, by name; other locals are left out.
pub(super) fn number_locals(locals: &CanonValue) -> Vec<(Box<str>, f64)> {
    table(locals)
        .into_iter()
        .filter_map(|(name, value)| match (name, value) {
            (CanonKey::Str(name), CanonValue::Number(n)) => Some((name.into_boxed_str(), n)),
            _ => None,
        })
        .collect()
}

/// The env inputs `env`. A capture whose party members hold mods is refused: the engine has no
/// party model, and calcResistForType reads them.
pub(super) fn env(env: &CanonValue) -> Result<EnvCheckpoint, Error> {
    let fields = table(env);
    let field = |name: &str| fields.get(&key(name));
    let number = |name: &str| match field(name) {
        None => Ok(None),
        Some(CanonValue::Number(n)) => Ok(Some(*n)),
        Some(_) => Err(Error::invalid("env number", name)),
    };
    let flag = |name: &str| match field(name) {
        None => Ok(false),
        Some(CanonValue::Bool(set)) => Ok(*set),
        Some(_) => Err(Error::invalid("env flag", name)),
    };
    let mode = match field("mode") {
        Some(CanonValue::Str(mode)) => mode.as_str().into(),
        _ => return Err(Error::invalid("env mode", "not a string")),
    };
    let config = table(field("configInput").unwrap_or(&CanonValue::Empty))
        .into_iter()
        .map(|(name, value)| {
            let CanonKey::Str(name) = name else {
                return Err(Error::invalid("config input", &format!("{name:?}")));
            };
            let value = match value {
                CanonValue::Number(n) => ConfigValue::Number(n),
                CanonValue::Str(text) => ConfigValue::Text(text),
                CanonValue::Bool(set) => ConfigValue::Boolean(set),
                _ => return Err(Error::invalid("config input", &name)),
            };
            Ok((name.into_boxed_str(), value))
        })
        .collect::<Result<_, _>>()?;
    let keystones_added = table(field("keystonesAdded").unwrap_or(&CanonValue::Empty))
        .into_iter()
        .filter_map(|(name, added)| match (name, added) {
            (CanonKey::Str(name), CanonValue::Bool(true)) => Some(Ok(name.into_boxed_str())),
            (_, CanonValue::Bool(false)) => None,
            (name, _) => Some(Err(Error::invalid("keystone added", &format!("{name:?}")))),
        })
        .collect::<Result<_, _>>()?;
    let party = number("partyMods")?.ok_or_else(|| Error::invalid("party members", "no count"))?;
    if party != 0.0 {
        return Err(Error::invalid("party members", &format!("{party} mods")));
    }
    let item_multipliers = table(field("itemMultipliers").unwrap_or(&CanonValue::Empty))
        .into_iter()
        .map(|(name, value)| match (name, value) {
            (CanonKey::Str(name), CanonValue::Number(n)) => Ok((VarId::from_pob(&name), n)),
            (name, _) => Err(Error::invalid("item multiplier", &format!("{name:?}"))),
        })
        .collect::<Result<_, _>>()?;
    Ok(EnvCheckpoint {
        config,
        enemy_level: number("enemyLevel")?,
        class_id: number("classId")?,
        mode,
        mode_buffs: flag("mode_buffs")?,
        mode_combat: flag("mode_combat")?,
        mode_effective: flag("mode_effective")?,
        keystones_added,
        item_multipliers,
    })
}

fn key(name: &str) -> CanonKey {
    CanonKey::Str(name.to_owned())
}
