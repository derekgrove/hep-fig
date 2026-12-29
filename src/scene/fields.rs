//! Reading the fields that scene layers and the archetypes have in common, on top of [`crate::json`].

use std::fmt::Arguments;
use std::ops::RangeInclusive;

use serde_json::Value;

use crate::json::Fields;
use crate::plots::{resolve_color, LineStyle, Theme};
use crate::render::Color;

use super::spec::YAxisRef;

/// The range of opacities and other fractions.
pub(super) const UNIT: RangeInclusive<f64> = 0.0..=1.0;

/// Lower and upper errors of a list of values.
pub(super) type ErrorPair = (Vec<f64>, Vec<f64>);

/// The number in `v`, or else `default`, moved into `range`.
pub(super) fn clamped(v: Option<&Value>, default: f64, range: RangeInclusive<f64>) -> f64 {
    let x = v.and_then(Value::as_f64).unwrap_or(default);
    x.clamp(*range.start(), *range.end())
}

/// The colour that `v` names. `"none"`, `"transparent"` and unknown names are no colour.
pub(super) fn named_color(v: Option<&Value>, theme: Theme) -> Option<Color> {
    resolve_color(v?.as_str()?, Some(theme))
}

/// `[a, b]` with two numbers.
pub(super) fn number_pair(v: Option<&Value>) -> Option<(f64, f64)> {
    let v = v?;
    Some((v.get(0)?.as_f64()?, v.get(1)?.as_f64()?))
}

/// The numbers in `list`, NaN where it has `null`; `not_a_number` makes the message for any other entry.
pub(super) fn numbers_or_gaps(
    list: &[Value],
    not_a_number: impl Fn(usize) -> String,
) -> Result<Vec<f64>, String> {
    let mut out = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        out.push(match item {
            Value::Null => f64::NAN,
            _ => item.as_f64().ok_or_else(|| not_a_number(i))?,
        });
    }
    Ok(out)
}

/// A list of numbers with `null` for gaps (NaN). Error messages call it `name`.
pub(super) fn number_list(v: &Value, name: Arguments) -> Result<Vec<f64>, String> {
    let list = v
        .as_array()
        .ok_or_else(|| format!("\"{name}\" must be an array of numbers"))?;
    numbers_or_gaps(list, |i| format!("\"{name}\"[{i}] is not a number"))
}

/// The middle of every bin.
pub(super) fn bin_centers(edges: &[f64]) -> Vec<f64> {
    edges.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect()
}

/// More ways to read a field; `owner` is what error messages call the object that has it.
pub(super) trait SceneFields: Fields {
    /// The field at `key`, unless it is `null`.
    fn given(&self, key: &str) -> Option<&Value> {
        self.field(key).filter(|v| !v.is_null())
    }

    /// See [`clamped`].
    fn number(&self, key: &str, default: f64, range: RangeInclusive<f64>) -> f64 {
        clamped(self.field(key), default, range)
    }

    fn positive_at(&self, key: &str) -> Option<f64> {
        self.f64_at(key).filter(|&x| x > 0.0)
    }

    fn count_at(&self, key: &str) -> Option<usize> {
        Some(self.field(key)?.as_u64()? as usize)
    }

    /// The text at `key`, unless it is empty.
    fn text_at(&self, key: &str) -> Option<String> {
        self.str_at(key).filter(|s| !s.is_empty()).map(String::from)
    }

    /// The texts in the list at `key`; one text can stand for a list of one.
    fn texts_at(&self, key: &str) -> Vec<String> {
        match self.array_at(key) {
            Some(list) => list
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            None => self.text_at(key).into_iter().collect(),
        }
    }

    fn line_style(&self, key: &str, default: LineStyle) -> LineStyle {
        LineStyle::parse(self.str_at(key), default)
    }

    /// The hatch pattern at `key`, unless it is blank or `"none"`.
    fn hatch_at(&self, key: &str) -> Option<String> {
        let pattern = self.str_at(key)?.trim();
        (!pattern.is_empty() && !pattern.eq_ignore_ascii_case("none")).then(|| pattern.to_string())
    }

    /// The vertical axis that the field `axis` names.
    fn y_axis_ref(&self) -> YAxisRef {
        match self.word_at("axis").as_deref() {
            Some("y2" | "right" | "secondary") => YAxisRef::Y2,
            _ => YAxisRef::Y1,
        }
    }

    /// See [`number_list`].
    fn numbers(&self, owner: &str, key: &str) -> Result<Option<Vec<f64>>, String> {
        self.given(key)
            .map(|v| number_list(v, format_args!("{owner}.{key}")))
            .transpose()
    }

    /// Errors given as one symmetric list, as a lower and an upper one, or as a mix: a side that is missing takes
    /// the symmetric errors, or else those of the other side.
    fn error_pair(
        &self,
        owner: &str,
        [both, lower, upper]: [&str; 3],
    ) -> Result<Option<ErrorPair>, String> {
        let lower = self.numbers(owner, lower)?;
        let upper = self.numbers(owner, upper)?;
        let both = self.numbers(owner, both)?;
        Ok(match (lower, upper) {
            (Some(lo), Some(hi)) => Some((lo, hi)),
            (Some(lo), None) => Some((lo.clone(), both.unwrap_or(lo))),
            (None, Some(hi)) => Some((both.unwrap_or_else(|| hi.clone()), hi)),
            (None, None) => both.map(|e| (e.clone(), e)),
        })
    }
}

impl<T: Fields + ?Sized> SceneFields for T {}
