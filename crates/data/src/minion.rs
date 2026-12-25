//! Minion data: PoB's `data.minions`, the spectres included.

// Behaviour reference: src/Modules/Data.lua data.minions and data.spectres (lines 1141-1152),
// src/Data/Minions.lua, src/Data/Spectres.lua @ 868135ae.

use tc_core::model::Modifier;

use crate::read::{At, Problem};

/// The typed paths, with `*` for any one key, at which [`Minion`] reads mods from its record.
/// Datagen round-trips the mods at these paths, as it does the node mods.
pub const MINION_MOD_PATHS: [&str; 1] = ["/modList/*"];

/// A minion or spectre, PoB's `data.minions[id]`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Minion {
    /// PoB's key, such as `RaisedZombie`, or a monster's metadata path for a spectre.
    pub id: Box<str>,
    /// The minion's name.
    pub name: Box<str>,
    /// The name of the output that caps how many the player can have, such as
    /// `ActiveZombieLimit`; `ActiveSpectreLimit` for every spectre.
    pub limit: Option<Box<str>>,
    /// The multiplier of the monster life table that gives the minion's base life.
    pub life: f64,
    /// The fraction of its life the minion has as energy shield, if it has any.
    pub energy_shield: Option<f64>,
    /// The multiplier of the monster armour table, if the minion has armour.
    pub armour: Option<f64>,
    /// The multiplier of the monster evasion table, if the minion has evasion.
    pub evasion: Option<f64>,
    /// The multiplier of the monster damage table that gives the minion's base damage.
    pub damage: f64,
    /// How far the minion's damage spreads around its base, as a fraction.
    pub damage_spread: f64,
    /// The base time of one attack, in seconds.
    pub attack_time: f64,
    /// PoB's `baseDamageIgnoresAttackSpeed`.
    pub base_damage_ignores_attack_speed: bool,
    /// The attack range.
    pub attack_range: f64,
    /// The multiplier of the monster accuracy table.
    pub accuracy: f64,
    /// The base critical hit chance, in percent.
    pub crit_chance: f64,
    /// The weapon type of the main hand, PoB's `weaponType1`.
    pub main_hand: Option<Box<str>>,
    /// The weapon type of the off hand, PoB's `weaponType2`.
    pub off_hand: Option<Box<str>>,
    /// The minion's resistances.
    pub resists: Resists,
    /// The resistances the minion has as a companion.
    pub companion_resists: Resists,
    /// The spirit a spectre of the monster reserves.
    pub spectre_reservation: f64,
    /// The spirit a companion of the monster reserves.
    pub companion_reservation: f64,
    /// The monster category, such as `Undead`.
    pub monster_category: Option<Box<str>>,
    /// The monster tags, in PoB's order.
    pub monster_tags: Box<[Box<str>]>,
    /// The ids of the minion's skills, in PoB's order.
    pub skills: Box<[Box<str>]>,
    /// The minion's own mods, in PoB's order, each from `Minion:<name>`.
    pub mods: Box<[Modifier]>,
}

/// The four resistances of a monster, in percent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Resists {
    /// Fire resistance.
    pub fire: f64,
    /// Cold resistance.
    pub cold: f64,
    /// Lightning resistance.
    pub lightning: f64,
    /// Chaos resistance.
    pub chaos: f64,
}

/// The fields of a minion record this crate does not read: movement, where the monster lives,
/// and the selector's flags.
const MINION_IGNORED: [&str; 3] = ["baseMovementSpeed", "extraFlags", "spawnLocation"];

/// The fields [`Minion::read`] reads.
const MINION_READ: [&str; 30] = [
    "id",
    "name",
    "limit",
    "life",
    "energyShield",
    "armour",
    "evasion",
    "damage",
    "damageSpread",
    "attackTime",
    "baseDamageIgnoresAttackSpeed",
    "attackRange",
    "accuracy",
    "critChance",
    "weaponType1",
    "weaponType2",
    "fireResist",
    "coldResist",
    "lightningResist",
    "chaosResist",
    "companionFireResist",
    "companionColdResist",
    "companionLightningResist",
    "companionChaosResist",
    "spectreReservation",
    "companionReservation",
    "monsterCategory",
    "monsterTags",
    "skillList",
    "modList",
];

