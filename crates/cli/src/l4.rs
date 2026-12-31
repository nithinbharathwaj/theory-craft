//! Eval kind `l4-oracle`: an L4 scenario fixture's `build.xml`, calculated on the game data the
//! request names (docs/design/crosscheck.md §5, §14.5).
//!
//! The answer is `{"output": <player output>, "mods": {"player": <entry>, "enemy": <entry>}}`:
//! the player's output after the calculation, nested, and each actor's ModDB after setup, before
//! any perform stage, as a `mods.json` actor entry (§5.2).

use std::path::Path;

use serde_json::Value;
use tc_build::{Build, Limits};
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonKey, CanonValue};
use tc_crosscheck::data::load_dir;
use tc_data::GameData;
use tc_engine::setup::{SetupStages, new_state, resolve};
use tc_engine::{ActorRef, CalcEnv, CalcError, EnvSetup, Envs, calculate};

use crate::{mod_source, read_input};

/// The largest `build.xml` read.
pub const BUILD_CAP: u64 = 4 << 20;

/// Answers `l4-oracle` requests, keeping the game data of the last data directory loaded:
/// a gate run asks for one directory per named run, in turn.
#[derive(Debug, Default)]
pub struct Evaluator {
    loaded: Option<(String, GameData)>,
}

impl Evaluator {
    /// Answers the fixture whose `build.xml` is `input` with the game data in `data`, both
    /// relative to `inputs`. The error is a short fixed message.
    pub fn answer(
        &mut self,
        inputs: &Path,
        input: &str,
        data: Option<&str>,
    ) -> Result<Value, &'static str> {
        let data = self.data(inputs, data.ok_or("no data directory")?)?;
        let xml = read_input(inputs, input, BUILD_CAP)?;
        let output = calculation(&xml, |build, budget| {
            calculate(build, data, mod_source(data), budget).map(|calc| calc.output().clone())
        })?;
        let mods = calculation(&xml, |build, budget| setup_mods(build, data, budget))?;
        let answer = CanonValue::Object(
            [("output", output), ("mods", mods)]
                .into_iter()
                .map(|(key, value)| (CanonKey::Str(key.to_owned()), value))
                .collect(),
        );
        serde_json::from_str(&canon::encode(&answer)).map_err(|_| "answer is not JSON")
    }

    fn data(&mut self, inputs: &Path, dir: &str) -> Result<&GameData, &'static str> {
        if !self
            .loaded
            .as_ref()
            .is_some_and(|(loaded, _)| loaded == dir)
        {
            self.loaded = None;
            if !crate::is_relative(dir) {
                return Err("data path is not relative");
            }
            let data = load_dir(&inputs.join(dir)).map_err(|_| "data does not load")?;
            self.loaded = Some((dir.to_owned(), data));
        }
        self.loaded
            .as_ref()
            .map(|(_, data)| data)
            .ok_or("data does not load")
    }
}

/// Runs `run` on the build `xml` with a fresh budget.
fn calculation(
    xml: &[u8],
    run: impl FnOnce(&Build, &mut RequestBudget) -> Result<CanonValue, CalcError>,
) -> Result<CanonValue, &'static str> {
    let budget = &mut RequestBudget::default();
    let build =
        Build::from_xml(xml, &Limits::default(), budget).map_err(|_| "build.xml is rejected")?;
    run(&build, budget).map_err(|_| "calculation failed")
}

/// Each actor's ModDB after the setup schedule alone, by actor name.
fn setup_mods(
    build: &Build,
    data: &GameData,
    budget: &mut RequestBudget,
) -> Result<CanonValue, CalcError> {
    let resolved = resolve(build, data, mod_source(data), budget)?;
    let env = CalcEnv::new(build, data, &resolved);
    let stages = SetupStages::new(build, data, &resolved, &env, mod_source(data));
    let schedule = stages.schedule(budget)?;
    let mut envs = Envs::new(new_state(data, EnvSetup::MAIN, budget)?);
    schedule.run(&mut envs, budget)?;
    let state = envs.main();
    let entries = [ActorRef::Player, ActorRef::Enemy]
        .into_iter()
        .map(|actor| {
            Ok((
                CanonKey::Str(actor.name().to_owned()),
                state.mods_snapshot(actor)?,
            ))
        })
        .collect::<Result<_, CalcError>>()?;
    Ok(CanonValue::Object(entries))
}
