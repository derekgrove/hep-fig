//! Cross-experiment publication themes modeled on official LHC / HEP guidelines and `mplhep`
//! (`CMS`, `ATLAS`, `LHCb`, `ALICE`, `DUNE`, and unbranded `none`).
//!
//! Each [`Experiment`] selects authentic typography (sans-serif TeX Gyre Heros `42` or serif
//! TeX Gyre Termes `132` for LHCb), experiment stamp styling (`#bf{CMS} #it{...}`,
//! `#bf{#it{ATLAS}} ...`, serif `LHCb ...`, `#bf{ALICE} ...`, `#bf{DUNE} ...`), default label
//! placement (`loc = 0..5`), axis-title alignment, tick proportions, grid visibility, legend
//! framing, and colourblind-safe palettes.

use serde_json::Value;

use crate::render::axis::pixel as pix;
use crate::render::pad::Frame;
use crate::render::{Canvas, Color, Latex, Pad};

/// Supported HEP collaboration / publication presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Experiment {
    #[default]
    Cms,
    Atlas,
    Lhcb,
    Alice,
    Dune,
    None,
}

impl Experiment {
    pub const ALL: &'static [&'static str] = &["cms", "atlas", "lhcb", "alice", "dune", "none"];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "cms" => Some(Self::Cms),
            "atlas" => Some(Self::Atlas),
            "lhcb" | "lhcb1" | "lhcb2" => Some(Self::Lhcb),
            "alice" => Some(Self::Alice),
            "dune" => Some(Self::Dune),
            "none" | "generic" | "plain" | "" => Some(Self::None),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Cms => "cms",
            Self::Atlas => "atlas",
            Self::Lhcb => "lhcb",
            Self::Alice => "alice",
            Self::Dune => "dune",
            Self::None => "none",
        }
    }

    /// Format the default experiment + status stamp using ROOT TLatex markup matching each
    /// collaboration's official typography.
    pub fn format_stamp(self, status: &str) -> String {
        let st = status.trim();
        match self {
            Self::Cms => {
                if st.is_empty() {
                    "#bf{CMS}".into()
                } else {
                    format!("#bf{{CMS}} #it{{{st}}}")
                }
            }
            Self::Atlas => {
                if st.is_empty() {
                    "#bf{#it{ATLAS}}".into()
                } else {
                    format!("#bf{{#it{{ATLAS}}}} {st}")
                }
            }
            Self::Lhcb => {
                if st.is_empty() {
                    "LHCb".into()
                } else {
                    format!("LHCb {st}")
                }
            }
            Self::Alice => {
                if st.is_empty() {
                    "#bf{ALICE}".into()
                } else {
                    format!("#bf{{ALICE}} {st}")
                }
            }
            Self::Dune => {
                if st.is_empty() {
                    "#bf{DUNE}".into()
                } else {
                    format!("#bf{{DUNE}} {st}")
                }
            }
            Self::None => st.to_string(),
        }
    }

    /// Default colour cycle (hex strings) recommended for each experiment.
    pub fn palette(self) -> &'static [&'static str] {
        match self {
            // Petroff CMS 10-colour palette (arXiv:2107.02270)
            Self::Cms | Self::None => &[
                "#3F90DA", "#FFA90E", "#BD1F01", "#832DB6", "#A96B59", "#3D9350", "#E76300", "#94A4A2", "#6CA3A8",
                "#717581",
            ],
            // ATLAS CVD-safe Okabe-Ito palette (mplhep ATLAS2)
            Self::Atlas => &["#D55E00", "#0072B2", "#009E73", "#E69F00", "#CC79A7", "#56B4E9", "#F0E442", "#333333"],
            // LHCb2 vivid palette (mplhep LHCb2)
            Self::Lhcb => &["#0078FF", "#FF6600", "#0AAFB6", "#FF3333", "#0000FF", "#00CC00", "#BF8040", "#FF33CC"],
            // ALICE high-contrast publication palette
            Self::Alice => &["#D62728", "#0072B2", "#009E73", "#E69F00", "#832DB6", "#17BECF", "#333333", "#A96B59"],
            // DUNE / Okabe-Ito palette
            Self::Dune => &["#0072B2", "#D55E00", "#009E73", "#E69F00", "#CC79A7", "#56B4E9", "#333333"],
        }
    }
}

