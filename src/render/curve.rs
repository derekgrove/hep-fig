// Derived from ROOT 6.30 hist/histpainter/src/TGraphPainter.cxx, hist/hist/src/TGraph.cxx and
// graf2d/gpad/src/TPad.cxx (LGPL-2.1-or-later); translated to Rust and modified for hepfig, 2026. See NOTICE.

//! A `TGraph` drawn with option `C` (a smooth curve through the points), as ROOT 6.30's `TGraphPainter::PaintGraph`
//! and `TGraphPainter::Smooth` compute it, clipped to the frame the way `TPad::PaintPolyLine` and `TPad::Clip` do.
//! The result is the list of polylines ROOT's PDF output strokes, in pad (user) coordinates.

/// `TPad::Clip`: clip the segment (x[0], y[0])-(x[1], y[1]) in place; 0 inside, 1 clipped, 2 outside. Points within
/// 1/10000 of the range from an edge are first moved onto it (and stay moved).
fn pad_clip(x: &mut [f64], y: &mut [f64], xl: f64, yb: f64, xr: f64, yt: f64) -> i32 {
    let kp = 10000.0;
    for i in 0..2 {
        if (xl - x[i]).abs() <= (xr - xl).abs() / kp {
            x[i] = xl;
        }
        if (xr - x[i]).abs() <= (xr - xl).abs() / kp {
            x[i] = xr;
        }
        if (yb - y[i]).abs() <= (yt - yb).abs() / kp {
            y[i] = yb;
        }
        if (yt - y[i]).abs() <= (yt - yb).abs() / kp {
            y[i] = yt;
        }
    }
    let code = |x: f64, y: f64| -> i32 {
        let mut c = 0;
        if x < xl {
            c |= 1;
        }
        if x > xr {
            c |= 2;
        }
        if y < yb {
            c |= 4;
        }
        if y > yt {
            c |= 8;
        }
        c
    };
    let mut code1 = code(x[0], y[0]);
    let mut code2 = code(x[1], y[1]);
    let mut clipped = 0;
    let (mut xt, mut ytt) = (0.0, 0.0);
    while code1 + code2 != 0 {
        clipped = 1;
        if code1 & code2 != 0 {
            return 2;
        }
        let ic = if code1 == 0 { code2 } else { code1 };
        if ic & 1 != 0 {
            ytt = y[0] + (y[1] - y[0]) * (xl - x[0]) / (x[1] - x[0]);
            xt = xl;
        }
        if ic & 2 != 0 {
            ytt = y[0] + (y[1] - y[0]) * (xr - x[0]) / (x[1] - x[0]);
            xt = xr;
        }
        if ic & 4 != 0 {
            xt = x[0] + (x[1] - x[0]) * (yb - y[0]) / (y[1] - y[0]);
            ytt = yb;
        }
        if ic & 8 != 0 {
            xt = x[0] + (x[1] - x[0]) * (yt - y[0]) / (y[1] - y[0]);
            ytt = yt;
        }
        if ic == code1 {
            x[0] = xt;
            y[0] = ytt;
            code1 = code(xt, ytt);
        } else {
            x[1] = xt;
            y[1] = ytt;
            code2 = code(xt, ytt);
        }
    }
    clipped
}

/// `TPad::PaintPolyLine` with frame clipping: the polylines it hands the PDF writer.
pub fn clipped_polylines(x: &[f64], y: &[f64], frame: (f64, f64, f64, f64), out: &mut Vec<Vec<(f64, f64)>>) {
    let n = x.len();
    if n < 2 {
        return;
    }
    let (xmin, ymin, xmax, ymax) = frame;
    let (mut x, mut y) = (x.to_vec(), y.to_vec());
    let (mut i1, mut np) = (-1i64, 1usize);
    let mut iclip;
    for i in 0..n - 1 {
        let (x1, y1, x2, y2) = (x[i], y[i], x[i + 1], y[i + 1]);
        iclip = pad_clip(&mut x[i..i + 2], &mut y[i..i + 2], xmin, ymin, xmax, ymax);
        if iclip == 2 {
            i1 = -1;
            continue;
        }
        np += 1;
        if i1 < 0 {
            i1 = i as i64;
        }
        if iclip == 0 && i < n - 2 {
            continue;
        }
        let s = i1 as usize;
        out.push((s..s + np).map(|k| (x[k], y[k])).collect());
        if iclip != 0 {
            x[i] = x1;
            y[i] = y1;
            x[i + 1] = x2;
            y[i + 1] = y2;
        }
        i1 = -1;
        np = 1;
    }
}

