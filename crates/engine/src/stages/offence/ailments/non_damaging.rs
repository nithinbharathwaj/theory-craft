//! The non-damaging ailments, the buildups against the enemy's poise, knockback and stun (design
//! note 0024 §8): per pass, the legacy and knockback chances before the ailment chances,
//! `offence.secondary_chances`.

mod secondary;
#[cfg(test)]
mod tests;

use tc_core::model::ModName;

pub use secondary::SecondaryChances;

fn names<const N: usize>(pob: [&str; N]) -> [ModName; N] {
    pob.map(ModName::from_pob)
}
