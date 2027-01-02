//! Moving, resizing, turning and lining up elements: the arithmetic behind the
//! canvas, without any drawing. It changes the numbers in the TOML tables, each
//! type of element in its own way, and keeps them whole where it can.

use breezedesk_engine::path::{PathData, Pt, Seg};
use eframe::egui::{emath::Rot2, pos2, vec2, Pos2, Rect, Vec2};
use toml_edit::{value, DocumentMut, Table};

// ------------------------------------------------------------------ tables

pub fn num(tb: &Table, k: &str) -> Option<f64> {
    tb.get(k).and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
}

/// Whole pixels, keeping the comments around the number.
pub fn set_num(tb: &mut Table, k: &str, n: f64) {
    let n = n.round() as i64;
    match tb.get_mut(k).and_then(|i| i.as_value_mut()) {
        Some(v) => crate::controls::set_value(v, n.into()),
        None => tb[k] = value(n),
    }
}

pub fn element(doc: &DocumentMut, i: usize) -> Option<&Table> {
    doc.get("element")?.as_array_of_tables()?.get(i)
}

pub fn element_mut(doc: &mut DocumentMut, i: usize) -> Option<&mut Table> {
    doc.get_mut("element")?.as_array_of_tables_mut()?.get_mut(i)
}

pub fn kind(tb: &Table) -> &str {
    tb.get("type").and_then(|v| v.as_str()).unwrap_or("")
}

/// Protected in the editor: the mouse does not select or move it.
pub fn locked(tb: &Table) -> bool {
    tb.get("locked").and_then(|v| v.as_bool()).unwrap_or(false)
}

/// Degrees, or None when it is an expression (a clock's hand).
pub fn angle(tb: &Table) -> Option<f64> {
    if tb.contains_key("rotate") { num(tb, "rotate") } else { Some(0.0) }
}

pub fn set_angle(tb: &mut Table, deg: f64) {
    let deg = (deg.round() + 180.0).rem_euclid(360.0) - 180.0;
    if deg == 0.0 && !tb.contains_key("rotate_center") {
        tb.remove("rotate");
    } else {
        set_num(tb, "rotate", deg);
    }
}

pub fn path(tb: &Table) -> Option<PathData> {
    PathData::parse(tb.get("d")?.as_str()?).ok()
}

/// Writes a path given in widget coordinates, as close as possible to `x`, `y`.
pub fn set_path(tb: &mut Table, d: &PathData, x: f64, y: f64) {
    let (x, y) = (x.round(), y.round());
    let text = map_path(d, |p| [p[0] - x as f32, p[1] - y as f32]).to_string();
    set_num(tb, "x", x);
    set_num(tb, "y", y);
    match tb.get_mut("d").and_then(|i| i.as_value_mut()) {
        Some(v) => crate::controls::set_value(v, text.into()),
        None => tb["d"] = value(text),
    }
}

pub fn map_path(d: &PathData, f: impl Fn(Pt) -> Pt) -> PathData {
    PathData(
        d.0.iter()
            .map(|s| match *s {
                Seg::Move(p) => Seg::Move(f(p)),
                Seg::Line(p) => Seg::Line(f(p)),
                Seg::Cubic(a, b, p) => Seg::Cubic(f(a), f(b), f(p)),
                Seg::Close => Seg::Close,
            })
            .collect(),
    )
}

/// An oval that fills `r`, as four curves.
pub fn ellipse(r: Rect) -> PathData {
    let (c, h) = (r.center(), r.size() / 2.0);
    let k = 0.552_284_8_f32;
    let p = |x: f32, y: f32| [c.x + x * h.x, c.y + y * h.y];
    PathData(vec![
        Seg::Move(p(0.0, -1.0)),
        Seg::Cubic(p(k, -1.0), p(1.0, -k), p(1.0, 0.0)),
        Seg::Cubic(p(1.0, k), p(k, 1.0), p(0.0, 1.0)),
        Seg::Cubic(p(-k, 1.0), p(-1.0, k), p(-1.0, 0.0)),
        Seg::Cubic(p(-1.0, -k), p(-k, -1.0), p(0.0, -1.0)),
        Seg::Close,
    ])
}

// ------------------------------------------------------------------ shapes

/// Where an element was drawn: its box before turning, and how it is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    /// Degrees, clockwise.
    pub angle: f32,
    pub center: Pos2,
}

