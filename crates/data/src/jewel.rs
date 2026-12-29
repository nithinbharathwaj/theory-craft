//! Jewel radii: PoB's `data.jewelRadius` for the tree version and the radius upgrades of
//! non-unique Time-Lost jewels.

// Behaviour reference: src/Modules/Data.lua data.setJewelRadiiGlobally, data.jewelRadii,
// data.nonUniqueTimeLostJewelRadiusUpgrades, data.resolveTimeLostRadiusIndex (lines 650-732)
// @ 868135ae

use tc_core::canon::CanonKey;

use crate::error::RecordProblem;
use crate::read::{At, Problem};

/// A radius's index in [`JewelRadii`], PoB's `jewelRadiusIndex`: 1 for the first radius.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RadiusIndex(u32);

impl RadiusIndex {
    /// The radius PoB numbers `index`.
    #[must_use]
    pub const fn new(index: u32) -> Self {
        Self(index)
    }

    /// PoB's index.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// A jewel radius, an entry of PoB's `data.jewelRadius`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct JewelRadius {
    /// The label a jewel's `Radius:` line names it by, such as `Small` or `Variable`.
    pub label: Box<str>,
    /// The inner edge, before the tree's jewel distance multiplier.
    pub inner: f64,
    /// The outer edge, before the tree's jewel distance multiplier.
    pub outer: f64,
    /// Whether only an upgraded jewel uses the radius, PoB's `increased`.
    pub increased: bool,
}

/// The radius upgrades of one `% increased radius` tier: the base index each upgrades to.
#[derive(Clone, Debug, PartialEq)]
struct Upgrade {
    percent: f64,
    to: Box<[(RadiusIndex, RadiusIndex)]>,
}

/// The tree version's jewel radii, in PoB's index order, and the radius upgrades of non-unique
/// Time-Lost jewels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JewelRadii {
    radii: Box<[JewelRadius]>,
    upgrades: Box<[Upgrade]>,
}

impl JewelRadii {
    /// Reads `jewelRadius` and `nonUniqueTimeLostJewelRadiusUpgrades` from the constants record.
    pub(crate) fn read(constants: &At<'_>) -> Result<Self, Problem> {
        let radii = constants.field("jewelRadius")?.list(|at| {
            at.only_fields(&[
                &["inner", "outer", "label", "col"],
                &["innerSquared", "outerSquared", "increased"],
            ])?;
            Ok(JewelRadius {
                label: at.field("label")?.text()?,
                inner: at.field("inner")?.f64()?,
                outer: at.field("outer")?.f64()?,
                increased: at
                    .opt_field("increased")?
                    .map_or(Ok(false), |at| at.bool())?,
            })
        })?;
        let upgrades = constants
            .field("nonUniqueTimeLostJewelRadiusUpgrades")?
            .entries()?
            .into_iter()
            .map(|(key, at)| {
                let percent = match key {
                    CanonKey::Int(percent) => i32::try_from(percent.get()).map(f64::from),
                    CanonKey::Str(_) => return at.fail(RecordProblem::WrongType),
                };
                let Ok(percent) = percent else {
                    return at.fail(RecordProblem::WrongType);
                };
                let to = (1..)
                    .zip(at.items()?)
                    .map(|(base, to)| Ok((RadiusIndex(base), RadiusIndex(to.u32()?))))
                    .collect::<Result<_, Problem>>()?;
                Ok(Upgrade { percent, to })
            })
            .collect::<Result<_, Problem>>()?;
        Ok(Self { radii, upgrades })
    }

    /// Every radius, in index order.
    #[must_use]
    pub fn radii(&self) -> &[JewelRadius] {
        &self.radii
    }

    /// The radius of index `index`.
    #[must_use]
    pub fn get(&self, index: RadiusIndex) -> Option<&JewelRadius> {
        let at = usize::try_from(index.0.checked_sub(1)?).ok()?;
        self.radii.get(at)
    }

