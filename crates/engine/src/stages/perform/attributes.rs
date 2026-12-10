//! The attribute stage, `perform.attributes`: the conditions, attributes, attribute bonuses and
//! buff radii PoB's `doActorAttribsConditions` gives one actor (design note 0004).

// Behaviour reference: CalcPerform.lua doActorAttribsConditions (lines 264-530),
// calculateAttributes (lines 233-262), calcBuffRadius (lines 203-232) @ 0ed218c5

mod conditions;

use std::f64::consts::PI;

use tc_core::calc::pob_math::{helpers, lua};
use tc_core::calc::scaler::Scaler;
use tc_core::model::{ModKind, ModName, ModValue, Numeral, VarId};
use tc_data::GameData;
use tc_moddb::calc::calc_val;
use tc_moddb::{ModLookup, QueryCfg, StoreId};

use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{ActorRef, CalcError, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("perform.attributes");

/// How many times PoB evaluates the attributes. Each evaluation sets the attribute conditions
/// (`StrHigherThanDex` and so on), and mods tagged with them count only in a later evaluation,
/// so PoB evaluates twice, and the second evaluation's values are the results.
const ATTRIBUTE_EVALUATIONS: usize = 2;

/// The attribute stage of one calculation, reading PoB's `data.misc` from the game data.
#[derive(Debug)]
pub struct Attributes<'d> {
    tables: Tables<'d>,
}

impl<'d> Attributes<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        Self {
            tables: Tables::new(data),
        }
    }
}

impl Stage for Attributes<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Attributes]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let db = Db::of(ctx, invocation.actor)?;
        let undecided = conditions::before_attributes(ctx, db)?;
        let mut attributes = Values::default();
        for _ in 0..ATTRIBUTE_EVALUATIONS {
            attributes = evaluate(ctx, db)?;
        }
        ctx.set_stat(db.actor, OutStat::TotalAttr, attributes.total())?;
        for (stat, name) in [
            (OutStat::Devotion, "Devotion"),
            (OutStat::Tribute, "Tribute"),
        ] {
            let sum = db.sum(ctx, ModKind::Base, name)?;
            ctx.set_stat(db.actor, stat, sum)?;
        }
        self.bonuses(ctx, db, attributes)?;
        let presence = buff_radius(ctx, db, &PRESENCE)?;
        let surrounded = buff_radius(ctx, db, &SURROUNDED)?;
        distance_conditions(ctx, db, presence, surrounded)?;
        conditions::report_read(ctx, db, &undecided)
    }
}

/// Str, Dex and Int, as one evaluation leaves them in the output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Values {
    str: f64,
    dex: f64,
    int: f64,
}

impl Values {
    fn total(self) -> f64 {
        self.str + self.dex + self.int
    }

    /// The values in ascending order, as `table.sort` leaves them. None is NaN: each is the
    /// `math.max` of a number and 0.
    fn sorted(self) -> [f64; 3] {
        let mut sorted = [self.str, self.dex, self.int];
        sorted.sort_by(f64::total_cmp);
        sorted
    }

    /// The conditions one evaluation sets, each true or false.
    #[expect(
        clippy::float_cmp,
        reason = "PoB compares the two highest attributes exactly"
    )]
    fn conditions(self) -> [(VarId, bool); 12] {
        let Self { str, dex, int } = self;
        let [_, middle, highest] = self.sorted();
        [
            (VarId::TWO_HIGHEST_ATTRIBUTES_EQUAL, middle == highest),
            (VarId::DEX_HIGHER_THAN_INT, dex > int),
            (VarId::STR_HIGHER_THAN_INT, str > int),
            (VarId::INT_HIGHER_THAN_DEX, int > dex),
            (VarId::STR_HIGHER_THAN_DEX, str > dex),
            (VarId::INT_HIGHER_THAN_STR, int > str),
            (VarId::DEX_HIGHER_THAN_STR, dex > str),
            (VarId::STR_HIGHEST_ATTRIBUTE, str >= dex && str >= int),
            (VarId::INT_HIGHEST_ATTRIBUTE, int >= str && int >= dex),
            (VarId::DEX_HIGHEST_ATTRIBUTE, dex >= str && dex >= int),
            (VarId::INT_SINGLE_HIGHEST_ATTRIBUTE, int > str && int > dex),
            (VarId::DEX_SINGLE_HIGHEST_ATTRIBUTE, dex > str && dex > int),
        ]
    }
}

