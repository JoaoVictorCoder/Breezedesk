//! Shapes made of lines and curves: the `d` of a `path` element, written like
//! the `d` of an SVG path. Platform independent, used by the renderer and by the
//! editor's pen and point tools.
//!
//! Everything becomes lines and cubic curves with absolute coordinates.

use serde::{Deserialize, Deserializer};

pub type Pt = [f32; 2];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(Pt),
    Line(Pt),
    /// Two control points and the end.
    Cubic(Pt, Pt, Pt),
    Close,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathData(pub Vec<Seg>);

/// Farther than any screen: larger numbers are a mistake, and the rasterizer
/// does not like them.
const FAR: f32 = 100_000.0;

impl PathData {
    pub fn parse(s: &str) -> Result<PathData, String> {
        Parser { s: s.as_bytes(), i: 0 }.path()
    }

    /// The path for drawing, moved by `x`, `y`. None when there is nothing to draw.
    pub fn build(&self, x: f32, y: f32) -> Option<tiny_skia::Path> {
        let mut pb = tiny_skia::PathBuilder::new();
        for s in &self.0 {
            match *s {
                Seg::Move(p) => pb.move_to(x + p[0], y + p[1]),
                Seg::Line(p) => pb.line_to(x + p[0], y + p[1]),
                Seg::Cubic(a, b, p) => pb.cubic_to(x + a[0], y + a[1], x + b[0], y + b[1], x + p[0], y + p[1]),
                Seg::Close => pb.close(),
            }
        }
        pb.finish()
    }
}

