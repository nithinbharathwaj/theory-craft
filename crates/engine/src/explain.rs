//! Breakdowns of the player's output stats: the mods behind a stat, with their sources, as the
//! ModDb's `Tabulate` lists them on the finished calculation.

use tc_core::RequestBudget;
use tc_core::model::{ModKind, ModName, ModValue, Source, TagKind};
use tc_moddb::{KindFilter, QueryCfg};

use crate::state::request;
use crate::{ActorRef, CalcError, Calculation};

/// How a [`Contribution`] combines into its stat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContributionKind {
    /// `BASE`: added to the base value.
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

/// One mod behind a stat: its kind, evaluated value, source and tag types.
#[derive(Clone, Debug, PartialEq)]
pub struct Contribution {
    /// How it combines.
    pub kind: ContributionKind,
    /// Its value after tag evaluation.
    pub value: f64,
    /// Where it comes from, if set.
    pub source: Option<Source>,
    /// The types of its visible tags, in order.
    pub tags: Box<[&'static str]>,
}

/// The mod names behind an explainable output stat: the stat's own name first, then the names
/// whose `BASE`, `INC` and `MORE` mods also apply to it.
// Behaviour reference: CalcPerform.lua (attributes, line 436); CalcDefence.lua (pools; resistances,
// lines 930-935) @ 868135ae
fn mod_names(stat: &str) -> Option<&'static [&'static str]> {
    Some(match stat {
        "Str" => &["Str"],
        "Dex" => &["Dex"],
        "Int" => &["Int"],
        "Life" => &["Life"],
        "Mana" => &["Mana"],
        "Spirit" => &["Spirit"],
        "FireResist" => &["FireResist", "ElementalResist"],
        "ColdResist" => &["ColdResist", "ElementalResist"],
        "LightningResist" => &["LightningResist", "ElementalResist"],
        "ChaosResist" => &["ChaosResist"],
        _ => return None,
    })
}

impl Calculation {
    /// The mods behind the player's output stat `stat`, in tabulation order: every `BASE`, `INC`
    /// and `MORE` mod of the names the stat sums, and the `OVERRIDE` mods of the stat itself.
    /// `None` when the stat cannot be explained yet.
    ///
    /// # Errors
    ///
    /// [`CalcError::BudgetExceeded`]; [`CalcError::ModDb`] with any other query error.
    pub fn explain(
        &self,
        stat: &str,
        budget: &mut RequestBudget,
    ) -> Result<Option<Vec<Contribution>>, CalcError> {
        let Some(names) = mod_names(stat) else {
            return Ok(None);
        };
        let state = self.state();
        let store = state.mod_db(ActorRef::Player)?;
        let names: Vec<ModName> = names.iter().map(|name| ModName::from_pob(name)).collect();
        let cfg = QueryCfg::default();
        let rows = request(
            state
                .world()
                .tabulate(store, KindFilter::Any, &cfg, &names, budget),
        )?;
        let own = names.first();
        Ok(Some(
            rows.into_iter()
                .filter_map(|row| {
                    let kind = ContributionKind::of(row.modifier.kind)?;
                    let ModValue::Number(value) = *row.value else {
                        return None;
                    };
                    let applies =
                        kind != ContributionKind::Override || Some(&row.modifier.name) == own;
                    applies.then(|| Contribution {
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
                .collect(),
        ))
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
        TagKind::Unknown(_) => "Unknown",
    }
}
