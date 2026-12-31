//! The combination walk PoB runs over a tree node's stat lines (design note 0003 §5.2).

// Behaviour reference: src/Classes/PassiveTree.lua PassiveTreeClass:ProcessStats
// (lines 467-544) @ 0ed218c5

use tc_core::model::Modifier;
use tc_core::{ModSource, ParseResult};

use crate::{CalcError, StageCtx};

/// What the walk gives for a node's stat lines.
#[derive(Debug, PartialEq)]
pub(super) enum Walk {
    /// The mods of the fully parsed lines, in line order, without a source.
    Mods(Vec<Modifier>),
    /// The mod source has no answer for this line or combination, so PoB's mods are unknown.
    NotInSource(Box<str>),
}

/// One line's place in the walk.
enum Line {
    /// Parsed alone or as the first of a combination: PoB's answer for it.
    Answered(ParseResult),
    /// Joined to an earlier line whose combination parsed.
    Combined,
}

/// Replays `ProcessStats` over `stats` with `source`, charging an iteration before each parse
/// and the bytes of each combined line before building it.
///
/// Each line is split at `\n` when the walk reaches it. A line that gives no list, or leaves an
/// unparsed part, is joined with the lines after it, one more at a time, until a combination
/// parses fully; those lines are then skipped. A line no combination completes keeps the last
/// answer, which adds nothing.
///
/// # Errors
///
/// [`CalcError::BudgetExceeded`]; [`CalcError::ModSource`].
pub(super) fn walk(
    ctx: &mut StageCtx<'_>,
    source: &dyn ModSource,
    stats: &[Box<str>],
) -> Result<Walk, CalcError> {
    let bytes = stats.iter().map(|line| line.len()).sum::<usize>();
    ctx.reserve_bytes(bytes)?;
    let mut sd: Vec<Box<str>> = stats.to_vec();
    let mut lines: Vec<Line> = Vec::with_capacity(sd.len());
    let mut i = 0;
    while i < sd.len() {
        split_at_newlines(&mut sd, i);
        let Some(line) = sd.get(i) else { break };
        let mut answer = match parse(ctx, source, line)? {
            Some(answer) => answer,
            None => return Ok(Walk::NotInSource(line.clone())),
        };
        let mut combined = 0;
        if !complete(&answer) {
            for end in i.saturating_add(1)..sd.len() {
                let parts = sd.get(i..=end).unwrap_or_default();
                let len = parts.iter().map(|part| part.len().saturating_add(1)).sum();
                ctx.reserve_bytes(len)?;
                let comb = parts.join(" ");
                answer = match parse(ctx, source, &comb)? {
                    Some(answer) => answer,
                    None => return Ok(Walk::NotInSource(comb.into())),
                };
                if complete(&answer) {
                    combined = end - i;
                    break;
                }
            }
        }
        lines.push(Line::Answered(answer));
        lines.extend((0..combined).map(|_| Line::Combined));
        i = lines.len();
    }
    let mods = lines
        .into_iter()
        .filter_map(|line| match line {
            Line::Answered(ParseResult {
                mods: Some(mods),
                extra: None,
            }) => Some(mods),
            Line::Answered(_) | Line::Combined => None,
        })
        .flatten()
        .collect();
    Ok(Walk::Mods(mods))
}

/// Whether PoB adds the answer's mods: a list, and nothing left unparsed.
fn complete(answer: &ParseResult) -> bool {
    answer.mods.is_some() && answer.extra.is_none()
}

fn parse(
    ctx: &mut StageCtx<'_>,
    source: &dyn ModSource,
    line: &str,
) -> Result<Option<ParseResult>, CalcError> {
    ctx.charge_iter(1)?;
    ctx.parse(source, line)
}