/// Short text that reads back as the same shape (to 1/100 of a pixel).
impl std::fmt::Display for PathData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = |v: f32| {
            let r = (v as f64 * 100.0).round() / 100.0;
            if r == 0.0 { 0.0 } else { r } // no "-0"
        };
        for (i, s) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            match *s {
                Seg::Move(p) => write!(f, "M{} {}", n(p[0]), n(p[1]))?,
                Seg::Line(p) => write!(f, "L{} {}", n(p[0]), n(p[1]))?,
                Seg::Cubic(a, b, p) => write!(f, "C{} {} {} {} {} {}", n(a[0]), n(a[1]), n(b[0]), n(b[1]), n(p[0]), n(p[1]))?,
                Seg::Close => f.write_str("Z")?,
            }
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for PathData {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        PathData::parse(&String::deserialize(d)?).map_err(|e| serde::de::Error::custom(format!("invalid path: {e}")))
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn skip(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.i += 1;
        }
    }

    fn number(&mut self) -> Result<f32, String> {
        self.skip();
        let from = self.i;
        let at = |i: usize| self.s.get(i).copied().unwrap_or(0);
        let mut i = from;
        i += matches!(at(i), b'+' | b'-') as usize;
        let mut dot = false;
        // "1.5.5" is 1.5 and .5
        while at(i).is_ascii_digit() || (at(i) == b'.' && !dot) {
            dot |= at(i) == b'.';
            i += 1;
        }
        if matches!(at(i), b'e' | b'E') {
            let sign = matches!(at(i + 1), b'+' | b'-') as usize;
            if at(i + 1 + sign).is_ascii_digit() {
                i += 1 + sign;
                while at(i).is_ascii_digit() {
                    i += 1;
                }
            }
        }
        self.i = i;
        let text = std::str::from_utf8(&self.s[from..i]).unwrap_or("");
        let v: f32 = text.parse().map_err(|_| format!("a number is missing at character {}", from + 1))?;
        if v.abs() <= FAR { Ok(v) } else { Err(format!("{text} is too large")) }
    }

    /// The flags of an arc are one digit, which may touch the next number ("0 01.5").
    fn flag(&mut self) -> Result<bool, String> {
        self.skip();
        let c = self.s.get(self.i).copied();
        self.i += 1;
        match c {
            Some(b'0') => Ok(false),
            Some(b'1') => Ok(true),
            _ => Err(format!("0 or 1 is missing at character {}", self.i)),
        }
    }

    fn path(mut self) -> Result<PathData, String> {
        let mut out = Vec::new();
        let (mut at, mut start): (Pt, Pt) = ([0.0; 2], [0.0; 2]);
        // Control point of the last curve, for S and T.
        let (mut cubic, mut quad): (Option<Pt>, Option<Pt>) = (None, None);
        let mut cmd = 0u8;
        loop {
            self.skip();
            let Some(&c) = self.s.get(self.i) else { break };
            if c.is_ascii_alphabetic() {
                if cmd == 0 && !matches!(c, b'M' | b'm') {
                    return Err("it must start with M".into());
                }
                cmd = c;
                self.i += 1;
            } else if cmd == 0 {
                return Err("it must start with M".into());
            } else if matches!(cmd, b'Z' | b'z') {
                return Err(format!("unexpected text at character {}", self.i + 1));
            }
            // After Z a new part may begin without M, where the last one began.
            if matches!(out.last(), Some(Seg::Close)) && !matches!(cmd.to_ascii_uppercase(), b'M' | b'Z') {
                out.push(Seg::Move(start));
            }
            let from = if cmd.is_ascii_lowercase() { at } else { [0.0; 2] };
            let mirror = |c: Option<Pt>| c.map_or(at, |c| [2.0 * at[0] - c[0], 2.0 * at[1] - c[1]]);
            let (mut next_cubic, mut next_quad) = (None, None);
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    at = self.point(from)?;
                    start = at;
                    out.push(Seg::Move(at));
                    // More pairs are lines.
                    cmd = if cmd == b'm' { b'l' } else { b'L' };
                }
                b'L' => {
                    at = self.point(from)?;
                    out.push(Seg::Line(at));
                }
                b'H' => {
                    at[0] = near(from[0] + self.number()?)?;
                    out.push(Seg::Line(at));
                }
                b'V' => {
                    at[1] = near(from[1] + self.number()?)?;
                    out.push(Seg::Line(at));
                }
                u @ (b'C' | b'S') => {
                    let a = if u == b'C' { self.point(from)? } else { mirror(cubic) };
                    let b = self.point(from)?;
                    at = self.point(from)?;
                    next_cubic = Some(b);
                    out.push(Seg::Cubic(a, b, at));
                }
                u @ (b'Q' | b'T') => {
                    let q = if u == b'Q' { self.point(from)? } else { mirror(quad) };
                    let to = self.point(from)?;
                    next_quad = Some(q);
                    let third = |p: Pt| [p[0] + (q[0] - p[0]) * 2.0 / 3.0, p[1] + (q[1] - p[1]) * 2.0 / 3.0];
                    out.push(Seg::Cubic(third(at), third(to), to));
                    at = to;
                }
                b'A' => {
                    let (rx, ry, turn) = (self.number()?, self.number()?, self.number()?);
                    let (large, sweep) = (self.flag()?, self.flag()?);
                    let to = self.point(from)?;
                    arc(&mut out, at, [rx.abs(), ry.abs()], turn, large, sweep, to);
                    at = to;
                }
                b'Z' => {
                    if !matches!(out.last(), Some(Seg::Close)) {
                        out.push(Seg::Close);
                    }
                    at = start;
                }
                c => return Err(format!("unknown command {}", c as char)),
            }
            (cubic, quad) = (next_cubic, next_quad);
        }
        if out.is_empty() { Err("it is empty".into()) } else { Ok(PathData(out)) }
    }

    fn point(&mut self, from: Pt) -> Result<Pt, String> {
        Ok([near(from[0] + self.number()?)?, near(from[1] + self.number()?)?])
    }
}

/// Relative steps can add up to somewhere far away too.
fn near(v: f32) -> Result<f32, String> {
    if v.abs() <= FAR { Ok(v) } else { Err("it goes too far away".into()) }
}

