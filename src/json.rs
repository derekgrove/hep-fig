//! Typed accessors for optional JSON object fields shared across figure parsers.

use serde_json::{Map, Value};

use crate::plots::{resolve_color, Theme};
use crate::render::Color;

/// Parses a JSON string into a [`Value`].
pub(crate) fn parse(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))
}

/// Parses a strictly increasing finite `[lo, hi]` axis range.
pub(crate) fn rising_pair(v: &Value) -> Option<(f64, f64)> {
    let pair = v.as_array()?;
    let (lo, hi) = (pair.first()?.as_f64()?, pair.get(1)?.as_f64()?);
    (lo.is_finite() && hi.is_finite() && hi > lo).then_some((lo, hi))
}

/// Typed access to optional fields of a JSON object.
/// Missing keys, mismatched types, and non-object values return `None`.
pub(crate) trait Fields {
    fn field(&self, key: &str) -> Option<&Value>;

    fn str_at(&self, key: &str) -> Option<&str> {
        self.field(key)?.as_str()
    }

    fn f64_at(&self, key: &str) -> Option<f64> {
        self.field(key)?.as_f64()
    }

    fn bool_at(&self, key: &str) -> Option<bool> {
        self.field(key)?.as_bool()
    }

    fn array_at(&self, key: &str) -> Option<&Vec<Value>> {
        self.field(key)?.as_array()
    }

    /// Returns the first present key in `keys` regardless of value type (for aliased fields).
    fn first_of(&self, keys: &[&str]) -> Option<&Value> {
        keys.iter().find_map(|key| self.field(key))
    }

    /// Returns the first present key in `keys` as a string slice.
    fn str_of(&self, keys: &[&str]) -> Option<&str> {
        self.first_of(keys)?.as_str()
    }

    /// Returns the first present key in `keys` as an `f64`.
    fn f64_of(&self, keys: &[&str]) -> Option<f64> {
        self.first_of(keys)?.as_f64()
    }

    /// Returns the `f64` at `key` (or `default`), clamped to `lo..=hi`.
    fn clamped_at(&self, key: &str, default: f64, lo: f64, hi: f64) -> f64 {
        self.f64_at(key).unwrap_or(default).clamp(lo, hi)
    }

    /// Returns the opacity at `key`, clamped to `0.0..=1.0`.
    fn alpha_at(&self, key: &str) -> Option<f64> {
        self.f64_at(key).map(|a| a.clamp(0.0, 1.0))
    }

    /// Parses an axis scale string at `key` (`"log"`/`"log10"`/`"logarithmic"` vs. `"lin"`/`"linear"`).
    fn log_scale_at(&self, key: &str) -> Option<bool> {
        match self.word_at(key)?.as_str() {
            "log" | "log10" | "logarithmic" => Some(true),
            "lin" | "linear" => Some(false),
            _ => None,
        }
    }

    /// Returns the string at `key`, or an empty `String` if absent.
    fn string_at(&self, key: &str) -> String {
        self.str_at(key).unwrap_or_default().to_string()
    }

    /// Returns the trimmed, lowercase string at `key` (for keyword/enum fields).
    fn word_at(&self, key: &str) -> Option<String> {
        self.str_at(key).map(|s| s.trim().to_ascii_lowercase())
    }

    /// Reads a mode field that accepts either a keyword string or a boolean.
    fn mode_at(&self, key: &str) -> Option<String> {
        match self.field(key)? {
            Value::Bool(on) => Some(on.to_string()),
            _ => self.word_at(key),
        }
    }

    /// Resolves the color named at `key` (see [`resolve_color`]).
    fn color_at(&self, key: &str, theme: Theme) -> Option<Color> {
        resolve_color(self.str_at(key)?, Some(theme))
    }

    /// Resolves the color from the first present key in `keys` (see [`resolve_color`]).
    fn color_of(&self, keys: &[&str], theme: Theme) -> Option<Color> {
        resolve_color(self.str_of(keys)?, Some(theme))
    }

    /// Parses the axis range at `key` (see [`rising_pair`]).
    fn range_at(&self, key: &str) -> Option<(f64, f64)> {
        rising_pair(self.field(key)?)
    }
}

impl Fields for Value {
    fn field(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
}

impl Fields for Map<String, Value> {
    fn field(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_null_and_mistyped_fields_read_as_none() {
        let v = json!({"text": " Top-Right ", "number": 2.5, "null": null, "flag": true, "color": "red"});
        assert_eq!(v.str_at("text"), Some(" Top-Right "));
        assert_eq!(v.word_at("text").as_deref(), Some("top-right"));
        assert_eq!(v.f64_at("number"), Some(2.5));
        assert_eq!(v.bool_at("flag"), Some(true));
        assert!(v.str_at("number").is_none() && v.f64_at("text").is_none());
        assert!(v.array_at("missing").is_none() && v.bool_at("null").is_none());
        assert_eq!(v.string_at("missing"), "");
        assert!(json!([1, 2]).field("text").is_none());
        assert_eq!(v.mode_at("text").as_deref(), Some("top-right"));
        assert_eq!(v.mode_at("flag").as_deref(), Some("true"));
        assert!(v.mode_at("number").is_none() && v.mode_at("null").is_none());
    }

    #[test]
    fn first_of_takes_the_first_key_that_is_there_even_if_null() {
        let v = json!({"second": null, "third": 3});
        assert_eq!(
            v.first_of(&["first", "second", "third"]),
            Some(&Value::Null)
        );
        assert_eq!(v.first_of(&["first"]), None);
    }

    #[test]
    fn values_out_of_bounds_are_brought_back() {
        let v = json!({"size": 9, "alpha": -0.5, "fill": 7, "scale": " LOG10 ", "other": "sqrt"});
        assert_eq!(v.clamped_at("size", 1.0, 0.2, 4.0), 4.0);
        assert_eq!(v.clamped_at("missing", 1.0, 0.2, 4.0), 1.0);
        assert_eq!(
            (v.alpha_at("alpha"), v.alpha_at("fill")),
            (Some(0.0), Some(1.0))
        );
        assert_eq!(v.log_scale_at("scale"), Some(true));
        assert_eq!(
            (v.log_scale_at("other"), v.log_scale_at("size")),
            (None, None)
        );
    }

    #[test]
    fn an_alias_counts_only_if_the_names_before_it_are_absent() {
        let v = json!({"line_style": "dashed", "width": 3, "style": null});
        assert_eq!(v.str_of(&["line_style", "style"]), Some("dashed"));
        assert_eq!(v.str_of(&["style", "line_style"]), None);
        assert_eq!(v.f64_of(&["line_width", "width"]), Some(3.0));
    }

    #[test]
    fn a_range_needs_two_rising_finite_numbers() {
        assert_eq!(rising_pair(&json!([-1, 2.5])), Some((-1.0, 2.5)));
        for bad in [
            json!([2, 1]),
            json!([1, 1]),
            json!([1]),
            json!([null, 1]),
            json!("1,2"),
            json!({"lo": 1}),
        ] {
            assert_eq!(rising_pair(&bad), None, "{bad}");
        }
    }
}
