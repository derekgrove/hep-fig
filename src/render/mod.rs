//! The drawing engine: an SVG canvas saved as PDF, PNG or SVG, the embedded fonts, and ROOT-style text layout.

pub mod axis;
pub mod canvas;
pub mod fonts;
pub mod latex;
pub mod palette;

pub use canvas::{Canvas, Color, Stroke};
pub use latex::{Latex, Pad};