impl Minion {
    /// Reads a minions record.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        at.only_fields(&[&MINION_READ, &MINION_IGNORED])?;
        let number = |name: &str| at.field(name)?.f64();
        let opt_number = |name: &str| at.opt_field(name)?.map(|n| n.f64()).transpose();
        let opt_text = |name: &str| at.opt_field(name)?.map(|t| t.text()).transpose();
        let resists = |[fire, cold, lightning, chaos]: [&str; 4]| -> Result<Resists, Problem> {
            Ok(Resists {
                fire: number(fire)?,
                cold: number(cold)?,
                lightning: number(lightning)?,
                chaos: number(chaos)?,
            })
        };
        Ok(Self {
            id: at.field("id")?.text()?,
            name: at.field("name")?.text()?,
            limit: opt_text("limit")?,
            life: number("life")?,
            energy_shield: opt_number("energyShield")?,
            armour: opt_number("armour")?,
            evasion: opt_number("evasion")?,
            damage: number("damage")?,
            damage_spread: number("damageSpread")?,
            attack_time: number("attackTime")?,
            base_damage_ignores_attack_speed: at
                .opt_field("baseDamageIgnoresAttackSpeed")?
                .map_or(Ok(false), |flag| flag.bool())?,
            attack_range: number("attackRange")?,
            accuracy: number("accuracy")?,
            crit_chance: number("critChance")?,
            main_hand: opt_text("weaponType1")?,
            off_hand: opt_text("weaponType2")?,
            resists: resists(["fireResist", "coldResist", "lightningResist", "chaosResist"])?,
            companion_resists: resists([
                "companionFireResist",
                "companionColdResist",
                "companionLightningResist",
                "companionChaosResist",
            ])?,
            spectre_reservation: number("spectreReservation")?,
            companion_reservation: number("companionReservation")?,
            monster_category: opt_text("monsterCategory")?,
            monster_tags: at.field("monsterTags")?.list(At::text)?,
            skills: at.field("skillList")?.list(At::text)?,
            mods: at.field("modList")?.list(At::modifier)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const SPECTRE: &str = concat!(
        r#"{"accuracy":1,"armour":0.40000000000000002,"attackRange":18,"attackTime":1.5,"#,
        r#""chaosResist":0,"coldResist":0,"companionChaosResist":0,"companionColdResist":0,"#,
        r#""companionFireResist":50,"companionLightningResist":0,"companionReservation":44.399999999999999,"#,
        r#""critChance":5,"damage":2.2000000000000002,"damageSpread":0.20000000000000001,"#,
        r#""energyShield":0.20000000000000001,"evasion":0.5,"extraFlags":{"recommendedSpectre":true},"#,
        r#""fireResist":75,"id":"Metadata/Cocoon","life":2.2000000000000002,"lightningResist":0,"#,
        r#""limit":"ActiveSpectreLimit","modList":{"$t":"empty"},"monsterCategory":"Demon","#,
        r#""monsterTags":["abyssal","demon"],"name":"Lightless Abomination","#,
        r#""skillList":["MeleeAtAnimationSpeed","MPSAbyssCocoon3BallSpit"],"#,
        r#""spawnLocation":["Lightless Void"],"spectreReservation":90,"weaponType1":"Bow","weaponType2":"Shield"}"#,
    );

    fn read(text: &str) -> Result<Minion, Problem> {
        Minion::read(&At::root(&canon::decode(text.as_bytes()).unwrap()))
    }

    #[test]
    fn read_spectre_gives_its_optional_defences_weapons_and_resists() {
        let spectre = read(SPECTRE).unwrap();
        assert_eq!(
            (spectre.energy_shield, spectre.armour, spectre.evasion),
            (Some(0.2), Some(0.4), Some(0.5))
        );
        assert_eq!(
            (spectre.main_hand.as_deref(), spectre.off_hand.as_deref()),
            (Some("Bow"), Some("Shield"))
        );
        assert_eq!(spectre.resists.fire, 75.0);
        assert_eq!(spectre.companion_resists.fire, 50.0);
        assert!(!spectre.base_damage_ignores_attack_speed);
        assert_eq!(spectre.skills.len(), 2);
        assert!(spectre.mods.is_empty());
    }
}