/// Replaces `sd[i]` by its non-empty `\n`-separated parts, as `gmatch("[^\n]+")` gives them.
fn split_at_newlines(sd: &mut Vec<Box<str>>, i: usize) {
    let Some(line) = sd.get(i).filter(|line| line.contains('\n')) else {
        return;
    };
    let parts: Vec<Box<str>> = line
        .split('\n')
        .filter(|part| !part.is_empty())
        .map(Box::from)
        .collect();
    sd.splice(i..=i, parts);
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::num::NonZeroU32;
    use std::path::Path;
    use std::sync::Mutex;

    use proptest::prelude::*;
    use tc_core::RequestBudget;
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_core::canon;
    use tc_core::model::ModName;
    use tc_data::{GameData, Manifest, NodeOptions};
    use tc_moddb::Precision;

    use super::*;
    use crate::{ActorRef, InvocationId, OutFamily, PassKind, Stage, StageId, State};

    struct Probe;

    impl Stage for Probe {
        fn id(&self) -> StageId {
            StageId::new("probe")
        }

        fn writes(&self) -> &'static [OutFamily] {
            &[]
        }

        fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
            Ok(())
        }
    }

    fn walk_with(
        source: &dyn ModSource,
        stats: &[&str],
        limits: BudgetLimits,
    ) -> Result<Walk, CalcError> {
        let mut state = State::new(Precision::new(2).unwrap());
        let mut budget = RequestBudget::new(limits);
        let invocation = InvocationId {
            stage: StageId::new("probe"),
            actor: ActorRef::Player,
            skill: None,
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut state, &mut budget, &Probe, &invocation);
        let stats: Vec<Box<str>> = stats.iter().map(|&line| line.into()).collect();
        walk(&mut ctx, source, &stats)
    }

    fn life(value: u32) -> Modifier {
        let json = format!(
            r#"{{"flags":0,"keywordFlags":0,"name":"Life","type":"BASE","value":{value}}}"#
        );
        Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    /// A mod source with fixed answers, `life <n>` giving `n` Life, that records what it parsed.
    struct Fake {
        answers: Vec<(&'static str, Option<ParseResult>)>,
        parsed: Mutex<Vec<String>>,
    }

    impl Fake {
        fn new(answers: &[(&'static str, Option<u32>, Option<&str>)]) -> Self {
            let answers = answers
                .iter()
                .map(|&(line, value, extra)| {
                    let answer = ParseResult {
                        mods: value.map(|value| vec![life(value)]),
                        extra: extra.map(Into::into),
                    };
                    (line, Some(answer))
                })
                .collect();
            Self {
                answers,
                parsed: Mutex::new(Vec::new()),
            }
        }

        fn parsed(&self) -> Vec<String> {
            self.parsed.lock().unwrap().clone()
        }
    }

    impl ModSource for Fake {
        fn parse(
            &self,
            line: &str,
            _: &mut RequestBudget,
        ) -> Result<Option<ParseResult>, tc_core::Error> {
            self.parsed.lock().unwrap().push(line.to_owned());
            if line == "broken" {
                return Err(tc_core::Error::IntKeyOutOfRange);
            }
            Ok(self
                .answers
                .iter()
                .find(|(known, _)| *known == line)
                .and_then(|(_, answer)| answer.clone()))
        }
    }

    #[test]
    fn walk_splits_lines_at_newlines_and_drops_empty_parts() {
        let source = Fake::new(&[("a", Some(1), None), ("b", Some(2), None)]);
        let got = walk_with(&source, &["a\n\nb"], BudgetLimits::default()).unwrap();
        assert_eq!(got, Walk::Mods(vec![life(1), life(2)]));
        assert_eq!(source.parsed(), ["a", "b"]);
    }

    #[test]
    fn walk_combines_an_unparsed_line_with_the_lines_after_it() {
        let source = Fake::new(&[
            ("a", None, Some("a")),
            ("a b", Some(1), Some("b")),
            ("a b c", Some(2), None),
            ("d", None, None),
            ("d e", Some(3), None),
            ("f", Some(4), None),
        ]);
        let got = walk_with(
            &source,
            &["a", "b", "c", "d", "e", "f"],
            BudgetLimits::default(),
        );
        assert_eq!(got.unwrap(), Walk::Mods(vec![life(2), life(3), life(4)]));
        assert_eq!(source.parsed(), ["a", "a b", "a b c", "d", "d e", "f"]);
    }

    #[test]
    fn walk_keeps_the_last_answer_when_no_combination_parses() {
        let source = Fake::new(&[
            ("a", None, None),
            ("a b", None, None),
            ("a b c", Some(1), Some("c")),
            ("b", Some(2), None),
            ("c", Some(3), None),
        ]);
        let got = walk_with(&source, &["a", "b", "c"], BudgetLimits::default());
        assert_eq!(got.unwrap(), Walk::Mods(vec![life(2), life(3)]));
        assert_eq!(source.parsed(), ["a", "a b", "a b c", "b", "c"]);
    }

    #[test]
    fn walk_stops_at_a_line_the_source_has_no_answer_for() {
        let source = Fake::new(&[("a", None, None), ("c", Some(1), None)]);
        let got = walk_with(&source, &["c", "a", "b", "c"], BudgetLimits::default());
        assert_eq!(got.unwrap(), Walk::NotInSource("a b".into()));
        assert_eq!(source.parsed(), ["c", "a", "a b"]);
    }

    #[test]
    fn walk_source_failure_ends_the_walk() {
        let source = Fake::new(&[]);
        let err = walk_with(&source, &["broken"], BudgetLimits::default()).unwrap_err();
        assert!(
            matches!(
                &err,
                CalcError::ModSource {
                    source: tc_core::Error::IntKeyOutOfRange,
                    ..
                }
            ),
            "{err:?}"
        );
    }

    proptest! {
        #[test]
        fn walk_charges_an_iteration_before_each_parse(
            stats in prop::collection::vec("[ab\n]{0,4}", 0..6),
            known in prop::collection::btree_map("[ab ]{1,9}", (0..3_u32, any::<bool>()), 0..12),
            iterations in 0..20_u64,
        ) {
            let answers: Vec<_> = known
                .iter()
                .map(|(line, &(value, extra))| {
                    let line: &'static str = Box::leak(line.clone().into_boxed_str());
                    (line, (value > 0).then_some(value), extra.then_some("x"))
                })
                .collect();
            let source = Fake::new(&answers);
            let stats: Vec<&str> = stats.iter().map(String::as_str).collect();
            let limits = BudgetLimits::default().with(Counter::Iterations, iterations);
            let result = walk_with(&source, &stats, limits);
            let parsed = u64::try_from(source.parsed().len()).unwrap();
            match result {
                Ok(_) => prop_assert!(parsed <= iterations),
                Err(CalcError::BudgetExceeded(exceeded)) => {
                    prop_assert_eq!(exceeded.counter, Counter::Iterations);
                    prop_assert_eq!(parsed, iterations);
                }
                Err(err) => prop_assert!(false, "{err:?}"),
            }
        }
    }

    fn data() -> GameData {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let dir = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("pob-")
            })
            .unwrap();
        let manifest = fs::read(dir.join("manifest.json")).unwrap();
        let files: BTreeMap<String, Vec<u8>> = Manifest::parse(&manifest)
            .unwrap()
            .files
            .into_iter()
            .map(|entry| (entry.path.clone(), fs::read(dir.join(&entry.path)).unwrap()))
            .collect();
        GameData::load(&manifest, |path| files.get(path).map(Vec::as_slice)).unwrap()
    }

    /// The walk over every node's and option's stats with the oracle gives PoB's `modList`,
    /// without the `ConnectedTo` flags PoB adds after it.
    #[test]
    fn walk_reproduces_every_node_and_option_modlist_with_the_oracle() {
        let data = data();
        let (mut checked, mut diverging) = (0, Vec::new());
        for node in data.nodes() {
            let own = (node.id, &node.stats, &node.mods);
            let switchable = matches!(node.options, NodeOptions::Switchable(_));
            let options = node.options.iter().map(|option| {
                let id = match option.id {
                    Some(id) if switchable => id,
                    _ => node.id,
                };
                (id, &option.stats, &option.mods)
            });
            for (id, stats, expected) in std::iter::once(own).chain(options) {
                let walked = walk_with(
                    data.oracle(),
                    &stats.iter().map(AsRef::as_ref).collect::<Vec<_>>(),
                    BudgetLimits::default(),
                );
                let Walk::Mods(mut mods) = walked.unwrap() else {
                    panic!("node {id:?}: a line is not in the oracle");
                };
                for modifier in &mut mods {
                    modifier.set_source(&format!("Tree:{}", id.get()));
                }
                let expected: Vec<_> = expected
                    .iter()
                    .filter(|modifier| !matches!(&modifier.name, ModName::Condition(var) if var.pob_name().starts_with("ConnectedTo")))
                    .cloned()
                    .collect();
                let names: BTreeSet<String> = (mods.iter().chain(&expected))
                    .map(|modifier| modifier.name.to_pob())
                    .collect();
                let differs = |name: &String| {
                    let named = |list: &[Modifier]| {
                        let list = list.iter().filter(|m| m.name.to_pob() == *name);
                        list.cloned().collect::<Vec<_>>()
                    };
                    named(&mods) != named(&expected)
                };
                let mut differing: Vec<String> = names.into_iter().filter(differs).collect();
                if differing.is_empty() && mods != expected {
                    differing.push("the order".to_owned());
                }
                if !differing.is_empty() {
                    let names = differing.join(", ");
                    diverging.push(format!("node {} {}: {names}", node.id.get(), id.get()));
                }
                checked += 1;
            }
        }
        assert!(checked > 4000, "{checked}");
        let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
        if let Err(drift) = known.check("setup.walk").unwrap().verify(diverging) {
            panic!("{drift}");
        }
    }
}
