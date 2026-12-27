//! The resistance stage, `defence.resists`: each element's resistance and its cap, for the actor
//! and its totems (design note 0004 §7).

// Behaviour reference: CalcDefence.lua calcs.defence § Resistances (lines 859-994) @ 0ed218c5

use std::slice;

use tc_core::calc::pob_math::lua;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName};
use tc_data::GameData;
use tc_moddb::QueryCfg;

use super::db::Db;
use super::unmodelled;
use crate::explain::{Term, TermNames};
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, DiagnosticKind, InvocationId, OutFamily, OutStat, Stage, StageCtx, StageId,
};

/// The stage's id, which `checkpoint_map.toml` names.
const ID: StageId = StageId::new("defence.resists");

/// PoB's `resistTypeList`, in its order: the order of every loop over the resistances.
const ELEMENTS: [Element; 4] = [
    Element::Fire,
    Element::Cold,
    Element::Lightning,
    Element::Chaos,
];

/// A resistance PoB calculates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Element {
    Fire,
    Cold,
    Lightning,
    Chaos,
}

impl Element {
    fn name(self) -> &'static str {
        match self {
            Self::Fire => "Fire",
            Self::Cold => "Cold",
            Self::Lightning => "Lightning",
            Self::Chaos => "Chaos",
        }
    }

    /// Whether the shared `Elemental…` mods also apply (PoB's `isElemental`).
    fn is_elemental(self) -> bool {
        self != Self::Chaos
    }

    /// The outputs of the resistance.
    fn stats(self) -> Outputs {
        match self {
            Self::Fire => FIRE,
            Self::Cold => COLD,
            Self::Lightning => LIGHTNING,
            Self::Chaos => CHAOS,
        }
    }
}

/// The outputs of one resistance, for the actor and for its totems.
#[derive(Clone, Copy, Debug)]
struct Outputs {
    resist: OutStat,
    total: OutStat,
    over_cap: OutStat,
    over_75: OutStat,
    over_time: OutStat,
    missing: OutStat,
    totem: OutStat,
    totem_total: OutStat,
    totem_over_cap: OutStat,
    missing_totem: OutStat,
}

const FIRE: Outputs = Outputs {
    resist: OutStat::FireResist,
    total: OutStat::FireResistTotal,
    over_cap: OutStat::FireResistOverCap,
    over_75: OutStat::FireResistOver75,
    over_time: OutStat::FireResistOverTime,
    missing: OutStat::MissingFireResist,
    totem: OutStat::TotemFireResist,
    totem_total: OutStat::TotemFireResistTotal,
    totem_over_cap: OutStat::TotemFireResistOverCap,
    missing_totem: OutStat::MissingTotemFireResist,
};

const COLD: Outputs = Outputs {
    resist: OutStat::ColdResist,
    total: OutStat::ColdResistTotal,
    over_cap: OutStat::ColdResistOverCap,
    over_75: OutStat::ColdResistOver75,
    over_time: OutStat::ColdResistOverTime,
    missing: OutStat::MissingColdResist,
    totem: OutStat::TotemColdResist,
    totem_total: OutStat::TotemColdResistTotal,
    totem_over_cap: OutStat::TotemColdResistOverCap,
    missing_totem: OutStat::MissingTotemColdResist,
};

const LIGHTNING: Outputs = Outputs {
    resist: OutStat::LightningResist,
    total: OutStat::LightningResistTotal,
    over_cap: OutStat::LightningResistOverCap,
    over_75: OutStat::LightningResistOver75,
    over_time: OutStat::LightningResistOverTime,
    missing: OutStat::MissingLightningResist,
    totem: OutStat::TotemLightningResist,
    totem_total: OutStat::TotemLightningResistTotal,
    totem_over_cap: OutStat::TotemLightningResistOverCap,
    missing_totem: OutStat::MissingTotemLightningResist,
};

const CHAOS: Outputs = Outputs {
    resist: OutStat::ChaosResist,
    total: OutStat::ChaosResistTotal,
    over_cap: OutStat::ChaosResistOverCap,
    over_75: OutStat::ChaosResistOver75,
    over_time: OutStat::ChaosResistOverTime,
    missing: OutStat::MissingChaosResist,
    totem: OutStat::TotemChaosResist,
    totem_total: OutStat::TotemChaosResistTotal,
    totem_over_cap: OutStat::TotemChaosResistOverCap,
    missing_totem: OutStat::MissingTotemChaosResist,
};

/// The mod names one resistance's queries read, each list headed by the resistance's own name,
/// followed for an element by the shared `Elemental…` name.
#[derive(Debug)]
struct Names {
    element: Element,
    resist: Box<[ModName]>,
    max: Box<[ModName]>,
    totem: Box<[ModName]>,
    totem_max: Box<[ModName]>,
    /// `<element>ResConvertTo<each>` and `<element>MaxResConvertTo<each>`.
    conversions: Box<[ModName]>,
}

