//! The enemy's resistance to a damage type, which hits and ailments meet.

// Behaviour reference: Modules/CalcOffence.lua calcResistForType (lines 829-843, the party's at
// 835-836) @ 868135ae

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::hit_damage::{enemy_max_resist, enemy_resist};
use tc_core::calc::pob_math::lua;
use tc_core::model::{ModKind, ModName};
use tc_data::GameData;

use super::mods::{Mods, actor_number, lua_number};
use crate::party;
use crate::stages::setup::tables::Tables;
use crate::{ActorRef, CalcError, CfgSel, StageCtx};

fn one(pob: &str) -> [ModName; 1] {
    [ModName::from_pob(pob)]
}

/// The names one type's resistance reads.
#[derive(Debug)]
struct TypeNames {
    resist: Box<[ModName]>,
    resist_override: [ModName; 1],
    resist_stat: Box<str>,
    equal_to_yours: [ModName; 1],
    party_equal_to_yours: Box<str>,
}

impl TypeNames {
    fn new(kind: DamageType) -> Self {
        let own = ModName::from_pob(&format!("{kind}Resist"));
        let resist = if kind.is_elemental() {
            vec![own.clone(), ModName::from_pob("ElementalResist")]
        } else {
            vec![own.clone()]
        };
        Self {
            resist: resist.into_boxed_slice(),
            resist_override: [own],
            resist_stat: format!("{kind}Resist").into(),
            equal_to_yours: one(&format!("Enemy{kind}ResistEqualToYours")),
            party_equal_to_yours: format!("Enemy{kind}ResistEqualToYours").into(),
        }
    }
}

/// The party's resistance when its `Enemy<Type>ResistEqualToYours` is set. PoB raises on a
/// party without that resistance, which is reported and read as the enemy's own.
fn party_resist(ctx: &mut StageCtx<'_>, names: &TypeNames) -> Result<Option<f64>, CalcError> {
    if !party::member_flag(ctx, &names.party_equal_to_yours) {
        return Ok(None);
    }
    let resist = party::member_number(ctx, &names.resist_stat)?;
    if resist.is_none()
        && ctx
            .state()
            .party()
            .member
            .output(&names.resist_stat)
            .is_none()
    {
        ctx.diagnose(party::UNREADABLE)?;
    }
    Ok(resist)
}

/// PoB's `calcResistForType`: the game's resistance limits, the config's enemy resistances and
/// the names they are read by.
#[derive(Debug)]
pub(crate) struct EnemyResist {
    enemy_max: f64,
    cap: f64,
    floor: f64,
    config: DamageTypeMap<Option<f64>>,
    names: DamageTypeMap<TypeNames>,
    do_not_change_max: [ModName; 1],
}

impl EnemyResist {
    /// The resistances with the config's enemy resistance of each type (`enemy<Type>Resist`).
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks a resistance limit.
    pub(crate) fn new(
        data: &GameData,
        config: DamageTypeMap<Option<f64>>,
    ) -> Result<Self, CalcError> {
        let misc = |key| Tables::new(data).constant("misc", key);
        Ok(Self {
            enemy_max: misc("EnemyMaxResist")?,
            cap: misc("MaxResistCap")?,
            floor: misc("ResistFloor")?,
            config,
            names: DamageTypeMap::from_fn(TypeNames::new),
            do_not_change_max: one("DoNotChangeMaxResFromConfig"),
        })
    }

    /// The enemy's resistance of `kind` queried with `cfg`.
    ///
    /// # Errors
    ///
    /// [`CalcError::NotANumber`] when an override or the player's resistance it equals is not a
    /// number; the errors of the queries.
    pub(crate) fn resist(
        &self,
        ctx: &mut StageCtx<'_>,
        kind: DamageType,
        cfg: CfgSel<'_>,
    ) -> Result<f64, CalcError> {
        let enemy = Mods::actor(ctx, ActorRef::Enemy)?;
        let player = Mods::actor(ctx, ActorRef::Player)?;
        let names = &self.names[kind];
        let stage = ctx.stage_id();
        let not_a_number = |stat| CalcError::NotANumber { stage, stat };
        let resist_override = enemy.override_value(ctx, cfg, &names.resist_override)?;
        let max = if enemy.flag(ctx, CfgSel::Nil, &self.do_not_change_max)? {
            self.enemy_max
        } else {
            enemy_max_resist(self.config[kind], self.enemy_max, self.cap)
        };
        let resist = match resist_override {
            Some(value) => lua_number(&value).ok_or_else(|| not_a_number("resist override"))?,
            None if player.flag(ctx, CfgSel::Nil, &names.equal_to_yours)? => {
                actor_number(ctx, ActorRef::Player, &names.resist_stat)?
                    .ok_or_else(|| not_a_number("player resist"))?
            }
            None => match party_resist(ctx, names)? {
                Some(resist) => resist,
                None => {
                    let base = enemy.sum(ctx, ModKind::Base, cfg, &names.resist)?;
                    base * lua::max(enemy.modifier(ctx, cfg, &names.resist)?, 0.0)
                }
            },
        };
        Ok(enemy_resist(resist, max, self.floor))
    }
}
