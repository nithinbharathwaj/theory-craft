// Behaviour reference: src/Modules/Data.lua data.charmEmpowerments (line 750),
// src/Data/CharmEmpowerments.lua @ 60e8e7c4.

use tc_core::canon::CanonKey;

use crate::error::RecordProblem;
use crate::read::{At, Problem};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Empowerment {
    pub(crate) name: Box<str>,
    pub(crate) lines: Box<[Box<str>]>,
}

impl Empowerment {
    pub(crate) fn read_all(constants: &At<'_>) -> Result<Box<[Self]>, Problem> {
        let Some(table) = constants.opt_field("charmEmpowerments")? else {
            return Ok(Box::default());
        };
        table
            .entries()?
            .into_iter()
            .map(|(key, at)| {
                let CanonKey::Str(name) = key else {
                    return at.fail(RecordProblem::WrongType);
                };
                Ok(Self {
                    name: name.as_str().into(),
                    lines: at.list(At::text)?,
                })
            })
            .collect()
    }

    pub(crate) fn lines<'a>(all: &'a [Self], name: &str) -> &'a [Box<str>] {
        all.binary_search_by(|entry| (*entry.name).cmp(name))
            .ok()
            .and_then(|index| all.get(index))
            .map_or(&[], |entry| &entry.lines)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn read(text: &str) -> Result<Box<[Empowerment]>, Problem> {
        let constants = canon::decode(text.as_bytes()).unwrap();
        Empowerment::read_all(&At::root(&constants))
    }

    #[test]
    fn lines_are_each_names_lines_in_order_by_its_exact_name() {
        let all = read(
            r#"{"charmEmpowerments":{"amethyst charm":["+20% to Chaos Resistance"],"ruby charm":["+20% to Fire Resistance","5% less Fire Damage taken"]}}"#,
        )
        .unwrap();
        let names: Vec<&str> = all.iter().map(|entry| &*entry.name).collect();
        assert_eq!(names, ["amethyst charm", "ruby charm"]);
        assert_eq!(
            Empowerment::lines(&all, "ruby charm"),
            [
                Box::from("+20% to Fire Resistance"),
                "5% less Fire Damage taken".into()
            ]
        );
        assert_eq!(
            Empowerment::lines(&all, "amethyst charm"),
            [Box::from("+20% to Chaos Resistance")]
        );
        assert!(Empowerment::lines(&all, "Ruby Charm").is_empty());
        assert!(Empowerment::lines(&all, "topaz charm").is_empty());
    }

    #[test]
    fn read_all_without_the_table_reads_none() {
        assert!(read(r#"{"costs":{"$t":"empty"}}"#).unwrap().is_empty());
    }

    #[test]
    fn read_all_rejects_a_line_that_is_not_text() {
        let err = read(r#"{"charmEmpowerments":{"ruby charm":["a",1]}}"#).unwrap_err();
        assert_eq!(
            (err.path.to_string(), err.problem.to_string()),
            (
                "/charmEmpowerments/ruby charm/#2".to_owned(),
                "wrong value type".to_owned()
            )
        );
    }
}
