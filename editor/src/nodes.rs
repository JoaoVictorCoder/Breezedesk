//! The points of a path, as the pen and the point editor see them: each point
//! has up to two handles that bend the lines beside it.

use breezedesk_engine::path::{PathData, Pt, Seg};
use eframe::egui::{pos2, Pos2, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub p: Pos2,
    /// Handle towards the previous point, and towards the next.
    pub into: Option<Pos2>,
    pub out: Option<Pos2>,
}

impl Node {
    pub fn corner(p: Pos2) -> Node {
        Node { p, into: None, out: None }
    }

    /// Both handles in one line: the curve goes through without a corner.
    pub fn smooth(&self) -> bool {
        match (self.into, self.out) {
            (Some(a), Some(b)) => {
                let (a, b) = (a - self.p, b - self.p);
                a.length() > 0.01 && b.length() > 0.01 && (a.normalized() + b.normalized()).length() < 0.05
            }
            _ => false,
        }
    }

    pub fn shift(&mut self, by: Vec2) {
        self.p += by;
        self.into = self.into.map(|h| h + by);
        self.out = self.out.map(|h| h + by);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub nodes: Vec<Node>,
    pub closed: bool,
}

/// A point of a path: (part, point).
pub type At = (usize, usize);

/// The path as points, in widget coordinates.
pub fn read(d: &PathData, x: f32, y: f32) -> Vec<Part> {
    let pos = |p: Pt| pos2(x + p[0], y + p[1]);
    let mut parts: Vec<Part> = Vec::new();
    for s in &d.0 {
        if let Seg::Move(p) = s {
            parts.push(Part { nodes: vec![Node::corner(pos(*p))], closed: false });
            continue;
        }
        let Some(part) = parts.last_mut() else { continue };
        match *s {
            Seg::Line(p) => part.nodes.push(Node::corner(pos(p))),
            Seg::Cubic(a, b, p) => {
                let (a, b, p) = (pos(a), pos(b), pos(p));
                if let Some(last) = part.nodes.last_mut().filter(|n| n.p != a) {
                    last.out = Some(a);
                }
                part.nodes.push(Node { p, into: (b != p).then_some(b), out: None });
            }
            Seg::Close => {
                part.closed = true;
                // It often ends where it began: that is one point, not two.
                let n = part.nodes.len();
                if n > 2 && (part.nodes[0].p - part.nodes[n - 1].p).length() < 0.02 {
                    part.nodes[0].into = part.nodes[n - 1].into;
                    part.nodes.pop();
                }
            }
            Seg::Move(_) => {}
        }
    }
    parts
}

pub fn write(parts: &[Part]) -> PathData {
    let pt = |p: Pos2| [p.x, p.y];
    let mut out = Vec::new();
    for part in parts.iter().filter(|p| !p.nodes.is_empty()) {
        out.push(Seg::Move(pt(part.nodes[0].p)));
        for i in 0..part.segments() {
            let [a, b, c, d] = part.curve(i);
            let last = part.closed && i + 1 == part.nodes.len();
            if a != b || c != d {
                out.push(Seg::Cubic(pt(b), pt(c), pt(d)));
            } else if !last {
                out.push(Seg::Line(pt(d)));
            }
        }
        if part.closed {
            out.push(Seg::Close);
        }
    }
    PathData(out)
}

impl Part {
    pub fn segments(&self) -> usize {
        if self.closed && self.nodes.len() > 1 { self.nodes.len() } else { self.nodes.len().saturating_sub(1) }
    }

    /// The line after point `i`, as a curve.
    pub fn curve(&self, i: usize) -> [Pos2; 4] {
        let (a, b) = (&self.nodes[i], &self.nodes[(i + 1) % self.nodes.len()]);
        [a.p, a.out.unwrap_or(a.p), b.into.unwrap_or(b.p), b.p]
    }

    fn straight(&self, i: usize) -> bool {
        let [a, b, c, d] = self.curve(i);
        a == b && c == d
    }

    /// The outline as short straight lines.
    pub fn outline(&self) -> Vec<Pos2> {
        let mut out: Vec<Pos2> = self.nodes.first().map(|n| n.p).into_iter().collect();
        for i in 0..self.segments() {
            let c = self.curve(i);
            let steps = if self.straight(i) { 1 } else { STEPS };
            out.extend((1..=steps).map(|k| bezier(c, k as f32 / steps as f32)));
        }
        out
    }

    /// Adds a point on the line after point `i`, without changing the shape.
    pub fn split(&mut self, i: usize, t: f32) {
        let straight = self.straight(i);
        let [a, b, c, d] = self.curve(i);
        let mid = |p: Pos2, q: Pos2| p + (q - p) * t;
        let (ab, bc, cd) = (mid(a, b), mid(b, c), mid(c, d));
        let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
        let next = (i + 1) % self.nodes.len();
        let new = if straight {
            Node::corner(mid(a, d))
        } else {
            self.nodes[i].out = Some(ab);
            self.nodes[next].into = Some(cd);
            Node { p: mid(abc, bcd), into: Some(abc), out: Some(bcd) }
        };
        self.nodes.insert(i + 1, new);
    }

