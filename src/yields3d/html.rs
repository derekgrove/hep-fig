//! Self-contained, zero-CDN HTML5 Canvas2D Yield Table, 3D, and 2D viewer.

const ASSETS_CSS: &str = include_str!("assets/yields3d.css");
const ASSETS_JS: &str = include_str!("assets/yields3d.js");

/// Configuration options for rendering the interactive `yields3d` HTML viewer.
#[derive(Debug, Clone)]
pub struct HtmlOptions {
    pub title: String,
    pub subtitle: String,
    /// Visual theme key: `"cms_light"`, `"paper"`, or `"slate"`.
    pub theme: String,
    pub log_z: bool,
    pub match_z: bool,
}

impl Default for HtmlOptions {
    fn default() -> Self {
        Self {
            title: "hep-fig yields3d".into(),
            subtitle: String::new(),
            theme: "cms_light".into(),
            log_z: false,
            match_z: false,
        }
    }
}

fn normalize_theme(raw: &str) -> &'static str {
    match raw.trim() {
        "paper" => "paper",
        "slate" => "slate",
        _ => "cms_light",
    }
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_json_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '<' => out.push_str("\\u003c"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Safely escape raw JSON for embedding inside a `<script>` element.
/// Replaces `</` with `<\/`, `<!--` with `\u003c!--`, and JS line separators.
fn escape_script_json(payload_json: &str) -> String {
    payload_json
        .replace("</", "<\\/")
        .replace("<!--", "\\u003c!--")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn serialize_opts_json(opts: &HtmlOptions, theme: &str) -> String {
    format!(
        "{{\"title\":{},\"subtitle\":{},\"theme\":{},\"log_z\":{},\"match_z\":{}}}",
        escape_json_str(&opts.title),
        escape_json_str(&opts.subtitle),
        escape_json_str(theme),
        if opts.log_z { "true" } else { "false" },
        if opts.match_z { "true" } else { "false" },
    )
}

/// Render a cleanly scoped HTML fragment (`<div>`, `<style>`, `<script>`) suitable
/// for embedding inside an existing report page without CSS or global JS collisions.
pub fn render_embed_fragment(payload_json: &str, opts: &HtmlOptions) -> String {
    let theme = normalize_theme(&opts.theme);
    let safe_payload = escape_script_json(payload_json);
    let safe_opts = serialize_opts_json(opts, theme);
    let safe_title = escape_html(&opts.title);
    let safe_subtitle = escape_html(&opts.subtitle);

    let mut out = String::with_capacity(
        ASSETS_CSS.len() + ASSETS_JS.len() + safe_payload.len() + safe_opts.len() + 512,
    );
    out.push_str("<div class=\"hf3d-root\" data-theme=\"");
    out.push_str(theme);
    out.push_str("\">\n");
    out.push_str("<script type=\"application/json\" class=\"hf3d-payload\">");
    out.push_str(&safe_payload);
    out.push_str("</script>\n");
    out.push_str("<script type=\"application/json\" class=\"hf3d-opts\">");
    out.push_str(&safe_opts);
    out.push_str("</script>\n");
    out.push_str("<noscript><p class=\"hf3d-empty\">Enable JavaScript to inspect ");
    out.push_str(&safe_title);
    if !safe_subtitle.is_empty() {
        out.push_str(" (");
        out.push_str(&safe_subtitle);
        out.push(')');
    }
    out.push_str(".</p></noscript>\n");
    out.push_str("</div>\n<style>\n");
    out.push_str(ASSETS_CSS);
    out.push_str("\n</style>\n<script>\n");
    out.push_str(ASSETS_JS);
    out.push_str("\n</script>");
    out
}

/// Render a complete, self-contained, 100% offline HTML document wrapping the
/// interactive Yield Table, 3D, and 2D viewer.
pub fn render_html(payload_json: &str, opts: &HtmlOptions) -> String {
    let theme = normalize_theme(&opts.theme);
    let safe_title = escape_html(&opts.title);
    let safe_subtitle = escape_html(&opts.subtitle);
    let fragment = render_embed_fragment(payload_json, opts);

    let mut out = String::with_capacity(fragment.len() + 512);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n");
    out.push_str("<meta charset=\"utf-8\" />\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n");
    out.push_str("<title>");
    out.push_str(&safe_title);
    out.push_str("</title>\n");
    if !safe_subtitle.is_empty() {
        out.push_str("<meta name=\"description\" content=\"");
        out.push_str(&safe_subtitle);
        out.push_str("\" />\n");
    }
    out.push_str("</head>\n<body class=\"hf3d-page\" data-theme=\"");
    out.push_str(theme);
    out.push_str("\">\n<div class=\"hf3d-page-wrap\">\n");
    out.push_str(&fragment);
    out.push_str("\n</div>\n</body>\n</html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_script_breakout_and_html_meta() {
        let evil_json = r#"{"title":"bad </script><script>alert(1)</script><!--x-->","bins":[]}"#;
        let opts = HtmlOptions {
            title: "A <script> & \"B\"".into(),
            subtitle: "138 fb^-1 <tag>".into(),
            theme: "slate".into(),
            log_z: true,
            match_z: true,
        };

        let frag = render_embed_fragment(evil_json, &opts);
        assert!(frag.starts_with("<div class=\"hf3d-root\" data-theme=\"slate\">"));
        assert!(!frag.contains("<!DOCTYPE"));
        assert!(!frag.contains("bad </script>"));
        assert!(frag.contains(r"bad <\/script>"));
        assert!(!frag.contains("<!--x-->"));
        assert!(frag.contains(r"\u003c!--x-->"));

        let doc = render_html(evil_json, &opts);
        assert!(doc.starts_with("<!DOCTYPE html>"));
        assert!(doc.contains("<title>A &lt;script&gt; &amp; &quot;B&quot;</title>"));
        assert!(doc.contains("content=\"138 fb^-1 &lt;tag&gt;\""));
        assert!(!doc.contains("http://"));
        assert!(!doc.contains("https://"));
    }

    #[test]
    fn normalizes_unknown_theme_and_has_zero_external_refs() {
        let opts = HtmlOptions {
            theme: "unknown_theme".into(),
            ..HtmlOptions::default()
        };
        let doc = render_html(r#"{"bins":[]}"#, &opts);
        assert!(doc.contains("data-theme=\"cms_light\""));
        assert!(!doc.contains("http://"));
        assert!(!doc.contains("https://"));
        assert!(!doc.to_lowercase().contains("plotly"));
    }
}
