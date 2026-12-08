//! Figure styles. A style decides everything about the look: channel order, layout, fonts, colours, labels.
//!
//! The data side (inputs, groups, merging) is shared; a style only turns a [`StackFigure`] into a drawing. To drop
//! a style, delete its directory and its line in [`by_name`].
//!
//! Figures: stack plots ([`Style::stack`]), expected significances ([`Style::significance`]), 2D yield tables
//! ([`Style::cutflow2d`]), nuisance impacts ([`Style::impacts`]), limit scans ([`Style::limits`]) and z-score
//! distributions ([`Style::zscore`]).
//!
//! Styles: `ku` (multi-pad CMS/KU figure suite) and `combine` (Combine's `plotImpacts.py`).

use std::path::{Path, PathBuf};

use crate::groups::Pattern;
use crate::render::Canvas;
use crate::stack::StackData;

pub mod combine;
pub mod ku;

/// Visual layout preset for Combine/ROOT fit-framework workflows (`--preset ku|generic`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preset {
    /// Classic KU multi-pad CMS/KU layout (byte-identical backward-compatible default).
    #[default]
    Ku,
    /// Analysis-agnostic, collaboration-theme-aware publication layout (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).
    Generic,
}

impl Preset {
    /// Canonical names accepted by `--preset`.
    pub const ALL: &'static [&'static str] = &["ku", "generic"];

    /// Parse a preset name (`"ku"`, `"generic"`, or `"default"`).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ku" | "custom" => Some(Self::Ku),
            "generic" | "default" => Some(Self::Generic),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Ku => "ku",
            Self::Generic => "generic",
        }
    }

    /// Resolve the active preset from an optional explicit `--preset` and an optional `--experiment`.
    ///
    /// - An explicit `--preset` always wins.
    /// - When `--preset` is omitted and `--experiment` is a non-CMS collaboration (`atlas`, `lhcb`,
    ///   `alice`, `dune`), automatically selects [`Preset::Generic`] so collaboration themes take full effect.
    /// - Otherwise defaults to [`Preset::Ku`] so existing KU CLI/Python calls remain 100% byte-identical.
    pub fn resolve(explicit: Option<Self>, experiment: Option<crate::plots::Experiment>) -> Self {
        if let Some(p) = explicit {
            return p;
        }
        match experiment {
            Some(
                crate::plots::Experiment::Atlas
                | crate::plots::Experiment::Lhcb
                | crate::plots::Experiment::Alice
                | crate::plots::Experiment::Dune,
            ) => Self::Generic,
            _ => Self::Ku,
        }
    }
}

/// A figure of one or more pages and where it goes under an output directory (a relative path without extension).
pub struct Figure {
    pub name: PathBuf,
    pub pages: Vec<Canvas>,
}

/// What a stack figure says about its channels, given outright (`hep-fig stack --labels FILE`) instead of being read
/// by the style from the channel names: for channels that are not named as the style expects.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StackLabels {
    /// The channels of the figure, left to right.
    pub channels: Vec<String>,
    /// The tick label under each channel (TLatex), one per channel; none are drawn when they are all the same.
    pub ticks: Vec<String>,
    /// The rows of brackets under the tick labels, the row nearest the axis first.
    pub tiers: Vec<BracketTier>,
    /// The text at the top right.
    pub heading: String,
}

/// One row of brackets under a stack figure.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BracketTier {
    /// What the row shows, written left of its first bracket (TLatex); may be empty.
    pub caption: String,
    /// The brackets: the first and the last channel each covers (the leftmost channel is 1) and the text under it.
    pub brackets: Vec<(usize, usize, String)>,
}

