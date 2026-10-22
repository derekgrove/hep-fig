//! Pads and frames: where ROOT puts a pad on the canvas, how a frame maps user coordinates to canvas pixels, and
//! the clipping ROOT applies to what a graph draws inside a frame.

use super::latex::Pad;

/// A pad's rectangle in canvas pixels (y down), from its NDC corners on the canvas (`TPad(name, title, xlow,
/// ylow, xup, yup)`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadRect {
    /// Left edge and top edge.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl PadRect {
    /// The pad spanning canvas NDC [xlow, xup] x [ylow, yup] of a `cw` x `ch` pixel canvas.
    pub fn of_canvas(cw: f64, ch: f64, xlow: f64, ylow: f64, xup: f64, yup: f64) -> PadRect {
        PadRect { x: xlow * cw, y: (1.0 - yup) * ch, w: (xup - xlow) * cw, h: (yup - ylow) * ch }
    }

    /// The whole canvas.
    pub fn canvas(cw: f64, ch: f64) -> PadRect {
        PadRect { x: 0.0, y: 0.0, w: cw, h: ch }
    }

    /// Canvas pixel x of pad NDC `u`.
    pub fn x(&self, u: f64) -> f64 {
        self.x + u * self.w
    }

    /// Canvas pixel y of pad NDC `v`.
    pub fn y(&self, v: f64) -> f64 {
        self.y + (1.0 - v) * self.h
    }

    /// The text metrics of the pad: TLatex measures in the smaller of its width and height, TTF sizes text in the
    /// smaller of its whole-pixel width and height.
    pub fn text(&self) -> Pad {
        let whole = |v: f64| (v + 0.00005).trunc();
        Pad { height: self.w.min(self.h), ttf_height: whole(self.w).min(whole(self.h)) }
    }

    /// The frame inside the margins (left, right, bottom, top: fractions of the pad), showing the user range
    /// [xmin, xmax] x [ymin, ymax].
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&self, left: f64, right: f64, bottom: f64, top: f64, xmin: f64, xmax: f64, ymin: f64, ymax: f64) -> Frame {
        Frame {
            x0: self.x(left),
            x1: self.x(1.0 - right),
            top: self.y(1.0 - top),
            bottom: self.y(bottom),
            xmin,
            xmax,
            ymin,
            ymax,
            logx: false,
            logy: false,
        }
    }
}

/// A frame: its edges in canvas pixels and the user coordinates it shows (log axes in decades, as ROOT keeps them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x0: f64,
    pub x1: f64,
    pub top: f64,
    pub bottom: f64,
    pub xmin: f64,
    pub xmax: f64,
    pub ymin: f64,
    pub ymax: f64,
    pub logx: bool,
    pub logy: bool,
}

impl Frame {
    /// Pad coordinate of a user x (its log10 on a log axis, ROOT's `XtoPad`).
    pub fn ux(&self, x: f64) -> f64 {
        if self.logx {
            x.max(1e-300).log10()
        } else {
            x
        }
    }

    pub fn uy(&self, y: f64) -> f64 {
        if self.logy {
            y.max(1e-300).log10()
        } else {
            y
        }
    }

    /// Canvas pixel x of a pad coordinate.
    pub fn px(&self, u: f64) -> f64 {
        let (a, b) = (self.ux_min(), self.ux_max());
        self.x0 + (u - a) / (b - a) * (self.x1 - self.x0)
    }

    /// Canvas pixel y of a pad coordinate.
    pub fn py(&self, v: f64) -> f64 {
        let (a, b) = (self.uy_min(), self.uy_max());
        self.bottom - (v - a) / (b - a) * (self.bottom - self.top)
    }

    /// The frame's range in pad coordinates.
    pub fn ux_min(&self) -> f64 {
        self.ux(self.xmin)
    }
    pub fn ux_max(&self) -> f64 {
        self.ux(self.xmax)
    }
    pub fn uy_min(&self) -> f64 {
        self.uy(self.ymin)
    }
    pub fn uy_max(&self) -> f64 {
        self.uy(self.ymax)
    }

    /// Whether a point (pad coordinates) is inside the frame, edges included.
    pub fn contains(&self, u: f64, v: f64) -> bool {
        u >= self.ux_min() && u <= self.ux_max() && v >= self.uy_min() && v <= self.uy_max()
    }

    /// The part of the segment (pad coordinates) inside the frame (`TPad::Clip`), if any.
    pub fn clip(&self, a: (f64, f64), b: (f64, f64)) -> Option<((f64, f64), (f64, f64))> {
        clip(a, b, (self.ux_min(), self.uy_min(), self.ux_max(), self.uy_max()))
    }
}

/// The part of segment `a`-`b` inside the box (xmin, ymin, xmax, ymax), as `TPad::Clip` cuts it (Cohen-Sutherland:
/// the outside end moved onto the crossed edge).
pub fn clip(a: (f64, f64), b: (f64, f64), bx: (f64, f64, f64, f64)) -> Option<((f64, f64), (f64, f64))> {
    let (xmin, ymin, xmax, ymax) = bx;
    let code = |p: (f64, f64)| -> u8 {
        let mut c = 0;
        if p.0 < xmin {
            c |= 1;
        }
        if p.0 > xmax {
            c |= 2;
        }
        if p.1 < ymin {
            c |= 4;
        }
        if p.1 > ymax {
            c |= 8;
        }
        c
    };
    let (mut p, mut q) = (a, b);
    let (mut cp, mut cq) = (code(p), code(q));
    for _ in 0..8 {
        if cp == 0 && cq == 0 {
            return Some((p, q));
        }
        if cp & cq != 0 {
            return None;
        }
        let out = if cp != 0 { cp } else { cq };
        let (x, y) = if out & 1 != 0 {
            (xmin, p.1 + (q.1 - p.1) * (xmin - p.0) / (q.0 - p.0))
        } else if out & 2 != 0 {
            (xmax, p.1 + (q.1 - p.1) * (xmax - p.0) / (q.0 - p.0))
        } else if out & 4 != 0 {
            (p.0 + (q.0 - p.0) * (ymin - p.1) / (q.1 - p.1), ymin)
        } else {
            (p.0 + (q.0 - p.0) * (ymax - p.1) / (q.1 - p.1), ymax)
        };
        if out == cp {
            p = (x, y);
            cp = code(p);
        } else {
            q = (x, y);
            cq = code(q);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping() {
        let b = (0.0, 0.0, 1.0, 1.0);
        assert_eq!(clip((0.5, 0.5), (2.0, 0.5), b), Some(((0.5, 0.5), (1.0, 0.5))));
        assert_eq!(clip((-1.0, 2.0), (2.0, 2.0), b), None);
        assert_eq!(clip((-1.0, 0.5), (2.0, 0.5), b), Some(((0.0, 0.5), (1.0, 0.5))));
    }

    #[test]
    fn pads_and_frames() {
        let p = PadRect::of_canvas(696.0, 572.0, 0.0, 0.0, 1.0, 1.0);
        let f = p.frame(0.4, 0.3, 0.1, 0.06, -2.9, 2.9, 0.0, 30.0);
        assert!((f.px(0.0) - 0.55 * 696.0).abs() < 1e-9);
        assert!((f.py(30.0) - 0.06 * 572.0).abs() < 1e-9);
        assert_eq!(p.text().ttf_height, 572.0);
    }
}