impl Names {
    fn new(element: Element) -> Self {
        let name = element.name();
        let list = |own: String, shared: &str| -> Box<[ModName]> {
            let shared = element.is_elemental().then(|| ModName::from_pob(shared));
            [ModName::from_pob(&own)]
                .into_iter()
                .chain(shared)
                .collect()
        };
        let conversions = ELEMENTS.iter().flat_map(|to| {
            let to = to.name();
            [
                ModName::from_pob(&format!("{name}ResConvertTo{to}")),
                ModName::from_pob(&format!("{name}MaxResConvertTo{to}")),
            ]
        });
        Self {
            element,
            resist: list(format!("{name}Resist"), "ElementalResist"),
            max: list(format!("{name}ResistMax"), "ElementalResistMax"),
            totem: list(format!("Totem{name}Resist"), "TotemElementalResist"),
            totem_max: list(format!("Totem{name}ResistMax"), "TotemElementalResistMax"),
            conversions: conversions.collect(),
        }
    }
}

/// The mod names behind resistance `stat`, as [`resistance`] reads them.
/// The flag under which the maximum block chance mods raise every maximum resistance.
const BLOCK_MAX_APPLIES: &str = "MaxBlockChanceModsApplyMaxResist";

/// The maximum block chance, whose `BASE` mods [`block_max_bonus`] adds to each maximum.
const BLOCK_CHANCE_MAX: &str = "BlockChanceMax";

/// The mod names behind resistance `stat`, as [`resistance`] reads them: its own, then its
/// maximum's, with the block bonus under [`BLOCK_MAX_APPLIES`].
pub(super) fn explained(stat: &str) -> Option<Vec<TermNames>> {
    let element = ELEMENTS
        .into_iter()
        .find(|element| element.stats().resist.pob_name() == stat)?;
    let Names { resist, max, .. } = Names::new(element);
    let bonus = Box::new([ModName::from_pob(BLOCK_CHANCE_MAX)]);
    Some(vec![
        TermNames::new(Term::Value, resist),
        TermNames::new(Term::Maximum, max),
        TermNames::bonus(Term::Maximum, bonus, ModName::from_pob(BLOCK_MAX_APPLIES)),
    ])
}

/// The head of a name list: the resistance's own name, which overrides are read by.
fn own(names: &[ModName]) -> &[ModName] {
    names
        .split_first()
        .map_or(&[], |(own, _)| slice::from_ref(own))
}

/// The resistance stage of one calculation, reading PoB's `data.misc` from the game data.
#[derive(Debug)]
pub struct Resistances<'d> {
    tables: Tables<'d>,
    names: [Names; 4],
    /// Every mod name the stage reads, which [`unmodelled::report_reads`] checks.
    reads: Box<[&'static str]>,
}

impl<'d> Resistances<'d> {
    /// The stage, reading the game data's tables.
    #[must_use]
    pub fn new(data: &'d GameData) -> Self {
        let names = ELEMENTS.map(Names::new);
        let lists = names.iter().flat_map(|names| {
            let lists = [&names.resist, &names.max, &names.totem, &names.totem_max];
            lists
                .into_iter()
                .chain([&names.conversions])
                .flat_map(|list| list.iter())
        });
        let flags = [
            "ElementalResistMaxIsHighestResistMax",
            BLOCK_MAX_APPLIES,
            BLOCK_CHANCE_MAX,
        ];
        let flags = flags.map(ModName::from_pob);
        let reads = unmodelled::stat_names(lists.chain(&flags));
        Self {
            tables: Tables::new(data),
            names,
            reads,
        }
    }
}

impl Stage for Resistances<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Resistances]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        ctx.charge_iter(ELEMENTS.len())?;
        let db = Db::of(ctx, invocation)?;
        unmodelled::report_reads(ctx, db, &self.reads)?;
        ctx.set_stat(db.actor, OutStat::PhysicalResist, 0.0)?;
        self.report_conversions(ctx, db)?;
        let limits = Limits {
            floor: self.tables.constant("misc", "ResistFloor")?,
            cap: self.tables.constant("misc", "MaxResistCap")?,
        };
        if db.flag(ctx, "ElementalResistMaxIsHighestResistMax")? {
            self.meld_maxima(ctx, db, limits)?;
        }
        for names in &self.names {
            resistance(ctx, db, limits, names)?;
        }
        Ok(())
    }
}

/// PoB's resistance floor and the cap of every maximum (`data.misc`).
#[derive(Clone, Copy, Debug)]
struct Limits {
    floor: f64,
    cap: f64,
}