/// `TGraph::Zero`'s state (static variables in ROOT).
#[derive(Default)]
struct Zero {
    a: f64,
    b: f64,
    ya: f64,
    ytest: f64,
    y1: f64,
    x1: f64,
    h: f64,
    j1: i32,
    it: i32,
    j3: i32,
    j2: i32,
}

impl Zero {
    #[allow(clippy::too_many_arguments)]
    fn step(&mut self, k: &mut i32, az: f64, bz: f64, e2: f64, x: &mut f64, y: &mut f64, maxiter: i32) {
        let mut yb;
        if *k <= 0 {
            self.a = az;
            self.b = bz;
            *x = self.a;
            self.j1 = 1;
            self.it = 1;
            *k = self.j1;
            return;
        }
        if y.abs() <= e2 {
            *k = 2;
            return;
        }
        if self.j1 == 1 {
            self.ya = *y;
            *x = self.b;
            self.j1 = 2;
            return;
        }
        #[derive(PartialEq)]
        enum L {
            L100,
            L120,
            L130,
            L150,
            L160,
            L170,
        }
        let mut lab;
        if self.j1 != 2 {
            lab = L::L100;
        } else if self.ya * *y < 0.0 {
            lab = L::L120;
        } else {
            self.x1 = self.a;
            self.y1 = self.ya;
            self.j1 = 3;
            self.h = self.b - self.a;
            self.j2 = 1;
            let x2 = self.a + 0.5 * self.h;
            self.j3 = 1;
            self.it += 1;
            if self.it >= maxiter {
                *k = self.j1;
            } else {
                *x = x2;
            }
            return;
        }
        yb = 0.0;
        loop {
            match lab {
                L::L100 => {
                    if self.j1 > 3 {
                        lab = L::L170;
                        continue;
                    }
                    if self.ya * *y >= 0.0 {
                        let x2;
                        if self.j3 >= self.j2 {
                            self.h *= 0.5;
                            self.j2 *= 2;
                            self.a = self.x1;
                            self.ya = self.y1;
                            x2 = self.a + 0.5 * self.h;
                            self.j3 = 1;
                        } else {
                            self.a = *x;
                            self.ya = *y;
                            x2 = *x + self.h;
                            self.j3 += 1;
                        }
                        self.it += 1;
                        if self.it >= maxiter {
                            *k = self.j1;
                        } else {
                            *x = x2;
                        }
                        return;
                    }
                    lab = L::L120;
                }
                L::L120 => {
                    self.b = *x;
                    yb = *y;
                    self.j1 = 4;
                    lab = L::L130;
                }
                L::L130 => {
                    if self.ya.abs() > yb.abs() {
                        self.x1 = self.a;
                        self.y1 = self.ya;
                        *x = self.b;
                        *y = yb;
                    } else {
                        self.x1 = self.b;
                        self.y1 = yb;
                        *x = self.a;
                        *y = self.ya;
                    }
                    lab = L::L150;
                }
                L::L150 => {
                    let x2 = *x - *y * (*x - self.x1) / (*y - self.y1);
                    self.x1 = *x;
                    self.y1 = *y;
                    self.ytest = 0.5 * self.ya.abs().min(yb.abs());
                    if (x2 - self.a) * (x2 - self.b) < 0.0 {
                        self.it += 1;
                        if self.it >= maxiter {
                            *k = self.j1;
                        } else {
                            *x = x2;
                        }
                        return;
                    }
                    lab = L::L160;
                }
                L::L160 => {
                    let x2 = 0.5 * (self.a + self.b);
                    self.ytest = 0.0;
                    if (x2 - self.a) * (x2 - self.b) >= 0.0 {
                        *k = 2;
                        return;
                    }
                    self.it += 1;
                    if self.it >= maxiter {
                        *k = self.j1;
                    } else {
                        *x = x2;
                    }
                    return;
                }
                L::L170 => {
                    if self.j1 != 4 {
                        return;
                    }
                    if self.ya * *y < 0.0 {
                        self.b = *x;
                        yb = *y;
                    } else {
                        self.a = *x;
                        self.ya = *y;
                    }
                    if self.ytest <= 0.0 {
                        lab = L::L130;
                    } else if y.abs() - self.ytest <= 0.0 {
                        lab = L::L150;
                    } else {
                        lab = L::L160;
                    }
                }
            }
        }
    }
}