impl Shape {
    pub fn flat(rect: Rect) -> Shape {
        Shape { rect, angle: 0.0, center: rect.center() }
    }

    fn turn(&self, back: bool) -> Rot2 {
        Rot2::from_angle(if back { -self.angle } else { self.angle }.to_radians())
    }

    /// From the element's own, straight coordinates to where it is seen.
    pub fn out(&self, p: Pos2) -> Pos2 {
        self.center + self.turn(false) * (p - self.center)
    }

    /// The opposite: where a point seen in the widget is in the straight element.
    pub fn back(&self, p: Pos2) -> Pos2 {
        self.center + self.turn(true) * (p - self.center)
    }

    /// The corners as seen, clockwise from the top left.
    pub fn corners(&self, grow: f32) -> [Pos2; 4] {
        let r = self.rect.expand(grow);
        [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(|p| self.out(p))
    }

    /// The straight box around what is seen.
    pub fn around(&self) -> Rect {
        if self.angle == 0.0 { self.rect } else { Rect::from_points(&self.corners(0.0)) }
    }

    pub fn contains(&self, p: Pos2, slack: f32) -> bool {
        self.rect.expand(slack).contains(self.back(p))
    }
}

pub fn union(shapes: impl IntoIterator<Item = Shape>) -> Option<Rect> {
    shapes.into_iter().map(|s| s.around()).reduce(|a, b| a.union(b))
}

// ------------------------------------------------------------------ moving

fn shift_center(tb: &mut Table, start: &Table, f: impl Fn(Pos2) -> Pos2) {
    let center: Vec<f64> = start.get("rotate_center").and_then(|i| i.as_array()).into_iter().flatten().filter_map(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64))).collect();
    if let [x, y] = center[..] {
        let p = f(pos2(x as f32, y as f32));
        tb["rotate_center"] = value(toml_edit::Array::from_iter([p.x.round() as i64, p.y.round() as i64]));
    }
}

/// Moves an element `by` pixels from where `start` had it.
pub fn move_by(tb: &mut Table, start: &Table, by: Vec2) {
    for (k, d) in [("x", by.x), ("y", by.y)] {
        set_num(tb, k, num(start, k).unwrap_or(0.0) + d as f64);
    }
    // The point it turns around goes along.
    shift_center(tb, start, |p| p + by);
}

// ------------------------------------------------------------------ resizing

/// A handle on the box: -1 is the left or top side, 1 the right or bottom, 0 neither.
pub type Side = (i8, i8);