impl StackLabels {
    /// The labels of every figure of a labels file, by figure name, in the file's order:
    /// `{"figures": [{"name": .., "heading": .., "channels": [..], "ticks": [..], "tiers": [{"caption": ..,
    /// "brackets": [[first, last, text], ..]}, ..]}, ..]}`. `heading`, `ticks` and `tiers` may be left out.
    pub fn from_json(text: &str) -> Result<Vec<(String, StackLabels)>, String> {
        let v: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        let figures = v["figures"].as_array().ok_or("no \"figures\" list")?;
        let mut out = Vec::new();
        for f in figures {
            let name = f["name"]
                .as_str()
                .ok_or("a figure without a \"name\"")?
                .to_string();
            let texts = |key: &str| -> Result<Vec<String>, String> {
                match &f[key] {
                    serde_json::Value::Null => Ok(Vec::new()),
                    list => list
                        .as_array()
                        .and_then(|a| a.iter().map(|x| x.as_str().map(str::to_string)).collect())
                        .ok_or(format!("figure {name}: \"{key}\" is not a list of texts")),
                }
            };
            let channels = texts("channels")?;
            if channels.is_empty() {
                return Err(format!("figure {name}: no \"channels\""));
            }
            let mut ticks = texts("ticks")?;
            if ticks.is_empty() {
                ticks = vec![String::new(); channels.len()];
            }
            if ticks.len() != channels.len() {
                return Err(format!(
                    "figure {name}: {} ticks for {} channels",
                    ticks.len(),
                    channels.len()
                ));
            }
            let mut tiers = Vec::new();
            for t in f["tiers"].as_array().map(Vec::as_slice).unwrap_or_default() {
                let mut tier = BracketTier {
                    caption: t["caption"].as_str().unwrap_or_default().to_string(),
                    brackets: Vec::new(),
                };
                for b in t["brackets"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                {
                    let place = |i: usize| b[i].as_u64().map(|n| n as usize);
                    match (place(0), place(1), b[2].as_str()) {
                        (Some(first), Some(last), Some(text)) if 1 <= first && first <= last && last <= channels.len() => {
                            tier.brackets.push((first, last, text.to_string()))
                        }
                        _ => {
                            return Err(format!(
                                "figure {name}: the bracket {b} is not [first, last, text] within channels 1 to {}",
                                channels.len()
                            ))
                        }
                    }
                }
                tiers.push(tier);
            }
            let heading = f["heading"].as_str().unwrap_or_default().to_string();
            out.push((
                name,
                StackLabels {
                    channels,
                    ticks,
                    tiers,
                    heading,
                },
            ));
        }
        Ok(out)
    }

    pub fn load(path: &Path) -> Result<Vec<(String, StackLabels)>, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        StackLabels::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// One stack figure to draw.
pub struct StackFigure<'a> {
    /// The channel group this figure shows.
    pub group: &'a Pattern,
    /// Every group of the groups file (styles may look at neighbours, e.g. for labels).
    pub all_groups: &'a [Pattern],
    /// The tick labels, brackets and heading, when the caller gives them; otherwise the style reads the channel
    /// names.
    pub labels: Option<&'a StackLabels>,
    /// `prefit`, `fit_b` or `fit_s`.
    pub fit: &'a str,
    /// The yields, channels already in the style's order.
    pub stack: StackData,
}

pub trait Style {
    /// Put a group's channels in left-to-right order.
    fn order_channels(&self, _channels: &mut [String]) {}

    /// Draw a stack figure.
    fn stack(&self, _figure: &StackFigure) -> Result<Canvas, String> {
        Err("this style has no stack figure".into())
    }

    /// Where a stack figure goes under an output directory (relative path with extension `ext`).
    fn stack_path(&self, group: &str, fit: &str, ext: &str) -> PathBuf {
        PathBuf::from(group).join(format!("can_stack_shapes_{fit}_{group}.{ext}"))
    }

    /// Draw the expected-significance figure of one set of signals.
    fn significance(&self, _set: &crate::significance::Set) -> Result<Canvas, String> {
        Err("this style has no significance figure".into())
    }

    /// Where a significance figure goes under an output directory (`set` is empty for a single-figure input).
    fn significance_path(&self, set: &str, ext: &str) -> PathBuf {
        PathBuf::from(format!(
            "Significance{}{set}.{ext}",
            if set.is_empty() { "" } else { "_" }
        ))
    }

    /// Draw one 2D yield table; `lumi` is the luminosity (fb^-1) named in the colour-axis title.
    fn cutflow2d(&self, _table: &crate::cutflow::Table, _lumi: i64) -> Result<Canvas, String> {
        Err("this style has no cutflow2d figure".into())
    }

    /// Where a 2D yield table goes under an output directory.
    fn cutflow2d_path(&self, group: &str, mode: &str, ext: &str) -> PathBuf {
        PathBuf::from(format!("{group}_Cutflow2D_{mode}.{ext}"))
    }

    /// Draw the impacts figures of one impacts file.
    fn impacts(
        &self,
        _impacts: &crate::impacts::Impacts,
        _options: &ImpactsOptions,
    ) -> Result<Vec<Figure>, String> {
        Err("this style has no impacts figure".into())
    }

    /// Draw the limit figures of one set of limits using default options.
    fn limits(&self, limits: &crate::limits::Limits) -> Result<Vec<Figure>, String> {
        self.limits_with(limits, &LimitsOptions::default())
    }