/// Experiment label placement matching `mplhep`'s `loc` conventions (plus `InsideTopRight`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelLoc {
    /// `0`: Above frame, left-aligned (CMS / DUNE default); lumi at top-right above frame.
    AboveLeft,
    /// `1`: Inside top-left corner, single line (LHCb / ALICE default); extra/lumi stacked below.
    InsideTopLeft,
    /// `2`: Inside top-left corner, experiment and status stacked across lines.
    InsideTopLeftStacked,
    /// `3`: Experiment above frame, secondary/lumi inside top-left.
    Split,
    /// `4`: ATLAS style — inside top-left with luminosity/energy and extra lines stacked directly below.
    AtlasInside,
    /// `5`: Inside top-right corner (useful for LHCb/ALICE when peaks occupy the left half).
    InsideTopRight,
}

impl LabelLoc {
    pub fn from_json(v: Option<&Value>) -> Option<Self> {
        let v = v?;
        if let Some(n) = v.as_i64() {
            return match n {
                0 => Some(Self::AboveLeft),
                1 => Some(Self::InsideTopLeft),
                2 => Some(Self::InsideTopLeftStacked),
                3 => Some(Self::Split),
                4 => Some(Self::AtlasInside),
                5 => Some(Self::InsideTopRight),
                _ => None,
            };
        }
        match v.as_str()?.trim().to_ascii_lowercase().replace(['-', '_'], " ").as_str() {
            "above" | "over left" | "above left" | "outside" | "0" => Some(Self::AboveLeft),
            "inside" | "top left" | "upper left" | "1" => Some(Self::InsideTopLeft),
            "stacked" | "multiline" | "2" => Some(Self::InsideTopLeftStacked),
            "split" | "3" => Some(Self::Split),
            "atlas" | "4" => Some(Self::AtlasInside),
            "top right" | "upper right" | "inside right" | "5" => Some(Self::InsideTopRight),
            _ => None,
        }
    }

    pub fn is_inside(self) -> bool {
        !matches!(self, Self::AboveLeft)
    }

    pub fn is_inside_left(self) -> bool {
        matches!(self, Self::InsideTopLeft | Self::InsideTopLeftStacked | Self::Split | Self::AtlasInside)
    }

    pub fn is_inside_right(self) -> bool {
        matches!(self, Self::InsideTopRight)
    }
}

/// Horizontal/vertical alignment of x and y axis titles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleAlign {
    /// Centered along each axis.
    Center,
    /// Right-aligned on x-axis, top-aligned on y-axis (CMS/ATLAS/LHCb/ALICE publication standard).
    End,
}

/// Resolved visual theme governing typography, ticks, grid, frame thickness, legend, and header.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub experiment: Experiment,
    /// ROOT font code (`42` = TeX Gyre Heros sans-serif, `132` = TeX Gyre Termes serif).
    pub font: u16,
    pub label_loc: LabelLoc,
    pub grid: bool,
    pub legend_frame: bool,
    pub title_align: TitleAlign,
    pub frame_width: f64,
    pub x_tick_size: f64,
    pub y_tick_size: f64,
}