const CORNERS: [Side; 4] = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
const SIDES: [Side; 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

/// The handles that make sense for an element.
pub fn handles(tb: &Table) -> Vec<Side> {
    let mut h = CORNERS.to_vec();
    match kind(tb) {
        "text" if !(tb.contains_key("wrap") || tb.contains_key("max_width")) => {}
        "text" => h.extend([(1, 0), (-1, 0)]),
        "ring" => {}
        _ => h.extend(SIDES),
    }
    h
}

/// Whether a corner keeps the proportions. `shift` is pressed.
pub fn keeps_shape(tb: &Table, shift: bool) -> bool {
    match kind(tb) {
        "text" | "ring" => true,
        "image" => !shift,
        _ => shift,
    }
}

/// The box after dragging `side` by `by`. The opposite side stands still.
pub fn stretch(r: Rect, side: Side, by: Vec2, keep: bool) -> Rect {
    let (hx, hy) = (side.0 as f32, side.1 as f32);
    let (w, h) = (r.width().max(0.01), r.height().max(0.01));
    let mut size = vec2((w + hx * by.x).max(1.0), (h + hy * by.y).max(1.0));
    if keep && hx != 0.0 && hy != 0.0 {
        // The axis that moved the most decides.
        let (kx, ky) = (size.x / w, size.y / h);
        let k = if (kx - 1.0).abs() > (ky - 1.0).abs() { kx } else { ky };
        size = vec2(w * k, h * k);
    }
    let left = if hx < 0.0 { r.right() - size.x } else { r.left() };
    let top = if hy < 0.0 { r.bottom() - size.y } else { r.top() };
    Rect::from_min_size(pos2(left, top), size)
}

/// Resizes an element, drawn in `from` when the drag began, to fill `to`.
/// `side` is the handle: what is opposite to it stands still when the element
/// can't have that exact size. `group`: it is being resized along with others.
pub fn fit(tb: &mut Table, start: &Table, from: Rect, to: Rect, side: Side, group: bool) {
    let pin = vec2(0.5 - side.0 as f32 / 2.0, 0.5 - side.1 as f32 / 2.0);
    let held = to.min + to.size() * pin;
    let at = |size: Vec2| Rect::from_min_size(held - size * pin, size);
    let n = |k: &str| num(start, k);
    let (sx, sy) = (to.width() / from.width().max(0.01), to.height() / from.height().max(0.01));
    match kind(start) {
        "text" => {
            let wrap = ["wrap", "max_width"].into_iter().find(|k| start.contains_key(k));
            let r = if side.1 == 0 {
                // Only the width where the lines break.
                let w = (wrap.and_then(n).unwrap_or(from.width() as f64) + (to.width() - from.width()) as f64).max(20.0);
                set_num(tb, wrap.unwrap_or("wrap"), w);
                // Lines may end before that width: it is that width that grows, to the side pulled.
                let by = w as f32 - wrap.and_then(n).unwrap_or(from.width() as f64) as f32;
                let along = match start.get("align").and_then(|v| v.as_str()) {
                    Some("center") => 0.5,
                    Some("right") => 1.0,
                    _ => 0.0,
                };
                let moved = if side.0 < 0 { by * (along - 1.0) } else { by * along };
                set_num(tb, "x", n("x").unwrap_or(0.0) + moved as f64);
                return;
            } else {
                let size = n("size").unwrap_or(14.0);
                let new = (size * sy as f64).clamp(6.0, 400.0).round();
                set_num(tb, "size", new);
                let k = new / size.max(0.01);
                if let Some(w) = wrap {
                    set_num(tb, w, (n(w).unwrap_or(0.0) * k).max(20.0));
                }
                at(from.size() * k as f32)
            };
            let x = match start.get("align").and_then(|v| v.as_str()) {
                Some("center") => r.center().x,
                Some("right") => r.right(),
                _ => r.left(),
            };
            set_num(tb, "x", x as f64);
            set_num(tb, "y", r.top() as f64);
        }
        "ring" => {
            let t = n("thickness").unwrap_or(6.0);
            let radius = ((to.width().min(to.height()) as f64 - t) / 2.0).round().max(4.0);
            set_num(tb, "radius", radius);
            let r = at(Vec2::splat((2.0 * radius + t) as f32));
            set_num(tb, "x", r.center().x as f64);
            set_num(tb, "y", r.center().y as f64);
        }
        "path" => {
            if let Some(d) = path(start) {
                let (x, y) = (n("x").unwrap_or(0.0) as f32, n("y").unwrap_or(0.0) as f32);
                let map = |p: Pt| [to.left() + (x + p[0] - from.left()) * sx, to.top() + (y + p[1] - from.top()) * sy];
                let o = map([0.0; 2]);
                set_path(tb, &map_path(&d, map), o[0] as f64, o[1] as f64);
            }
        }
        ty => {
            set_num(tb, "x", to.left() as f64);
            set_num(tb, "y", to.top() as f64);
            // With only one side in the file, a picture's other side follows its shape.
            let (w, h) = (start.contains_key("w"), start.contains_key("h"));
            let free = ty != "image" || (sx - sy).abs() > 0.01;
            if w || !h || free {
                set_num(tb, "w", to.width().max(1.0) as f64);
            }
            if h || free {
                set_num(tb, "h", to.height().max(1.0) as f64);
            }
        }
    }
    if group {
        shift_center(tb, start, |p| to.min + (p - from.min) * vec2(sx, sy));
    }
}

/// Resizes one element with the mouse `by` pixels away from where it took `side`.
pub fn resize(tb: &mut Table, start: &Table, shape: Shape, side: Side, by: Vec2, keep: bool) {
    let mut to = stretch(shape.rect, side, shape.turn(true) * by, keep);
    if shape.angle != 0.0 && !start.contains_key("rotate_center") {
        // It turns around its middle, which moves as it grows: put back the
        // corner that should have stayed in place.
        let d = to.center() - shape.rect.center();
        to = to.translate(shape.turn(false) * d - d);
    }
    fit(tb, start, shape.rect, to, side, false);
}

/// Mirrors a path inside its box.
pub fn flip(tb: &mut Table, r: Rect, sideways: bool) {
    let start = tb.clone();
    if let Some(d) = path(&start) {
        let (x, y) = (num(&start, "x").unwrap_or(0.0), num(&start, "y").unwrap_or(0.0));
        let map = |p: Pt| {
            let (px, py) = (x as f32 + p[0], y as f32 + p[1]);
            if sideways { [r.left() + r.right() - px, py] } else { [px, r.top() + r.bottom() - py] }
        };
        set_path(tb, &map_path(&d, map), x, y);
    }
}

// ------------------------------------------------------------------ lining up

/// Small push that puts one of `xs` and one of `ys` on an edge or the middle of
/// the others, when closer than `near`. Returns the push and the lines to show.
pub fn line_up(xs: &[f32], ys: &[f32], others: &[Rect], near: f32) -> (Vec2, Option<f32>, Option<f32>) {
    let axis = |mine: &[f32], theirs: Vec<f32>| {
        let mut best: Option<(f32, f32)> = None;
        for a in mine {
            for &b in &theirs {
                if (b - a).abs() <= near && best.is_none_or(|(d, _)| (b - a).abs() < d.abs()) {
                    best = Some((b - a, b));
                }
            }
        }
        best
    };
    let x = axis(xs, others.iter().flat_map(|o| [o.left(), o.center().x, o.right()]).collect());
    let y = axis(ys, others.iter().flat_map(|o| [o.top(), o.center().y, o.bottom()]).collect());
    (vec2(x.map_or(0.0, |b| b.0), y.map_or(0.0, |b| b.0)), x.map(|b| b.1), y.map(|b| b.1))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
    /// The same space between all of them.
    SpreadX,
    SpreadY,
}

/// How far each box moves: one alone lines up with `page`, many with each other.
pub fn align(boxes: &[Rect], page: Rect, how: Align) -> Vec<Vec2> {
    let all = match boxes {
        [_] => page,
        _ => boxes.iter().copied().reduce(|a, b| a.union(b)).unwrap_or(page),
    };
    if matches!(how, Align::SpreadX | Align::SpreadY) {
        let side = how == Align::SpreadX;
        let (lo, len) = (|r: &Rect| if side { r.left() } else { r.top() }, |r: &Rect| if side { r.width() } else { r.height() });
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        let mid = |i: &usize| lo(&boxes[*i]) + len(&boxes[*i]) / 2.0;
        order.sort_by(|a, b| mid(a).total_cmp(&mid(b)));
        let gap = (len(&all) - boxes.iter().map(len).sum::<f32>()) / (boxes.len().max(2) - 1) as f32;
        let mut moves = vec![Vec2::ZERO; boxes.len()];
        let mut at = lo(&all);
        for i in order {
            let d = at - lo(&boxes[i]);
            moves[i] = if side { vec2(d, 0.0) } else { vec2(0.0, d) };
            at += len(&boxes[i]) + gap;
        }
        return moves;
    }
    boxes
        .iter()
        .map(|r| match how {
            Align::Left => vec2(all.left() - r.left(), 0.0),
            Align::Center => vec2(all.center().x - r.center().x, 0.0),
            Align::Right => vec2(all.right() - r.right(), 0.0),
            Align::Top => vec2(0.0, all.top() - r.top()),
            Align::Middle => vec2(0.0, all.center().y - r.center().y),
            _ => vec2(0.0, all.bottom() - r.bottom()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tb(s: &str) -> Table {
        s.parse::<DocumentMut>().unwrap().as_table().clone()
    }

    fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    #[test]
    fn moving_keeps_comments_and_whole_pixels() {
        let start = tb("x = 10 # left\ny = 5.5\nrotate_center = [20, 30]\n");
        let mut t = start.clone();
        move_by(&mut t, &start, vec2(3.4, -2.0));
        assert_eq!(t.to_string(), "x = 13 # left\ny = 4\nrotate_center = [23, 28]\n");
        move_by(&mut t, &start, Vec2::ZERO); // back where it began: nothing adds up
        assert_eq!(t["x"].as_integer(), Some(10));
    }

    #[test]
    fn stretching_a_box() {
        let b = r(10.0, 10.0, 40.0, 20.0);
        assert_eq!(stretch(b, (1, 1), vec2(5.0, 6.0), false), r(10.0, 10.0, 45.0, 26.0));
        assert_eq!(stretch(b, (-1, -1), vec2(5.0, 6.0), false), r(15.0, 16.0, 35.0, 14.0));
        assert_eq!(stretch(b, (0, -1), vec2(5.0, -6.0), false), r(10.0, 4.0, 40.0, 26.0));
        assert_eq!(stretch(b, (-1, 1), vec2(-40.0, 0.0), true), r(-30.0, 10.0, 80.0, 40.0));
        assert_eq!(stretch(b, (1, 0), vec2(-400.0, 0.0), false).width(), 1.0); // never inside out
    }

    #[test]
    fn each_type_resizes_its_own_way() {
        let go = |s: &str, side: Side, by: Vec2| {
            let start = tb(s);
            let mut t = start.clone();
            resize(&mut t, &start, Shape::flat(r(0.0, 0.0, 100.0, 20.0)), side, by, keeps_shape(&start, false));
            t.to_string()
        };
        assert_eq!(go("type = 'bar'\nx = 0\ny = 0\nw = 100\nh = 20\n", (1, 1), vec2(5.0, 5.0)), "type = 'bar'\nx = 0\ny = 0\nw = 105\nh = 25\n");
        assert_eq!(go("type = 'bar'\nx = 0\ny = 0\nw = 100\nh = 20\n", (-1, 0), vec2(5.0, 5.0)), "type = 'bar'\nx = 5\ny = 0\nw = 95\nh = 20\n");
        assert_eq!(go("type = 'text'\nx = 0\ny = 0\nsize = 14\n", (1, 1), vec2(0.0, 20.0)), "type = 'text'\nx = 0\ny = 0\nsize = 28\n");
        // Pulled from the top left: the bottom right corner stays.
        assert_eq!(go("type = 'text'\nx = 0\ny = 0\nsize = 14\n", (-1, -1), vec2(0.0, -20.0)), "type = 'text'\nx = -100\ny = -20\nsize = 28\n");
        assert_eq!(go("type = 'text'\nalign = 'center'\nx = 50\ny = 0\nsize = 14\n", (1, 1), vec2(0.0, 20.0)), "type = 'text'\nalign = 'center'\nx = 100\ny = 0\nsize = 28\n");
        assert_eq!(go("type = 'text'\nx = 0\nmax_width = 120\n", (1, 0), vec2(9.0, 0.0)), "type = 'text'\nx = 0\nmax_width = 129\n");
        assert_eq!(go("type = 'text'\nx = 0\nwrap = 120\n", (-1, 0), vec2(-9.0, 0.0)), "type = 'text'\nx = -9\nwrap = 129\n");
        // A picture with its own size gets a width; its height follows, unless it is deformed.
        assert_eq!(go("type = 'image'\n", (1, 1), vec2(10.0, 0.0)), "type = 'image'\nx = 0\ny = 0\nw = 110\n");
        assert_eq!(go("type = 'image'\nx = 0\ny = 0\nh = 20\n", (1, 1), vec2(0.0, 10.0)), "type = 'image'\nx = 0\ny = 0\nh = 30\n");
        assert_eq!(go("type = 'image'\nx = 0\ny = 0\nw = 100\n", (0, 1), vec2(0.0, 10.0)), "type = 'image'\nx = 0\ny = 0\nw = 100\nh = 30\n");
        let start = tb("type = 'ring'\nx = 50\ny = 50\nradius = 47\n");
        let mut t = start.clone();
        resize(&mut t, &start, Shape::flat(r(0.0, 0.0, 100.0, 100.0)), (1, 1), vec2(20.0, 3.0), true);
        assert_eq!(t.to_string(), "type = 'ring'\nx = 60\ny = 60\nradius = 57\nthickness = 6\n".replace("thickness = 6\n", ""));
    }

    #[test]
    fn paths_scale_and_flip() {
        let start = tb("type = 'path'\nx = 10\ny = 10\nd = 'M0 0L20 0L20 10'\n");
        let mut t = start.clone();
        fit(&mut t, &start, r(10.0, 10.0, 20.0, 10.0), r(10.0, 5.0, 40.0, 15.0), (1, -1), false);
        assert_eq!(t.to_string(), "type = 'path'\nx = 10\ny = 5\nd = \"M0 0 L40 0 L40 15\"\n");
        let mut t = start.clone();
        flip(&mut t, r(10.0, 10.0, 20.0, 10.0), true);
        assert_eq!(t["d"].as_str(), Some("M20 0 L0 0 L0 10"));
        // A flat line has no height to scale.
        let start = tb("type = 'path'\nx = 0\ny = 10\nd = 'M0 0H20'\nborder_width = 2\n");
        let mut t = start.clone();
        fit(&mut t, &start, r(0.0, 9.0, 20.0, 2.0), r(0.0, 9.0, 30.0, 2.0), (1, 0), false);
        assert_eq!((t["d"].as_str(), t["y"].as_integer()), (Some("M0 0 L30 0"), Some(10)));
    }

    #[test]
    fn turned_elements_keep_their_far_corner() {
        let start = tb("type = 'rect'\nx = 0\ny = 0\nw = 100\nh = 40\nrotate = 90\n");
        let s = Shape { rect: r(0.0, 0.0, 100.0, 40.0), angle: 90.0, center: pos2(50.0, 20.0) };
        assert!(s.contains(pos2(50.0, 60.0), 0.0) && !s.contains(pos2(95.0, 20.0), 0.0));
        assert!((s.around().height() - 100.0).abs() < 0.01);
        assert!((s.back(s.out(pos2(3.0, 4.0))) - pos2(3.0, 4.0)).length() < 0.001);
        let far = s.out(pos2(0.0, 20.0));
        // Turned a quarter, its right side points down.
        let mut t = start.clone();
        resize(&mut t, &start, s, (1, 0), vec2(0.0, 20.0), false);
        assert_eq!((t["w"].as_integer(), t["h"].as_integer()), (Some(120), Some(40)));
        let now = r(num(&t, "x").unwrap() as f32, num(&t, "y").unwrap() as f32, 120.0, 40.0);
        let after = Shape { rect: now, angle: 90.0, center: now.center() }.out(now.left_center());
        assert!((after - far).length() < 1.0, "{far} {after}");
        let mut t = start.clone();
        set_angle(&mut t, 360.0);
        assert!(!t.contains_key("rotate") && angle(&t) == Some(0.0));
        set_angle(&mut t, 200.0);
        assert_eq!(angle(&t), Some(-160.0));
        assert_eq!(angle(&tb("rotate = 'second * 6'")), None);
    }

    #[test]
    fn lining_up() {
        let whole = r(0.0, 0.0, 200.0, 100.0);
        let go = |b: Rect, others: &[Rect]| line_up(&[b.left(), b.center().x, b.right()], &[b.top(), b.center().y, b.bottom()], others, 4.0);
        // Near the middle of the widget, horizontally only.
        assert_eq!(go(r(73.0, 20.0, 50.0, 10.0), &[whole]), (vec2(2.0, 0.0), Some(100.0), None));
        // The nearest line wins.
        let (push, x, _) = go(r(41.0, 20.0, 10.0, 10.0), &[r(40.0, 60.0, 30.0, 10.0), r(43.0, 80.0, 5.0, 5.0)]);
        assert_eq!((push.x, x), (-0.5, Some(45.5)));
        assert_eq!(go(r(20.0, 20.0, 10.0, 10.0), &[whole]), (Vec2::ZERO, None, None));
    }

    #[test]
    fn aligning() {
        let page = r(0.0, 0.0, 200.0, 100.0);
        assert_eq!(align(&[r(10.0, 10.0, 20.0, 20.0)], page, Align::Right), [vec2(170.0, 0.0)]);
        let b = [r(10.0, 10.0, 20.0, 20.0), r(50.0, 0.0, 10.0, 10.0), r(90.0, 40.0, 10.0, 10.0)];
        assert_eq!(align(&b, page, Align::Bottom), [vec2(0.0, 20.0), vec2(0.0, 40.0), Vec2::ZERO]);
        // 90 wide, 40 used: 25 between each.
        assert_eq!(align(&b, page, Align::SpreadX), [Vec2::ZERO, vec2(5.0, 0.0), Vec2::ZERO]);
        assert!(align(&[], page, Align::SpreadY).is_empty());
    }
}
