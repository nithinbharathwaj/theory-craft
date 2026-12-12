//! Captured checkpoint instances, and the JSON form a crosscheck reads them in
//! (docs/design/crosscheck.md §7.3).

use tc_core::canon::{self, CanonValue};

use crate::{CalcError, CheckpointInstance, Hand};

/// One checkpoint step as [`Schedule::run_captured`](crate::Schedule::run_captured) captured it.
#[derive(Clone, Debug, PartialEq)]
pub struct Capture {
    /// The checkpoint instance.
    pub instance: CheckpointInstance,
    /// The instance's actor's output when the step ran, as
    /// [`StatStore::project`](crate::StatStore::project) gives it.
    pub output: CanonValue,
}

impl Capture {
    /// The capture as one instance of the crosscheck's instance input: the members of a
    /// `trace.v1` capture, with the checkpoint as `point`, `null` for no skill or hand, no
    /// `call_seq`, and the output in the flattened form, `{"$t":"empty"}` when it has no keys.
    ///
    /// It encodes after the request, as a snapshot does, so it charges no budget.
    ///
    /// # Errors
    ///
    /// [`CalcError::Projection`] when the output is not a table the flattened form can hold.
    pub fn to_json(&self) -> Result<String, CalcError> {
        let CheckpointInstance {
            checkpoint,
            actor,
            skill,
            hand,
            pass,
            occurrence,
        } = &self.instance;
        let output = match &self.output {
            CanonValue::Empty => canon::encode(&CanonValue::Empty),
            table => canon::encode_flat(table).map_err(|err| CalcError::Projection(err.into()))?,
        };
        let skill = skill.as_ref().map(|skill| skill.id().as_str());
        Ok(format!(
            r#"{{"point":{},"actor":{},"skill":{},"hand":{},"pass":{},"occurrence":{occurrence},"output":{output}}}"#,
            text(checkpoint.name()),
            text(actor.name()),
            skill.map_or_else(null, text),
            hand.map(Hand::pob_name).map_or_else(null, text),
            text(pass.name()),
        ))
    }
}

/// `captures` as the crosscheck's instance input: a JSON array of [`Capture::to_json`], in
/// capture order.
///
/// # Errors
///
/// As [`Capture::to_json`].
pub fn instances_json(captures: &[Capture]) -> Result<String, CalcError> {
    let items = captures
        .iter()
        .map(Capture::to_json)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(format!("[{}]", items.join(",")))
}

/// `value` as a JSON string.
fn text(value: &str) -> String {
    canon::encode(&CanonValue::Str(value.to_owned()))
}

fn null() -> String {
    "null".to_owned()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::num::NonZeroU32;

    use tc_core::budget::RequestBudget;
    use tc_core::canon::CanonKey;
    use tc_moddb::Precision;

    use super::*;
    use crate::{ActorRef, CheckpointId, PassKind, SkillId, State};

    fn instance(skill: Option<crate::SkillRef>, hand: Option<Hand>) -> CheckpointInstance {
        CheckpointInstance {
            checkpoint: CheckpointId::new("AfterDefence"),
            actor: ActorRef::Player,
            skill,
            hand,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN.saturating_add(1),
        }
    }

    #[test]
    fn to_json_writes_null_for_no_skill_or_hand_and_an_empty_output_as_the_empty_table() {
        let capture = Capture {
            instance: instance(None, None),
            output: CanonValue::Empty,
        };
        assert_eq!(
            instances_json(&[capture]).unwrap(),
            r#"[{"point":"AfterDefence","actor":"player","skill":null,"hand":null,"pass":"main","occurrence":2,"output":{"$t":"empty"}}]"#
        );
        assert_eq!(instances_json(&[]).unwrap(), "[]");
    }

    #[test]
    fn to_json_writes_the_skill_hand_and_flattened_output() {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let id = SkillId::new("MeleeUnarmedPlayer").unwrap();
        let skill = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
        let table = BTreeMap::from([(CanonKey::Str("Life".into()), CanonValue::Number(82.0))]);
        let capture = Capture {
            instance: instance(Some(skill), Some(Hand::OffHand)),
            output: CanonValue::Object(table),
        };
        assert_eq!(
            capture.to_json().unwrap(),
            r#"{"point":"AfterDefence","actor":"player","skill":"MeleeUnarmedPlayer","hand":"OffHand","pass":"main","occurrence":2,"output":{"/Life":82}}"#
        );
    }
}
