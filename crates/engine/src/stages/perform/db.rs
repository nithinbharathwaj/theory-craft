//! The ModDb queries the perform stages make on one actor's main ModDb, with PoB's `nil` cfg.

use tc_core::calc::scaler::Scaler;
use tc_core::model::{ModKind, ModName, ModValue, Numeral, VarId};
use tc_moddb::calc::calc_val;
use tc_moddb::{ModLookup, QueryCfg, StoreId};

use crate::{ActorRef, CalcError, InvocationId, StageCtx, StageId};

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
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.sum(self.store, kind, &cfg, names, budget))
    }

    /// `modDB:Sum("INC", nil, name)` and `modDB:More(nil, name)`, in that order.
    pub(super) fn scaler(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<Scaler, CalcError> {
        let increased = self.sum(ctx, ModKind::Inc, name)?;
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        let more = ctx.query(|world, budget| world.more(self.store, &cfg, &names, budget))?;
        Ok(Scaler::new(increased, more))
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

    /// `modDB:HasMod(kind, nil, name)`.
    pub(super) fn has_mod(
        self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &str,
    ) -> Result<bool, CalcError> {
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.has_mod(self.store, kind, &cfg, &names, budget))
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

    /// `modDB:Override(nil, name)`, read as a number by `number`.
    ///
    /// # Errors
    ///
    /// [`CalcError::NotANumber`] when `number` gives no number for the value.
    fn override_as(
        self,
        ctx: &mut StageCtx<'_>,
        name: &'static str,
        number: fn(&ModValue) -> Option<f64>,
    ) -> Result<Option<f64>, CalcError> {
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        let value = ctx.query(|world, budget| {
            let value = world.override_value(self.store, &cfg, &names, budget)?;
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
        self.override_as(ctx, name, |value| match value {
            ModValue::Number(number) => Some(*number),
            ModValue::Str(text) => Numeral::new(text).map(|numeral| numeral.value()),
            _ => None,
        })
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
        self.override_as(ctx, name, |value| match value {
            ModValue::Number(number) => Some(*number),
            _ => None,
        })
    }
}