/// `TGraphPainter::Smooth` (draw type 1, a curve): the polylines it paints (before clipping), each handed to
/// `PaintPolyLine`. `xorg`/`yorg` are unused for this draw type.
fn smooth(x: &mut [f64], y: &mut [f64], zero: &mut Zero, out: &mut Vec<Vec<(f64, f64)>>) {
    let npoints = x.len();
    let n2 = npoints * 10 - 2;
    let banksize = n2;
    let mut qlx = vec![0.0; npoints * 10];
    let mut qly = vec![0.0; npoints * 10];
    let delta = 0.00055;
    let maxiterations = 20;
    let (mut sxmin, mut sxmax, mut symin, mut symax) = (x[0], x[0], y[0], y[0]);
    let (mut six, mut siy) = (1.0f64, 1.0f64);
    for i in 1..npoints {
        if i > 1 {
            if (x[i] - x[i - 1]) * (x[i - 1] - x[i - 2]) < 0.0 {
                six += 1.0;
            }
            if (y[i] - y[i - 1]) * (y[i - 1] - y[i - 2]) < 0.0 {
                siy += 1.0;
            }
        }
        sxmin = sxmin.min(x[i]);
        sxmax = sxmax.max(x[i]);
        symin = symin.min(y[i]);
        symax = symax.max(y[i]);
    }
    let mut closed = false;
    let dx1n = (x[npoints - 1] - x[0]).abs();
    let dy1n = (y[npoints - 1] - y[0]).abs();
    if dx1n < 0.01 * (sxmax - sxmin) && dy1n < 0.01 * (symax - symin) {
        closed = true;
    }
    let xratio = if sxmin == sxmax {
        1.0
    } else {
        let ratio_signs = if six > 1.0 { siy / six } else { 20.0 };
        ratio_signs / (sxmax - sxmin)
    };
    let yratio = if symin == symax { 1.0 } else { 1.0 / (symax - symin) };
    qlx[0] = x[0];
    qly[0] = y[0];
    for i in 0..npoints {
        x[i] = (x[i] - sxmin) * xratio;
        y[i] = (y[i] - symin) * yratio;
    }

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum L {
        L40,
        L50,
        L60,
        L80,
        L90,
        L100,
        L110,
        L120,
        L130,
        L150,
        L160,
        L170,
        L180,
        L190,
        L200,
        L210,
        L220,
        L230,
        L240,
        L250,
        L290,
        L300,
        L310,
        L320,
        L390,
    }
    let mut finished: i32 = 0;
    let mut npt: usize = 1;
    let mut k: usize = 1;
    let (mut kp, mut km): (usize, usize) = (0, 0);
    let (mut flgic, mut flgis) = (false, false);
    let (mut co, mut so, mut ct, mut st, mut ctu, mut stu) = (0.0f64, 0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut dx1, mut dy1, mut dx2, mut dy2) = (0.0f64, 0.0, 0.0, 0.0);
    let (mut xt, mut yt, mut xa, mut xb, mut ya, mut yb) = (0.0f64, 0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut u1, mut u2, mut u3, mut tj) = (0.0f64, 0.0, 0.0, 0.0);
    let (mut c, mut t, mut s, mut z, mut sb) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
    let (mut p1, mut p2, mut p3, mut p4, mut p5, mut p6) = (0.0f64, 0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut a, mut b) = (0.0f64, 0.0f64);
    let mut iw: i32 = 0;
    let mut kz: i32 = 0;
    let (cc, err) = (0.8209285, 0.1209835);

    let mut lab = if !closed
        && (x[0] != x[npoints - 1]
            || y[0] != y[npoints - 1]
            || (x[npoints - 2] == x[npoints - 1] && y[npoints - 2] == y[npoints - 1])
            || (x[0] == x[1] && y[0] == y[1]))
    {
        L::L40
    } else {
        flgic = false;
        flgis = true;
        km = npoints - 1;
        L::L100
    };
    loop {
        match lab {
            L::L40 => {
                flgic = true;
                flgis = false;
                lab = L::L50;
            }
            L::L50 => {
                if k >= npoints {
                    finished = 1;
                    lab = if npt > 1 { L::L310 } else { L::L390 };
                    continue;
                }
                k += 1;
                lab = if x[k - 1] == x[k - 2] && y[k - 1] == y[k - 2] { L::L50 } else { L::L60 };
            }
            L::L60 => {
                km = k - 1;
                if k > npoints {
                    finished = 1;
                    lab = if npt > 1 { L::L310 } else { L::L390 };
                    continue;
                }
                if k < npoints {
                    lab = L::L90;
                    continue;
                }
                if !flgic {
                    kp = 2;
                    lab = L::L130;
                    continue;
                }
                lab = L::L80;
            }
            L::L80 => {
                if flgis {
                    lab = L::L150;
                    continue;
                }
                finished = -1;
                lab = L::L170;
            }
            L::L90 => {
                lab = if x[k - 1] == x[k] && y[k - 1] == y[k] { L::L80 } else { L::L100 };
            }
            L::L100 => {
                kp = k + 1;
                lab = L::L130;
            }
            L::L110 => {
                lab = if !flgis { L::L50 } else { L::L120 };
            }
            L::L120 => {
                co = ct;
                so = st;
                k += 1;
                lab = L::L60;
            }
            L::L130 => {
                dx1 = x[k - 1] - x[km - 1];
                dy1 = y[k - 1] - y[km - 1];
                let dk1 = dx1 * dx1 + dy1 * dy1;
                dx2 = x[kp - 1] - x[k - 1];
                dy2 = y[kp - 1] - y[k - 1];
                let dk2 = dx2 * dx2 + dy2 * dy2;
                ctu = dx1 * dk2 + dx2 * dk1;
                stu = dy1 * dk2 + dy2 * dk1;
                let mut xnt = ctu * ctu + stu * stu;
                if xnt < 1.0e-25 {
                    ctu = dy1;
                    stu = -dx1;
                    xnt = dk1;
                }
                ct = ctu / xnt.sqrt();
                st = stu / xnt.sqrt();
                if flgis {
                    lab = L::L160;
                    continue;
                }
                let w3 = 2.0 * (dx1 * dy2 - dx2 * dy1);
                co = ctu + w3 * dy1;
                so = stu - w3 * dx1;
                let xnt = 1.0 / (co * co + so * so).sqrt();
                co *= xnt;
                so *= xnt;
                flgis = true;
                lab = L::L170;
            }
            L::L150 => {
                let w3 = 2.0 * (dx1 * dy2 - dx2 * dy1);
                ct = ctu - w3 * dy2;
                st = stu + w3 * dx2;
                let xnt = 1.0 / (ct * ct + st * st).sqrt();
                ct *= xnt;
                st *= xnt;
                flgis = false;
                lab = L::L170;
            }
            L::L160 => {
                lab = if k <= 1 { L::L120 } else { L::L170 };
            }
            L::L170 => {
                let xo = x[k - 2];
                let yo = y[k - 2];
                let dx = x[k - 1] - xo;
                let dy = y[k - 1] - yo;
                xt = xo;
                yt = yo;
                if finished < 0 {
                    xt += dx;
                    yt += dy;
                    lab = L::L300;
                    continue;
                }
                c = dx * dx + dy * dy;
                a = co + ct;
                b = so + st;
                let r = dx * a + dy * b;
                t = c * 6.0 / ((r * r + 2.0 * (7.0 - co * ct - so * st) * c).sqrt() + r);
                let tsquare = t * t;
                let tcube = t * tsquare;
                xa = (a * t - 2.0 * dx) / tcube;
                xb = (3.0 * dx - (co + a) * t) / tsquare;
                ya = (b * t - 2.0 * dy) / tcube;
                yb = (3.0 * dy - (so + b) * t) / tsquare;
                if 0.75 * (dx * so - dy * co).abs().max((dx * st - dy * ct).abs()) <= delta {
                    finished = -1;
                    xt += dx;
                    yt += dy;
                    lab = L::L300;
                    continue;
                }
                tj = 0.0;
                u1 = ya * xb - yb * xa;
                u2 = yb * co - xb * so;
                u3 = so * xa - ya * co;
                lab = L::L180;
            }
            L::L180 => {
                s = t - tj;
                iw = -2;
                p1 = (2.0 * u1) * tj - u3;
                p2 = (u1 * tj - u3) * 3.0 * tj + u2;
                p3 = 3.0 * tj * ya + yb;
                p4 = (p3 + yb) * tj + so;
                p5 = 3.0 * tj * xa + xb;
                p6 = (p5 + xb) * tj + co;
                lab = L::L190;
            }
            L::L190 => {
                iw -= 2;
                lab = L::L200;
            }
            L::L200 => {
                a = (s * ya + p3) * s + p4;
                b = (s * xa + p5) * s + p6;
                let w1 = -s * (s * u1 + p1);
                let w2 = s * s * u1 - p2;
                let w3 = 1.5 * w1 + w2;
                let wsign = if w3 > 0.0 { w1.abs() } else { -w1.abs() };
                let sth = 0.5 + wsign / (3.4 * w1.abs() + 5.2 * w3.abs());
                z = s * sth * (s - s * sth) * (w1 * sth + w1 + w2);
                z = z * z / ((a * a + b * b) * (delta * delta));
                z = (z + 2.642937) * z / ((0.3715652 * z + 3.063444) * z + 0.2441889) - cc;
                lab = if iw > 0 {
                    L::L250
                } else if z > err {
                    L::L240
                } else {
                    L::L220
                };
            }
            L::L210 => {
                iw -= 2;
                lab = L::L220;
            }
            L::L220 => {
                lab = if iw + 2 == 0 {
                    L::L190
                } else if iw + 2 > 0 {
                    L::L290
                } else {
                    L::L230
                };
            }
            L::L230 => {
                xt = x[k - 1];
                yt = y[k - 1];
                s = 0.0;
                lab = L::L300;
            }
            L::L240 => {
                kz = 0;
                c = z;
                sb = s;
                lab = L::L250;
            }
            L::L250 => {
                zero.step(&mut kz, 0.0, sb, err, &mut s, &mut z, maxiterations);
                if kz == 2 {
                    lab = L::L210;
                    continue;
                }
                if kz > 2 {
                    lab = L::L230;
                    continue;
                }
                if iw > 0 {
                    lab = L::L200;
                    continue;
                }
                if iw < 0 {
                    z = -cc;
                    iw = 0;
                    lab = L::L250;
                    continue;
                }
                z = c;
                iw = 1;
                lab = L::L250;
            }
            L::L290 => {
                xt += s * b;
                yt += s * a;
                tj += s;
                lab = L::L300;
            }
            L::L300 => {
                qlx[npt] = sxmin + xt / xratio;
                qly[npt] = symin + yt / yratio;
                npt += 1;
                lab = if npt < banksize { L::L320 } else { L::L310 };
            }
            L::L310 => {
                out.push((0..npt).map(|i| (qlx[i], qly[i])).collect());
                npt = 1;
                qlx[0] = sxmin + xt / xratio;
                qly[0] = symin + yt / yratio;
                lab = L::L320;
            }
            L::L320 => {
                if finished > 0 {
                    lab = L::L390;
                } else if finished < 0 {
                    finished = 0;
                    lab = L::L110;
                } else if s > 0.0 {
                    lab = L::L180;
                } else {
                    lab = L::L110;
                }
            }
            L::L390 => {
                for i in 0..npoints {
                    x[i] = sxmin + x[i] / xratio;
                    y[i] = symin + y[i] / yratio;
                }
                return;
            }
        }
    }
}

