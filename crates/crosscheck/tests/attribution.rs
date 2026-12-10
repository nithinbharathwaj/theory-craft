//! Attribution by instance matching (docs/design/crosscheck.md §7.3, PLAN M0-09).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::collections::BTreeMap;

use common::{POB, Run, attribute, instances, instances_of, runs};
use tc_crosscheck::attribution::{
    self, Boundary, CheckpointMap, Divergence, FixtureRun, InstanceKey, Trace, parse_instances,
};
use tc_crosscheck::compare::Verdict;
use tc_crosscheck::records::Actor;
use tc_crosscheck::tolerance::{ConfigErrorKind, Level, Tolerance};

fn keys(keys: &[InstanceKey]) -> Vec<String> {
    keys.iter().map(ToString::to_string).collect()
}

fn ours_of(divergences: &[Divergence]) -> Vec<(String, Boundary)> {
    (divergences.iter())
        .map(|d| (d.ours.to_string(), d.boundary))
        .collect()
}

/// A map from `pob` points to `ours` checkpoints, each `(point, checkpoint, actor, boundary)`.
fn map_of(rows: &[(&str, &str, &str, &str)]) -> CheckpointMap {
    let mut text = String::from("schema = \"checkpoint-map.v1\"\n");
    for (point, checkpoint, actor, boundary) in rows {
        text.push_str(&format!(
            "[[map]]\npob = {{ point = \"{point}\", actor = \"{actor}\", pass = \"main\" }}\n\
             ours = {{ checkpoint = \"{checkpoint}\", actor = \"{actor}\", pass = \"main\" }}\n\
             stages = [\"{checkpoint}.stage\"]\nboundary = \"{boundary}\"\n"
        ));
    }
    CheckpointMap::from_toml(&text).unwrap()
}

fn first(pob_overrides: &BTreeMap<usize, &str>, failing: &[&str]) -> Option<(String, String)> {
    let (pob, ours) = runs(POB, pob_overrides);
    let attribution = attribute(&pob, &ours, failing);
    attribution.first.map(|d| {
        (
            d.ours.to_string(),
            d.stages.iter().map(|s| s.to_string()).collect(),
        )
    })
}