impl Theme {
    /// Default resolved theme for an [`Experiment`], optionally overridden by user fields.
    pub fn for_experiment(
        experiment: Experiment,
        label_loc: Option<LabelLoc>,
        grid: Option<bool>,
        legend_frame: Option<bool>,
        title_align: Option<TitleAlign>,
    ) -> Self {
        let base = match experiment {
            Experiment::Cms => Theme {
                experiment,
                font: 42,
                label_loc: LabelLoc::AboveLeft,
                grid: true,
                legend_frame: true,
                title_align: TitleAlign::Center,
                frame_width: 1.0,
                x_tick_size: 0.025,
                y_tick_size: 0.025,
            },
            Experiment::Atlas => Theme {
                experiment,
                font: 42,
                label_loc: LabelLoc::AtlasInside,
                grid: false,
                legend_frame: false,
                title_align: TitleAlign::End,
                frame_width: 1.15,
                x_tick_size: 0.020,
                y_tick_size: 0.030,
            },
            Experiment::Lhcb => Theme {
                experiment,
                font: 132, // TeX Gyre Termes (Times Roman serif, matching mplhep LHCb2)
                label_loc: LabelLoc::InsideTopLeft,
                grid: false,
                legend_frame: false,
                title_align: TitleAlign::End,
                frame_width: 1.55,
                x_tick_size: 0.026,
                y_tick_size: 0.026,
            },
            Experiment::Alice => Theme {
                experiment,
                font: 42,
                label_loc: LabelLoc::InsideTopLeft,
                grid: false,
                legend_frame: false,
                title_align: TitleAlign::End,
                frame_width: 1.15,
                x_tick_size: 0.022,
                y_tick_size: 0.028,
            },
            Experiment::Dune => Theme {
                experiment,
                font: 42,
                label_loc: LabelLoc::AboveLeft,
                grid: false,
                legend_frame: false,
                title_align: TitleAlign::End,
                frame_width: 1.15,
                x_tick_size: 0.024,
                y_tick_size: 0.024,
            },
            Experiment::None => Theme {
                experiment,
                font: 42,
                label_loc: LabelLoc::AboveLeft,
                grid: true,
                legend_frame: true,
                title_align: TitleAlign::Center,
                frame_width: 1.0,
                x_tick_size: 0.024,
                y_tick_size: 0.024,
            },
        };
        Theme {
            label_loc: label_loc.unwrap_or(base.label_loc),
            grid: grid.unwrap_or(base.grid),
            legend_frame: legend_frame.unwrap_or(base.legend_frame),
            title_align: title_align.unwrap_or(base.title_align),
            ..base
        }
    }

    /// Pick colour `index` from this experiment's palette.
    pub fn color(self, index: usize) -> Color {
        let pal = self.experiment.palette();
        Color::hex(pal[index % pal.len()]).unwrap_or(Color::BLACK)
    }

    /// Parse an optional colour specification (`#RRGGBB`, `#RGB`, CSS/matplotlib/ROOT colour name,
    /// or `C0`..`C9` cycle index) or fall back to this experiment's palette.
    pub fn parse_color(self, spec: Option<&str>, fallback_idx: usize) -> Color {
        spec.and_then(|s| super::resolve_color(s, Some(self))).unwrap_or_else(|| self.color(fallback_idx))
    }

    /// Draw the experiment logo/status stamp, luminosity/energy label, and optional extra physics
    /// annotation lines according to [`Theme::label_loc`].
    ///
    /// Returns the pixel y-coordinate of the bottom of any inside-frame label block (useful if a
    /// caller wants to stack additional notes below it).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_experiment_header(
        self,
        c: &mut Canvas,
        pad: &Pad,
        f: &Frame,
        stamp: &str,
        lumi: &str,
        extra_lines: &[String],
        base_size: f64,
    ) -> f64 {
        let stamp_size = match self.experiment {
            Experiment::Lhcb => base_size * 1.18,
            Experiment::Atlas => base_size * 1.08,
            _ => base_size,
        };
        let sub_size = base_size * 0.84;
        let line_step = (sub_size * pad.height * 1.38).max(24.0);
        let stamp_step = (stamp_size * pad.height * 1.28).max(28.0);

        match self.label_loc {
            LabelLoc::AboveLeft => {
                let y = pix(f.top - 10.0);
                if !stamp.is_empty() {
                    Latex::new(stamp, pix(f.x0), y, stamp_size, self.font, 11).draw(c, pad);
                }
                if !lumi.is_empty() {
                    Latex::new(lumi, pix(f.x1), y, base_size * 0.95, self.font, 31).draw(c, pad);
                }
                let mut cur_y = f.top + 24.0;
                for line in extra_lines {
                    if !line.is_empty() {
                        Latex::new(line, pix(f.x0 + 22.0), pix(cur_y), sub_size, self.font, 13).draw(c, pad);
                        cur_y += line_step;
                    }
                }
                cur_y
            }
            LabelLoc::Split => {
                let y_out = pix(f.top - 10.0);
                if !stamp.is_empty() {
                    Latex::new(stamp, pix(f.x0), y_out, stamp_size, self.font, 11).draw(c, pad);
                }
                if !lumi.is_empty() {
                    Latex::new(lumi, pix(f.x1), y_out, base_size * 0.95, self.font, 31).draw(c, pad);
                }
                let mut cur_y = f.top + 24.0;
                for line in extra_lines {
                    if !line.is_empty() {
                        Latex::new(line, pix(f.x0 + 22.0), pix(cur_y), sub_size, self.font, 13).draw(c, pad);
                        cur_y += line_step;
                    }
                }
                cur_y
            }
            LabelLoc::InsideTopLeft | LabelLoc::InsideTopLeftStacked | LabelLoc::AtlasInside => {
                let x_in = pix(f.x0 + 24.0);
                let mut cur_y = f.top + 22.0;
                if !stamp.is_empty() {
                    Latex::new(stamp, x_in, pix(cur_y), stamp_size, self.font, 13).draw(c, pad);
                    cur_y += stamp_step;
                }
                if !lumi.is_empty() {
                    if self.label_loc == LabelLoc::InsideTopLeft && self.experiment == Experiment::Cms {
                        // CMS inside-left still keeps lumi above the top-right corner
                        Latex::new(lumi, pix(f.x1), pix(f.top - 10.0), base_size * 0.95, self.font, 31).draw(c, pad);
                    } else {
                        Latex::new(lumi, x_in, pix(cur_y), sub_size, self.font, 13).draw(c, pad);
                        cur_y += line_step;
                    }
                }
                for line in extra_lines {
                    if !line.is_empty() {
                        Latex::new(line, x_in, pix(cur_y), sub_size, self.font, 13).draw(c, pad);
                        cur_y += line_step;
                    }
                }
                cur_y
            }
            LabelLoc::InsideTopRight => {
                let x_in = pix(f.x1 - 24.0);
                let mut cur_y = f.top + 22.0;
                if !stamp.is_empty() {
                    Latex::new(stamp, x_in, pix(cur_y), stamp_size, self.font, 33).draw(c, pad);
                    cur_y += stamp_step;
                }
                if !lumi.is_empty() {
                    Latex::new(lumi, x_in, pix(cur_y), sub_size, self.font, 33).draw(c, pad);
                    cur_y += line_step;
                }
                for line in extra_lines {
                    if !line.is_empty() {
                        Latex::new(line, x_in, pix(cur_y), sub_size, self.font, 33).draw(c, pad);
                        cur_y += line_step;
                    }
                }
                cur_y
            }
        }
    }
}

