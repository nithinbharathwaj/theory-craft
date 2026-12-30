//! Character classes and their ascendancies.

use tc_core::canon::CanonKey;

use crate::error::RecordProblem;
use crate::node::NodeId;
use crate::read::{At, Problem};

/// A character class, from PoB's `tree.classes`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Class {
    /// PoB's `integerId`.
    pub id: u32,
    /// The class's name.
    pub name: Box<str>,
    /// The node the class starts from.
    pub start_node: NodeId,
    /// The class's base attributes.
    pub base: Attributes,
    /// The class's ascendancies by PoB index, starting with PoB's index 0, `None`.
    pub ascendancies: Box<[Ascendancy]>,
}

/// Strength, Dexterity and Intelligence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attributes {
    /// Strength.
    pub strength: u32,
    /// Dexterity.
    pub dexterity: u32,
    /// Intelligence.
    pub intelligence: u32,
}

/// An ascendancy of a [`Class`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Ascendancy {
    /// PoB's index of the ascendancy within its class.
    pub index: u32,
    /// The ascendancy's name.
    pub name: Box<str>,
    /// PoB's `internalId`, such as `Witch1`, which a saved build names its ascendancy by; PoB's
    /// index 0 has none.
    pub internal_id: Option<Box<str>>,
    /// The node the ascendancy starts from; PoB's index 0 has none.
    pub start_node: Option<NodeId>,
    /// The ascendancy this one is an alternative form of, PoB's `replace`; the two share a
    /// start node.
    pub replaces: Option<Box<str>>,
    /// The alternative form of this ascendancy, PoB's `replaceBy`.
    pub replaced_by: Option<Box<str>>,
}

impl Class {
    /// Reads every class of the classes record, in id order.
    pub(crate) fn read_all(record: &At<'_>) -> Result<Box<[Self]>, Problem> {
        record
            .field("classes")?
            .values()?
            .iter()
            .map(Self::read)
            .collect()
    }

    fn read(at: &At<'_>) -> Result<Self, Problem> {
        let ascendancies = at
            .field("ascendancies")?
            .entries()?
            .iter()
            .map(|(key, ascendancy)| Ascendancy::read(key, ascendancy))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            id: at.field("integerId")?.u32()?,
            name: at.field("name")?.text()?,
            start_node: NodeId::new(at.field("startNodeId")?.u32()?),
            base: Attributes {
                strength: at.field("base_str")?.u32()?,
                dexterity: at.field("base_dex")?.u32()?,
                intelligence: at.field("base_int")?.u32()?,
            },
            ascendancies,
        })
    }
}

pub(crate) fn read_default_class(tree: &At<'_>, classes: &[Class]) -> Result<u32, Problem> {
    let at = tree
        .field("constants")?
        .field("classes")?
        .field("DexClass")?;
    let id = at.u32()?;
    if classes.iter().any(|class| class.id == id) {
        Ok(id)
    } else {
        at.fail(RecordProblem::UnknownClass)
    }
}

