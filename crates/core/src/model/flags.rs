//! `ModFlags` and `KeywordFlags` with PoB's exact bit values.
//!
//! The constants are written by hand because code names them; the M1-01 dump check compares
//! them with PoB's tables in both directions (design note 0001 §6), allowing a pinned PoB to lack
//! a constant a newer PoB added. Unknown bits are kept.

// Behaviour reference: Data/Global.lua ModFlag, KeywordFlag (lines 231-306) @ 0ed218c5
// Behaviour reference: Data/Global.lua ModFlag.Trap @ 868548716 (added after 0ed218c5)
// Behaviour reference: Data/Global.lua ModFlag.Quarterstaff (line 265) @ 60e8e7c4

use crate::canon::CanonValue;
use crate::error::ModProblem;
use crate::model::Fault;

/// `2^53`: PoB's 64-bit flag helpers keep 53 bits (`HIGH_MASK_53`), so every flag value is an
/// exact `f64`.
const MAX_FLAGS: u64 = 1 << 53;

bitflags::bitflags! {
    /// What a mod applies to: damage modes, sources and weapon types (PoB `ModFlag`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct ModFlags: u64 {
        /// PoB `ModFlag.Attack`.
        const ATTACK = 0x0000_0000_0000_0001;
        /// PoB `ModFlag.Spell`.
        const SPELL = 0x0000_0000_0000_0002;
        /// PoB `ModFlag.Hit`.
        const HIT = 0x0000_0000_0000_0004;
        /// PoB `ModFlag.Dot`.
        const DOT = 0x0000_0000_0000_0008;
        /// PoB `ModFlag.Cast`.
        const CAST = 0x0000_0000_0000_0010;
        /// PoB `ModFlag.Thorns`.
        const THORNS = 0x0000_0000_0000_0020;
        /// PoB `ModFlag.Melee`.
        const MELEE = 0x0000_0000_0000_0100;
        /// PoB `ModFlag.Area`.
        const AREA = 0x0000_0000_0000_0200;
        /// PoB `ModFlag.Projectile`.
        const PROJECTILE = 0x0000_0000_0000_0400;
        /// PoB `ModFlag.SourceMask`.
        const SOURCE_MASK = 0x0000_0000_0000_0600;
        /// PoB `ModFlag.Ailment`.
        const AILMENT = 0x0000_0000_0000_0800;
        /// PoB `ModFlag.MeleeHit`.
        const MELEE_HIT = 0x0000_0000_0000_1000;
        /// PoB `ModFlag.Weapon`.
        const WEAPON = 0x0000_0000_0000_2000;
        /// PoB `ModFlag.Axe`.
        const AXE = 0x0000_0000_0001_0000;
        /// PoB `ModFlag.Bow`.
        const BOW = 0x0000_0000_0002_0000;
        /// PoB `ModFlag.Claw`.
        const CLAW = 0x0000_0000_0004_0000;
        /// PoB `ModFlag.Dagger`.
        const DAGGER = 0x0000_0000_0008_0000;
        /// PoB `ModFlag.Mace`.
        const MACE = 0x0000_0000_0010_0000;
        /// PoB `ModFlag.Staff`.
        const STAFF = 0x0000_0000_0020_0000;
        /// PoB `ModFlag.Sword`.
        const SWORD = 0x0000_0000_0040_0000;
        /// PoB `ModFlag.Wand`.
        const WAND = 0x0000_0000_0080_0000;
        /// PoB `ModFlag.Unarmed`.
        const UNARMED = 0x0000_0000_0100_0000;
        /// PoB `ModFlag.Fishing`.
        const FISHING = 0x0000_0000_0200_0000;
        /// PoB `ModFlag.Crossbow`.
        const CROSSBOW = 0x0000_0000_0400_0000;
        /// PoB `ModFlag.Flail`.
        const FLAIL = 0x0000_0000_0800_0000;
        /// PoB `ModFlag.Spear`.
        const SPEAR = 0x0000_0000_1000_0000;
        /// PoB `ModFlag.Warstaff`.
        const WARSTAFF = 0x0000_0000_2000_0000;
        /// PoB `ModFlag.Quarterstaff`, the name of [`ModFlags::WARSTAFF`] from PoB 60e8e7c4 on.
        const QUARTERSTAFF = 0x0000_0000_2000_0000;
        /// PoB `ModFlag.Talisman`.
        const TALISMAN = 0x0000_0000_4000_0000;
        /// PoB `ModFlag.Trap`, from PoB 868548716 on.
        const TRAP = 0x0000_0000_8000_0000;
        /// PoB `ModFlag.WeaponMelee`.
        const WEAPON_MELEE = 0x0000_0001_0000_0000;
        /// PoB `ModFlag.WeaponRanged`.
        const WEAPON_RANGED = 0x0000_0002_0000_0000;
        /// PoB `ModFlag.Weapon1H`.
        const WEAPON_1H = 0x0000_0004_0000_0000;
        /// PoB `ModFlag.Weapon2H`.
        const WEAPON_2H = 0x0000_0008_0000_0000;
        // PoB's mask leaves out WARSTAFF (0x20000000); copied as is, never "fixed".
        /// PoB `ModFlag.WeaponMask`.
        const WEAPON_MASK = 0x0000_000F_5FFF_0000;
    }
}