/// One evaluation of `calculateAttributes`: each attribute is its `calcLib.val` rounded and at
/// least 0, written to the output before the next is read, so a later attribute's `PerStat` tag
/// reads it; then the lowest attribute and the attribute conditions.
fn evaluate(ctx: &mut StageCtx<'_>, db: Db) -> Result<Values, CalcError> {
    let value = |ctx: &mut StageCtx<'_>, stat: OutStat| {
        let value = lua::max(helpers::round(db.val(ctx, stat.pob_name())?), 0.0);
        ctx.set_stat(db.actor, stat, value).map(|()| value)
    };
    let values = Values {
        str: value(ctx, OutStat::Str)?,
        dex: value(ctx, OutStat::Dex)?,
        int: value(ctx, OutStat::Int)?,
    };
    let [lowest, ..] = values.sorted();
    ctx.set_stat(db.actor, OutStat::LowestAttribute, lowest)?;
    for (var, holds) in values.conditions() {
        ctx.set_condition(db.actor, var, holds)?;
    }
    Ok(values)
}

/// What one attribute's bonus adds per point, before the inherent multiplier.
#[derive(Clone, Copy, Debug)]
enum PerPoint {
    /// Life per Str: 2, or 1 under `HalvesLifeFromStrength`.
    Life,
    /// Accuracy per Dex: the `DexAccBonusOverride` override, else `data.misc.AccuracyPerDexBase`.
    Accuracy,
    /// Mana per Int: 2.
    Mana,
}

impl Attributes<'_> {
    /// The attribute bonuses: a `BASE` mod per attribute, of the attribute's value times its
    /// per-point bonus times the inherent multiplier (2 under `DoubledInherentAttributeBonuses`),
    /// unless the attribute's or that bonus's flag turns it off.
    fn bonuses(&self, ctx: &mut StageCtx<'_>, db: Db, values: Values) -> Result<(), CalcError> {
        if db.flag(ctx, "NoAttributeBonuses")? {
            return Ok(());
        }
        let inherent = if db.flag(ctx, "DoubledInherentAttributeBonuses")? {
            2.0
        } else {
            1.0
        };
        let bonuses = [
            (
                values.str,
                ["NoStrengthAttributeBonuses", "NoStrBonusToLife"],
                PerPoint::Life,
                "Strength",
            ),
            (
                values.dex,
                ["NoDexterityAttributeBonuses", "NoDexBonusToAccuracy"],
                PerPoint::Accuracy,
                "Dexterity",
            ),
            (
                values.int,
                ["NoIntelligenceAttributeBonuses", "NoIntBonusToMana"],
                PerPoint::Mana,
                "Intelligence",
            ),
        ];
        for (points, [all, this], per, source) in bonuses {
            if db.flag(ctx, all)? || db.flag(ctx, this)? {
                continue;
            }
            let (stat, per) = self.per_point(ctx, db, per)?;
            let value = points * per * inherent;
            let modifier = NewMod::new(stat, ModKind::Base, value).source(source);
            ctx.add_mod(db.actor, modifier.build())?;
        }
        Ok(())
    }

    /// The stat `per` adds to, and how much per point.
    fn per_point(
        &self,
        ctx: &mut StageCtx<'_>,
        db: Db,
        per: PerPoint,
    ) -> Result<(&'static str, f64), CalcError> {
        Ok(match per {
            PerPoint::Life if db.flag(ctx, "HalvesLifeFromStrength")? => ("Life", 1.0),
            PerPoint::Life => ("Life", 2.0),
            PerPoint::Accuracy => {
                let per = match db.override_number(ctx, "DexAccBonusOverride")? {
                    Some(per) => per,
                    None => self.tables.constant("misc", "AccuracyPerDexBase")?,
                };
                ("Accuracy", per)
            }
            PerPoint::Mana => ("Mana", 2.0),
        })
    }
}

/// A buff radius `calcBuffRadius` computes: its mod names and output stats.
struct BuffRadius {
    radius: &'static str,
    area: &'static str,
    out: OutStat,
    metres: OutStat,
    ratio: OutStat,
}

const PRESENCE: BuffRadius = BuffRadius {
    radius: "PresenceRadius",
    area: "PresenceArea",
    out: OutStat::PresenceRadius,
    metres: OutStat::PresenceRadiusMetres,
    ratio: OutStat::PresenceMod,
};

const SURROUNDED: BuffRadius = BuffRadius {
    radius: "SurroundedRadius",
    area: "SurroundedArea",
    out: OutStat::SurroundedRadius,
    metres: OutStat::SurroundedRadiusMetres,
    ratio: OutStat::SurroundedMod,
};

/// `calcBuffRadius`: the radius scaled by its own mods, then the area of that radius scaled by
/// the area's mods, back to a radius floored to an integer. Writes the radius, the radius in
/// metres and, when the scaled radius differs from the base radius, their ratio, which is NaN for
/// a base of 0 as in PoB. Returns the radius.
///
/// Both scalings multiply left to right ([`Scaler::apply_left_to_right`]), and an override of
/// either replaces its scaling.
#[expect(
    clippy::float_cmp,
    reason = "PoB writes the ratio only when it is not exactly 1"
)]
fn buff_radius(ctx: &mut StageCtx<'_>, db: Db, buff: &BuffRadius) -> Result<f64, CalcError> {
    let base = db.sum(ctx, ModKind::Base, buff.radius)?;
    let scaled = match db.override_number(ctx, buff.radius)? {
        Some(scaled) => scaled,
        None => db.scaler(ctx, buff.radius)?.apply_left_to_right(base),
    };
    let base_area = PI * (scaled * scaled);
    let area = match db.override_number(ctx, buff.area)? {
        Some(area) => area,
        None => db.scaler(ctx, buff.area)?.apply_left_to_right(base_area),
    };
    let radius = lua::floor(lua::sqrt(area / PI));
    ctx.set_stat(db.actor, buff.out, radius)?;
    ctx.set_stat(db.actor, buff.metres, radius / 10.0)?;
    let ratio = scaled / base;
    if ratio != 1.0 {
        ctx.set_stat(db.actor, buff.ratio, ratio)?;
    }
    Ok(radius)
}