/// An elliptical arc as curves (SVG 1.1, appendix F.6).
fn arc(out: &mut Vec<Seg>, from: Pt, r: Pt, turn: f32, large: bool, sweep: bool, to: Pt) {
    if r[0] < 1e-3 || r[1] < 1e-3 || from == to {
        out.push(Seg::Line(to));
        return;
    }
    let (sin, cos) = (turn as f64).to_radians().sin_cos();
    let (x0, y0, x1, y1) = (from[0] as f64, from[1] as f64, to[0] as f64, to[1] as f64);
    let (mut rx, mut ry) = (r[0] as f64, r[1] as f64);
    let (dx, dy) = ((x0 - x1) / 2.0, (y0 - y1) / 2.0);
    let (px, py) = (cos * dx + sin * dy, cos * dy - sin * dx);
    // Too small to reach the end: as large as needed.
    let need = (px / rx).powi(2) + (py / ry).powi(2);
    if need > 1.0 {
        rx *= need.sqrt();
        ry *= need.sqrt();
    }
    let (a, b) = ((rx * py).powi(2), (ry * px).powi(2));
    let k = (((rx * ry).powi(2) - a - b) / (a + b)).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let (cx, cy) = (k * rx * py / ry, -k * ry * px / rx);
    let center = [cos * cx - sin * cy + (x0 + x1) / 2.0, sin * cx + cos * cy + (y0 + y1) / 2.0];
    let angle = |x: f64, y: f64| y.atan2(x);
    let a0 = angle((px - cx) / rx, (py - cy) / ry);
    let mut span = angle((-px - cx) / rx, (-py - cy) / ry) - a0;
    let full = std::f64::consts::TAU;
    if sweep && span < 0.0 {
        span += full;
    } else if !sweep && span > 0.0 {
        span -= full;
    }
    let n = (span.abs() / (full / 4.0) - 1e-6).ceil().clamp(1.0, 4.0) as usize;
    let step = span / n as f64;
    let h = 4.0 / 3.0 * (step / 4.0).tan();
    let map = |x: f64, y: f64| [(center[0] + cos * rx * x - sin * ry * y) as f32, (center[1] + sin * rx * x + cos * ry * y) as f32];
    for i in 0..n {
        let ((s0, c0), (s1, c1)) = ((a0 + step * i as f64).sin_cos(), (a0 + step * (i + 1) as f64).sin_cos());
        let end = if i + 1 == n { to } else { map(c1, s1) };
        out.push(Seg::Cubic(map(c0 - h * s0, s0 + h * c0), map(c1 + h * s1, s1 - h * c1), end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(s: &str) -> String {
        PathData::parse(s).unwrap_or_else(|e| panic!("{s}: {e}")).to_string()
    }

    #[test]
    fn svg_paths() {
        assert_eq!(same("M0 0 10 0 10 10z"), "M0 0 L10 0 L10 10 Z");
        assert_eq!(same("m5,5 h10 v-2.5 H0V1"), "M5 5 L15 5 L15 2.5 L0 2.5 L0 1");
        assert_eq!(same("M0 0c1 2 3 4 5 6s7 8 9 10"), "M0 0 C1 2 3 4 5 6 C7 8 12 14 14 16");
        assert_eq!(same("M0 0Q3 3 6 0T12 0"), "M0 0 C2 2 4 2 6 0 C8 -2 10 -2 12 0");
        assert_eq!(same("M1.5.5-1-1e1"), "M1.5 0.5 L-1 -10"); // numbers that touch
        assert_eq!(same("m1 1 1 0z l0 5"), "M1 1 L2 1 Z M1 1 L1 6"); // goes on after closing
        // Half a circle, with flags that touch. It reads back as it was written.
        let half = same("M0 0a5 5 0 0110 0");
        assert!(half.starts_with("M0 0 C0 -2.76 2.24 -5 5 -5 C"), "{half}");
        assert!(half.ends_with(" 10 0"), "{half}");
        assert_eq!(same(&half), half);
        assert_eq!(same("M0 0A0 5 0 0 1 9 9"), "M0 0 L9 9");
        // A radius that can't reach the end grows.
        let b = PathData::parse("M0 0A1 1 0 0 1 20 0").unwrap().build(0.0, 0.0).unwrap().compute_tight_bounds().unwrap();
        assert!((b.height() - 10.0).abs() < 0.05, "{b:?}");
    }

    #[test]
    fn mistakes() {
        for s in ["", " ", "10 10", "L1 1", "M", "M1", "M1 x", "M0 0 X1", "M0 0L1e40 0", "M0 0z5", "M0 0A1 1 0 2 0 1 1", "M0 0 é", "M0 0 L. 1", "M0 0 L-", "M0 0 L1e 1"] {
            assert!(PathData::parse(s).is_err(), "{s}");
        }
        assert!(PathData::parse(&format!("M0 0{}", "l90000 0".repeat(3))).is_err());
        // Nothing to draw, but no mistake either.
        assert!(PathData::parse("M5 5").unwrap().build(0.0, 0.0).is_none());
        assert_eq!(same("M0 0 zZz"), "M0 0 Z");
    }
}
