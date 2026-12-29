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
        let status = status.trim();
        let name = match self {
            Self::Cms => "#bf{CMS}",
            Self::Atlas => "#bf{#it{ATLAS}}",
            Self::Lhcb => "LHCb",
            Self::Alice => "#bf{ALICE}",
            Self::Dune => "#bf{DUNE}",
            Self::None => return status.to_string(),
        };
        match (self, status) {
            (_, "") => name.to_string(),
            (Self::Cms, _) => format!("{name} #it{{{status}}}"),
            _ => format!("{name} {status}"),
        }
    }

    /// Default colour cycle (hex strings) recommended for each experiment.
    pub fn palette(self) -> &'static [&'static str] {
        match self {
            // Petroff CMS 10-colour palette (arXiv:2107.02270)
            Self::Cms | Self::None => &[
                "#3F90DA", "#FFA90E", "#BD1F01", "#832DB6", "#A96B59", "#3D9350", "#E76300",
                "#94A4A2", "#6CA3A8", "#717581",
            ],
            // ATLAS CVD-safe Okabe-Ito palette (mplhep ATLAS2)
            Self::Atlas => &[
                "#D55E00", "#0072B2", "#009E73", "#E69F00", "#CC79A7", "#56B4E9", "#F0E442",
                "#333333",
            ],
            // LHCb2 vivid palette (mplhep LHCb2)
            Self::Lhcb => &[
                "#0078FF", "#FF6600", "#0AAFB6", "#FF3333", "#0000FF", "#00CC00", "#BF8040",
                "#FF33CC",
            ],
            // ALICE high-contrast publication palette
            Self::Alice => &[
                "#D62728", "#0072B2", "#009E73", "#E69F00", "#832DB6", "#17BECF", "#333333",
                "#A96B59",
            ],
            // DUNE / Okabe-Ito palette
            Self::Dune => &[
                "#0072B2", "#D55E00", "#009E73", "#E69F00", "#CC79A7", "#56B4E9", "#333333",
            ],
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
        match v
            .as_str()?
            .trim()
            .to_ascii_lowercase()
            .replace(['-', '_'], " ")
            .as_str()
        {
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
        matches!(
            self,
            Self::InsideTopLeft | Self::InsideTopLeftStacked | Self::Split | Self::AtlasInside
        )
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
        let base = Theme {
            experiment,
            font: 42,
            label_loc: LabelLoc::AboveLeft,
            grid: false,
            legend_frame: false,
            title_align: TitleAlign::End,
            frame_width: 1.15,
            x_tick_size: 0.024,
            y_tick_size: 0.024,
        };
        let base = match experiment {
            Experiment::Cms | Experiment::None => {
                let tick_size = if experiment == Experiment::Cms {
                    0.025
                } else {
                    0.024
                };
                Theme {
                    grid: true,
                    legend_frame: true,
                    title_align: TitleAlign::Center,
                    frame_width: 1.0,
                    x_tick_size: tick_size,
                    y_tick_size: tick_size,
                    ..base
                }
            }
            Experiment::Atlas => Theme {
                label_loc: LabelLoc::AtlasInside,
                x_tick_size: 0.020,
                y_tick_size: 0.030,
                ..base
            },
            Experiment::Lhcb => Theme {
                font: 132, // TeX Gyre Termes (Times Roman serif, matching mplhep LHCb2)
                label_loc: LabelLoc::InsideTopLeft,
                frame_width: 1.55,
                x_tick_size: 0.026,
                y_tick_size: 0.026,
                ..base
            },
            Experiment::Alice => Theme {
                label_loc: LabelLoc::InsideTopLeft,
                x_tick_size: 0.022,
                y_tick_size: 0.028,
                ..base
            },
            Experiment::Dune => base,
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
        spec.and_then(|s| super::resolve_color(s, Some(self)))
            .unwrap_or_else(|| self.color(fallback_idx))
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
        let sub_size = SUB_SIZE * base_size;
        let line_gap = (sub_size * pad.height * 0.34).max(7.0);
        let above = pix(f.top - 10.0);
        let (x_inside, align) = self.header_anchor(f);
        let mut y = f.top
            + if self.label_loc == LabelLoc::AboveLeft {
                24.0
            } else {
                22.0
            };
        for line in self.header_lines(stamp, lumi, extra_lines, base_size) {
            let latex = |x: f64, y: f64, align: u8| {
                Latex::new(line.text, x, y, line.size, self.font, align)
            };
            match line.place {
                HeaderPlace::AboveLeft => latex(pix(f.x0), above, 11).draw(c, pad),
                HeaderPlace::AboveRight => latex(pix(f.x1), above, 31).draw(c, pad),
                HeaderPlace::Inside => {
                    let height = latex(0.0, 0.0, align).size(pad).height();
                    latex(pix(x_inside), pix(y), align).draw(c, pad);
                    let step = if line.is_stamp {
                        (line.size * pad.height * 1.32).max(28.0)
                    } else {
                        (sub_size * pad.height * 1.48).max(26.0)
                    };
                    y += (height + line_gap).max(step);
                }
            }
        }
        y
    }

    /// The header's lines in drawing order, without the empty ones.
    pub(crate) fn header_lines<'a>(
        self,
        stamp: &'a str,
        lumi: &'a str,
        extra_lines: &'a [String],
        base_size: f64,
    ) -> Vec<HeaderLine<'a>> {
        use HeaderPlace::{AboveLeft, AboveRight, Inside};
        let stamp_size = match self.experiment {
            Experiment::Lhcb => base_size * 1.18,
            Experiment::Atlas => base_size * 1.08,
            _ => base_size,
        };
        let (name, status) = match self.label_loc {
            LabelLoc::Split | LabelLoc::InsideTopLeftStacked => split_stamp(stamp),
            _ => (stamp, None),
        };
        let name_place = match self.label_loc {
            LabelLoc::AboveLeft | LabelLoc::Split => AboveLeft,
            _ => Inside,
        };
        // the luminosity stays above the frame when CMS puts its name inside
        let lumi_above = match self.label_loc {
            LabelLoc::AboveLeft => true,
            LabelLoc::InsideTopLeft | LabelLoc::InsideTopLeftStacked => {
                self.experiment == Experiment::Cms
            }
            _ => false,
        };
        let (lumi_size, lumi_place) = if lumi_above {
            (base_size * 0.95, AboveRight)
        } else {
            (base_size * SUB_SIZE, Inside)
        };
        let line = |text, size, place| HeaderLine {
            text,
            size,
            place,
            is_stamp: false,
        };
        let mut lines = vec![
            HeaderLine {
                is_stamp: true,
                ..line(name, stamp_size, name_place)
            },
            line(status.unwrap_or(""), base_size * 0.90, Inside),
            line(lumi, lumi_size, lumi_place),
        ];
        lines.extend(
            extra_lines
                .iter()
                .map(|text| line(text.as_str(), base_size * SUB_SIZE, Inside)),
        );
        lines.retain(|line| !line.text.is_empty());
        lines
    }

    /// Where the header's lines inside the frame start (or end, on the right), and their text alignment.
    pub(crate) fn header_anchor(self, f: &Frame) -> (f64, u8) {
        match self.label_loc {
            LabelLoc::InsideTopRight => (f.x1 - 24.0, 33),
            LabelLoc::AboveLeft => (f.x0 + 22.0, 13),
            _ => (f.x0 + 24.0, 13),
        }
    }
}

