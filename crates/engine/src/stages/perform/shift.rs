// Behaviour reference: CalcDefence.lua calcs.buildDefenceEstimations § damage shift tables
// (lines 2359-2375) @ 868135ae

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::damage_shift::ShiftTable;
use tc_core::model::{ModKind, ModName};

use super::db::Db;
use crate::{CalcError, StageCtx};

#[derive(Debug, Default)]
struct Shares {
    over_time: Box<[ModName]>,
    hits: Box<[ModName]>,
}

#[derive(Debug)]
pub(super) struct ShiftNames(DamageTypeMap<DamageTypeMap<Shares>>);

impl ShiftNames {
    pub(super) fn new() -> Self {
        Self(DamageTypeMap::from_fn(|from| {
            DamageTypeMap::from_fn(|to| {
                if to == from {
                    return Shares::default();
                }
                let (name, to) = (from.name(), to.name());
                let group = |infix: &str| {
                    let own = ModName::from_pob(&format!("{name}{infix}{to}"));
                    let elemental = (from.is_elemental())
                        .then(|| ModName::from_pob(&format!("Elemental{infix}{to}")));
                    [own].into_iter().chain(elemental).collect()
                };
                Shares {
                    over_time: group("DamageTakenAs"),
                    hits: group("DamageFromHitsTakenAs"),
                }
            })
        }))
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &ModName> {
        let rows = self.0.iter().flat_map(|(_, row)| row.iter());
        rows.flat_map(|(_, shares)| shares.over_time.iter().chain(shares.hits.iter()))
    }

    pub(super) fn read(&self, ctx: &mut StageCtx<'_>, db: Db) -> Result<ShiftTable, CalcError> {
        ShiftTable::try_new(|from: DamageType, to| {
            let shares = &self.0[from][to];
            let over_time = db.sum_names(ctx, ModKind::Base, &shares.over_time)?;
            Ok::<_, CalcError>(over_time + db.sum_names(ctx, ModKind::Base, &shares.hits)?)
        })
    }
}