/// `EnemyInPresence` and `Surrounded`: whether the enemy's distance, at least 0, is within each
/// radius; `Surrounded` also needs the minimum number of enemies, at least 1, to be 1.
#[expect(clippy::float_cmp, reason = "PoB compares the minimum with 1 exactly")]
fn distance_conditions(
    ctx: &mut StageCtx<'_>,
    db: Db,
    presence: f64,
    surrounded: f64,
) -> Result<(), CalcError> {
    let distance = lua::max(db.sum(ctx, ModKind::Base, "Multiplier:enemyDistance")?, 0.0);
    let minimum = lua::max(db.sum(ctx, ModKind::Base, "SurroundedMinimum")?, 1.0);
    let in_presence = presence >= distance;
    let is_surrounded = minimum == 1.0 && surrounded >= distance;
    ctx.set_condition(db.actor, VarId::from_pob("EnemyInPresence"), in_presence)?;
    ctx.set_condition(db.actor, VarId::from_pob("Surrounded"), is_surrounded)
}

/// One actor's main ModDb, queried with PoB's `nil` cfg.
#[derive(Clone, Copy, Debug)]
struct Db {
    actor: ActorRef,
    store: StoreId,
}

impl Db {
    fn of(ctx: &StageCtx<'_>, actor: ActorRef) -> Result<Self, CalcError> {
        let store = ctx.state().mod_db(actor)?;
        Ok(Self { actor, store })
    }

    /// `modDB:Sum(kind, nil, name)`.
    fn sum(self, ctx: &mut StageCtx<'_>, kind: ModKind, name: &str) -> Result<f64, CalcError> {
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.sum(self.store, kind, &cfg, &names, budget))
    }

    /// `modDB:Sum("INC", nil, name)` and `modDB:More(nil, name)`, in that order.
    fn scaler(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<Scaler, CalcError> {
        let increased = self.sum(ctx, ModKind::Inc, name)?;
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        let more = ctx.query(|world, budget| world.more(self.store, &cfg, &names, budget))?;
        Ok(Scaler::new(increased, more))
    }

    /// `calcLib.val(modDB, name)`.
    fn val(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<f64, CalcError> {
        let name = ModName::from_pob(name);
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| calc_val(world, self.store, &name, &cfg, budget))
    }

    /// `modDB:Flag(nil, name)`.
    fn flag(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.flag(self.store, &cfg, &names, budget))
    }

    /// `modDB:HasMod(kind, nil, name)`.
    fn has_mod(self, ctx: &mut StageCtx<'_>, kind: ModKind, name: &str) -> Result<bool, CalcError> {
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        ctx.query(|world, budget| world.has_mod(self.store, kind, &cfg, &names, budget))
    }

    /// `modDB.conditions[var]`, without the `Condition:<var>` mods.
    fn condition(self, ctx: &mut StageCtx<'_>, var: &str) -> Result<bool, CalcError> {
        let var = VarId::from_pob(var);
        let cfg = QueryCfg::default();
        let lookup = ModLookup::VarsOnly;
        let held =
            ctx.query(|world, budget| world.condition(self.store, &var, &cfg, lookup, budget))?;
        Ok(held.unwrap_or(false))
    }

    /// `modDB:Override(nil, name)` where PoB does arithmetic on it: a number, or a numeral
    /// string as Lua converts it.
    ///
    /// # Errors
    ///
    /// [`CalcError::NotANumber`] for any other value, on which PoB raises a Lua error.
    fn override_number(
        self,
        ctx: &mut StageCtx<'_>,
        name: &'static str,
    ) -> Result<Option<f64>, CalcError> {
        let names = [ModName::from_pob(name)];
        let cfg = QueryCfg::default();
        let value = ctx.query(|world, budget| {
            let value = world.override_value(self.store, &cfg, &names, budget)?;
            Ok(value.map(|value| match value.as_ref() {
                ModValue::Number(number) => Some(*number),
                ModValue::Str(text) => Numeral::new(text).map(|numeral| numeral.value()),
                _ => None,
            }))
        })?;
        value
            .map(|number| {
                number.ok_or(CalcError::NotANumber {
                    stage: ID,
                    stat: name,
                })
            })
            .transpose()
    }
}
