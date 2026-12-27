//! Breakdowns of the player's output stats: the mods behind a stat, with their sources, as the
//! ModDb's `Tabulate` lists them on the finished calculation.

use std::slice;

use tc_core::RequestBudget;
use tc_core::model::{ModKind, ModName, ModValue, Source, TagKind};
use tc_moddb::{KindFilter, QueryCfg};

use crate::state::request;
use crate::{ActorRef, CalcError, Calculation, perform};

/// The term of a stat's formula a [`Contribution`] feeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Term {
    /// The stat's own sum, scaled by its increases and mores.
    Value,
    /// A resistance's maximum, which caps it.
    Maximum,
    /// A pool's flat amount added after conversion, before scaling.
    Extra,
    /// A pool's flat amount added after scaling.
    Total,
    /// A pool's percentage converted to other defences.
    Conversion,
}

impl Term {
    fn accepts(self, kind: ContributionKind) -> bool {
        match self {
            Self::Value => true,
            Self::Maximum => matches!(kind, ContributionKind::Base | ContributionKind::Override),
            Self::Extra | Self::Total | Self::Conversion => kind == ContributionKind::Base,
        }
    }
}

/// The mod names a stage reads for one term of a stat's formula, headed by the name whose
/// overrides apply.
#[derive(Debug)]
pub(crate) struct TermNames {
    term: Term,
    names: Box<[ModName]>,
    /// For a bonus the stage adds only while this flag is set and the names carry no override:
    /// then the names' `BASE` mods alone feed the term.
    bonus_flag: Option<ModName>,
}

impl TermNames {
    pub(crate) fn new(term: Term, names: Box<[ModName]>) -> Self {
        Self {
            term,
            names,
            bonus_flag: None,
        }
    }

    pub(crate) fn bonus(term: Term, names: Box<[ModName]>, flag: ModName) -> Self {
        Self {
            term,
            names,
            bonus_flag: Some(flag),
        }
    }
}

/// How a [`Contribution`] combines into its term.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContributionKind {
    /// `BASE`: added.
    Base,
    /// `INC`: increased or reduced, in percent.
    Inc,
    /// `MORE`: more or less, in percent.
    More,
    /// `OVERRIDE`: replaces the calculated value.
    Override,
}

impl ContributionKind {
    fn of(kind: ModKind) -> Option<Self> {
        match kind {
            ModKind::Base => Some(Self::Base),
            ModKind::Inc => Some(Self::Inc),
            ModKind::More => Some(Self::More),
            ModKind::Override => Some(Self::Override),
            _ => None,
        }
    }
}

/// One mod behind a stat: the term it feeds, its kind, evaluated value, source and tag types.
#[derive(Clone, Debug, PartialEq)]
pub struct Contribution {
    /// The formula term it feeds.
    pub term: Term,
    /// How it combines.
    pub kind: ContributionKind,
    /// Its value after tag evaluation.
    pub value: f64,
    /// Where it comes from, if set.
    pub source: Option<Source>,
    /// The types of its visible tags, in order.
    pub tags: Box<[&'static str]>,
}

impl Calculation {
    /// The mods behind the player's output stat `stat`, term by term in the order the perform
    /// stage reads them, each term's in tabulation order: the kinds the term combines, and
    /// `OVERRIDE` mods only of the term's own name; a bonus term's `BASE` mods only while the stage
    /// adds it. `None` when the stat cannot be explained yet.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::ModDb`] with any other query error.
    pub fn explain(
        &self,
        stat: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<Vec<Contribution>>, CalcError> {
        let Some(terms) = perform::explained(stat) else {
            return Ok(None);
        };
        let mut contributions = Vec::new();
        for names in terms {
            if self.applies(&names, budget)? {
                contributions.extend(self.tabulate(&names, budget)?);
            }
        }
        Ok(Some(contributions))
    }

    /// Whether the stage counts `names` at all: a bonus only while its flag is set and its names
    /// carry no override.
    fn applies(&self, names: &TermNames, budget: &mut RequestBudget) -> Result<bool, CalcError> {
        let Some(flag) = &names.bonus_flag else {
            return Ok(true);
        };
        let world = self.state().world();
        let store = self.state().mod_db(ActorRef::Player)?;
        let cfg = QueryCfg::default();
        let flagged = request(world.flag(store, &cfg, slice::from_ref(flag), budget))?;
        let overridden = request(world.override_value(store, &cfg, &names.names, budget))?;
        Ok(flagged && overridden.is_none())
    }

    fn tabulate(
        &self,
        names: &TermNames,
        budget: &mut RequestBudget,
    ) -> Result<Vec<Contribution>, CalcError> {
        let TermNames {
            term,
            names,
            bonus_flag,
        } = names;
        let (term, bonus) = (*term, bonus_flag.is_some());
        let state = self.state();
        let store = state.mod_db(ActorRef::Player)?;
        let cfg = QueryCfg::default();
        let rows = request(
            state
                .world()
                .tabulate(store, KindFilter::Any, &cfg, names, budget),
        )?;
        let own = names.first();
        Ok(rows
            .into_iter()
            .filter_map(|row| {
                if perform::added_after_reading(row.modifier) {
                    return None;
                }
                let kind = ContributionKind::of(row.modifier.kind)?;
                let ModValue::Number(value) = *row.value else {
                    return None;
                };
                let own_override =
                    kind != ContributionKind::Override || Some(&row.modifier.name) == own;
                let accepted = if bonus {
                    kind == ContributionKind::Base
                } else {
                    term.accepts(kind) && own_override
                };
                accepted.then(|| Contribution {
                    term,
                    kind,
                    value,
                    source: row.modifier.source.clone(),
                    tags: row
                        .modifier
                        .tags
                        .iter()
                        .map(|tag| tag_type(&tag.kind))
                        .collect(),
                })
            })
            .collect())
    }
}

/// The tag's PoB `type`.
fn tag_type(kind: &TagKind) -> &'static str {
    match kind {
        TagKind::Condition(_) => "Condition",
        TagKind::ActorCondition(_) => "ActorCondition",
        TagKind::Multiplier(_) => "Multiplier",
        TagKind::MultiplierThreshold(_) => "MultiplierThreshold",
        TagKind::PerStat(_) => "PerStat",
        TagKind::PercentStat(_) => "PercentStat",
        TagKind::StatThreshold(_) => "StatThreshold",
        TagKind::SkillType(_) => "SkillType",
        TagKind::SkillName(_) => "SkillName",
        TagKind::SkillId(_) => "SkillId",
        TagKind::SkillPart(_) => "SkillPart",
        TagKind::SlotName(_) => "SlotName",
        TagKind::GemTag(_) => "GemTag",
        TagKind::MonsterTag(_) => "MonsterTag",
        TagKind::BaseFlag(_) => "BaseFlag",
        TagKind::ModFlagOr(_) => "ModFlagOr",
        TagKind::KeywordFlagAnd(_) => "KeywordFlagAnd",
        TagKind::Limit(_) => "Limit",
        TagKind::DistanceRamp(_) => "DistanceRamp",
        TagKind::SocketedIn(_) => "SocketedIn",
        TagKind::ItemCondition(_) => "ItemCondition",
        TagKind::Global => "Global",
        TagKind::GlobalEffect(_) => "GlobalEffect",
        TagKind::IgnoreCond => "IgnoreCond",
        TagKind::Unknown(_) => "Unknown",
    }
}