    /// The index a jewel's `Radius:` label picks, the first radius named exactly `label`.
    #[must_use]
    pub fn by_label(&self, label: &str) -> Option<RadiusIndex> {
        (1..)
            .zip(&self.radii)
            .find(|(_, radius)| &*radius.label == label)
            .map(|(index, _)| RadiusIndex(index))
    }

    /// The radius a non-unique Time-Lost jewel of radius `base` uses with `percent`% increased
    /// radius: the upgrade of the largest tier at or below `percent` that upgrades `base`, or
    /// `base` when none does.
    #[must_use]
    pub fn time_lost(&self, base: RadiusIndex, percent: f64) -> RadiusIndex {
        if percent <= 0.0 {
            return base;
        }
        self.upgrades
            .iter()
            .filter(|tier| tier.percent <= percent)
            .filter_map(|tier| {
                let to = tier.to.iter().find(|(from, _)| *from == base)?;
                Some((tier.percent, to.1))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(base, |(_, to)| to)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    const RADII: &str = r##"{"jewelRadius":[{"col":"a","inner":0,"innerSquared":0,"label":"Small","outer":1000,"outerSquared":705600},{"col":"b","inner":650,"innerSquared":298116,"label":"Variable","outer":950,"outerSquared":636804},{"col":"c","increased":true,"inner":0,"innerSquared":0,"label":"Increased Small","outer":1400,"outerSquared":1382976}],"nonUniqueTimeLostJewelRadiusUpgrades":{"#20":[2],"#40":[3,1]}}"##;

    fn radii(text: &str) -> Result<JewelRadii, Problem> {
        let constants = canon::decode(text.as_bytes()).unwrap();
        JewelRadii::read(&At::root(&constants))
    }

    #[test]
    fn read_keeps_index_order_labels_edges_and_increased() {
        let radii = radii(RADII).unwrap();
        let got: Vec<_> = radii
            .radii()
            .iter()
            .map(|r| (&*r.label, r.inner, r.outer, r.increased))
            .collect();
        assert_eq!(
            got,
            [
                ("Small", 0.0, 1000.0, false),
                ("Variable", 650.0, 950.0, false),
                ("Increased Small", 0.0, 1400.0, true),
            ]
        );
        assert_eq!(radii.get(RadiusIndex::new(2)).unwrap().inner, 650.0);
        assert_eq!(radii.get(RadiusIndex::new(0)), None);
        assert_eq!(radii.get(RadiusIndex::new(4)), None);
    }

    #[test]
    fn by_label_takes_the_first_radius_with_exactly_that_label() {
        let radii = radii(RADII).unwrap();
        assert_eq!(radii.by_label("Small"), Some(RadiusIndex::new(1)));
        assert_eq!(radii.by_label("Increased Small"), Some(RadiusIndex::new(3)));
        assert_eq!(radii.by_label("Small "), None);
        assert_eq!(radii.by_label("Smal"), None);
        assert_eq!(radii.by_label("small"), None);
    }

    #[test]
    fn time_lost_takes_the_largest_tier_at_or_below_the_percent_that_upgrades_the_base() {
        let radii = radii(RADII).unwrap();
        let [one, two, three] = [1, 2, 3].map(RadiusIndex::new);
        assert_eq!(radii.time_lost(one, 0.0), one);
        assert_eq!(radii.time_lost(one, -50.0), one);
        assert_eq!(radii.time_lost(one, 39.0), two);
        assert_eq!(radii.time_lost(one, 40.0), three);
        assert_eq!(radii.time_lost(two, 100.0), one);
        assert_eq!(radii.time_lost(three, 100.0), three);
    }

    #[test]
    fn read_rejects_an_unknown_radius_field_and_a_string_tier() {
        let extra = RADII.replace(r#""col":"a","#, r#""col":"a","x":1,"#);
        let err = radii(&extra).unwrap_err();
        assert!(
            matches!(err.problem, RecordProblem::UnexpectedField),
            "{err:?}"
        );
        let named = RADII.replace(r##""#20""##, r#""twenty""#);
        let err = radii(&named).unwrap_err();
        assert!(matches!(err.problem, RecordProblem::WrongType), "{err:?}");
    }
}
