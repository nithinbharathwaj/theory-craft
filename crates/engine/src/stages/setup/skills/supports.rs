//! A group's best supports, the supports an active skill takes, and the support contexts
//! (design note 0012 §3).

// Behaviour reference: src/Modules/CalcSetup.lua addBestSupport (lines 583-625),
// processGrantedEffect (line 657), calcs.initEnv (lines 2436-2485);
// src/Modules/CalcActiveSkill.lua calcs.createActiveSkill (lines 184-234);
// src/Modules/CalcTools.lua doesTypeExpressionMatch and canGrantedEffectSupportActiveSkill
// (lines 80-133) @ 868135ae. No skill in the data has `plusVersionOf` or `supportGemsOnly`, and
// every `modSource` names a skill, so those tests are left out. No skill has an empty
// `minionSkillTypes`, so a summoner without them is one whose list is empty. Every type expression in the
// data is well formed, so the stack Lua shares between calls never reaches an earlier value.

use tc_core::model::SkillTypeId;
use tc_data::{Skill, SupportContext};

use super::gem_property::Grade;
use super::gems::valid_level;
use super::{ActiveEffect, Group, SupportEffect, Unsupported};

/// PoB's `SkillType.OR`, `SkillType.AND` and `SkillType.NOT`.
const OR: f64 = 73.0;
const AND: f64 = 74.0;
const NOT: f64 = 75.0;
/// PoB's `SkillType.Attack` and `SkillType.Spell`.
pub(super) const ATTACK: f64 = 1.0;
const SPELL: f64 = 2.0;

/// A support effect with the level and quality it competes with.
#[derive(Clone, Copy, Debug)]
pub(super) struct Candidate<'a> {
    pub(super) skill: &'a Skill,
    pub(super) level: f64,
    pub(super) quality: f64,
}

/// The supports `addBestSupport` applies from a group's candidates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Best {
    /// The indices of the applied candidates, in list order.
    pub(super) applied: Vec<usize>,
    /// Whether two copies of a support tied on level with one of them without a quality, which
    /// PoB cannot compare (a Lua error); the listed copy is kept.
    pub(super) uncomparable: bool,
}

/// `addBestSupport` over `candidates` in order. A candidate of the same skill replaces the one
/// listed when its level is higher, or its level equal and its quality higher; one sharing a gem
/// family replaces every listed support of that family.
pub(super) fn best_supports(candidates: &[Candidate<'_>]) -> Best {
    let mut applied: Vec<usize> = Vec::new();
    let mut uncomparable = false;
    for (index, candidate) in candidates.iter().enumerate() {
        let mut add = true;
        for slot in &mut applied {
            let Some(other) = candidates.get(*slot) else {
                continue;
            };
            if candidate.skill.id == other.skill.id {
                add = false;
                let tie = candidate.level.total_cmp(&other.level).is_eq();
                uncomparable |= tie && (candidate.quality.is_nan() || other.quality.is_nan());
                if candidate.level > other.level
                    || (candidate.level.total_cmp(&other.level).is_eq()
                        && candidate.quality > other.quality)
                {
                    *slot = index;
                }
                break;
            }
            let family = &candidate.skill.gem_family;
            if family
                .iter()
                .any(|name| other.skill.gem_family.contains(name))
            {
                add = false;
                *slot = index;
            }
        }
        if add {
            applied.push(index);
        }
    }
    Best {
        applied,
        uncomparable,
    }
}

/// The grades of the skill setup's supports, by index: `graded` with gem properties applied
/// and levels validated, `base` as the resolution saw them.
#[derive(Clone, Copy, Debug)]
pub(super) struct GroupGrades<'a> {
    pub(super) graded: &'a [Grade],
    pub(super) base: &'a [Grade],
}

