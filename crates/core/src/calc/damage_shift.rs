//! Damage taken as another type: the share of each type's damage that is taken as each type, and
//! the damage taken per type it gives (design note 0032 §3).

// Behaviour reference: Modules/CalcDefence.lua calcs.buildDefenceEstimations § Damage Taken as
// (lines 2359-2431) @ 868135ae

use super::damage::{DamageType, DamageTypeMap};
use super::pob_math::lua;

/// For each source type, the percentage of its damage taken as each type.
///
/// ```
/// use tc_core::calc::damage::{DamageType, DamageTypeMap};
/// use tc_core::calc::damage_shift::ShiftTable;
///
/// let shares = |from, to| Ok::<_, ()>(if (from, to) == (DamageType::Cold, DamageType::Fire) { 30.0 } else { 0.0 });
/// let table = ShiftTable::try_new(shares)?;
/// assert_eq!(table.share(DamageType::Cold, DamageType::Cold), 70.0);
/// let taken = table.taken(&DamageTypeMap::from_fn(|_| 100.0));
/// assert_eq!(taken[DamageType::Fire], 130.0);
/// # Ok::<(), ()>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShiftTable(DamageTypeMap<DamageTypeMap<f64>>);

impl ShiftTable {
    /// The table in which each source type moves `moved(from, to)` percent to each other type and
    /// keeps the rest, at least 0. Shares that add up to more than 100 are not scaled down.
    /// `moved` is called sources first, both in PoB's order, skipping the source itself.
    ///
    /// # Errors
    ///
    /// The first error of `moved`.
    pub fn try_new<E>(
        mut moved: impl FnMut(DamageType, DamageType) -> Result<f64, E>,
    ) -> Result<Self, E> {
        let mut table = DamageTypeMap::from_fn(|_| DamageTypeMap::from_fn(|_| 0.0));
        for from in DamageType::ALL {
            let mut total = 0.0;
            for to in DamageType::ALL.into_iter().filter(|to| *to != from) {
                let share = moved(from, to)?;
                table[from][to] = share;
                total += share;
            }
            table[from][from] = lua::max(100.0 - total, 0.0);
        }
        Ok(Self(table))
    }

    /// The percentage of `from` damage taken as `to` damage.
    #[must_use]
    pub fn share(&self, from: DamageType, to: DamageType) -> f64 {
        self.0[from][to]
    }

    /// The damage taken per type from `damage` per type: each type's own share first, then, in
    /// PoB's order of sources, the shares the other types move into it.
    #[must_use]
    pub fn taken(&self, damage: &DamageTypeMap<f64>) -> DamageTypeMap<f64> {
        let mut taken = damage.map(|kind, amount| amount * self.share(kind, kind) / 100.0);
        for from in DamageType::ALL {
            for to in DamageType::ALL.into_iter().filter(|to| *to != from) {
                taken[to] += damage[from] * self.share(from, to) / 100.0;
            }
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(shares: &[(DamageType, DamageType, f64)]) -> ShiftTable {
        let moved = |from, to| {
            let share = shares.iter().find(|(f, t, _)| (*f, *t) == (from, to));
            Ok::<_, ()>(share.map_or(0.0, |(.., share)| *share))
        };
        ShiftTable::try_new(moved).unwrap()
    }

    #[test]
    fn try_new_keeps_the_rest_and_never_less_than_zero() {
        use DamageType::{Chaos, Cold, Fire, Lightning, Physical};
        let table = table(&[
            (Physical, Fire, 30.0),
            (Physical, Cold, 20.0),
            (Lightning, Chaos, 80.0),
            (Lightning, Cold, 40.0),
        ]);
        assert_eq!(table.share(Physical, Physical), 50.0);
        assert_eq!(table.share(Lightning, Lightning), 0.0);
        assert_eq!(table.share(Lightning, Chaos), 80.0);
        assert_eq!(table.share(Fire, Fire), 100.0);
    }

    #[test]
    fn try_new_asks_sources_first_in_pob_order_and_stops_at_the_first_error() {
        let mut asked = Vec::new();
        let result = ShiftTable::try_new(|from, to| {
            asked.push((from, to));
            if asked.len() == 6 { Err(()) } else { Ok(0.0) }
        });
        assert_eq!(result, Err(()));
        use DamageType::{Chaos, Cold, Fire, Lightning, Physical};
        let want = [
            (Physical, Lightning),
            (Physical, Cold),
            (Physical, Fire),
            (Physical, Chaos),
            (Lightning, Physical),
            (Lightning, Cold),
        ];
        assert_eq!(asked, want);
    }

    #[test]
    fn taken_adds_the_own_share_then_the_moved_shares_in_source_order() {
        use DamageType::{Chaos, Cold, Fire, Lightning, Physical};
        let table = table(&[
            (Physical, Fire, 10.0),
            (Cold, Fire, 25.0),
            (Cold, Chaos, 100.0),
        ]);
        let damage = DamageTypeMap::from_fn(|kind| match kind {
            Physical => 0.1,
            Lightning => 1.0,
            Cold => 0.7,
            Fire => 0.3,
            Chaos => 2.0,
        });
        let taken = table.taken(&damage);
        assert_eq!(
            taken[Physical].to_bits(),
            (0.1_f64 * 90.0 / 100.0).to_bits()
        );
        assert_eq!(taken[Cold], 0.0);
        let fire = 0.3_f64 * 100.0 / 100.0 + 0.1 * 10.0 / 100.0 + 0.7 * 25.0 / 100.0;
        assert_eq!(taken[Fire].to_bits(), fire.to_bits());
        let chaos = 2.0_f64 * 100.0 / 100.0 + 0.7 * 100.0 / 100.0;
        assert_eq!(taken[Chaos].to_bits(), chaos.to_bits());
        assert_eq!(taken[Lightning], 1.0);
    }
}