/// Inject or override `"experiment"` and `"status"` inside a JSON specification string (for CLI
/// `--experiment` / `--status` flags).
pub fn apply_json_overrides(text: &str, experiment: Option<&str>, status: Option<&str>) -> Result<String, String> {
    if experiment.is_none() && status.is_none() {
        return Ok(text.to_string());
    }
    let mut v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
    let Some(obj) = v.as_object_mut() else {
        return Err("expected a top-level JSON object".into());
    };
    if let Some(exp) = experiment {
        if Experiment::parse(exp).is_none() {
            return Err(format!(
                "unknown --experiment '{exp}'; use one of: {}",
                Experiment::ALL.join(", ")
            ));
        }
        obj.insert("experiment".into(), Value::String(exp.to_string()));
        // Clear any fixture-specific cms_label/exp_label so the experiment stamp takes effect cleanly
        obj.remove("cms_label");
        obj.remove("exp_label");
    }
    if let Some(st) = status {
        obj.insert("status".into(), Value::String(st.to_string()));
        obj.remove("cms_label");
        obj.remove("exp_label");
    }
    serde_json::to_string(&v).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn experiment_stamps_and_fonts() {
        assert_eq!(Experiment::Cms.format_stamp("Preliminary"), "#bf{CMS} #it{Preliminary}");
        assert_eq!(Experiment::Atlas.format_stamp("Internal"), "#bf{#it{ATLAS}} Internal");
        assert_eq!(Experiment::Lhcb.format_stamp("Preliminary"), "LHCb Preliminary");
        assert_eq!(Experiment::Alice.format_stamp("Performance"), "#bf{ALICE} Performance");
        assert_eq!(Experiment::Dune.format_stamp("Simulation"), "#bf{DUNE} Simulation");
        assert_eq!(Experiment::None.format_stamp(""), "");

        assert_eq!(Theme::for_experiment(Experiment::Lhcb, None, None, None, None).font, 132);
        assert_eq!(Theme::for_experiment(Experiment::Atlas, None, None, None, None).label_loc, LabelLoc::AtlasInside);
        assert!(!Theme::for_experiment(Experiment::Atlas, None, None, None, None).grid);
        assert!(!Theme::for_experiment(Experiment::Atlas, None, None, None, None).legend_frame);
        assert_eq!(Theme::for_experiment(Experiment::Alice, None, None, None, None).title_align, TitleAlign::End);
    }
}