#[test]
fn attribute_divergence_after_a_matching_boundary_names_the_later_instance() {
    let ours = BTreeMap::from([(1, r#"{"/Str":21}"#), (2, r#"{"/Str":23}"#)]);
    assert_eq!(
        first(&ours, &["/Str"]),
        Some((
            "AfterAttributes|player|-|-|main|1".to_owned(),
            "perform.attributes".to_owned()
        ))
    );
}

#[test]
fn attribute_divergence_at_two_reliable_boundaries_names_the_earliest() {
    let mut pob = POB;
    pob[0] = r#"{"/Life":10}"#;
    let ours = BTreeMap::from([(0, r#"{"/Life":11}"#), (1, r#"{"/Life":10,"/Str":21}"#)]);
    let (theirs, mine) = runs(pob, &ours);
    let attribution = attribute(&theirs, &mine, &["/Life"]);
    let divergence = attribution.first.unwrap();
    assert_eq!(divergence.pob.to_string(), "initEnv.exit|player|-|-|main|1");
    assert_eq!(divergence.ours.to_string(), "SetupModDb|player|-|-|main|1");
    let stages: Vec<String> = divergence.stages.iter().map(|s| s.to_string()).collect();
    assert_eq!(stages, ["setup.character", "setup.tree"]);
    assert_eq!(
        divergence.paths.into_iter().collect::<Vec<_>>(),
        [(common::paths(&["/Life"])[0].clone(), Verdict::Fail)]
    );
}

#[test]
fn attribute_repeated_pass_diverging_only_the_second_time_names_occurrence_two() {
    let ours = BTreeMap::from([(2, r#"{"/Str":20}"#)]);
    assert_eq!(
        first(&ours, &["/Str"]),
        Some((
            "AfterAttributes|player|-|-|main|2".to_owned(),
            "perform.attributes".to_owned()
        ))
    );
}

#[test]
fn attribute_coupled_divergence_reports_candidate_stages_not_a_first_divergence() {
    let ours = BTreeMap::from([(3, r#"{"/FireResist":-50,"/Life":119,"/Str":22}"#)]);
    let (pob, mine) = runs(POB, &ours);
    let attribution = attribute(&pob, &mine, &["/Life"]);
    assert_eq!(attribution.first, None);
    let [coupled] = attribution.candidates.as_slice() else {
        panic!("{:?}", attribution.candidates);
    };
    assert_eq!(coupled.ours.to_string(), "AfterDefence|player|-|-|main|1");
    let stages: Vec<String> = coupled.stages.iter().map(|s| s.to_string()).collect();
    assert_eq!(stages, ["defence.pools", "defence.resists"]);
    assert!(attribution.unmapped.is_empty());
}

#[test]
fn attribute_failing_key_no_pair_locates_reports_owner_candidates() {
    let (pob, ours) = runs(POB, &BTreeMap::new());
    let attribution = attribute(&pob, &ours, &["/MainHand/Speed", "/Life"]);
    assert_eq!(attribution.first, None);
    assert!(attribution.candidates.is_empty());
    let got: Vec<(String, Vec<String>, usize)> = attribution
        .unmapped
        .iter()
        .map(|c| {
            let stages = c.stages.iter().map(|s| s.to_string()).collect();
            (c.path.as_str().to_owned(), stages, c.pob_writers.len())
        })
        .collect();
    assert_eq!(
        got,
        [
            ("/Life".to_owned(), vec!["defence.pools".to_owned()], 0),
            (
                "/MainHand/Speed".to_owned(),
                vec!["offence.dps".to_owned(), "offence.hit".to_owned()],
                2
            ),
        ]
    );
}

#[test]
fn attribute_instances_without_a_counterpart_are_listed_on_their_side() {
    let pob = instances(&[
        ("initEnv.exit", 1, "{}"),
        ("attributes.exit", 1, r#"{"/Str":20}"#),
        ("attributes.exit", 2, r#"{"/Str":22}"#),
        ("offence.exit", 1, "{}"),
    ]);
    let ours = instances(&[
        ("SetupModDb", 1, "{}"),
        ("AfterAttributes", 1, r#"{"/Str":20}"#),
        ("AfterDefence", 1, r#"{"/Life":1}"#),
    ]);
    let attribution = attribute(&pob, &ours, &[]);
    assert_eq!(
        keys(&attribution.unmatched_ours),
        ["AfterDefence|player|-|-|main|1"]
    );
    assert_eq!(
        keys(&attribution.unmatched_pob),
        ["attributes.exit|player|-|-|main|2"]
    );
    assert_eq!(attribution.first, None);
}

#[test]
fn attribute_out_of_order_occurrences_are_rejected() {
    let pob = instances(&[("attributes.exit", 1, "{}")]);
    let mut ours = instances(&[("AfterAttributes", 1, "{}"), ("AfterAttributes", 2, "{}")]);
    ours.swap(0, 1);
    let keys = common::paths(&common::KEYS);
    let run = FixtureRun {
        level: tc_crosscheck::tolerance::Level::L4,
        actors: &[Actor::Player],
        keys: &keys,
        exact_keys: &[],
        failing: &[],
        trace: Trace::Valid,
        pob: &pob,
        ours: &ours,
    };
    let err = attribution::attribute(
        &common::map(),
        &common::tolerance(),
        &common::owners(),
        &run,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        tc_crosscheck::Error::Invalid {
            field: "instance occurrence",
            ..
        }
    ));
}

#[test]
fn attribute_coupled_divergence_before_a_reliable_one_names_no_first_divergence() {
    let pob = instances(&[
        ("initEnv.exit", 1, "{}"),
        ("defence.exit", 1, r#"{"/Life":120}"#),
        ("attributes.exit", 1, r#"{"/Life":120,"/Str":20}"#),
    ]);
    let ours = instances(&[
        ("SetupModDb", 1, "{}"),
        ("AfterDefence", 1, r#"{"/Life":119}"#),
        ("AfterAttributes", 1, r#"{"/Life":119,"/Str":21}"#),
    ]);
    let attribution = attribute(&pob, &ours, &["/Life", "/Str"]);
    assert_eq!(attribution.first, None);
    assert_eq!(
        ours_of(&attribution.candidates),
        [
            (
                "AfterDefence|player|-|-|main|1".to_owned(),
                Boundary::Coupled
            ),
            (
                "AfterAttributes|player|-|-|main|1".to_owned(),
                Boundary::Reliable
            ),
        ]
    );
    assert!(attribution.unmapped.is_empty());
}

#[test]
fn attribute_invalid_trace_names_no_first_divergence() {
    let (pob, ours) = runs(POB, &BTreeMap::from([(2, r#"{"/Str":20}"#)]));
    let run = Run {
        map: common::map(),
        trace: Trace::Invalid,
        actors: &[Actor::Player],
        failing: common::player(&["/Str"]),
    };
    let attribution = run.attribute(&pob, &ours);
    assert_eq!(attribution.trace, Trace::Invalid);
    assert_eq!(attribution.first, None);
    assert_eq!(
        ours_of(&attribution.candidates),
        [(
            "AfterAttributes|player|-|-|main|2".to_owned(),
            Boundary::Reliable
        )]
    );
}

#[test]
fn attribute_rows_listed_against_schedule_order_follow_our_schedule() {
    let map = map_of(&[
        ("defence.exit", "AfterDefence", "player", "reliable"),
        ("initEnv.exit", "SetupModDb", "player", "reliable"),
    ]);
    let pob = instances(&[
        ("initEnv.exit", 1, r#"{"/Life":1}"#),
        ("defence.exit", 1, r#"{"/Life":2}"#),
    ]);
    let ours = instances(&[
        ("SetupModDb", 1, r#"{"/Life":9}"#),
        ("AfterDefence", 1, r#"{"/Life":9}"#),
    ]);
    let run = Run {
        map,
        trace: Trace::Valid,
        actors: &[Actor::Player],
        failing: common::player(&["/Life"]),
    };
    let first = run.attribute(&pob, &ours).first.unwrap();
    assert_eq!(first.ours.to_string(), "SetupModDb|player|-|-|main|1");
}

#[test]
fn attribute_two_actors_diverging_at_one_path_are_told_apart() {
    let map = map_of(&[
        ("defence.exit", "AfterDefence", "minion", "reliable"),
        ("defence.exit", "AfterDefence", "player", "reliable"),
    ]);
    let pob = instances_of(&[
        ("minion", "defence.exit", 1, r#"{"/Life":50}"#),
        ("player", "defence.exit", 1, r#"{"/Life":100}"#),
    ]);
    let ours = instances_of(&[
        ("minion", "AfterDefence", 1, r#"{"/Life":51}"#),
        ("player", "AfterDefence", 1, r#"{"/Life":100}"#),
    ]);
    let failing = |actors: &[Actor]| -> Vec<(Actor, tc_core::canon::TypedPath)> {
        let life = common::paths(&["/Life"]).remove(0);
        actors.iter().map(|actor| (*actor, life.clone())).collect()
    };
    let both = Run {
        map: map.clone(),
        trace: Trace::Valid,
        actors: &[Actor::Player, Actor::Minion],
        failing: failing(&[Actor::Player, Actor::Minion]),
    };
    let attribution = both.attribute(&pob, &ours);
    let first = attribution.first.unwrap();
    assert_eq!(first.actor, Actor::Minion);
    assert_eq!(first.ours.to_string(), "AfterDefence|minion|-|-|main|1");
    let unmapped: Vec<(Actor, Vec<String>)> = (attribution.unmapped.iter())
        .map(|c| (c.actor, c.stages.iter().map(ToString::to_string).collect()))
        .collect();
    assert_eq!(
        unmapped,
        [(Actor::Player, vec!["defence.pools".to_owned()])]
    );
    let player_only = Run {
        map,
        trace: Trace::Valid,
        actors: &[Actor::Player],
        failing: failing(&[Actor::Player]),
    };
    let attribution = player_only.attribute(&pob, &ours);
    assert_eq!(attribution.first, None);
    assert!(attribution.candidates.is_empty());
}

#[test]
fn attribute_skill_and_hand_carry_over_to_the_pob_key() {
    let instance = |point: &str, skill: &str, life: u32| {
        format!(
            r#"{{"point":"{point}","actor":"player","skill":"{skill}","hand":"OffHand","pass":"main","occurrence":1,"output":{{"/Life":{life}}}}}"#
        )
    };
    let pob = parse_instances(
        format!(
            "[{},{}]",
            instance("defence.exit", "Fire ball", 1),
            instance("defence.exit", "Ice", 2)
        )
        .as_bytes(),
    )
    .unwrap();
    let ours =
        parse_instances(format!("[{}]", instance("AfterDefence", "Ice", 3)).as_bytes()).unwrap();
    let run = Run {
        map: map_of(&[("defence.exit", "AfterDefence", "player", "reliable")]),
        trace: Trace::Valid,
        actors: &[Actor::Player],
        failing: common::player(&["/Life"]),
    };
    let attribution = run.attribute(&pob, &ours);
    let first = attribution.first.unwrap();
    assert_eq!(
        first.pob.to_string(),
        "defence.exit|player|Ice|OffHand|main|1"
    );
    assert_eq!(
        first.ours.to_string(),
        "AfterDefence|player|Ice|OffHand|main|1"
    );
    assert_eq!(
        keys(&attribution.unmatched_pob),
        ["defence.exit|player|Fire ball|OffHand|main|1"]
    );
}

#[test]
fn attribute_absent_outputs_compare_nothing_on_pob_side_and_miss_on_ours() {
    let pob = instances(&[
        ("initEnv.exit", 1, "null"),
        ("defence.exit", 1, r#"{"/Life":1}"#),
    ]);
    let ours = instances(&[
        ("SetupModDb", 1, r#"{"/Life":5}"#),
        ("AfterDefence", 1, "null"),
    ]);
    let attribution = attribute(&pob, &ours, &["/Life"]);
    assert_eq!(attribution.first, None);
    let [coupled] = attribution.candidates.as_slice() else {
        panic!("{:?}", attribution.candidates);
    };
    assert_eq!(coupled.ours.to_string(), "AfterDefence|player|-|-|main|1");
    assert_eq!(
        coupled.paths.values().collect::<Vec<_>>(),
        [&Verdict::Missing]
    );
}

#[test]
fn attribute_unscorable_path_is_reported_and_the_others_still_compared() {
    let tolerance = Tolerance::from_toml(
        "schema = \"tolerance.v1\"\n[default]\nulps = 4\n\
         [[override]]\nkeys = [\"/St*\"]\nulps = 8\nreason = \"r\"\nissue = \"#1\"\n\
         [[override]]\nkeys = [\"/S*r\"]\nulps = 9\nreason = \"r\"\nissue = \"#2\"\n",
    )
    .unwrap();
    let pob = instances(&[("attributes.exit", 1, r#"{"/Life":1,"/Str":20}"#)]);
    let ours = instances(&[("AfterAttributes", 1, r#"{"/Life":2,"/Str":21}"#)]);
    let keys = common::paths(&common::KEYS);
    let run = FixtureRun {
        level: Level::L4,
        actors: &[Actor::Player],
        keys: &keys,
        exact_keys: &[],
        failing: &[],
        trace: Trace::Valid,
        pob: &pob,
        ours: &ours,
    };
    let attribution =
        attribution::attribute(&common::map(), &tolerance, &common::owners(), &run).unwrap();
    let first = attribution.first.unwrap();
    assert_eq!(
        first.paths.keys().map(|p| p.as_str()).collect::<Vec<_>>(),
        ["/Life"]
    );
    let unscored: Vec<(&str, ConfigErrorKind)> = (attribution.unscored.iter())
        .map(|u| (u.path.as_str(), u.kind))
        .collect();
    assert_eq!(unscored, [("/Str", ConfigErrorKind::AmbiguousOverride)]);
}