    /// Draw the limit figures of one set of limits with custom options (`--xsec`, axis titles, labels).
    fn limits_with(
        &self,
        _limits: &crate::limits::Limits,
        _options: &LimitsOptions,
    ) -> Result<Vec<Figure>, String> {
        Err("this style has no limits figure".into())
    }

    /// Draw the z-score figure of one histogram.
    fn zscore(&self, _histogram: &crate::zscore::Histogram) -> Result<Vec<Figure>, String> {
        Err("this style has no zscore figure".into())
    }

    /// Use this table of process labels and colours on top of the style's own.
    fn add_processes(&mut self, _path: &Path) -> Result<(), String> {
        Err("this style has no process table".into())
    }

    /// Override the experiment/status stamp (e.g. `#bf{#it{ATLAS}} Preliminary`, `LHCb Preliminary`,
    /// `#bf{ALICE} Performance`, or empty string for unbranded figures).
    fn set_exp_label(&mut self, _label: Option<String>) {}

    /// Select the visual layout preset ([`Preset::Ku`] or [`Preset::Generic`]).
    fn set_preset(&mut self, _preset: Preset) {}

    /// Set the active collaboration experiment theme (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).
    fn set_experiment(&mut self, _experiment: Option<crate::plots::Experiment>) {}
}

/// What an impacts figure is drawn from besides the impacts file (each style uses what it needs).
#[derive(Debug, Clone)]
pub struct ImpactsOptions {
    /// The POI to show (default: the file's first).
    pub poi: Option<String>,
    /// plotImpacts.py `--sort`.
    pub sort: crate::impacts::Sort,
    /// Parameters per page.
    pub per_page: usize,
    /// The text after the experiment stamp (e.g. "Internal", "Preliminary").
    pub cms_label: String,
    /// Optional experiment override (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).
    pub experiment: Option<crate::plots::Experiment>,
    /// Visual layout preset (`Ku` default, or `Generic` for theme-aware typography and spacing).
    pub preset: Preset,
    /// Hide the fitted POI value.
    pub blind: bool,
    /// Impacts relative to the POI's uncertainty.
    pub relative: bool,
    /// Display names of parameters (plotImpacts.py `--translate`).
    pub translate: Vec<(String, String)>,
    /// The datacard (custom impacts style: lnN values for absolute scale factors).
    pub datacard: Option<PathBuf>,
    /// Custom impacts style: every point a pull (`--no-absolute`).
    pub pulls: bool,
    /// Custom impacts style: only these groups (names; empty for all).
    pub groups: Vec<String>,
}

/// What a limit-plane figure uses besides the limits JSON (`--xsec`, axis titles, experiment labels).
#[derive(Debug, Clone, Default)]
pub struct LimitsOptions {
    /// Optional cross-section table (mass -> xsec) to scale signal-strength `r` limits into cross-section limits.
    pub xsec: Option<PathBuf>,
    /// X-axis title (default: `m_{1} [GeV]`).
    pub x_title: Option<String>,
    /// Y-axis title on the mass-mass plane (default: `m_{2} [GeV]`).
    pub y_title: Option<String>,
    /// Y-axis title on the mass-splitting plane (default: `#Delta m [GeV]`).
    pub dm_title: Option<String>,
    /// Colour-axis title (default: `95% CL upper limit on r`, or `95% CL cross-section upper limit [fb]` with `--xsec`).
    pub z_title: Option<String>,
    /// Top-left experiment/status label (default: `#bf{CMS} #it{Preliminary}`).
    pub cms_label: Option<String>,
    /// Optional top-right luminosity/energy label (e.g. `138 fb^{-1} (13 TeV)`).
    pub lumi_label: Option<String>,
    /// Colourmap name (any of the 19 built-in palettes, append `_r` to reverse; default: `"viridis"`).
    pub palette: Option<String>,
    /// Number of discrete colour levels (default: `20`).
    pub n_levels: Option<usize>,
    /// Rasterize dense Delaunay heatmap cells inside SVG/PDF (`auto` when > 2500 cells, `always`, or `never`).
    pub rasterize: crate::plots::RasterMode,
    /// Optional collaboration experiment theme (`cms`, `atlas`, `lhcb`, `alice`, `dune`, `none`).
    pub experiment: Option<crate::plots::Experiment>,
    /// Visual layout preset (`Ku` default for backward compatibility, or `Generic` for theme-aware styling).
    pub preset: Preset,
}

impl Default for ImpactsOptions {
    fn default() -> Self {
        ImpactsOptions {
            poi: None,
            sort: crate::impacts::Sort::Impact,
            per_page: 30,
            cms_label: "Internal".into(),
            experiment: None,
            preset: Preset::Ku,
            blind: false,
            relative: false,
            translate: Vec::new(),
            datacard: None,
            pulls: false,
            groups: Vec::new(),
        }
    }
}

/// The style names `--style` accepts.
pub const NAMES: &[&str] = &["ku", "combine"];

pub fn by_name(name: &str) -> Result<Box<dyn Style>, String> {
    match name.to_ascii_lowercase().as_str() {
        "ku" | "custom" => Ok(Box::new(ku::Ku::new())),
        "generic" | "default" => Ok(Box::new(ku::Ku::with_preset(Preset::Generic))),
        "combine" => Ok(Box::new(combine::Combine)),
        other => Err(format!(
            "unknown style '{other}' (available: {})",
            NAMES.join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_labels_file() {
        let text = r##"{"figures": [
            {"name": "a", "heading": "A, x #geq 1", "channels": ["c1", "c2", "c3"], "ticks": ["e", "m", "e"],
             "tiers": [{"caption": "M", "brackets": [[1, 2, "[0,15]"], [3, 3, "#geq 15"]]}]},
            {"name": "b", "channels": ["c4"]}]}"##;
        let labels = StackLabels::from_json(text).unwrap();
        assert_eq!(labels.len(), 2);
        let (name, a) = &labels[0];
        assert_eq!((name.as_str(), a.heading.as_str()), ("a", "A, x #geq 1"));
        assert_eq!(a.channels, ["c1", "c2", "c3"]);
        assert_eq!(a.ticks, ["e", "m", "e"]);
        assert_eq!(
            a.tiers,
            [BracketTier {
                caption: "M".into(),
                brackets: vec![(1, 2, "[0,15]".into()), (3, 3, "#geq 15".into())]
            }]
        );
        // heading, ticks and tiers left out: no heading, an empty tick per channel, no brackets
        assert_eq!(
            labels[1].1,
            StackLabels {
                channels: vec!["c4".into()],
                ticks: vec![String::new()],
                tiers: Vec::new(),
                heading: String::new()
            }
        );
    }

    #[test]
    fn stack_labels_refusals() {
        let refused = |text: &str| StackLabels::from_json(text).unwrap_err();
        assert!(refused("{}").contains("figures"));
        assert!(refused(r#"{"figures": [{"name": "a"}]}"#).contains("no \"channels\""));
        assert!(refused(
            r#"{"figures": [{"name": "a", "channels": ["c1", "c2"], "ticks": ["e"]}]}"#
        )
        .contains("1 ticks for 2 channels"));
        let beyond = r#"{"figures": [{"name": "a", "channels": ["c1"], "tiers": [{"brackets": [[1, 2, "x"]]}]}]}"#;
        assert!(refused(beyond).contains("within channels 1 to 1"));
    }

    #[test]
    fn preset_parsing_and_resolution() {
        use crate::plots::Experiment;

        assert_eq!(Preset::parse("ku"), Some(Preset::Ku));
        assert_eq!(Preset::parse("KU"), Some(Preset::Ku));
        assert_eq!(Preset::parse("generic"), Some(Preset::Generic));
        assert_eq!(Preset::parse("default"), Some(Preset::Generic));
        assert_eq!(Preset::parse("bogus"), None);

        // Default when omitted is Ku (100% backward compatible for CMS / unspecified)
        assert_eq!(Preset::resolve(None, None), Preset::Ku);
        assert_eq!(Preset::resolve(None, Some(Experiment::Cms)), Preset::Ku);
        assert_eq!(Preset::resolve(None, Some(Experiment::None)), Preset::Ku);

        // Non-CMS collaborations automatically opt into Generic unless --preset ku is passed
        assert_eq!(
            Preset::resolve(None, Some(Experiment::Atlas)),
            Preset::Generic
        );
        assert_eq!(
            Preset::resolve(None, Some(Experiment::Lhcb)),
            Preset::Generic
        );
        assert_eq!(
            Preset::resolve(None, Some(Experiment::Alice)),
            Preset::Generic
        );
        assert_eq!(
            Preset::resolve(None, Some(Experiment::Dune)),
            Preset::Generic
        );

        // Explicit --preset always wins
        assert_eq!(
            Preset::resolve(Some(Preset::Ku), Some(Experiment::Atlas)),
            Preset::Ku
        );
        assert_eq!(
            Preset::resolve(Some(Preset::Generic), Some(Experiment::Cms)),
            Preset::Generic
        );
        assert_eq!(
            Preset::resolve(Some(Preset::Generic), None),
            Preset::Generic
        );
    }
}
