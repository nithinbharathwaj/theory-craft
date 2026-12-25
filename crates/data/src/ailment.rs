//! PoB's ailment tables: which ailments there are, what each scales from, and the bounds of the
//! ailments that deal no damage.

// Behaviour reference: src/Modules/Data.lua data.ailmentTypeList, data.nonDamagingAilment,
// data.buildupTypes, data.defaultAilmentDamageTypes (lines 420-489) @ 868135ae.

use tc_core::calc::damage::DamageType;
use tc_core::canon::CanonKey;

use crate::error::RecordProblem;
use crate::read::{At, Problem};

/// PoB's ailment tables, read from the constants.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct AilmentTables {
    /// Every ailment, PoB's `ailmentTypeList`, in its order.
    pub types: Box<[Box<str>]>,
    /// The elemental ailments, PoB's `elementalAilmentTypeList`, in its order.
    pub elemental: Box<[Box<str>]>,
    /// The other ailments, PoB's `nonElementalAilmentTypeList`, in its order.
    pub non_elemental: Box<[Box<str>]>,
    /// PoB's `nonDamagingAilment`, ascending by name.
    pub non_damaging: Box<[NonDamagingAilment]>,
    /// What each buildup scales from, PoB's `buildupTypes`, ascending by name.
    pub buildup: Box<[AilmentSource]>,
    /// What each ailment scales from by default, PoB's `defaultAilmentDamageTypes`, ascending
    /// by name.
    pub default_damage: Box<[AilmentSource]>,
}

/// An ailment that deals no damage, PoB's `data.nonDamagingAilment[name]`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct NonDamagingAilment {
    /// The ailment, such as `Chill`.
    pub name: Box<str>,
    /// The damage type that inflicts it, PoB's `associatedType`.
    pub associated_type: DamageType,
    /// PoB's `alt`.
    pub alt: bool,
    /// The effect the config assumes, if any.
    pub default: Option<f64>,
    /// The lowest effect.
    pub min: f64,
    /// The highest effect.
    pub max: f64,
    /// The decimal places PoB rounds the effect to.
    pub precision: u32,
    /// The base duration, in seconds.
    pub duration: f64,
}

/// What an ailment or buildup scales from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AilmentSource {
    /// The ailment or buildup, such as `Ignite` or `HeavyStun`.
    pub name: Box<str>,
    /// The damage types it scales from, in PoB's `dmgTypeList` order.
    pub scales_from: Box<[DamageType]>,
    /// The type of damage a damaging ailment deals, PoB's `DamageType`.
    pub damage_type: Option<DamageType>,
}

impl AilmentTables {
    /// The ailment named `name` of [`non_damaging`](Self::non_damaging).
    #[must_use]
    pub fn non_damaging(&self, name: &str) -> Option<&NonDamagingAilment> {
        find(&self.non_damaging, name, |a| &a.name)
    }

    /// What the buildup `name` scales from.
    #[must_use]
    pub fn buildup(&self, name: &str) -> Option<&AilmentSource> {
        find(&self.buildup, name, |a| &a.name)
    }

    /// What the ailment `name` scales from by default.
    #[must_use]
    pub fn default_damage(&self, name: &str) -> Option<&AilmentSource> {
        find(&self.default_damage, name, |a| &a.name)
    }

    /// Reads the tables from the constants record.
    pub(crate) fn read(constants: &At<'_>) -> Result<Self, Problem> {
        let names = |field: &str| constants.field(field)?.list(At::text);
        Ok(Self {
            types: names("ailmentTypeList")?,
            elemental: names("elementalAilmentTypeList")?,
            non_elemental: names("nonElementalAilmentTypeList")?,
            non_damaging: by_name(&constants.field("nonDamagingAilment")?, |name, at| {
                at.only_fields(&[&[
                    "associatedType",
                    "alt",
                    "default",
                    "min",
                    "max",
                    "precision",
                    "duration",
                ]])?;
                Ok(NonDamagingAilment {
                    name,
                    associated_type: damage_type(&at.field("associatedType")?)?,
                    alt: at.field("alt")?.bool()?,
                    default: at.opt_field("default")?.map(|d| d.f64()).transpose()?,
                    min: at.field("min")?.f64()?,
                    max: at.field("max")?.f64()?,
                    precision: at.field("precision")?.u32()?,
                    duration: at.field("duration")?.f64()?,
                })
            })?,
            buildup: by_name(&constants.field("buildupTypes")?, AilmentSource::read)?,
            default_damage: by_name(
                &constants.field("defaultAilmentDamageTypes")?,
                AilmentSource::read,
            )?,
        })
    }
}

