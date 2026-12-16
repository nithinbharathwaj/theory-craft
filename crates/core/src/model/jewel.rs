//! The value of a `JewelFunc` mod: the radius jewel function `parseMod` answers with, named by
//! its `jewelFuncList` entry and what PoB passed it, so the tree pass can implement it.

// Behaviour reference: Modules/ModParser.lua parseMod (the jewelFuncList loop and lookup,
// lines 6682-6691) and the jewelFuncList entries (lines 7448-7471) @ 868135ae

use std::collections::BTreeMap;

use crate::canon::{CanonKey, CanonValue};

/// How many arguments PoB passes a `jewelFuncList` function: `cap1` to `cap5`.
pub const JEWEL_FUNC_ARGS: usize = 5;

/// The `type` of a `jewelFuncList` entry: which nodes its function reads and changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JewelFuncKind {
    /// `Other`: the nodes in the jewel's radius.
    Other,
    /// `Self`: the jewel itself, from the allocated nodes in its radius.
    Itself,
    /// `SelfUnalloc`: the jewel itself, from the unallocated nodes in its radius.
    ItselfUnallocated,
    /// `Threshold`: the jewel itself, once the attributes in its radius reach a threshold.
    Threshold,
}

impl JewelFuncKind {
    /// The kind PoB names `text`, or `None` for a name it does not use.
    #[must_use]
    pub fn from_pob(text: &str) -> Option<Self> {
        Some(match text {
            "Other" => Self::Other,
            "Self" => Self::Itself,
            "SelfUnalloc" => Self::ItselfUnallocated,
            "Threshold" => Self::Threshold,
            _ => return None,
        })
    }

    /// PoB's name of the kind.
    #[must_use]
    pub fn as_pob(self) -> &'static str {
        match self {
            Self::Other => "Other",
            Self::Itself => "Self",
            Self::ItselfUnallocated => "SelfUnalloc",
            Self::Threshold => "Threshold",
        }
    }
}

/// How `parseMod` reached the function.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JewelFuncStage {
    /// The lowered line is the entry's key: the value is the entry's own function, not called.
    Entry,
    /// A pattern of the entry matched with a capture: the value is what the entry's function
    /// returned when PoB called it with `captures`, `cap1` to `cap5` of the lowered line, `None`
    /// standing for the `nil` past the pattern's captures.
    Called {
        /// The five arguments PoB passed.
        captures: [Option<Box<str>>; JEWEL_FUNC_ARGS],
    },
}

/// A `JewelFunc` mod's value: PoB's `{ func = <closure>, type = <kind> }`, with the closure
/// named by what made it.
///
/// It encodes to canon as that table, `func` a `$fn` marker at `site` keyed
/// `parser:jewelFuncList/<entry>/func` (with `()` appended for [`JewelFuncStage::Called`]); the
/// stage and captures are not in the encoding, so canon never decodes back to this type
/// (crosscheck §9.3 compares the marker by site).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JewelFunc {
    /// The entry's `type`.
    pub kind: JewelFuncKind,
    /// How the function was reached, with the captures PoB passed.
    pub stage: JewelFuncStage,
    /// The entry's key, a lowered pattern or line.
    pub entry: Box<str>,
    /// Where PoB defines the closure, `<file relative to PoB src/>:<linedefined>`.
    pub site: Box<str>,
}

impl JewelFunc {
    /// The canon table PoB holds as the mod's value.
    pub(crate) fn encode(&self) -> CanonValue {
        let entry = self.entry.replace('~', "~0").replace('/', "~1");
        let call = match self.stage {
            JewelFuncStage::Entry => "",
            JewelFuncStage::Called { .. } => "()",
        };
        let func = CanonValue::Function {
            site: self.site.as_ref().to_owned(),
            key: format!("parser:jewelFuncList/{entry}/func{call}"),
        };
        let kind = CanonValue::Str(self.kind.as_pob().to_owned());
        let field = |name: &str| CanonKey::Str(name.to_owned());
        CanonValue::Object(BTreeMap::from([
            (field("func"), func),
            (field("type"), kind),
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canon;

    fn encoded(stage: JewelFuncStage) -> String {
        let jewel = JewelFunc {
            kind: JewelFuncKind::ItselfUnallocated,
            stage,
            entry: "(%d+) a/b~c".into(),
            site: "Modules/ModParser.lua:7456".into(),
        };
        canon::encode(&jewel.encode())
    }

    #[test]
    fn jewel_func_kind_round_trips_every_pob_name() {
        for name in ["Other", "Self", "SelfUnalloc", "Threshold"] {
            assert_eq!(JewelFuncKind::from_pob(name).unwrap().as_pob(), name);
        }
        assert_eq!(JewelFuncKind::from_pob("self"), None);
    }

    #[test]
    fn jewel_func_encodes_as_pob_table_with_escaped_entry_key() {
        let site = r#""$fn":"Modules/ModParser.lua:7456""#;
        assert_eq!(
            encoded(JewelFuncStage::Entry),
            format!(
                r#"{{"func":{{{site},"key":"parser:jewelFuncList/(%d+) a~1b~0c/func"}},"type":"SelfUnalloc"}}"#
            )
        );
        let captures = [Some("20".into()), None, None, None, None];
        assert_eq!(
            encoded(JewelFuncStage::Called { captures }),
            format!(
                r#"{{"func":{{{site},"key":"parser:jewelFuncList/(%d+) a~1b~0c/func()"}},"type":"SelfUnalloc"}}"#
            )
        );
    }
}
