//! Shared JSON field parsers for scene layers and archetypes built on [`crate::json`].

use std::fmt::Arguments;
use std::ops::RangeInclusive;

use serde_json::Value;

use crate::json::Fields;
use crate::plots::{resolve_color, LineStyle, Theme};
use crate::render::Color;

use super::spec::YAxisRef;

/// Normalized `[0.0, 1.0]` range for opacities and fractional positions.
pub(super) const UNIT: RangeInclusive<f64> = 0.0..=1.0;

/// Lower and upper error arrays `(err_lo, err_hi)`.
pub(super) type ErrorPair = (Vec<f64>, Vec<f64>);

/// Extracts an `f64` from `v` (or `default`), clamped to `range`.
pub(super) fn clamped(v: Option<&Value>, default: f64, range: RangeInclusive<f64>) -> f64 {
    let x = v.and_then(Value::as_f64).unwrap_or(default);
    x.clamp(*range.start(), *range.end())
}

/// Resolves a named or hex color from `v`; `"none"`, `"transparent"`, and unknown strings return `None`.
pub(super) fn named_color(v: Option<&Value>, theme: Theme) -> Option<Color> {
    resolve_color(v?.as_str()?, Some(theme))
}

/// Extracts a 2-element numeric `[a, b]` pair from `v`.
pub(super) fn number_pair(v: Option<&Value>) -> Option<(f64, f64)> {
    let v = v?;
    Some((v.get(0)?.as_f64()?, v.get(1)?.as_f64()?))
}

/// Converts a JSON array to `Vec<f64>`, mapping `null` to `f64::NAN` and calling `not_a_number(i)` on invalid entries.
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

/// Parses a JSON array of numbers (mapping `null` gaps to `f64::NAN`), naming it `name` in errors.
pub(super) fn number_list(v: &Value, name: Arguments) -> Result<Vec<f64>, String> {
    let list = v
        .as_array()
        .ok_or_else(|| format!("\"{name}\" must be an array of numbers"))?;
    numbers_or_gaps(list, |i| format!("\"{name}\"[{i}] is not a number"))
}

/// Scene-specific field accessors; `owner` names the enclosing JSON object in error messages.
pub(super) trait SceneFields: Fields {
    /// Returns the field at `key` if present and non-null.
    fn given(&self, key: &str) -> Option<&Value> {
        self.field(key).filter(|v| !v.is_null())
    }

    /// Reads an `f64` at `key` (or `default`), clamped to `range`.
    fn number(&self, key: &str, default: f64, range: RangeInclusive<f64>) -> f64 {
        clamped(self.field(key), default, range)
    }

    fn positive_at(&self, key: &str) -> Option<f64> {
        self.f64_at(key).filter(|&x| x > 0.0)
    }

    fn count_at(&self, key: &str) -> Option<usize> {
        Some(self.field(key)?.as_u64()? as usize)
    }

    /// Returns the string at `key` if non-empty.
    fn text_at(&self, key: &str) -> Option<String> {
        self.str_at(key).filter(|s| !s.is_empty()).map(String::from)
    }

    /// Reads a string array at `key`, accepting a single non-empty string as a 1-element list.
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

    /// Reads a hatch pattern string at `key`, ignoring blank strings and `"none"`.
    fn hatch_at(&self, key: &str) -> Option<String> {
        let pattern = self.str_at(key)?.trim();
        (!pattern.is_empty() && !pattern.eq_ignore_ascii_case("none")).then(|| pattern.to_string())
    }

    /// Resolves the `"axis"` field to primary (`Y1`) or secondary (`Y2`).
    fn y_axis_ref(&self) -> YAxisRef {
        match self.word_at("axis").as_deref() {
            Some("y2" | "right" | "secondary") => YAxisRef::Y2,
            _ => YAxisRef::Y1,
        }
    }

    /// Parses an optional numeric array at `key` (see [`number_list`]).
    fn numbers(&self, owner: &str, key: &str) -> Result<Option<Vec<f64>>, String> {
        self.given(key)
            .map(|v| number_list(v, format_args!("{owner}.{key}")))
            .transpose()
    }

    /// Parses symmetric and/or asymmetric error arrays `(both, lower, upper)`; an omitted side falls
    /// back to `both`, or to the other provided side.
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn number_lists_have_nan_for_null_and_name_the_wrong_entry() {
        let list = number_list(&json!([1, null, -2.5]), format_args!("y")).unwrap();
        assert_eq!((list[0], list[2]), (1.0, -2.5));
        assert!(list[1].is_nan());
        let error = |v: Value| number_list(&v, format_args!("y")).unwrap_err();
        assert_eq!(error(json!([1, "2"])), "\"y\"[1] is not a number");
        assert_eq!(error(json!(3)), "\"y\" must be an array of numbers");
    }

    #[test]
    fn a_missing_error_side_comes_from_the_symmetric_errors_or_the_other_side() {
        let pair = |v: Value| v.error_pair("o", ["e", "lo", "hi"]).unwrap();
        let sides = |lo: f64, hi: f64| Some((vec![lo], vec![hi]));
        assert_eq!(pair(json!({"e": [1]})), sides(1.0, 1.0));
        assert_eq!(pair(json!({"lo": [2]})), sides(2.0, 2.0));
        assert_eq!(pair(json!({"hi": [3]})), sides(3.0, 3.0));
        assert_eq!(pair(json!({"e": [1], "lo": [2]})), sides(2.0, 1.0));
        assert_eq!(pair(json!({"e": [1], "hi": [3]})), sides(1.0, 3.0));
        assert_eq!(
            pair(json!({"e": [1], "lo": [2], "hi": [3]})),
            sides(2.0, 3.0)
        );
        assert_eq!(pair(json!({"e": null})), None);
        let error = json!({"hi": [true]}).error_pair("o", ["e", "lo", "hi"]);
        assert_eq!(error.unwrap_err(), "\"o.hi\"[0] is not a number");
    }

    #[test]
    fn numbers_are_moved_into_their_range_and_null_is_not_given() {
        let v = json!({"big": 9, "text": "9", "null": null, "zero": 0});
        assert_eq!(v.number("big", 0.5, UNIT), 1.0);
        assert_eq!(v.number("text", 0.5, UNIT), 0.5);
        assert_eq!(v.positive_at("zero"), None);
        assert!(v.given("null").is_none() && v.given("zero").is_some());
    }

    #[test]
    fn texts_and_hatches_leave_out_what_is_blank() {
        let v = json!({"one": "a", "list": ["a", 1, ""], "empty": "", "hatch": " /// ", "none": "None"});
        assert_eq!(v.texts_at("one"), ["a"]);
        assert_eq!(v.texts_at("list"), ["a", ""]);
        assert!(v.texts_at("empty").is_empty());
        assert_eq!(v.hatch_at("hatch").as_deref(), Some("///"));
        assert!(v.hatch_at("none").is_none() && v.hatch_at("empty").is_none());
    }
}