/// Text size of the luminosity and the extra lines in the header, relative to the experiment's name.
const SUB_SIZE: f64 = 0.84;

/// Where a line of the header goes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum HeaderPlace {
    AboveLeft,
    AboveRight,
    Inside,
}

/// A line of the header.
pub(crate) struct HeaderLine<'a> {
    pub text: &'a str,
    pub size: f64,
    pub place: HeaderPlace,
    /// The line with the experiment's name, which gets more room.
    pub is_stamp: bool,
}

/// Split an experiment+status stamp at the first top-level (brace-depth 0) whitespace, e.g.
/// `"#bf{CMS} #it{Preliminary}"` -> `("#bf{CMS}", Some("#it{Preliminary}"))`,
/// `"#bf{#it{ATLAS}} Internal"` -> `("#bf{#it{ATLAS}}", Some("Internal"))`.
fn split_stamp(stamp: &str) -> (&str, Option<&str>) {
    let s = stamp.trim();
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            c if c.is_whitespace() && depth == 0 => {
                let first = s[..idx].trim_end();
                let rest = s[idx..].trim();
                if !first.is_empty() && !rest.is_empty() {
                    return (first, Some(rest));
                }
            }
            _ => {}
        }
    }
    (s, None)
}

/// Inject or override `"experiment"` and `"status"` inside a JSON specification string (for CLI
/// `--experiment` / `--status` flags).
pub fn apply_json_overrides(
    text: &str,
    experiment: Option<&str>,
    status: Option<&str>,
) -> Result<String, String> {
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
        assert_eq!(
            Experiment::Cms.format_stamp("Preliminary"),
            "#bf{CMS} #it{Preliminary}"
        );
        assert_eq!(
            Experiment::Atlas.format_stamp("Internal"),
            "#bf{#it{ATLAS}} Internal"
        );
        assert_eq!(
            Experiment::Lhcb.format_stamp("Preliminary"),
            "LHCb Preliminary"
        );
        assert_eq!(
            Experiment::Alice.format_stamp("Performance"),
            "#bf{ALICE} Performance"
        );
        assert_eq!(
            Experiment::Dune.format_stamp("Simulation"),
            "#bf{DUNE} Simulation"
        );
        assert_eq!(Experiment::None.format_stamp(""), "");

        assert_eq!(
            Theme::for_experiment(Experiment::Lhcb, None, None, None, None).font,
            132
        );
        assert_eq!(
            Theme::for_experiment(Experiment::Atlas, None, None, None, None).label_loc,
            LabelLoc::AtlasInside
        );
        assert!(!Theme::for_experiment(Experiment::Atlas, None, None, None, None).grid);
        assert!(!Theme::for_experiment(Experiment::Atlas, None, None, None, None).legend_frame);
        assert_eq!(
            Theme::for_experiment(Experiment::Alice, None, None, None, None).title_align,
            TitleAlign::End
        );
    }

    #[test]
    fn split_and_stacked_label_locs_and_extra_line_spacing() {
        use crate::render::pad::PadRect;

        assert_eq!(
            split_stamp("#bf{CMS} #it{Preliminary}"),
            ("#bf{CMS}", Some("#it{Preliminary}"))
        );
        assert_eq!(
            split_stamp("#bf{#it{ATLAS}} Work in Progress"),
            ("#bf{#it{ATLAS}}", Some("Work in Progress"))
        );
        assert_eq!(split_stamp("#bf{CMS}"), ("#bf{CMS}", None));

        let pad_rect = PadRect::canvas(900.0, 700.0);
        let pad = pad_rect.text();
        let f = pad_rect.frame(0.14, 0.04, 0.13, 0.08, 0.0, 1.0, 0.0, 1.0);
        let find_y = |svg: &str, needle: &str| -> f64 {
            let ln = svg
                .lines()
                .find(|l| l.contains(needle))
                .unwrap_or_else(|| panic!("missing {needle} in {svg}"));
            ln.split("y=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .parse::<f64>()
                .unwrap()
        };

        // LabelLoc::Split places primary stamp above f.top and secondary + lumi inside f.top
        let mut c_split = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let t_split =
            Theme::for_experiment(Experiment::Cms, Some(LabelLoc::Split), None, None, None);
        t_split.draw_experiment_header(
            &mut c_split,
            &pad,
            &f,
            "#bf{CMS} #it{Preliminary}",
            "138 fb^{-1}",
            &[],
            0.042,
        );
        let svg_split = c_split.svg();
        let y_cms = find_y(&svg_split, ">CMS<");
        let y_prelim = find_y(&svg_split, ">Preliminary<");
        let y_lumi = find_y(&svg_split, ">138 fb<");
        assert!(
            y_cms < f.top,
            "CMS should sit above frame (y={y_cms}, top={})",
            f.top
        );
        assert!(
            y_prelim > f.top,
            "Preliminary should sit inside frame (y={y_prelim}, top={})",
            f.top
        );
        assert!(
            y_lumi > y_prelim + 15.0,
            "lumi should stack below Preliminary (y_lumi={y_lumi}, y_prelim={y_prelim})"
        );

        // LabelLoc::InsideTopLeftStacked puts CMS and Preliminary on distinct vertical lines inside the frame
        let mut c_stack = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let t_stack = Theme::for_experiment(
            Experiment::Cms,
            Some(LabelLoc::InsideTopLeftStacked),
            None,
            None,
            None,
        );
        let bot_stack = t_stack.draw_experiment_header(
            &mut c_stack,
            &pad,
            &f,
            "#bf{CMS} #it{Preliminary}",
            "138 fb^{-1}",
            &[],
            0.042,
        );
        let svg_stack = c_stack.svg();
        let y_cms_s = find_y(&svg_stack, ">CMS<");
        let y_prelim_s = find_y(&svg_stack, ">Preliminary<");
        assert!(y_cms_s > f.top, "CMS should sit inside frame");
        assert!(
            y_prelim_s > y_cms_s + 20.0,
            "Preliminary should sit on line below CMS ({y_cms_s} vs {y_prelim_s})"
        );

        // Compare against InsideTopLeft (single line): stacked block must extend lower than single-line
        let mut c_single = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let t_single = Theme::for_experiment(
            Experiment::Cms,
            Some(LabelLoc::InsideTopLeft),
            None,
            None,
            None,
        );
        let bot_single = t_single.draw_experiment_header(
            &mut c_single,
            &pad,
            &f,
            "#bf{CMS} #it{Preliminary}",
            "138 fb^{-1}",
            &[],
            0.042,
        );
        assert!(
            bot_stack > bot_single + 20.0,
            "stacked header ({bot_stack}) should be taller than single-line ({bot_single})"
        );

        // Tall SUSY extra_lines must advance further than plain extra_lines so subscripts don't graze the next line
        let mut c_plain = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let mut c_tall = Canvas::new(900.0, 700.0, 566.9 / 900.0);
        let t_atlas = Theme::for_experiment(Experiment::Atlas, None, None, None, None);
        let bot_plain = t_atlas.draw_experiment_header(
            &mut c_plain,
            &pad,
            &f,
            "#bf{#it{ATLAS}}",
            "",
            &["plain line".into(), "second line".into()],
            0.042,
        );
        let bot_tall = t_atlas.draw_experiment_header(
            &mut c_tall,
            &pad,
            &f,
            "#bf{#it{ATLAS}}",
            "",
            &[
                "pp #rightarrow #tilde{#chi}^{#pm}_{1}#tilde{#chi}^{0}_{2}".into(),
                "m(#tilde{#chi}^{0}_{1})".into(),
            ],
            0.042,
        );
        assert!(
            bot_tall > bot_plain + 8.0,
            "tall scripts should get extra vertical spacing ({bot_tall} vs {bot_plain})"
        );
    }
}