impl GroupGrades<'_> {
    /// Each processed group's applied supports, as indices into `supports`: none for a group
    /// that takes no supports, else its best supports at their graded grades. Notes
    /// `skills.gem_quality` when the graded grades cannot be compared, and
    /// `skills.support_contexts` when a group with a context effect gets its best supports from
    /// other gems than at its base grades, which the resolution filtered the contexts with.
    pub(super) fn applied(
        self,
        supports: &[SupportEffect],
        has_context: impl Fn(usize) -> bool,
        takes_none: impl Fn(usize) -> bool,
        unsupported: &mut Unsupported,
    ) -> Vec<(usize, Vec<usize>)> {
        let mut applied = Vec::new();
        let mut first = 0;
        while let Some(head) = supports.get(first) {
            let len = supports
                .iter()
                .skip(first)
                .take_while(|support| support.group == head.group)
                .count();
            let best = |grades: &[Grade]| {
                let candidates: Vec<_> = (first..first + len)
                    .filter_map(|at| {
                        let (support, grade) = (supports.get(at)?, grades.get(at)?);
                        Some(Candidate {
                            skill: &support.skill,
                            level: grade.level,
                            quality: grade.quality,
                        })
                    })
                    .collect();
                let best = best_supports(&candidates);
                let applied = best.applied.into_iter().map(|at| first + at);
                (applied.collect::<Vec<_>>(), best.uncomparable)
            };
            let (chosen, uncomparable) = best(self.graded);
            if uncomparable {
                unsupported.add("skills.gem_quality");
            }
            if has_context(head.group) && best(self.base).0 != chosen {
                unsupported.add("skills.support_contexts");
            }
            let list = if takes_none(head.group) {
                Vec::new()
            } else {
                chosen
            };
            applied.push((head.group, list));
            first += len;
        }
        applied
    }
}

/// A support's level as `validateGemLevel` leaves it, noting `skills.gem_level` where the
/// skill's levels have a gap, which PoB's `#levels` makes unpredictable.
pub(super) fn support_level(
    support: &SupportEffect,
    groups: &[Group<'_>],
    level: f64,
    unsupported: &mut Unsupported,
) -> f64 {
    let gem = groups
        .get(support.group)
        .and_then(|group| group.gems.get(support.gem))
        .and_then(|gem| gem.gem);
    valid_level(&support.skill, gem, level).unwrap_or_else(|| {
        unsupported.add("skills.gem_level");
        level
    })
}

/// The supports an active skill takes, and its types with those they add.
#[derive(Debug)]
pub(super) struct Taken {
    pub(super) types: Vec<SkillTypeId>,
    pub(super) takes: Vec<bool>,
}

/// The types of the skill that summoned a minion skill's minion: PoB's `summonSkill.skillTypes`
/// and `summonSkill.minionSkillTypes`.
#[derive(Clone, Copy, Debug)]
pub(super) struct SummonerTypes<'s> {
    pub(super) skill: &'s [SkillTypeId],
    pub(super) minion: &'s [SkillTypeId],
}

/// `createActiveSkill`'s two passes over `supports` for the active skill `active`, a minion
/// skill when `summoner` holds its summoner's types: the types the supports it can take add,
/// until none is added, then each support it takes.
pub(super) fn taken(
    active: &Skill,
    supports: &[&Skill],
    summoner: Option<SummonerTypes<'_>>,
) -> Taken {
    let mut types = active.skill_types.to_vec();
    let mut rejected: Vec<Option<&Skill>> = Vec::new();
    for &support in supports {
        if can_support(support, active, &types, summoner) {
            add_types(&mut types, support);
        } else {
            rejected.push(Some(support));
        }
    }
    // Lua's `ipairs` stops at the first entry a pass has set to nil.
    loop {
        let mut added = false;
        for entry in &mut rejected {
            let Some(support) = *entry else {
                break;
            };
            if can_support(support, active, &types, summoner) {
                *entry = None;
                added = true;
                add_types(&mut types, support);
            }
        }
        if !added {
            break;
        }
    }
    let takes = supports
        .iter()
        .map(|support| can_support(support, active, &types, summoner))
        .collect();
    Taken { types, takes }
}

fn add_types(types: &mut Vec<SkillTypeId>, support: &Skill) {
    for &added in &support.add_skill_types {
        if !types.contains(&added) {
            types.push(added);
        }
    }
}