impl Ascendancy {
    fn read(key: &CanonKey, at: &At<'_>) -> Result<Self, Problem> {
        let index = match key {
            CanonKey::Int(index) => u32::try_from(index.get()).ok(),
            CanonKey::Str(_) => None,
        };
        let Some(index) = index else {
            return at.fail(RecordProblem::WrongType);
        };
        let start_node = match at.opt_field("startNodeId")? {
            Some(id) => Some(NodeId::new(id.u32()?)),
            None => None,
        };
        let text = |name| at.opt_field(name)?.map(|field| field.text()).transpose();
        Ok(Self {
            index,
            name: at.field("name")?.text()?,
            internal_id: text("internalId")?,
            start_node,
            replaces: text("replace")?,
            replaced_by: text("replaceBy")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const WARRIOR: &str = r##"{"ascendancies":{"#0":{"name":"None"},"#1":{"internalId":"Warrior1","name":"Titan","replaceBy":"Ascended Titan","startNodeId":4},"#2":{"name":"Ascended Titan","replace":"Titan","startNodeId":4}},"base_dex":7,"base_int":8,"base_str":15,"integerId":6,"name":"Warrior","startNodeId":1}"##;

    fn read_all(text: &str) -> Result<Box<[Class]>, Problem> {
        Class::read_all(&At::root(&canon::decode(text.as_bytes()).unwrap()))
    }

    #[test]
    fn read_all_gives_classes_in_key_order_with_their_ascendancies() {
        let other = WARRIOR.replace(r#""integerId":6"#, r#""integerId":2"#);
        let classes = read_all(&format!(
            r##"{{"classes":{{"#2":{other},"#6":{WARRIOR}}}}}"##
        ));
        let ids: Vec<u32> = classes.unwrap().iter().map(|class| class.id).collect();
        assert_eq!(ids, [2, 6]);
        let [warrior] = &*read_all(&format!(r#"{{"classes":[{WARRIOR}]}}"#)).unwrap() else {
            panic!("one class");
        };
        let base = Attributes {
            strength: 15,
            dexterity: 7,
            intelligence: 8,
        };
        let titan =
            |index, name: &str, start_node, replaces: Option<&str>, replaced_by: Option<&str>| {
                Ascendancy {
                    index,
                    name: name.into(),
                    internal_id: (index == 1).then(|| "Warrior1".into()),
                    start_node,
                    replaces: replaces.map(Box::from),
                    replaced_by: replaced_by.map(Box::from),
                }
            };
        let want = Class {
            id: 6,
            name: "Warrior".into(),
            start_node: NodeId::new(1),
            base,
            ascendancies: Box::new([
                titan(0, "None", None, None, None),
                titan(
                    1,
                    "Titan",
                    Some(NodeId::new(4)),
                    None,
                    Some("Ascended Titan"),
                ),
                titan(
                    2,
                    "Ascended Titan",
                    Some(NodeId::new(4)),
                    Some("Titan"),
                    None,
                ),
            ]),
        };
        assert_eq!(*warrior, want);
    }

    #[test]
    fn read_default_class_gives_the_dex_class_id_when_a_class_has_it() {
        let classes = read_all(&format!(r#"{{"classes":[{WARRIOR}]}}"#)).unwrap();
        let read = |tree: &str| {
            read_default_class(
                &At::root(&canon::decode(tree.as_bytes()).unwrap()),
                &classes,
            )
            .map_err(|Problem { path, problem }| format!("{path} {problem}"))
        };
        assert_eq!(
            read(r#"{"constants":{"classes":{"DexClass":6,"StrClass":2}}}"#),
            Ok(6)
        );
        assert_eq!(
            read(r#"{"constants":{"classes":{"DexClass":2,"StrClass":6}}}"#),
            Err("/constants/classes/DexClass unknown class".to_owned())
        );
        assert_eq!(
            read(r#"{"constants":{"classes":{"StrClass":6}}}"#),
            Err("/constants/classes/DexClass missing field".to_owned())
        );
    }

    #[test]
    fn read_all_class_that_breaks_its_shape_is_a_problem_at_its_path() {
        let cases = [
            (
                WARRIOR.replace(r#""base_str":15,"#, ""),
                "/classes/#1/base_str missing field",
            ),
            (
                WARRIOR.replace("#0", "x"),
                "/classes/#1/ascendancies/x wrong value type",
            ),
            (
                WARRIOR.replace(r#""startNodeId":4"#, r#""startNodeId":"4""#),
                "/classes/#1/ascendancies/#1/startNodeId wrong value type",
            ),
        ];
        for (class, want) in cases {
            let Problem { path, problem } =
                read_all(&format!(r#"{{"classes":[{class}]}}"#)).unwrap_err();
            assert_eq!(format!("{path} {problem}"), want, "{class}");
        }
    }
}