/// `TGraph::Draw("C")` in a frame: the polylines ROOT strokes, in pad coordinates. The points are cut into runs
/// at every point outside the frame's y range (`PaintGraph`), each run of more than two points smoothed
/// (`Smooth`), and every polyline clipped to the frame (`TPad::PaintPolyLine`). `frame` is (xmin, ymin, xmax, ymax).
pub fn smooth_curve(x: &[f64], y: &[f64], frame: (f64, f64, f64, f64)) -> Vec<Vec<(f64, f64)>> {
    let n = x.len().min(y.len());
    let mut zero = Zero::default();
    let mut raw: Vec<Vec<(f64, f64)>> = Vec::new();
    let (mut gx, mut gy): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let (rwymin, rwymax) = (frame.1, frame.3);
    for i in 0..n {
        gx.push(x[i]);
        gy.push(y[i]);
        let last = gy[gy.len() - 1];
        if last < rwymin || last > rwymax {
            if gx.len() > 2 {
                let (mut sx, mut sy) = (gx.clone(), gy.clone());
                smooth(&mut sx, &mut sy, &mut zero, &mut raw);
            }
            let (lx, ly) = (gx[gx.len() - 1], gy[gy.len() - 1]);
            gx = vec![lx];
            gy = vec![ly];
        }
    }
    if gx.len() > 1 {
        let (mut sx, mut sy) = (gx.clone(), gy.clone());
        smooth(&mut sx, &mut sy, &mut zero, &mut raw);
    }
    let mut out = Vec::new();
    for p in raw {
        let (xs, ys): (Vec<f64>, Vec<f64>) = p.into_iter().unzip();
        clipped_polylines(&xs, &ys, frame, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_like_tpad() {
        let mut out = Vec::new();
        clipped_polylines(&[0.5, 0.5, 0.5, 2.0, 0.5], &[0.2, 0.5, 0.8, 0.8, 0.9], (0.0, 0.0, 1.0, 1.0), &mut out);
        // the run up to the exit, then the re-entering segment alone
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].len(), 4);
        assert_eq!(out[0][3], (1.0, 0.8));
        assert_eq!(out[1][0], (1.0, 0.8 + 0.1 * 1.0 / 1.5));
    }

    #[test]
    fn smooth_passes_through_the_points() {
        let x = [0.0, 1.0, 2.0, 3.0];
        let y = [0.0, 1.0, 0.0, 1.0];
        let lines = smooth_curve(&x, &y, (-1.0, -1.0, 4.0, 2.0));
        let pts: Vec<(f64, f64)> = lines.concat();
        for (&a, &b) in x.iter().zip(&y) {
            assert!(pts.iter().any(|p| (p.0 - a).abs() < 1e-9 && (p.1 - b).abs() < 1e-9), "{a} {b}");
        }
        assert!(pts.len() > 10);
    }
}