/// `canGrantedEffectSupportActiveSkill` for a skill with the types `types`. A minion skill's
/// supports are checked against its summoner's types, and take no trigger.
fn can_support(
    support: &Skill,
    active: &Skill,
    types: &[SkillTypeId],
    summoner: Option<SummonerTypes<'_>>,
) -> bool {
    if active.cannot_be_supported || (support.from_item && support.support && active.from_item) {
        return false;
    }
    let (types, minion) = match summoner {
        Some(summoner) if !summoner.minion.is_empty() => (summoner.skill, summoner.minion),
        Some(summoner) => (summoner.skill, &*active.minion_skill_types),
        None => (types, &*active.minion_skill_types),
    };
    let minion = (!support.ignore_minion_types).then_some(minion);
    if !support.exclude_skill_types.is_empty()
        && type_expression(&support.exclude_skill_types, types, None)
    {
        return false;
    }
    if support.is_trigger && summoner.is_some() {
        return false;
    }
    support.require_skill_types.is_empty()
        || type_expression(&support.require_skill_types, types, minion)
}

/// `doesTypeExpressionMatch`: evaluates the postfix expression `check` against `types` and
/// `minion`, true when any value left on the stack is.
fn type_expression(
    check: &[SkillTypeId],
    types: &[SkillTypeId],
    minion: Option<&[SkillTypeId]>,
) -> bool {
    let mut stack: Vec<bool> = Vec::new();
    for &id in check {
        let value = id.pob_value();
        let operator = [OR, AND, NOT]
            .iter()
            .find(|op| op.total_cmp(&value).is_eq());
        match operator.copied() {
            Some(NOT) => {
                if let Some(top) = stack.last_mut() {
                    *top = !*top;
                }
            }
            Some(op) => {
                let other = stack.pop().unwrap_or(false);
                if let Some(top) = stack.last_mut() {
                    *top = if op.total_cmp(&OR).is_eq() {
                        *top || other
                    } else {
                        *top && other
                    };
                }
            }
            None => {
                let has = types.contains(&id) || minion.is_some_and(|m| m.contains(&id));
                stack.push(has);
            }
        }
    }
    stack.contains(&true)
}

/// Whether `types` holds the skill type PoB numbers `value`.
pub(super) fn has_type(types: &[SkillTypeId], value: f64) -> bool {
    types
        .iter()
        .any(|id| id.pob_value().total_cmp(&value).is_eq())
}