impl ModFlags {
    /// The constants that name one bit by PoB's old and new names, `(old, new)`. PoB's table
    /// holds one name of each pair.
    pub const RENAMED: [(&'static str, &'static str); 1] = [("WARSTAFF", "QUARTERSTAFF")];
}

bitflags::bitflags! {
    /// Skill keywords and effect types a mod applies to (PoB `KeywordFlag`).
    ///
    /// A mod matches any of its keywords, or all of them when it has `MATCH_ALL`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct KeywordFlags: u64 {
        /// PoB `KeywordFlag.Aura`.
        const AURA = 0x0000_0001;
        /// PoB `KeywordFlag.Curse`.
        const CURSE = 0x0000_0002;
        /// PoB `KeywordFlag.Warcry`.
        const WARCRY = 0x0000_0004;
        /// PoB `KeywordFlag.Movement`.
        const MOVEMENT = 0x0000_0008;
        /// PoB `KeywordFlag.Physical`.
        const PHYSICAL = 0x0000_0010;
        /// PoB `KeywordFlag.Fire`.
        const FIRE = 0x0000_0020;
        /// PoB `KeywordFlag.Cold`.
        const COLD = 0x0000_0040;
        /// PoB `KeywordFlag.Lightning`.
        const LIGHTNING = 0x0000_0080;
        /// PoB `KeywordFlag.Chaos`.
        const CHAOS = 0x0000_0100;
        /// PoB `KeywordFlag.Vaal`.
        const VAAL = 0x0000_0200;
        /// PoB `KeywordFlag.Bow`.
        const BOW = 0x0000_0400;
        /// PoB `KeywordFlag.Arrow`.
        const ARROW = 0x0000_0800;
        /// PoB `KeywordFlag.Trap`.
        const TRAP = 0x0000_1000;
        /// PoB `KeywordFlag.Mine`.
        const MINE = 0x0000_2000;
        /// PoB `KeywordFlag.Totem`.
        const TOTEM = 0x0000_4000;
        /// PoB `KeywordFlag.Minion`.
        const MINION = 0x0000_8000;
        /// PoB `KeywordFlag.Attack`.
        const ATTACK = 0x0001_0000;
        /// PoB `KeywordFlag.Spell`.
        const SPELL = 0x0002_0000;
        /// PoB `KeywordFlag.Hit`.
        const HIT = 0x0004_0000;
        /// PoB `KeywordFlag.Ailment`.
        const AILMENT = 0x0008_0000;
        /// PoB `KeywordFlag.Brand`.
        const BRAND = 0x0010_0000;
        /// PoB `KeywordFlag.Poison`.
        const POISON = 0x0020_0000;
        /// PoB `KeywordFlag.Bleed`.
        const BLEED = 0x0040_0000;
        /// PoB `KeywordFlag.Ignite`.
        const IGNITE = 0x0080_0000;
        /// PoB `KeywordFlag.PhysicalDot`.
        const PHYSICAL_DOT = 0x0100_0000;
        /// PoB `KeywordFlag.LightningDot`.
        const LIGHTNING_DOT = 0x0200_0000;
        /// PoB `KeywordFlag.ColdDot`.
        const COLD_DOT = 0x0400_0000;
        /// PoB `KeywordFlag.FireDot`.
        const FIRE_DOT = 0x0800_0000;
        /// PoB `KeywordFlag.ChaosDot`.
        const CHAOS_DOT = 0x1000_0000;
        /// PoB `KeywordFlag.MatchAll`.
        const MATCH_ALL = 0x4000_0000;
    }
}

/// Decodes a flags number: an integer in `[0, 2^53]`, and not `-0`.
pub(crate) fn decode_bits(value: &CanonValue) -> Result<u64, Fault> {
    let CanonValue::Number(x) = *value else {
        return Err(Fault::new(ModProblem::WrongType));
    };
    whole_number(x).ok_or_else(|| Fault::new(ModProblem::InvalidFlags))
}

/// `x` as an integer, if it is one in `[0, 2^53]` that re-encodes to the same number.
pub(crate) fn whole_number(x: f64) -> Option<u64> {
    // 2^53 is an exact f64, so the bound check is exact. `-0` passes it but would re-encode as
    // `0`, so its sign is checked too.
    let in_range = (0.0..=MAX_FLAGS as f64).contains(&x) && x.is_sign_positive();
    if !in_range || x.fract() != 0.0 {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "x is an integer in [0, 2^53], checked above, so the cast is exact"
    )]
    Some(x as u64)
}

/// Encodes flag bits as a canon number. Bits above 2^53 cannot come from PoB.
pub(crate) fn encode_bits(bits: u64) -> CanonValue {
    CanonValue::Number(bits_number(bits))
}

/// Flag bits as PoB's number. Bits above 2^53 cannot come from PoB.
pub(crate) fn bits_number(bits: u64) -> f64 {
    bits as f64
}
