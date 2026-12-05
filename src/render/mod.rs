//! The drawing engine: an SVG canvas saved as PDF, PNG or SVG, the embedded fonts, ROOT-style text layout, and the
//! ROOT painters the figures share (axes, pads and frames, graphs, markers, legends, palettes).

pub mod axis;
pub mod canvas;
pub mod colors;
pub mod contour;
pub mod curve;
pub mod delaunay;
pub mod fonts;
pub mod graph;
pub mod hist;
pub mod latex;
pub mod legend;
pub mod marker;
pub mod pad;
pub mod palette;
pub mod zaxis;

pub use canvas::{Canvas, Color, LineCap, LineJoin, Stroke, StrokeStyle};
pub use latex::{Latex, Pad};
