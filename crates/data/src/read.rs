//! Reading typed values out of a canon record, keeping the typed path of any problem.

use tc_core::canon::{CanonKey, CanonValue, IntKey, TypedPath};
use tc_core::model::{FnRef, Modifier, Tag};

use crate::error::RecordProblem;

/// A problem in a record, before its file and record number are known.
#[derive(Debug)]
pub(crate) struct Problem {
    pub(crate) path: TypedPath,
    pub(crate) problem: RecordProblem,
}

/// A value of a record and its path.
pub(crate) struct At<'a> {
    value: &'a CanonValue,
    path: TypedPath,
}

impl<'a> At<'a> {
    /// The whole record.
    pub(crate) fn root(value: &'a CanonValue) -> Self {
        Self {
            value,
            path: TypedPath::default(),
        }
    }

    /// The value here.
    pub(crate) fn value(&self) -> &'a CanonValue {
        self.value
    }

    pub(crate) fn fail<T>(&self, problem: RecordProblem) -> Result<T, Problem> {
        Err(Problem {
            path: self.path.clone(),
            problem,
        })
    }

    fn child(&self, key: &CanonKey, value: &'a CanonValue) -> Self {
        Self {
            value,
            path: self.path.join(key),
        }
    }

    /// The field `name` of this table; an error if it is absent.
    pub(crate) fn field(&self, name: &str) -> Result<Self, Problem> {
        let key = CanonKey::Str(name.to_owned());
        match self.opt_field(name)? {
            Some(field) => Ok(field),
            None => Err(Problem {
                path: self.path.join(&key),
                problem: RecordProblem::MissingField,
            }),
        }
    }

    /// The field `name` of this table, if present.
    pub(crate) fn opt_field(&self, name: &str) -> Result<Option<Self>, Problem> {
        match self.value {
            CanonValue::Object(entries) => {
                let key = CanonKey::Str(name.to_owned());
                Ok(entries.get(&key).map(|value| self.child(&key, value)))
            }
            CanonValue::Empty => Ok(None),
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// Fails with [`RecordProblem::UnexpectedField`] at the first field of this table that no
    /// list of `known` names.
    pub(crate) fn only_fields(&self, known: &[&[&str]]) -> Result<(), Problem> {
        for (key, field) in self.entries()? {
            let listed = match key {
                CanonKey::Str(name) => known.iter().any(|names| names.contains(&name.as_str())),
                CanonKey::Int(_) => false,
            };
            if !listed {
                return field.fail(RecordProblem::UnexpectedField);
            }
        }
        Ok(())
    }

    /// A function marker, as a [`FnRef`].
    pub(crate) fn function(&self) -> Result<FnRef, Problem> {
        match self.value {
            CanonValue::Function { site, key } => Ok(FnRef {
                site: site.as_str().into(),
                key: key.as_str().into(),
            }),
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    pub(crate) fn bool(&self) -> Result<bool, Problem> {
        match self.value {
            CanonValue::Bool(flag) => Ok(*flag),
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    pub(crate) fn str(&self) -> Result<&'a str, Problem> {
        match self.value {
            CanonValue::Str(text) => Ok(text),
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// A number that is an integer in `u32` range.
    pub(crate) fn u32(&self) -> Result<u32, Problem> {
        match self.value {
            CanonValue::Number(n)
                if n.fract() == 0.0 && n.is_sign_positive() && *n <= f64::from(u32::MAX) =>
            {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "n is an integer in [0, u32::MAX], checked above, so the cast is exact"
                )]
                Ok(*n as u32)
            }
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// A finite number.
    pub(crate) fn f64(&self) -> Result<f64, Problem> {
        match self.value {
            CanonValue::Number(n) if n.is_finite() => Ok(*n),
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// A number.
    pub(crate) fn number(&self) -> Result<f64, Problem> {
        match self.value {
            CanonValue::Number(n) => Ok(*n),
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// A number that is an integer in `i32` range.
    pub(crate) fn i32(&self) -> Result<i32, Problem> {
        match self.value {
            CanonValue::Number(n)
                if n.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(n) =>
            {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "n is an integer in i32's range, checked above, so the cast is exact"
                )]
                Ok(*n as i32)
            }
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// Flag bits: an integer in `[0, 2^53]`, the integers a Lua number holds exactly.
    pub(crate) fn bits(&self) -> Result<u64, Problem> {
        const MAX: f64 = 9_007_199_254_740_992.0;
        match self.value {
            CanonValue::Number(n) if n.fract() == 0.0 && n.is_sign_positive() && *n <= MAX =>
            {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "n is an integer in [0, 2^53], checked above, so the cast is exact"
                )]
                Ok(*n as u64)
            }
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// A mod tag table.
    pub(crate) fn tag(&self) -> Result<Tag, Problem> {
        Tag::try_from(self.value).or_else(|err| self.fail(RecordProblem::Mod(err)))
    }

    /// The items of a sequence, in order; the empty table is the empty sequence.
    pub(crate) fn items(&self) -> Result<Vec<Self>, Problem> {
        match self.value {
            CanonValue::Array(items) => Ok((1_i64..)
                .zip(items)
                .map(|(index, item)| match IntKey::try_from(index) {
                    Ok(key) => self.child(&CanonKey::Int(key), item),
                    Err(_) => Self::root(item),
                })
                .collect()),
            CanonValue::Empty => Ok(Vec::new()),
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// The entries of a table that is not a sequence, in key order; the empty table has none.
    pub(crate) fn entries(&self) -> Result<Vec<(&'a CanonKey, Self)>, Problem> {
        match self.value {
            CanonValue::Object(entries) => Ok(entries
                .iter()
                .map(|(key, value)| (key, self.child(key, value)))
                .collect()),
            CanonValue::Empty => Ok(Vec::new()),
            _ => self.fail(RecordProblem::WrongType),
        }
    }

    /// The values of any table, in key order.
    pub(crate) fn values(&self) -> Result<Vec<Self>, Problem> {
        match self.entries() {
            Ok(entries) => Ok(entries.into_iter().map(|(_, value)| value).collect()),
            Err(_) => self.items(),
        }
    }

    /// The items of a sequence, each read by `read`.
    pub(crate) fn list<T>(
        &self,
        read: impl Fn(&Self) -> Result<T, Problem>,
    ) -> Result<Box<[T]>, Problem> {
        self.items()?.iter().map(read).collect()
    }

    pub(crate) fn modifier(&self) -> Result<Modifier, Problem> {
        Modifier::try_from(self.value).or_else(|err| self.fail(RecordProblem::Mod(err)))
    }

    pub(crate) fn text(&self) -> Result<Box<str>, Problem> {
        self.str().map(Box::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u32_accepts_integers_in_range_only() {
        let read = |n: f64| At::root(&CanonValue::Number(n)).u32().ok();
        assert_eq!(read(0.0), Some(0));
        assert_eq!(read(4_294_967_295.0), Some(u32::MAX));
        for n in [4_294_967_296.0, -1.0, -0.0, 0.5, f64::NAN, f64::INFINITY] {
            assert_eq!(read(n), None, "{n}");
        }
        assert!(At::root(&CanonValue::Str("1".into())).u32().is_err());
    }

    #[test]
    fn i32_accepts_integers_in_range_only() {
        let read = |n: f64| At::root(&CanonValue::Number(n)).i32().ok();
        assert_eq!(read(-2_147_483_648.0), Some(i32::MIN));
        assert_eq!(read(2_147_483_647.0), Some(i32::MAX));
        assert_eq!(read(-0.0), Some(0));
        for n in [
            2_147_483_648.0,
            -2_147_483_649.0,
            0.5,
            f64::NAN,
            f64::INFINITY,
        ] {
            assert_eq!(read(n), None, "{n}");
        }
    }

    #[test]
    fn f64_accepts_finite_numbers_only() {
        let read = |n: f64| At::root(&CanonValue::Number(n)).f64().ok();
        assert_eq!(read(-1.5), Some(-1.5));
        for n in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(read(n), None, "{n}");
        }
    }
}