impl AilmentSource {
    fn read(name: Box<str>, at: &At<'_>) -> Result<Self, Problem> {
        at.only_fields(&[&["ScalesFrom", "DamageType"]])?;
        let mut scales_from = Vec::new();
        for (key, flag) in at.field("ScalesFrom")?.entries()? {
            let kind = match key {
                CanonKey::Str(name) => parse_damage_type(name),
                CanonKey::Int(_) => None,
            };
            match (kind, flag.bool()?) {
                (Some(kind), true) => scales_from.push(kind),
                _ => return flag.fail(RecordProblem::WrongType),
            }
        }
        scales_from.sort_unstable();
        Ok(Self {
            name,
            scales_from: scales_from.into_boxed_slice(),
            damage_type: at
                .opt_field("DamageType")?
                .map(|t| damage_type(&t))
                .transpose()?,
        })
    }
}

/// Each entry of the table at `at`, keyed by name, read by `read`, ascending by name.
fn by_name<T>(
    at: &At<'_>,
    read: impl Fn(Box<str>, &At<'_>) -> Result<T, Problem>,
) -> Result<Box<[T]>, Problem> {
    at.entries()?
        .into_iter()
        .map(|(key, entry)| match key {
            CanonKey::Str(name) => read(name.as_str().into(), &entry),
            CanonKey::Int(_) => entry.fail(RecordProblem::WrongType),
        })
        .collect()
}

fn find<'t, T>(items: &'t [T], name: &str, key: impl Fn(&T) -> &str) -> Option<&'t T> {
    let index = items.binary_search_by(|item| key(item).cmp(name)).ok()?;
    items.get(index)
}

fn parse_damage_type(name: &str) -> Option<DamageType> {
    DamageType::ALL.into_iter().find(|kind| kind.name() == name)
}

fn damage_type(at: &At<'_>) -> Result<DamageType, Problem> {
    parse_damage_type(at.str()?).map_or_else(|| at.fail(RecordProblem::WrongType), Ok)
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const TABLES: &str = concat!(
        r#"{"ailmentTypeList":["Bleed","Ignite"],"elementalAilmentTypeList":["Ignite"],"#,
        r#""nonElementalAilmentTypeList":["Bleed"],"#,
        r#""nonDamagingAilment":{"Shock":{"alt":false,"associatedType":"Lightning","default":20,"duration":8,"max":100,"min":20,"precision":0},"#,
        r#""Freeze":{"alt":false,"associatedType":"Cold","duration":4,"max":3,"min":0.3,"precision":2}},"#,
        r#""buildupTypes":{"Pin":{"ScalesFrom":{"$t":"empty"}},"HeavyStun":{"ScalesFrom":{"Chaos":true,"Physical":true}}},"#,
        r#""defaultAilmentDamageTypes":{"Ignite":{"DamageType":"Fire","ScalesFrom":{"Fire":true}}}}"#,
    );

    fn read(text: &str) -> Result<AilmentTables, Problem> {
        AilmentTables::read(&At::root(&canon::decode(text.as_bytes()).unwrap()))
    }

    #[test]
    fn read_types_each_table_and_looks_entries_up_by_name() {
        let tables = read(TABLES).unwrap();
        assert_eq!(&*tables.types, ["Bleed".into(), "Ignite".into()]);
        assert_eq!(&*tables.elemental, ["Ignite".into()]);
        assert_eq!(&*tables.non_elemental, ["Bleed".into()]);
        let freeze = tables.non_damaging("Freeze").unwrap();
        assert_eq!(
            (
                freeze.associated_type,
                freeze.default,
                freeze.min,
                freeze.precision
            ),
            (DamageType::Cold, None, 0.3, 2)
        );
        assert_eq!(tables.non_damaging("Shock").unwrap().default, Some(20.0));
        let stun = tables.buildup("HeavyStun").unwrap();
        assert_eq!(
            &*stun.scales_from,
            [DamageType::Physical, DamageType::Chaos]
        );
        assert!(tables.buildup("Pin").unwrap().scales_from.is_empty());
        let ignite = tables.default_damage("Ignite").unwrap();
        assert_eq!(
            (&*ignite.scales_from, ignite.damage_type),
            (&[DamageType::Fire][..], Some(DamageType::Fire))
        );
        assert_eq!(tables.default_damage("Chill"), None);
    }

    #[test]
    fn read_unknown_or_unset_damage_type_is_an_error() {
        for (from, to) in [
            (r#""Fire":true"#, r#""Holy":true"#),
            (r#""Fire":true"#, r#""Fire":false"#),
            ("\"Cold\"", "\"Ice\""),
        ] {
            let err = read(&TABLES.replacen(from, to, 1)).unwrap_err();
            assert!(
                matches!(err.problem, RecordProblem::WrongType),
                "{to}: {err:?}"
            );
        }
    }
}