impl Resistances<'_> {
    /// Reports `defence.resist_conversion` once when any conversion of a resistance or its
    /// maximum to another applies, which the stage does not model.
    fn report_conversions(&self, ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
        for name in self.names.iter().flat_map(|names| &names.conversions) {
            let rate = db.sum_names(ctx, ModKind::Base, slice::from_ref(name))? / 100.0;
            if rate != 0.0 {
                return ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: "defence.resist_conversion",
                });
            }
        }
        Ok(())
    }

    /// Overrides every elemental maximum with the highest elemental maximum, through an
    /// `OVERRIDE` mod sourced from that element's Melding of the Flesh. As in PoB, the mods are
    /// added even when no maximum is above 0: their value is then 0 and their source names no
    /// element.
    fn meld_maxima(&self, ctx: &mut StageCtx<'_>, db: Db, limits: Limits) -> Result<(), CalcError> {
        let mut highest = 0.0;
        let mut highest_element = "";
        for names in &self.names {
            let max = maximum(ctx, db, limits, &names.max, None)?;
            if max > highest && names.element.is_elemental() {
                highest = max;
                highest_element = names.element.name();
            }
        }
        let source = format!("{highest_element} Melding of the Flesh");
        for names in self.names.iter().filter(|n| n.element.is_elemental()) {
            for name in own(&names.max) {
                let modifier = NewMod::new(&name.to_pob(), ModKind::Override, highest);
                ctx.add_mod(db.actor, modifier.source(&source).build())?;
            }
        }
        Ok(())
    }
}

/// A maximum: its own override, else its `BASE` sum plus any `bonus`, at most the cap.
fn maximum(
    ctx: &mut StageCtx<'_>,
    db: Db,
    limits: Limits,
    names: &[ModName],
    bonus: Option<f64>,
) -> Result<f64, CalcError> {
    Ok(match db.override_number_names(ctx, own(names))? {
        Some(max) => max,
        None => {
            let sum = db.sum_names(ctx, ModKind::Base, names)?;
            lua::min(limits.cap, bonus.map_or(sum, |bonus| sum + bonus))
        }
    })
}

/// A resistance that is not overridden: its `BASE` sum times its modifier, at least 0; and that
/// modifier.
fn scaled(ctx: &mut StageCtx<'_>, db: Db, names: &[ModName]) -> Result<(f64, f64), CalcError> {
    let base = db.sum_names(ctx, ModKind::Base, names)?;
    let modifier = lua::max(db.scaler_names(ctx, names)?.factor(), 0.0);
    Ok((base * modifier, modifier))
}

/// PoB's `math.modf` integral part: fractional resistances are truncated toward 0.
fn truncate(x: f64) -> f64 {
    lua::modf(x).0
}

/// One resistance: its total, written before its maximum is read (PoB notes that a maximum may
/// depend on it), its maximum, and the resistance between the floor and the maximum, for damage
/// over time too; then the same for totems, which have no damage over time value.
fn resistance(
    ctx: &mut StageCtx<'_>,
    db: Db,
    limits: Limits,
    names: &Names,
) -> Result<(), CalcError> {
    let out = names.element.stats();
    let overridden = db.override_number_names(ctx, own(&names.resist))?;
    let totem_max = maximum(ctx, db, limits, &names.totem_max, None)?;
    let totem_overridden = db.override_number_names(ctx, own(&names.totem))?;
    let (total, over_time) = match overridden {
        Some(total) => (total, None),
        None => {
            let (total, modifier) = scaled(ctx, db, &names.resist)?;
            let mut dot = QueryCfg::table();
            dot.flags = ModFlags::DOT;
            dot.keyword_flags = Some(KeywordFlags::empty());
            let dot_base = db.sum_cfg(ctx, ModKind::Base, &dot, &names.resist)?;
            (total, Some(dot_base * modifier))
        }
    };
    let totem_total = match totem_overridden {
        Some(total) => total,
        None => scaled(ctx, db, &names.totem)?.0,
    };
    let total = truncate(total);
    ctx.set_stat(db.actor, out.total, total)?;
    let bonus = if db.flag(ctx, BLOCK_MAX_APPLIES)? {
        Some(block_max_bonus(ctx, db)?)
    } else {
        None
    };
    let max = truncate(maximum(ctx, db, limits, &names.max, bonus)?);
    let over_time = over_time.map_or(total, truncate);
    let totem_total = truncate(totem_total);
    let floor = truncate(limits.floor);
    let totem_max = truncate(totem_max);
    let clamp = |value: f64, max: f64| lua::max(lua::min(value, max), floor);
    let resist = clamp(total, max);
    let totem = clamp(totem_total, totem_max);
    let writes = [
        (out.resist, resist),
        (out.over_cap, lua::max(0.0, total - max)),
        (out.over_75, lua::max(0.0, resist - 75.0)),
        (out.missing, lua::max(0.0, max - resist)),
        (out.over_time, clamp(over_time, max)),
        (out.totem, totem),
        (out.totem_total, totem_total),
        (out.totem_over_cap, lua::max(0.0, totem_total - totem_max)),
        (out.missing_totem, lua::max(0.0, totem_max - totem)),
    ];
    for (stat, value) in writes {
        ctx.set_stat(db.actor, stat, value)?;
    }
    Ok(())
}

/// What the maximum block chance mods add to each maximum: nothing when the maximum block
/// chance is overridden, else their `BASE` sum.
fn block_max_bonus(ctx: &mut StageCtx<'_>, db: Db) -> Result<f64, CalcError> {
    Ok(match db.override_number(ctx, BLOCK_CHANCE_MAX)? {
        Some(_) => 0.0,
        None => db.sum(ctx, ModKind::Base, BLOCK_CHANCE_MAX)?,
    })
}
