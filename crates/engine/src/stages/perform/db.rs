//! The ModDb queries the perform stages make on one actor's main ModDb, with PoB's `nil` cfg.

use std::slice;

use tc_core::budget::Counter;
use tc_core::calc::scaler::Scaler;
use tc_core::model::{ActorLink, ModKind, ModName, ModValue, Numeral, Source, VarId};
use tc_moddb::calc::calc_val;
use tc_moddb::{KindFilter, ModLookup, QueryCfg, StoreId};

use crate::{ActorRef, CalcError, InvocationId, OutStat, StageCtx, StageId};

/// One actor's main ModDb, queried for one stage invocation.
#[derive(Clone, Copy, Debug)]
pub(super) struct Db {
    pub(super) actor: ActorRef,
    store: StoreId,
    stage: StageId,
}

impl Db {
    pub(super) fn of(ctx: &StageCtx<'_>, invocation: &InvocationId) -> Result<Self, CalcError> {
        let store = ctx.state().mod_db(invocation.actor)?;
        Ok(Self {
            actor: invocation.actor,
            store,
            stage: invocation.stage,
        })
    }

    /// The ModDb of the actor `link` reaches from this one, if any.
    pub(super) fn linked(
        self,
        ctx: &StageCtx<'_>,
        link: ActorLink,
    ) -> Result<Option<Self>, CalcError> {
        let Some(actor) = ctx.state().resolve(self.actor, link) else {
            return Ok(None);
        };
        self.with_actor(ctx, actor).map(Some)
    }

    pub(super) fn with_actor(self, ctx: &StageCtx<'_>, actor: ActorRef) -> Result<Self, CalcError> {
        Ok(Self {
            actor,
            store: ctx.state().mod_db(actor)?,
            stage: self.stage,
        })
    }

    /// `modDB:Sum(kind, nil, name)`.
    pub(super) fn sum(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &str,
    ) -> Result<f64, CalcError> {
        self.sum_names(ctx, kind, &[ModName::from_pob(name)])
    }

    /// `modDB:Sum(kind, nil, names…)`, the names in PoB's order.
    pub(super) fn sum_names(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        names: &[ModName],
    ) -> Result<f64, CalcError> {
        self.sum_cfg(ctx, kind, &QueryCfg::default(), names)
    }

    /// `modDB:Sum(kind, cfg, names…)`, the names in PoB's order.
    pub(super) fn sum_cfg(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        cfg: &QueryCfg,
        names: &[ModName],
    ) -> Result<f64, CalcError> {
        ctx.query(|world, budget| world.sum(self.store, kind, cfg, names, budget))
    }

    /// `calcLib.mods(modDB, nil, names…)`: `modDB:Sum("INC", nil, names…)`, then
    /// `modDB:More(nil, names…)`.
    pub(super) fn scaler_names(
        self,
        ctx: &mut StageCtx<'_>,
        names: &[ModName],
    ) -> Result<Scaler, CalcError> {
        self.scaler_cfg(ctx, &QueryCfg::default(), names)
    }

    /// `calcLib.mods(modDB, cfg, names…)`.
    pub(super) fn scaler_cfg(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: &QueryCfg,
        names: &[ModName],
    ) -> Result<Scaler, CalcError> {
        let increased = self.sum_cfg(ctx, ModKind::Inc, cfg, names)?;
        let more = ctx.query(|world, budget| world.more(self.store, cfg, names, budget))?;
        Ok(Scaler::new(increased, more))
    }