    /// Corner ↔ smooth curve.
    pub fn toggle(&mut self, i: usize) {
        let n = self.nodes.len();
        let node = self.nodes[i];
        if node.into.is_some() || node.out.is_some() {
            self.nodes[i] = Node::corner(node.p);
            return;
        }
        let before = if i > 0 { Some(i - 1) } else { self.closed.then(|| n - 1) };
        let after = if i + 1 < n { Some(i + 1) } else { self.closed.then_some(0) };
        let (b, a) = (before.map_or(node.p, |k| self.nodes[k].p), after.map_or(node.p, |k| self.nodes[k].p));
        let along = (a - b).normalized();
        self.nodes[i].into = before.map(|_| node.p - along * (b - node.p).length() / 3.0);
        self.nodes[i].out = after.map(|_| node.p + along * (a - node.p).length() / 3.0);
    }
}

const STEPS: usize = 24;

fn bezier([a, b, c, d]: [Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    (a.to_vec2() * (u * u * u) + b.to_vec2() * (3.0 * u * u * t) + c.to_vec2() * (3.0 * u * t * t) + d.to_vec2() * (t * t * t)).to_pos2()
}

/// The place on the lines closest to `p`: (distance, part, line, how far along it).
pub fn nearest(parts: &[Part], p: Pos2) -> Option<(f32, usize, usize, f32)> {
    let mut best: Option<(f32, usize, usize, f32)> = None;
    for (k, part) in parts.iter().enumerate() {
        for i in 0..part.segments() {
            let c = part.curve(i);
            let steps = if part.straight(i) { 1 } else { STEPS };
            let mut from = c[0];
            for s in 0..steps {
                let to = bezier(c, (s + 1) as f32 / steps as f32);
                let d = to - from;
                let along = if d.length_sq() > 0.0 { ((p - from).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
                let far = (from + d * along - p).length();
                if best.is_none_or(|b| far < b.0) {
                    best = Some((far, k, i, (s as f32 + along) / steps as f32));
                }
                from = to;
            }
        }
    }
    best
}

/// Whether `p` is in the filled area (open parts are filled as if closed).
pub fn inside(parts: &[Part], p: Pos2) -> bool {
    let mut winding = 0;
    for part in parts {
        let line = part.outline();
        for i in 0..line.len() {
            let (a, b) = (line[i], line[(i + 1) % line.len()]);
            if (a.y <= p.y) != (b.y <= p.y) && a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) > p.x {
                winding += if a.y < b.y { 1 } else { -1 };
            }
        }
    }
    winding != 0
}

/// Takes points away. Parts left with fewer than two vanish.
pub fn remove(parts: &mut Vec<Part>, at: At) {
    if let Some(part) = parts.get_mut(at.0).filter(|p| at.1 < p.nodes.len()) {
        part.nodes.remove(at.1);
        if part.nodes.len() < 3 {
            part.closed &= part.nodes.iter().any(|n| n.into.is_some() || n.out.is_some());
        }
    }
    parts.retain(|p| p.nodes.len() > 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(s: &str) -> Vec<Part> {
        read(&PathData::parse(s).unwrap(), 0.0, 0.0)
    }

    #[test]
    fn points_read_back_the_same() {
        for s in ["M0 0 L10 0 L10 10 Z", "M0 0 C1 2 3 4 5 6 L9 9", "M0 0 L5 5 M10 10 C11 11 12 12 13 10 Z", "M5 0 C8 0 10 2 10 5 C10 8 8 10 5 10 C2 10 0 8 0 5 C0 2 2 0 5 0 Z"] {
            assert_eq!(write(&parts(s)).to_string(), s);
        }
        assert_eq!(parts("M5 0 C8 0 10 2 10 5 C10 8 8 10 5 10 C2 10 0 8 0 5 C0 2 2 0 5 0 Z")[0].nodes.len(), 4);
        assert_eq!(write(&parts("M0 0 L10 0 L10 10 L0 0 Z")).to_string(), "M0 0 L10 0 L10 10 Z");
    }

    #[test]
    fn adding_a_point_keeps_the_shape() {
        let mut p = parts("M0 0 C0 40 40 40 40 0");
        let before = p[0].outline();
        p[0].split(0, 0.5);
        assert_eq!(p[0].nodes.len(), 3);
        assert!((p[0].nodes[1].p - pos2(20.0, 30.0)).length() < 0.001 && p[0].nodes[1].smooth());
        for q in before {
            assert!(nearest(&p, q).unwrap().0 < 0.1);
        }
        let mut p = parts("M0 0 L10 0 L10 10 Z");
        p[0].split(2, 0.5); // the line that closes it
        assert_eq!(write(&p).to_string(), "M0 0 L10 0 L10 10 L5 5 Z");
    }

    #[test]
    fn corners_and_curves() {
        let mut p = parts("M0 0 L30 0 L60 0 L60 60");
        p[0].toggle(2);
        assert!(p[0].nodes[2].smooth());
        p[0].toggle(2);
        assert_eq!(write(&p).to_string(), "M0 0 L30 0 L60 0 L60 60");
        p[0].toggle(0); // an end has one handle only
        assert!(p[0].nodes[0].into.is_none() && p[0].nodes[0].out.is_some());
    }

    #[test]
    fn finding_and_removing() {
        let mut p = parts("M0 0 L40 0 L40 40 L0 40 Z");
        assert!(inside(&p, pos2(20.0, 20.0)) && !inside(&p, pos2(50.0, 20.0)) && !inside(&p, pos2(-1.0, 20.0)));
        let (d, part, line, t) = nearest(&p, pos2(43.0, 10.0)).unwrap();
        assert_eq!((d, part, line, t), (3.0, 0, 1, 0.25));
        remove(&mut p, (0, 1));
        assert!(!inside(&p, pos2(30.0, 10.0)) && p[0].closed);
        remove(&mut p, (0, 0));
        assert!(!p[0].closed);
        remove(&mut p, (0, 0));
        assert!(p.is_empty() && nearest(&p, Pos2::ZERO).is_none());
        remove(&mut p, (3, 3));
    }
}