/// Filters the support contexts of one group's effects, `effects[first..]`, given the group's
/// applied supports `applied` as indices into `supports`: a context version is kept when the
/// gem's support supports a skill of its kind, or, when it supports no attack or spell, when it
/// is the gem's first. Notes `skills.support_effects` when an effect takes a support.
pub(super) fn filter_contexts(
    effects: &mut Vec<ActiveEffect>,
    first: usize,
    supports: &[SupportEffect],
    applied: &[usize],
    unsupported: &mut Unsupported,
) {
    let skills: Vec<&Skill> = applied
        .iter()
        .filter_map(|&at| supports.get(at).map(|support| &*support.skill))
        .collect();
    let mut contexts: Vec<(usize, bool, bool)> = Vec::new();
    for effect in effects.iter().skip(first) {
        let taken = taken(&effect.skill, &skills, None);
        if taken.takes.contains(&true) {
            unsupported.add("skills.support_effects");
        }
        if effect.skill.support_context.is_some() {
            continue;
        }
        let attack = has_type(&taken.types, ATTACK);
        let spell = has_type(&taken.types, SPELL);
        for (&at, &takes) in applied.iter().zip(&taken.takes) {
            let Some(support) = supports.get(at).filter(|_| takes) else {
                continue;
            };
            match contexts.iter_mut().find(|(gem, _, _)| *gem == support.gem) {
                Some((_, a, s)) => (*a, *s) = (*a || attack, *s || spell),
                None => contexts.push((support.gem, attack, spell)),
            }
        }
    }
    let mut seen: Vec<usize> = Vec::new();
    let mut index = 0;
    effects.retain(|effect| {
        let at = index;
        index += 1;
        let Some(context) = effect.skill.support_context.filter(|_| at >= first) else {
            return true;
        };
        let found = contexts.iter().find(|(gem, _, _)| *gem == effect.gem);
        let keep = match found {
            Some(&(_, attack, spell)) if attack || spell => match context {
                SupportContext::Attack => attack,
                SupportContext::Spell => spell,
            },
            _ => !seen.contains(&effect.gem),
        };
        seen.push(effect.gem);
        keep
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_data::DATA;

    /// A support with id `id`, the families `families`, the required types `require`, the
    /// excluded types `exclude` and the added types `add`, by PoB's numbers.
    fn support(
        id: &str,
        families: &[&str],
        require: &[f64],
        exclude: &[f64],
        add: &[f64],
    ) -> Skill {
        let types = |list: &[f64]| {
            list.iter()
                .map(|&t| SkillTypeId::from_pob(t).unwrap())
                .collect()
        };
        let mut skill = DATA.skill("SupportManaFlarePlayer").unwrap().unwrap();
        skill.id = id.into();
        skill.gem_family = families.iter().map(|&f| f.into()).collect();
        skill.require_skill_types = types(require);
        skill.exclude_skill_types = types(exclude);
        skill.add_skill_types = types(add);
        skill.ignore_minion_types = false;
        skill
    }

    /// An active skill with the types `types` and the minion types `minion`.
    fn active(types: &[f64], minion: &[f64]) -> Skill {
        let ids = |list: &[f64]| {
            list.iter()
                .map(|&t| SkillTypeId::from_pob(t).unwrap())
                .collect()
        };
        let mut skill = DATA.skill("FireballPlayer").unwrap().unwrap();
        skill.skill_types = ids(types);
        skill.minion_skill_types = ids(minion);
        skill
    }

    fn candidate(skill: &Skill, level: f64, quality: f64) -> Candidate<'_> {
        Candidate {
            skill,
            level,
            quality,
        }
    }

    #[test]
    fn best_supports_same_skill_keeps_the_higher_level_then_the_higher_quality() {
        let a = support("A", &[], &[], &[], &[]);
        let b = support("B", &[], &[], &[], &[]);
        for (later, want) in [
            ((2.0, 0.0), [2, 1]),
            ((1.0, 6.0), [2, 1]),
            ((1.0, 5.0), [0, 1]),
            ((0.0, 9.0), [0, 1]),
        ] {
            let list = [
                candidate(&a, 1.0, 5.0),
                candidate(&b, 1.0, 0.0),
                candidate(&a, later.0, later.1),
            ];
            let best = best_supports(&list).applied;
            assert_eq!(best, want, "{later:?}");
        }
    }

    #[test]
    fn best_supports_shared_family_replaces_every_listed_member() {
        let a = support("A", &["F"], &[], &[], &[]);
        let b = support("B", &["G"], &[], &[], &[]);
        let c = support("C", &["G", "F"], &[], &[], &[]);
        let d = support("D", &["H"], &[], &[], &[]);
        let list = [
            candidate(&a, 20.0, 20.0),
            candidate(&d, 1.0, 0.0),
            candidate(&b, 20.0, 20.0),
            candidate(&c, 1.0, 0.0),
        ];
        let best = best_supports(&list).applied;
        assert_eq!(best, [3, 1, 3]);
    }

    #[test]
    fn type_expression_evaluates_postfix_operators_and_minion_types() {
        let types = [SkillTypeId::from_pob(1.0).unwrap()];
        let minion = [SkillTypeId::from_pob(9.0).unwrap()];
        let expr = |list: &[f64]| -> Vec<SkillTypeId> {
            list.iter()
                .map(|&t| SkillTypeId::from_pob(t).unwrap())
                .collect()
        };
        for (check, with_minion, want) in [
            (&[1.0][..], false, true),
            (&[2.0], false, false),
            (&[2.0, 1.0, OR], false, true),
            (&[2.0, 1.0, AND], false, false),
            (&[2.0, NOT], false, true),
            (&[1.0, NOT], false, false),
            (&[2.0, 3.0], false, false),
            (&[2.0, 1.0], false, true),
            (&[9.0], false, false),
            (&[9.0], true, true),
        ] {
            let minion = with_minion.then_some(&minion[..]);
            assert_eq!(
                type_expression(&expr(check), &types, minion),
                want,
                "{check:?}"
            );
        }
    }

    #[test]
    fn taken_adds_types_until_none_is_added_and_stops_at_a_taken_hole() {
        let skill = active(&[1.0], &[]);
        let needs_two = support("NeedsTwo", &[], &[2.0], &[], &[4.0]);
        let adds_two = support("AddsTwo", &[], &[1.0], &[], &[2.0]);
        let taken_late = taken(&skill, &[&needs_two, &adds_two], None);
        assert_eq!(taken_late.takes, [true, true]);
        assert!(has_type(&taken_late.types, 4.0));
        // All three are rejected before AddsTwo adds type 2. The next pass takes Late and
        // AddsThree, and leaves a hole where Late was, at which the pass after stops: so
        // NeedsThree is taken in the end, but its type 5 is never added.
        let late = support("Late", &[], &[2.0], &[], &[]);
        let needs_three = support("NeedsThree", &[], &[3.0], &[], &[5.0]);
        let adds_three = support("AddsThree", &[], &[2.0], &[], &[3.0]);
        let hole = taken(&skill, &[&late, &needs_three, &adds_three, &adds_two], None);
        assert_eq!(hole.takes, [true, true, true, true]);
        assert!(has_type(&hole.types, 3.0) && !has_type(&hole.types, 5.0));
    }

    #[test]
    fn taken_respects_exclusions_minion_types_and_unsupportable_skills() {
        let excluded = support("Excluded", &[], &[], &[1.0], &[]);
        let minion = support("Minion", &[], &[9.0], &[], &[]);
        let skill = active(&[1.0], &[9.0]);
        assert_eq!(
            taken(&skill, &[&excluded, &minion], None).takes,
            [false, true]
        );
        let mut ignoring = minion.clone();
        ignoring.ignore_minion_types = true;
        assert_eq!(taken(&skill, &[&ignoring], None).takes, [false]);
        let mut unsupportable = skill;
        unsupportable.cannot_be_supported = true;
        assert_eq!(taken(&unsupportable, &[&minion], None).takes, [false]);
    }

    #[test]
    fn taken_checks_a_minion_skill_against_its_summoners_types_and_takes_no_trigger() {
        let summoner = active(&[2.0], &[9.0]);
        let types = SummonerTypes {
            skill: &summoner.skill_types,
            minion: &summoner.minion_skill_types,
        };
        let skill = active(&[1.0], &[8.0]);
        let by_summoner = support("BySummoner", &[], &[2.0], &[1.0], &[4.0]);
        let by_minion = support("ByMinion", &[], &[9.0], &[], &[]);
        let by_own = support("ByOwn", &[], &[1.0], &[], &[]);
        let needs_added = support("NeedsAdded", &[], &[4.0], &[], &[]);
        let mut trigger = by_minion.clone();
        trigger.is_trigger = true;
        let supports = [&by_summoner, &by_minion, &by_own, &needs_added, &trigger];
        let minion = taken(&skill, &supports, Some(types));
        assert_eq!(minion.takes, [true, true, false, false, false]);
        assert!(has_type(&minion.types, 4.0));
        let player = taken(&skill, &supports, None);
        assert_eq!(player.takes, [false, false, true, false, false]);
        let no_minion_types = SummonerTypes {
            minion: &[],
            ..types
        };
        let own = support("OwnMinion", &[], &[8.0], &[], &[]);
        assert_eq!(taken(&skill, &[&own], Some(no_minion_types)).takes, [true]);
    }

    #[test]
    fn group_grades_report_contexts_only_when_grading_changes_a_context_groups_best_supports() {
        let copy = |group| SupportEffect {
            group,
            gem: 0,
            skill: support("A", &[], &[], &[], &[]).into(),
            level: 1.0,
            quality: 0.0,
        };
        let supports = [copy(0), copy(0), copy(1)];
        let grade = |level| Grade {
            level,
            quality: 0.0,
        };
        let base = [grade(2.0), grade(1.0), grade(1.0)];
        let graded = [grade(1.0), grade(2.0), grade(1.0)];
        for (graded, context, report, want) in [
            (&graded, true, true, [1]),
            (&graded, false, false, [1]),
            (&base, true, false, [0]),
        ] {
            let grades = GroupGrades {
                graded,
                base: &base,
            };
            let mut unsupported = Unsupported::default();
            let applied = grades.applied(
                &supports,
                |g| g == 0 && context,
                |g| g == 1,
                &mut unsupported,
            );
            assert_eq!(applied, [(0, want.to_vec()), (1, Vec::new())]);
            let reported = unsupported.0.contains(&"skills.support_contexts");
            assert_eq!(reported, report, "{graded:?} {context}");
        }
    }
}