    pub(super) fn sum_positive(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &str,
    ) -> Result<f64, CalcError> {
        let name = ModName::from_pob(name);
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.sum_positive(self.store, kind, &cfg, &name, budget))
    }

    /// `modDB:Flag(nil, names…)`.
    pub(super) fn flag_names(
        self,
        ctx: &mut StageCtx<'_>,
        names: &[ModName],
    ) -> Result<bool, CalcError> {
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.flag(self.store, &cfg, names, budget))
    }

    /// `modDB:Max(nil, name)`: the largest value above 0, if any.
    pub(super) fn max(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<Option<f64>, CalcError> {
        self.max_cfg(ctx, &QueryCfg::default(), name)
    }

    /// `modDB:Max(nil, name)` for a name built at run time.
    pub(super) fn max_name(
        self,
        ctx: &mut StageCtx<'_>,
        name: &ModName,
    ) -> Result<Option<f64>, CalcError> {
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.max(self.store, &cfg, slice::from_ref(name), budget))
    }

    pub(super) fn max_cfg(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: &QueryCfg,
        name: &str,
    ) -> Result<Option<f64>, CalcError> {
        let names = [ModName::from_pob(name)];
        ctx.query(|world, budget| world.max(self.store, cfg, &names, budget))
    }

    pub(super) fn more_names(
        self,
        ctx: &mut StageCtx<'_>,
        names: &[ModName],
    ) -> Result<f64, CalcError> {
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.more(self.store, &cfg, names, budget))
    }

    pub(super) fn multiplier(self, ctx: &mut StageCtx<'_>, var: &str) -> Result<f64, CalcError> {
        let var = VarId::from_pob(var);
        ctx.query(|world, budget| {
            for (held, value) in world.multipliers(self.store)? {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if *held == var {
                    return Ok(value);
                }
            }
            Ok(0.0)
        })
    }

    /// The source of the first mod `modDB:Tabulate(kind, nil, name)` lists, if it lists any.
    pub(super) fn first_source(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &str,
    ) -> Result<Option<Option<Source>>, CalcError> {
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        let kinds = KindFilter::Only(kind);
        ctx.query(|world, budget| {
            let rows = world.tabulate(self.store, kinds, &cfg, &names, budget)?;
            Ok(rows.first().map(|row| row.modifier.source.clone()))
        })
    }

    pub(super) fn first_mod_source(
        self,
        ctx: &mut StageCtx<'_>,
        name: &str,
    ) -> Result<Option<Source>, CalcError> {
        let wanted = ModName::from_pob(name);
        ctx.query(|world, budget| {
            for (name, mut bucket) in world.buckets(self.store)? {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if *name == wanted {
                    return Ok(bucket.next().and_then(|modifier| modifier.source.clone()));
                }
            }
            Ok(None)
        })
    }

    /// `modDB:Sum("INC", nil, name)` and `modDB:More(nil, name)`, in that order.
    pub(super) fn scaler(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<Scaler, CalcError> {
        let increased = self.sum(ctx, ModKind::Inc, name)?;
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        let more = ctx.query(|world, budget| world.more(self.store, &cfg, &names, budget))?;
        Ok(Scaler::new(increased, more))
    }

    pub(super) fn written(self, ctx: &StageCtx<'_>, stat: OutStat) -> Result<f64, CalcError> {
        let value = ctx.state().stats(self.actor)?.get(stat);
        value.ok_or(CalcError::NotANumber {
            stage: self.stage,
            stat: stat.pob_name(),
        })
    }

    /// `calcLib.val(modDB, name)`.
    pub(super) fn val(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<f64, CalcError> {
        let name = ModName::from_pob(name);
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| calc_val(world, self.store, &name, &cfg, budget))
    }

    /// `modDB:Flag(nil, name)`.
    pub(super) fn flag(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.flag(self.store, &cfg, &names, budget))
    }

    /// `modDB:Flag(cfg, name)`.
    pub(super) fn flag_cfg(
        self,
        ctx: &mut StageCtx<'_>,
        cfg: &QueryCfg,
        name: &str,
    ) -> Result<bool, CalcError> {
        let names = [ModName::from_pob(name)];
        ctx.query(|world, budget| world.flag(self.store, cfg, &names, budget))
    }

    /// `modDB:HasMod(kind, nil, name)`.
    pub(super) fn has_mod(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &str,
    ) -> Result<bool, CalcError> {
        self.has_mod_cfg(ctx, kind, &QueryCfg::default(), name)
    }

    pub(super) fn has_mod_cfg(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        cfg: &QueryCfg,
        name: &str,
    ) -> Result<bool, CalcError> {
        let names = [ModName::from_pob(name)];
        ctx.query(|world, budget| world.has_mod(self.store, kind, cfg, &names, budget))
    }

    /// `modDB.conditions[var]`, without the `Condition:<var>` mods.
    pub(super) fn condition(self, ctx: &mut StageCtx<'_>, var: &str) -> Result<bool, CalcError> {
        let var = VarId::from_pob(var);
        let cfg = QueryCfg::default();
        let lookup = ModLookup::VarsOnly;
        let held =
            ctx.query(|world, budget| world.condition(self.store, &var, &cfg, lookup, budget))?;
        Ok(held.unwrap_or(false))
    }

    /// `modDB:Override(nil, names…)`, read as a number by `number`.
    ///
    /// # Errors
    ///
    /// [`CalcError::NotANumber`], naming `name`, when `number` gives no number for the value.
    fn override_as(
        self,
        ctx: &mut StageCtx<'_>,
        names: &[ModName],
        name: &'static str,
        number: fn(&ModValue) -> Option<f64>,
    ) -> Result<Option<f64>, CalcError> {
        let cfg = QueryCfg::default();
        let value = ctx.query(|world, budget| {
            let value = world.override_value(self.store, &cfg, names, budget)?;
            Ok(value.map(|value| number(value.as_ref())))
        })?;
        value
            .map(|number| {
                number.ok_or(CalcError::NotANumber {
                    stage: self.stage,
                    stat: name,
                })
            })
            .transpose()
    }

    /// `modDB:Override(nil, name)` where PoB does arithmetic on it: a number, or a numeral
    /// string as Lua converts it.
    ///
    /// # Errors
    ///
    /// [`CalcError::NotANumber`] for any other value, on which PoB raises a Lua error.
    pub(super) fn override_number(
        self,
        ctx: &mut StageCtx<'_>,
        name: &'static str,
    ) -> Result<Option<f64>, CalcError> {
        let names = [ModName::from_pob(name)];
        self.override_as(ctx, &names, name, lua_number)
    }

    /// `modDB:Override(nil, names…)` as [`override_number`](Self::override_number) reads it; an
    /// error names the first name.
    pub(super) fn override_number_names(
        self,
        ctx: &mut StageCtx<'_>,
        names: &[ModName],
    ) -> Result<Option<f64>, CalcError> {
        let name = match names.first() {
            Some(ModName::Stat(stat)) => stat.pob_name(),
            Some(ModName::Condition(var) | ModName::Multiplier(var)) => var.pob_name(),
            None => "",
        };
        self.override_as(ctx, names, name, lua_number)
    }

    /// `modDB:Override(nil, name)` where PoB writes it to the output as it is: a number.
    ///
    /// # Errors
    ///
    /// [`CalcError::NotANumber`] for any other value, which a numeric output cannot hold.
    pub(super) fn override_output(
        self,
        ctx: &mut StageCtx<'_>,
        name: &'static str,
    ) -> Result<Option<f64>, CalcError> {
        let names = [ModName::from_pob(name)];
        self.override_as(ctx, &names, name, |value| match value {
            ModValue::Number(number) => Some(*number),
            _ => None,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Enemy(pub(super) Option<Db>);

impl Enemy {
    pub(super) fn of(ctx: &StageCtx<'_>, db: Db) -> Result<Self, CalcError> {
        db.linked(ctx, ActorLink::Enemy).map(Self)
    }

    pub(super) fn flag(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        self.0.map_or(Ok(false), |enemy| enemy.flag(ctx, name))
    }

    pub(super) fn sum(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<f64, CalcError> {
        self.0
            .map_or(Ok(0.0), |enemy| enemy.sum(ctx, ModKind::Base, name))
    }

    pub(super) fn sum_cfg(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        cfg: &QueryCfg,
        names: &[ModName],
    ) -> Result<f64, CalcError> {
        self.0
            .map_or(Ok(0.0), |enemy| enemy.sum_cfg(ctx, kind, cfg, names))
    }

    pub(super) fn factor(
        self,
        ctx: &mut StageCtx<'_>,
        names: &[ModName],
    ) -> Result<f64, CalcError> {
        self.0.map_or(Ok(1.0), |enemy| {
            Ok(enemy.scaler_names(ctx, names)?.factor())
        })
    }

    pub(super) fn has_mod(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &str,
    ) -> Result<bool, CalcError> {
        self.0
            .map_or(Ok(false), |enemy| enemy.has_mod(ctx, kind, name))
    }
}

/// A value PoB does arithmetic on: a number, or a numeral string as Lua converts it.
fn lua_number(value: &ModValue) -> Option<f64> {
    match value {
        ModValue::Number(number) => Some(*number),
        ModValue::Str(text) => Numeral::new(text).map(|numeral| numeral.value()),
        _ => None,
    }
}
