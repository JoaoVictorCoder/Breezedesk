//! The middle of the editor: the widget itself, edited with the mouse as in a
//! vector drawing program. Select, move, resize and turn elements, draw shapes,
//! edit the points of a path, zoom and pan. The changes go to the TOML document
//! (the arithmetic is in geometry.rs, the points of paths in nodes.rs).

use crate::geometry::{self as geo, element, element_mut, locked, Shape, Side};
use crate::i18n::t;
use crate::nodes::{self, At, Node, Part};
use crate::panel::{self, Ask, Op};
use crate::preview::Preview;
use crate::templates;
use crate::ui::{self, icon};
use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use toml_edit::{value, DocumentMut, Table};

pub const ACCENT: Color32 = Color32::from_rgb(56, 152, 255);
const GUIDE: Color32 = Color32::from_rgb(255, 92, 170);
/// Widget pixels between the lines of the grid.
const GRID: f32 = 10.0;
const ZOOMS: std::ops::RangeInclusive<f32> = 0.1..=32.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tool {
    #[default]
    Select,
    Rect,
    Ellipse,
    Line,
    Pen,
    Text,
}

/// Every tool: its key, icon and name.
pub fn tools() -> [(Tool, Key, char, &'static str); 6] {
    [
        (Tool::Select, Key::V, icon::POINTER, t("Selecionar", "Select")),
        (Tool::Rect, Key::R, icon::SQUARE, t("Retângulo", "Rectangle")),
        (Tool::Ellipse, Key::O, icon::CIRCLE, t("Elipse", "Ellipse")),
        (Tool::Line, Key::L, icon::SLASH, t("Linha", "Line")),
        (Tool::Pen, Key::P, icon::PEN, t("Caneta: clique para pontos, arraste para curvas", "Pen: click for points, drag for curves")),
        (Tool::Text, Key::T, icon::TYPE, t("Texto", "Text")),
    ]
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    Move,
    Size(Side),
    Turn,
    /// The widget's own corner.
    Widget,
    Marquee,
    /// A new shape, with the current tool.
    Draw,
    Point(At),
    /// A handle of a point: before it, or after it.
    Bend(At, bool),
    /// The handles of the point just placed with the pen.
    Pen,
}

/// A drag in progress: everything is computed from where it began, so rounding never adds up.
struct Drag {
    grab: Grab,
    /// In widget coordinates.
    from: Pos2,
    /// What is being resized, or the box of everything that moves.
    rect: Rect,
    starts: Vec<(usize, Table, Shape)>,
    parts: Vec<Part>,
    /// What was selected before (a box drawn with Shift adds to it).
    before: Vec<usize>,
    moved: bool,
}

#[derive(Default)]
pub struct Canvas {
    pub tool: Tool,
    drag: Option<Drag>,
    /// The rest of this click is not for what is under it.
    done: bool,
    /// The points of the selected path are shown.
    pub points: bool,
    point: Option<At>,
    /// The path being drawn.
    pen: Option<Part>,
    /// Zoom and how far from the middle; None: as large as fits.
    view: Option<(f32, Vec2)>,
    /// Zoom and top left corner of the last frame.
    shown: (f32, Pos2),
}

/// What happened in a frame.
#[derive(Default)]
pub struct Out {
    pub changed: bool,
    pub ask: Option<Ask>,
}

/// A path that is just one straight line: its two ends are its handles.
fn is_line(parts: &[Part]) -> bool {
    matches!(parts, [p] if p.nodes.len() == 2 && !p.closed && p.nodes.iter().all(|n| n.into.is_none() && n.out.is_none()))
}

fn points_of(tb: &Table) -> Option<Vec<Part>> {
    let at = |k| geo::num(tb, k).unwrap_or(0.0) as f32;
    (geo::kind(tb) == "path").then(|| geo::path(tb)).flatten().map(|d| nodes::read(&d, at("x"), at("y")))
}

/// Writes edited points back. `shape`: as the path was before, so a turned one
/// does not jump when its middle moves.
fn write_points(tb: &mut Table, parts: &[Part], shape: Shape) {
    let d = nodes::write(parts);
    let Some(b) = d.build(0.0, 0.0).and_then(|p| p.compute_tight_bounds()) else { return };
    let mut by = Vec2::ZERO;
    if shape.angle != 0.0 && !tb.contains_key("rotate_center") {
        let c = pos2((b.left() + b.right()) / 2.0, (b.top() + b.bottom()) / 2.0);
        by = shape.out(c) - c;
    }
    let d = geo::map_path(&d, |p| [p[0] + by.x, p[1] + by.y]);
    geo::set_path(tb, &d, (b.left() + by.x).floor() as f64, (b.top() + by.y).floor() as f64);
}

/// The element a click selects: the topmost one, or the next one below when it
/// is selected already (so one behind another can be reached).
fn pick(hits: &[usize], now: Option<usize>) -> Option<usize> {
    match now.and_then(|n| hits.iter().position(|&i| i == n)) {
        Some(at) => hits.get((at + 1) % hits.len()).copied(),
        None => hits.first().copied(),
    }
}

/// The elements under a point of the widget, the topmost first. Locked ones are not there.
fn hits_of(shapes: &[Option<Shape>], paths: &[Option<Vec<Part>>], doc: &DocumentMut, p: Pos2, slack: f32) -> Vec<usize> {
    let hit = |i: &usize| {
        let (Some(s), Some(tb)) = (shapes[*i], element(doc, *i).filter(|tb| !locked(tb))) else { return false };
        let Some(parts) = &paths[*i] else { return s.contains(p, slack) };
        // A path is where it is painted, not its whole box.
        let filled = tb.contains_key("color") || !tb.contains_key("border");
        let reach = (geo::num(tb, "border_width").unwrap_or(1.0) as f32 / 2.0).max(0.0) + slack;
        let q = s.back(p);
        s.contains(p, reach) && (filled && nodes::inside(parts, q) || nodes::nearest(parts, q).is_some_and(|(d, ..)| d <= reach))
    };
    (0..shapes.len()).rev().filter(hit).collect()
}

/// The element a tool makes when dragged from `a` to `b`.
fn drawn(tool: Tool, a: Pos2, b: Pos2) -> Table {
    let r = Rect::from_two_pos(a.round(), b.round());
    let mut tb = Table::new();
    match tool {
        Tool::Ellipse | Tool::Line | Tool::Pen => {
            tb["type"] = value("path");
            let d = if tool == Tool::Ellipse { geo::ellipse(r) } else { nodes::write(&[Part { nodes: vec![Node::corner(a.round()), Node::corner(b.round())], closed: false }]) };
            geo::set_path(&mut tb, &d, r.left() as f64, r.top() as f64);
            paint(&mut tb, tool == Tool::Ellipse);
            // In the list of layers, or everything would be a "free shape".
            tb["name"] = value(if tool == Tool::Ellipse { t("Elipse", "Ellipse") } else { t("Linha", "Line") });
        }
        Tool::Text => {
            tb = templates::new_element("text", 0, 0);
            geo::set_num(&mut tb, "x", r.left() as f64);
            geo::set_num(&mut tb, "y", r.top() as f64);
        }
        _ => {
            tb["type"] = value("rect");
            for (k, v) in [("x", r.left()), ("y", r.top()), ("w", r.width().max(1.0)), ("h", r.height().max(1.0))] {
                geo::set_num(&mut tb, k, v as f64);
            }
            tb["color"] = value("#5AC8FA");
        }
    }
    tb
}

/// Colors for a new path: filled, or just a line.
fn paint(tb: &mut Table, filled: bool) {
    if filled {
        tb["color"] = value("#5AC8FA");
    } else {
        tb["border"] = value("#FFFFFF");
        tb["border_width"] = value(2i64);
    }
}

/// `p` moved so the line from `a` is horizontal, vertical or diagonal.
fn straight(a: Pos2, p: Pos2) -> Pos2 {
    let d = p - a;
    let step = std::f32::consts::FRAC_PI_4;
    a + Vec2::angled((d.angle() / step).round() * step) * d.length()
}

/// `b` moved so the box from `a` is a square.
fn square(a: Pos2, b: Pos2) -> Pos2 {
    let (d, side) = (b - a, (b - a).abs().max_elem());
    a + vec2(side.copysign(d.x), side.copysign(d.y))
}

/// Lines up with the others, or else with the grid. Returns the push and the lines to show.
fn snap(xs: &[f32], ys: &[f32], others: &[Rect], near: f32, grid: bool) -> (Vec2, Option<f32>, Option<f32>) {
    let (mut push, x, y) = geo::line_up(xs, ys, others, near);
    let to_grid = |v: Option<&f32>| v.map_or(0.0, |v| (v / GRID).round() * GRID - v);
    if grid && x.is_none() {
        push.x = to_grid(xs.first());
    }
    if grid && y.is_none() {
        push.y = to_grid(ys.first());
    }
    (push, x, y)
}

/// A soft wallpaper, so transparent widgets look as they do on a desktop.
fn wallpaper(ui: &egui::Ui, r: Rect) {
    let mut mesh = egui::Mesh::default();
    for (p, c) in [(r.left_top(), (38, 52, 92)), (r.right_top(), (70, 56, 110)), (r.right_bottom(), (112, 74, 104)), (r.left_bottom(), (30, 78, 104))] {
        mesh.colored_vertex(p, Color32::from_rgb(c.0, c.1, c.2));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().with_clip_rect(r).add(mesh);
}

/// The grid over the widget, and rulers along the edges of the page.
fn grid_and_rulers(p: &egui::Painter, area: Rect, page: Rect, zoom: f32) {
    let step = if GRID * zoom >= 7.0 { GRID } else { GRID * 5.0 };
    let lines = |from: f32, to: f32| (0..=((to - from) / zoom / step) as i32).map(move |i| (from + i as f32 * step * zoom, i as f32 * step));
    let pen = |v: f32| Stroke::new(1.0_f32, Color32::from_white_alpha(if v % (GRID * 5.0) == 0.0 { 34 } else { 15 }));
    for (x, v) in lines(page.left(), page.right()) {
        p.vline(x, page.y_range(), pen(v));
    }
    for (y, v) in lines(page.top(), page.bottom()) {
        p.hline(page.x_range(), y, pen(v));
    }
    let size = 18.0;
    let (back, ink) = (Color32::from_black_alpha(130), Color32::from_white_alpha(150));
    p.rect_filled(Rect::from_min_size(area.min, vec2(area.width(), size)), 0.0, back);
    p.rect_filled(Rect::from_min_max(area.min + vec2(0.0, size), pos2(area.left() + size, area.bottom())), 0.0, back);
    let step = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0].into_iter().find(|s| s * zoom >= 48.0).unwrap_or(1000.0);
    let marks = |from: f32, to: f32, zero: f32| {
        let first = ((from - zero) / zoom / step).ceil() as i32;
        (first..=((to - zero) / zoom / step).floor() as i32).map(move |i| (zero + i as f32 * step * zoom, i as f32 * step))
    };
    for (x, v) in marks(area.left() + size, area.right(), page.left()) {
        p.vline(x, area.top() + size - 5.0..=area.top() + size, Stroke::new(1.0_f32, ink));
        p.text(pos2(x + 3.0, area.top() + 2.0), egui::Align2::LEFT_TOP, v, egui::FontId::proportional(9.5), ink);
    }
    for (y, v) in marks(area.top() + size, area.bottom(), page.top()) {
        p.hline(area.left() + size - 5.0..=area.left() + size, y, Stroke::new(1.0_f32, ink));
        // Sideways, reading upwards.
        let g = p.layout_no_wrap(v.to_string(), egui::FontId::proportional(9.5), ink);
        let at = pos2(area.left() + 2.0, y - 3.0);
        p.add(egui::epaint::TextShape::new(at, g, ink).with_angle(-std::f32::consts::FRAC_PI_2));
    }
}

fn badge(p: &egui::Painter, center_top: Pos2, text: String) {
    let g = p.layout_no_wrap(text, egui::FontId::proportional(12.0), Color32::WHITE);
    let back = Rect::from_center_size(center_top + vec2(0.0, g.size().y / 2.0 + 2.0), g.size() + vec2(12.0, 4.0));
    p.rect_filled(back, 4.0, ACCENT);
    p.galley(back.min + vec2(6.0, 2.0), g, Color32::WHITE);
}

/// The double arrow closest to a direction.
fn arrows(d: Vec2) -> CursorIcon {
    match (d.angle().to_degrees() / 45.0).round() as i32 & 3 {
        0 => CursorIcon::ResizeHorizontal,
        1 => CursorIcon::ResizeNwSe,
        2 => CursorIcon::ResizeVertical,
        _ => CursorIcon::ResizeNeSw,
    }
}

impl Canvas {
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Another widget, or the file changed under it: what was going on no longer applies.
    pub fn cancel(&mut self) {
        *self = Canvas { view: self.view, shown: self.shown, ..Canvas::default() };
    }

    pub fn reset_view(&mut self) {
        self.view = None;
    }

    pub fn set_tool(&mut self, tool: Tool, doc: &mut DocumentMut, sel: &mut Vec<usize>) -> bool {
        let done = self.finish_pen(doc, sel);
        self.tool = tool;
        self.points = false;
        self.point = None;
        done
    }

    /// Zooms around the middle of the page.
    pub fn zoom_by(&mut self, k: f32) {
        let (zoom, off) = self.view.unwrap_or((self.shown.0, Vec2::ZERO));
        let new = (zoom * k).clamp(*ZOOMS.start(), *ZOOMS.end());
        self.view = Some((new, off * (new / zoom)));
    }

    /// Adds what the pen drew. True if there was something.
    fn finish_pen(&mut self, doc: &mut DocumentMut, sel: &mut Vec<usize>) -> bool {
        let Some(part) = self.pen.take().filter(|p| p.nodes.len() > 1) else { return false };
        let mut tb = Table::new();
        tb["type"] = value("path");
        let closed = part.closed;
        // Written once to have a place, as the middle of something not turned.
        write_points(&mut tb, &[part], Shape::flat(Rect::ZERO));
        if !tb.contains_key("d") {
            return false;
        }
        paint(&mut tb, closed);
        self.add(tb, doc, sel);
        true
    }

    fn add(&mut self, tb: Table, doc: &mut DocumentMut, sel: &mut Vec<usize>) {
        if let Some(i) = panel::push(doc, tb) {
            panel::match_background(doc, i);
            *sel = vec![i];
        }
        self.tool = Tool::Select;
    }

    /// Keys that mean something special now. None: not used here; else whether the widget changed.
    pub fn keys(&mut self, ctx: &egui::Context, doc: &mut DocumentMut, sel: &mut Vec<usize>) -> Option<bool> {
        let hit = |k: Key| ctx.input(|i| i.key_pressed(k) && !i.modifiers.command);
        let undo = ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Z));
        let erase = hit(Key::Delete) || hit(Key::Backspace);
        if let Some(pen) = &mut self.pen {
            if hit(Key::Enter) || hit(Key::Escape) {
                return Some(self.finish_pen(doc, sel));
            }
            if undo || erase {
                pen.nodes.pop();
                if pen.nodes.is_empty() {
                    self.pen = None;
                }
            }
            // Nothing else: the rest would act on something not being looked at.
            return Some(false);
        }
        for (tool, key, ..) in tools() {
            if hit(key) {
                return Some(self.set_tool(tool, doc, sel));
            }
        }
        if hit(Key::Escape) && (self.points || self.tool != Tool::Select) {
            self.points = false;
            self.point = None;
            self.tool = Tool::Select;
            return Some(false);
        }
        let &[i] = &sel[..] else { return None };
        let tb = element_mut(doc, i)?;
        let mut parts = points_of(tb)?;
        if hit(Key::Enter) {
            self.points = !self.points;
            return Some(false);
        }
        let at = self.point.filter(|_| self.points)?;
        let start = Shape::flat(Rect::ZERO);
        if erase {
            self.point = None;
            nodes::remove(&mut parts, at);
            if parts.is_empty() {
                return None; // nothing left: the element goes
            }
            write_points(tb, &parts, start);
            return Some(true);
        }
        let by = arrows_pressed(ctx);
        if by != Vec2::ZERO {
            parts.get_mut(at.0)?.nodes.get_mut(at.1)?.shift(by);
            write_points(tb, &parts, start);
            return Some(true);
        }
        None
    }

    /// Draws the widget and handles the mouse.
    pub fn show(&mut self, ui: &mut egui::Ui, pv: &mut Preview, doc: &mut DocumentMut, sel: &mut Vec<usize>, titles: &[String], grid: &mut bool) -> Out {
        let mut out = Out::default();
        let (area, resp) = ui.allocate_exact_size(ui.available_size().max(vec2(50.0, 50.0)), Sense::click_and_drag());
        wallpaper(ui, area);
        let painter = ui.painter().with_clip_rect(area);
        let Some(size) = pv.size() else {
            painter.text(area.center(), egui::Align2::CENTER_CENTER, t("Não dá para mostrar este widget ainda.", "This widget can't be shown yet."), egui::FontId::proportional(16.0), Color32::WHITE);
            return out;
        };
        let (mods, space) = ui.input(|i| (i.modifiers, i.key_down(Key::Space)));
        let panning = resp.dragged_by(egui::PointerButton::Middle) || space && self.drag.is_none() && resp.dragged();

        // ---------------------------------------------- zoom and pan
        let room = (area.size() - vec2(90.0, 130.0)).max(vec2(40.0, 40.0));
        let fit = (room.x / size.x).min(room.y / size.y).clamp(0.05, 2.5);
        let place = |zoom: f32, off: Vec2| area.center() - size * zoom / 2.0 + off;
        if resp.contains_pointer() && self.drag.is_none() {
            let (k, scroll, p) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
            let (zoom, off) = self.view.unwrap_or((fit, Vec2::ZERO));
            if k != 1.0 {
                // The point under the mouse stays there.
                let p = p.unwrap_or(area.center());
                let new = (zoom * k).clamp(*ZOOMS.start(), *ZOOMS.end());
                let corner = p - (p - place(zoom, off)) * (new / zoom);
                self.view = Some((new, corner - place(new, Vec2::ZERO)));
            } else if scroll != Vec2::ZERO || panning {
                let by = if panning { ui.input(|i| i.pointer.delta()) } else { scroll };
                // Some of the widget always stays in sight.
                let most = (size * zoom + area.size()) / 2.0 - vec2(40.0, 40.0);
                self.view = Some((zoom, (off + by).clamp(-most, most)));
            }
        }
        // While dragging the picture must stand still under the mouse.
        let (zoom, origin) = if self.drag.is_some() {
            self.shown
        } else {
            let (zoom, off) = self.view.unwrap_or((fit, Vec2::ZERO));
            (zoom, place(zoom, off))
        };
        self.shown = (zoom, origin);
        let screen = |p: Pos2| origin + p.to_vec2() * zoom;
        let to_screen = |r: Rect| Rect::from_min_max(screen(r.min), screen(r.max));
        let to_widget = |p: Pos2| ((p - origin) / zoom).to_pos2();

        let whole = Rect::from_min_size(Pos2::ZERO, size);
        if let Some(tex) = pv.texture(ui.ctx(), zoom * ui.ctx().pixels_per_point()) {
            painter.image(tex, to_screen(whole), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        painter.rect_stroke(to_screen(whole).expand(1.0), 0.0, Stroke::new(1.0_f32, Color32::from_white_alpha(if sel.is_empty() { 120 } else { 45 })), StrokeKind::Outside);
        if *grid {
            grid_and_rulers(&painter, area, to_screen(whole), zoom);
        }

        // ---------------------------------------------- what is where
        let shapes: Vec<Option<Shape>> = (0..pv.count()).map(|i| pv.shape(i)).collect();
        let paths: Vec<Option<Vec<Part>>> = (0..shapes.len()).map(|i| points_of(element(doc, i)?)).collect();
        sel.retain(|i| *i < shapes.len());
        let free = |i: usize| element(doc, i).is_some_and(|tb| !locked(tb));
        let picked: Vec<(usize, Shape)> = sel.iter().filter_map(|&i| Some((i, shapes[i]?))).filter(|(i, _)| free(*i)).collect();
        let single = picked.first().copied().filter(|_| sel.len() == 1);
        // The path whose points are shown.
        let editing = single.filter(|(i, _)| paths[*i].as_ref().is_some_and(|p| self.points || is_line(p)));
        if editing.is_none() {
            self.points = false;
            self.point = None;
        }
        let slack = 4.0 / zoom;
        let hits = |p: Pos2| hits_of(&shapes, &paths, doc, p, slack);

        // ---------------------------------------------- handles
        let grow = 5.0 / zoom;
        let mut grips: Vec<(Grab, Pos2)> = Vec::new();
        let select = self.tool == Tool::Select;
        if let Some((i, s)) = editing.filter(|_| select) {
            let see = |p: Pos2| screen(s.out(p));
            for (a, part) in paths[i].iter().flatten().enumerate() {
                for (b, n) in part.nodes.iter().enumerate() {
                    grips.push((Grab::Point((a, b)), see(n.p)));
                    // The handles of the chosen point and of its neighbours would be too many: just its own.
                    if self.point == Some((a, b)) {
                        grips.extend(n.into.map(|h| (Grab::Bend((a, b), false), see(h))));
                        grips.extend(n.out.map(|h| (Grab::Bend((a, b), true), see(h))));
                    }
                }
            }
        } else if let Some((i, s)) = single.filter(|_| select) {
            let r = s.rect.expand(grow);
            let (w, h) = (r.width() * zoom, r.height() * zoom);
            for side in element(doc, i).map(geo::handles).unwrap_or_default() {
                // No room for the ones in the middle on a thin bar.
                if (side.0 == 0 && w < 34.0) || (side.1 == 0 && h < 34.0) {
                    continue;
                }
                let at = r.center() + vec2(side.0 as f32, side.1 as f32) * r.size() / 2.0;
                grips.push((Grab::Size(side), screen(s.out(at))));
            }
            if element(doc, i).and_then(geo::angle).is_some() {
                grips.push((Grab::Turn, screen(s.out(r.center_top() - vec2(0.0, 22.0 / zoom)))));
            }
        } else if let Some(r) = geo::union(picked.iter().map(|p| p.1)).filter(|_| select && picked.len() > 1) {
            let r = to_screen(r).expand(5.0);
            grips.extend([((-1, -1), r.left_top()), ((1, -1), r.right_top()), ((1, 1), r.right_bottom()), ((-1, 1), r.left_bottom())].map(|(s, p)| (Grab::Size(s), p)));
        } else if sel.is_empty() && select {
            grips.push((Grab::Widget, to_screen(whole).right_bottom()));
        }
        let grip_at = |p: Pos2| {
            // The last ones are drawn on top.
            let near = grips.iter().rev().filter(|(_, g)| g.distance(p) <= 9.0);
            near.min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p))).map(|(g, _)| *g)
        };

        // ---------------------------------------------- the mouse
        let mouse = resp.hover_pos();
        let others: Vec<Rect> = (0..shapes.len()).filter(|i| !sel.contains(i) || self.tool != Tool::Select).filter_map(|i| Some(shapes[i]?.around())).chain([whole]).collect();
        let near = if mods.alt { 0.0 } else { 5.0 / zoom };
        let on_grid = *grid && !mods.alt;
        // A place for a new point: whole pixels, lined up with what is near.
        let aim = |p: Pos2| {
            let p = to_widget(p);
            let (push, x, y) = if mods.alt { (Vec2::ZERO, None, None) } else { snap(&[p.x], &[p.y], &others, near, on_grid) };
            ((p + push).round(), x, y)
        };
        let mut guides = (None, None);
        let begin = |grab: Grab, from: Pos2, rect: Rect, which: &[(usize, Shape)], before: Vec<usize>| {
            let starts = which.iter().filter_map(|(i, s)| Some((*i, element(doc, *i)?.clone(), *s))).collect();
            let parts = editing.and_then(|(i, _)| paths[i].clone()).unwrap_or_default();
            Some(Drag { grab, from, rect, starts, parts, before, moved: false })
        };
        let pressed = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
        if self.tool == Tool::Pen && pressed && !space {
            if let Some(p) = mouse {
                let pen = self.pen.get_or_insert_with(Part::default);
                let close = |n: Option<&Node>| n.is_some_and(|n| screen(n.p).distance(p) <= 9.0);
                if pen.nodes.len() > 1 && close(pen.nodes.last()) {
                    // Twice in the same place: that is the end.
                    self.done = true;
                    out.changed |= self.finish_pen(doc, sel);
                } else {
                    if pen.nodes.len() > 1 && close(pen.nodes.first()) {
                        pen.closed = true;
                    } else {
                        let (mut q, ..) = aim(p);
                        if let Some(last) = pen.nodes.last().filter(|_| mods.shift) {
                            q = straight(last.p, q);
                        }
                        pen.nodes.push(Node::corner(q));
                    }
                    self.drag = Some(Drag { grab: Grab::Pen, from: to_widget(p), rect: whole, starts: vec![], parts: vec![], before: vec![], moved: false });
                }
            }
        } else if resp.drag_started_by(egui::PointerButton::Primary) && !space && self.drag.is_none() && self.tool != Tool::Pen {
            let press = ui.input(|i| i.pointer.press_origin()).or(mouse).unwrap_or_default();
            let at = to_widget(press);
            let add = mods.shift || mods.command;
            self.drag = match grip_at(press) {
                _ if self.tool != Tool::Select => begin(Grab::Draw, aim(press).0, whole, &[], vec![]),
                Some(Grab::Widget) => begin(Grab::Widget, at, whole, &[], vec![]),
                Some(g) => {
                    if let Grab::Point(p) = g {
                        self.point = Some(p);
                    }
                    let rect = geo::union(picked.iter().map(|p| p.1)).unwrap_or(whole);
                    begin(g, at, rect, &picked, vec![])
                }
                None => {
                    // What is selected moves even when something covers it.
                    let mut moving = picked.clone();
                    let under = hits(at);
                    if !picked.iter().any(|(i, _)| under.contains(i)) {
                        if !add {
                            sel.clear();
                            moving.clear();
                        }
                        if let Some((i, s)) = under.first().and_then(|&i| Some((i, shapes[i]?))) {
                            sel.push(i);
                            moving.push((i, s));
                        } else {
                            moving.clear();
                        }
                    }
                    match geo::union(moving.iter().map(|m| m.1)) {
                        Some(r) => begin(Grab::Move, at, r, &moving, vec![]),
                        None => begin(Grab::Marquee, at, whole, &[], sel.clone()),
                    }
                }
            };
        }

        let held = ui.input(|i| i.pointer.primary_down());
        let mut note = None;
        if let (Some(d), Some(p)) = (&mut self.drag, ui.input(|i| i.pointer.interact_pos())) {
            let at = to_widget(p);
            let by = at - d.from;
            d.moved |= by.length() * zoom > 2.0;
            let before = doc.to_string();
            let live = d.moved && held;
            match d.grab {
                _ if !d.moved => {}
                Grab::Move if live => {
                    let mut by = by;
                    if mods.shift {
                        // Straight along one axis.
                        by = if by.x.abs() > by.y.abs() { vec2(by.x, 0.0) } else { vec2(0.0, by.y) };
                    }
                    if !mods.alt {
                        let r = d.rect.translate(by);
                        let (push, x, y) = snap(&[r.left(), r.center().x, r.right()], &[r.top(), r.center().y, r.bottom()], &others, near, on_grid);
                        // Shift keeps the other axis where it was.
                        by += vec2(if mods.shift && by.x == 0.0 { 0.0 } else { push.x }, if mods.shift && by.y == 0.0 { 0.0 } else { push.y });
                        guides = (x, y);
                    }
                    for (i, start, _) in &d.starts {
                        if let Some(tb) = element_mut(doc, *i) {
                            geo::move_by(tb, start, by);
                        }
                    }
                    let r = d.rect.translate(by);
                    note = Some(format!("{}, {}", r.left().round(), r.top().round()));
                }
                Grab::Size(side) if live => {
                    let mut by = by;
                    let alone = match &d.starts[..] {
                        [one] => Some(one),
                        _ => None,
                    };
                    if alone.is_none_or(|(_, _, s)| s.angle == 0.0) && !mods.alt {
                        // Only the sides that move line up.
                        let xs: Vec<f32> = [(-1, d.rect.left()), (1, d.rect.right())].iter().filter(|s| s.0 == side.0).map(|s| s.1 + by.x).collect();
                        let ys: Vec<f32> = [(-1, d.rect.top()), (1, d.rect.bottom())].iter().filter(|s| s.0 == side.1).map(|s| s.1 + by.y).collect();
                        let (push, x, y) = snap(&xs, &ys, &others, near, on_grid);
                        by += push;
                        guides = (x, y);
                    }
                    if let Some((i, start, shape)) = alone {
                        let keep = geo::keeps_shape(start, mods.shift);
                        if keep && side.0 != 0 && side.1 != 0 {
                            guides = (None, None); // the other side decides the size
                        }
                        if let Some(tb) = element_mut(doc, *i) {
                            geo::resize(tb, start, *shape, side, by, keep);
                        }
                    } else {
                        guides = (None, None);
                        let to = geo::stretch(d.rect, side, by, true);
                        let k = to.width() / d.rect.width().max(0.01);
                        for (i, start, s) in &d.starts {
                            let center = to.min + (s.rect.center() - d.rect.min) * k;
                            if let Some(tb) = element_mut(doc, *i) {
                                geo::fit(tb, start, s.rect, Rect::from_center_size(center, s.rect.size() * k), side, true);
                            }
                        }
                    }
                    let now = match sel[..] {
                        [i] => pv.shape(i).map(|s| s.rect),
                        _ => Some(geo::stretch(d.rect, side, by, true)),
                    };
                    note = now.map(|r| format!("{} × {}", r.width().round(), r.height().round()));
                }
                Grab::Turn if live => {
                    if let Some((i, start, s)) = d.starts.first() {
                        let turn = ((at - s.center).angle() - (d.from - s.center).angle()).to_degrees();
                        let step = if mods.shift { 15.0 } else { 1.0 };
                        let mut deg = geo::angle(start).unwrap_or(0.0) + turn as f64;
                        deg = (deg / step).round() * step;
                        // Straight is what is wanted most of the time.
                        let right = (deg / 90.0).round() * 90.0;
                        if !mods.alt && (deg - right).abs() <= 3.0 {
                            deg = right;
                        }
                        if let Some(tb) = element_mut(doc, *i) {
                            geo::set_angle(tb, deg);
                        }
                        note = Some(format!("{}°", (deg + 180.0).rem_euclid(360.0) - 180.0));
                    }
                }
                Grab::Widget if live => {
                    let end = d.rect.max + by;
                    let end = if on_grid { (end / GRID).round() * GRID } else { end };
                    geo::set_num(doc.as_table_mut(), "width", end.x.max(16.0) as f64);
                    geo::set_num(doc.as_table_mut(), "height", end.y.max(16.0) as f64);
                    note = Some(format!("{} × {}", end.x.max(16.0).round(), end.y.max(16.0).round()));
                }
                Grab::Marquee if live => {
                    let r = Rect::from_two_pos(d.from, at);
                    *sel = (0..shapes.len()).filter(|i| d.before.contains(i) || element(doc, *i).is_some_and(|tb| !locked(tb)) && shapes[*i].is_some_and(|s| r.intersects(s.around()))).collect();
                    let r = to_screen(r);
                    painter.rect(r, 0.0, ACCENT.gamma_multiply(0.15), Stroke::new(1.0_f32, ACCENT), StrokeKind::Inside);
                }
                Grab::Draw => {
                    let (mut q, x, y) = aim(p);
                    if mods.shift {
                        q = if self.tool == Tool::Line { straight(d.from, q) } else { square(d.from, q) };
                    }
                    if held {
                        guides = (x, y);
                        let (r, pen) = (Rect::from_two_pos(screen(d.from), screen(q)), Stroke::new(1.5_f32, ACCENT));
                        let fill = ACCENT.gamma_multiply(0.25);
                        match self.tool {
                            Tool::Line => _ = painter.line_segment([screen(d.from), screen(q)], pen),
                            Tool::Ellipse => _ = painter.add(egui::epaint::EllipseShape { center: r.center(), radius: r.size() / 2.0, fill, stroke: pen }),
                            _ => _ = painter.rect(r, 0.0, fill, pen, StrokeKind::Middle),
                        }
                        let s = (q - d.from).abs();
                        note = Some(if self.tool == Tool::Line { format!("{}", s.length().round()) } else { format!("{} × {}", s.x, s.y) });
                    } else {
                        let (tool, from) = (self.tool, d.from);
                        self.drag = None;
                        self.add(drawn(tool, from, q), doc, sel);
                    }
                }
                Grab::Point(n) | Grab::Bend(n, _) if live => {
                    if let Some((i, _, s)) = d.starts.first() {
                        let mut parts = d.parts.clone();
                        let (from, mut to) = (s.back(d.from), s.back(at));
                        let line = is_line(&parts);
                        if let Some(part) = parts.get_mut(n.0).filter(|p| n.1 < p.nodes.len()) {
                            let old = part.nodes[n.1];
                            let other = line.then(|| part.nodes[1 - n.1].p);
                            let node = &mut part.nodes[n.1];
                            match d.grab {
                                Grab::Bend(_, after) => {
                                    if let Some(h) = if after { old.out } else { old.into } {
                                        let h = h + (to - from);
                                        // The other side follows, unless Alt breaks the curve into a corner.
                                        let mirror = |o: Option<Pos2>| if old.smooth() && !mods.alt && (h - node.p).length() > 0.01 { o.map(|o| node.p - (h - node.p).normalized() * (o - node.p).length()) } else { o };
                                        if after { (node.into, node.out) = (mirror(old.into), Some(h)) } else { (node.out, node.into) = (mirror(old.out), Some(h)) }
                                    }
                                }
                                _ => {
                                    to = old.p + (to - from);
                                    if let Some(o) = other.filter(|_| mods.shift) {
                                        to = straight(o, to);
                                    } else if !mods.alt {
                                        if s.angle == 0.0 {
                                            let (push, x, y) = snap(&[to.x], &[to.y], &others, near, on_grid);
                                            to += push;
                                            guides = (x, y);
                                        }
                                        to = to.round();
                                    }
                                    node.shift(to - old.p);
                                    note = Some(format!("{}, {}", node.p.x.round(), node.p.y.round()));
                                }
                            }
                            if let Some(tb) = element_mut(doc, *i) {
                                write_points(tb, &parts, *s);
                            }
                        }
                    }
                }
                Grab::Pen if held => {
                    if let Some(pen) = &mut self.pen {
                        let n = if pen.closed { pen.nodes.first_mut() } else { pen.nodes.last_mut() };
                        if let Some(n) = n.filter(|n| screen(n.p).distance(p) > 4.0) {
                            let h = if mods.shift { straight(n.p, at) } else { at };
                            if !pen.closed {
                                n.out = Some(h);
                            }
                            n.into = Some(n.p - (h - n.p));
                        }
                    }
                }
                _ => {}
            }
            out.changed |= doc.to_string() != before;
        }
        if !held && self.drag.take().is_some_and(|d| d.grab == Grab::Pen) && self.pen.as_ref().is_some_and(|p| p.closed) {
            out.changed |= self.finish_pen(doc, sel);
            self.done = true;
        }

        // ---------------------------------------------- clicks
        let clicked = resp.interact_pointer_pos().filter(|_| resp.clicked() && !space && !self.done);
        self.done &= held;
        if let Some(p) = clicked.filter(|_| select) {
            let at = to_widget(p);
            let found = hits_of(&shapes, &paths, doc, at, slack);
            let grip = grip_at(p);
            let node = match grip {
                Some(Grab::Point(n)) => Some(n),
                _ => None,
            };
            if resp.double_clicked() {
                let on_line = editing.filter(|_| self.points).and_then(|(i, s)| {
                    let (d, a, b, k) = nodes::nearest(paths[i].as_ref()?, s.back(at))?;
                    (d <= slack * 1.5).then_some((a, b, k))
                });
                if let (Some((i, s)), true) = (editing, node.is_some() && self.points || on_line.is_some()) {
                    let mut parts = paths[i].clone().unwrap_or_default();
                    if let Some(n) = node {
                        parts[n.0].toggle(n.1);
                        self.point = Some(n);
                    } else if let Some((a, b, k)) = on_line {
                        parts[a].split(b, k);
                        self.point = Some((a, b + 1));
                    }
                    if let Some(tb) = element_mut(doc, i) {
                        write_points(tb, &parts, s);
                        out.changed = true;
                    }
                } else if let Some(&i) = found.first().filter(|_| grip.is_none()) {
                    *sel = vec![i];
                    self.point = None;
                    self.points = paths[i].is_some();
                    if element(doc, i).is_some_and(|tb| geo::kind(tb) == "text") {
                        ui::focus_text(ui.ctx());
                    }
                }
            } else if node.is_some() {
                self.point = node;
            } else if grip.is_none() {
                if mods.shift || mods.command {
                    if let Some(&i) = found.first() {
                        match sel.iter().position(|s| *s == i) {
                            Some(k) => _ = sel.remove(k),
                            None => sel.push(i),
                        }
                    }
                } else if self.points && found.contains(&sel[0]) {
                    self.point = None; // still the same path
                } else {
                    *sel = pick(&found, if sel.len() == 1 { sel.first().copied() } else { None }).into_iter().collect();
                }
            }
        } else if let Some(p) = clicked.filter(|_| self.tool != Tool::Pen) {
            // A click without dragging: a shape of a good size, there.
            let c = aim(p).0;
            let half = if self.tool == Tool::Line { vec2(30.0, 0.0) } else { vec2(30.0, 30.0) };
            let (a, b) = if self.tool == Tool::Text { (c - vec2(0.0, 12.0), c) } else { (c - half, c + half) };
            self.add(drawn(self.tool, a, b), doc, sel);
            out.changed = true;
        }
        if resp.secondary_clicked() {
            if let Some(&i) = resp.interact_pointer_pos().map(|p| hits_of(&shapes, &paths, doc, to_widget(p), slack)).unwrap_or_default().first() {
                if !sel.contains(&i) {
                    *sel = vec![i];
                }
            }
        }
        if self.pen.is_none() {
            let (any, path) = (!sel.is_empty(), matches!(sel[..], [i] if paths.get(i).is_some_and(|p| p.is_some())));
            resp.context_menu(|ui| out.ask = menu(ui, any, path));
        }

        // ---------------------------------------------- over the picture
        for (at, vertical) in [(guides.0, true), (guides.1, false)] {
            if let Some(v) = at {
                let s = to_screen(whole);
                let line = if vertical { [pos2(origin.x + v * zoom, s.top() - 14.0), pos2(origin.x + v * zoom, s.bottom() + 14.0)] } else { [pos2(s.left() - 14.0, origin.y + v * zoom), pos2(s.right() + 14.0, origin.y + v * zoom)] };
                painter.line_segment(line, Stroke::new(1.0_f32, GUIDE));
            }
        }
        let frame = |s: &Shape, grow: f32, pen: Stroke| painter.add(egui::Shape::closed_line(s.corners(grow / zoom).map(screen).to_vec(), pen));
        let hover = mouse.filter(|p| self.drag.is_none() && select && !space && grip_at(*p).is_none()).and_then(|p| hits_of(&shapes, &paths, doc, to_widget(p), slack).first().copied());
        if let Some((i, s)) = hover.filter(|h| !sel.contains(h)).and_then(|i| Some((i, shapes[i]?))) {
            frame(&s, 3.0, Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.8)));
            if let Some(title) = titles.get(i) {
                let at = to_screen(s.around()).left_top() - vec2(3.0, 8.0);
                let text = painter.layout_no_wrap(title.clone(), egui::FontId::proportional(12.0), Color32::WHITE);
                let back = Rect::from_min_size(at - vec2(0.0, text.size().y), text.size()).expand2(vec2(5.0, 2.0));
                painter.rect_filled(back, 4.0, ACCENT);
                painter.galley(back.min + vec2(5.0, 2.0), text, Color32::WHITE);
            }
        }
        // What was just selected shows at once; what was just moved, on the next frame.
        let marked: Vec<(usize, Shape)> = sel.iter().filter_map(|&i| Some((i, pv.shape(i)?))).collect();
        if editing.is_none_or(|(i, _)| *sel != [i]) {
            for (i, s) in &marked {
                let dim = element(doc, *i).is_some_and(locked);
                frame(s, if marked.len() > 1 { 2.0 } else { 5.0 }, Stroke::new(if marked.len() > 1 { 1.0_f32 } else { 1.5 }, if dim { ACCENT.gamma_multiply(0.5) } else { ACCENT }));
            }
        }
        if let Some(r) = geo::union(marked.iter().map(|m| m.1)).filter(|_| marked.len() > 1) {
            painter.rect_stroke(to_screen(r).expand(5.0), 0.0, Stroke::new(1.5_f32, ACCENT), StrokeKind::Middle);
        }
        if let (Some((i, s)), true) = (editing, select) {
            for part in paths[i].iter().flatten() {
                let mut line: Vec<Pos2> = part.outline().into_iter().map(|p| screen(s.out(p))).collect();
                if part.closed {
                    line.extend(line.first().copied());
                }
                painter.line(line, Stroke::new(1.0_f32, ACCENT));
            }
        }
        let busy = self.drag.as_ref().is_some_and(|d| matches!(d.grab, Grab::Move | Grab::Marquee));
        for (g, p) in grips.iter().filter(|_| !busy) {
            let pen = Stroke::new(1.5_f32, ACCENT);
            match g {
                Grab::Turn => {
                    // Joined to the box it turns.
                    if let Some((_, s)) = single {
                        painter.line_segment([screen(s.out(s.rect.center_top() - vec2(0.0, grow))), *p], pen);
                    }
                    painter.circle(*p, 5.0, Color32::WHITE, pen);
                }
                Grab::Bend(n, _) => {
                    if let Some(c) = grips.iter().find(|g| g.0 == Grab::Point(*n)) {
                        painter.line_segment([c.1, *p], Stroke::new(1.0_f32, ACCENT));
                    }
                    painter.circle(*p, 4.0, ACCENT, Stroke::new(1.0_f32, Color32::WHITE));
                }
                Grab::Point(n) => {
                    let on = self.point == Some(*n);
                    painter.rect(Rect::from_center_size(*p, Vec2::splat(8.0)), 1.0, if on { ACCENT } else { Color32::WHITE }, Stroke::new(1.5_f32, if on { Color32::WHITE } else { ACCENT }), StrokeKind::Middle);
                }
                _ => _ = painter.rect(Rect::from_center_size(*p, Vec2::splat(9.0)), 2.0, Color32::WHITE, pen, StrokeKind::Middle),
            }
        }
        self.draw_pen(&painter, mouse.map(|p| aim(p).0), &screen);
        if let (Some(text), Some(p)) = (note, mouse.or(ui.input(|i| i.pointer.interact_pos()))) {
            badge(&painter, p + vec2(0.0, 22.0), text);
        }

        let dir = |side: Side| vec2(side.0 as f32, side.1 as f32);
        let turned = single.map_or(0.0, |(_, s)| s.angle);
        let cursor = match self.drag.as_ref().map(|d| d.grab).or_else(|| mouse.and_then(grip_at)) {
            _ if panning => Some(CursorIcon::Grabbing),
            _ if space && mouse.is_some() => Some(CursorIcon::Grab),
            _ if !select && mouse.is_some() => Some(CursorIcon::Crosshair),
            Some(Grab::Move) => Some(CursorIcon::Grabbing),
            Some(Grab::Size(side)) => Some(arrows(egui::emath::Rot2::from_angle(turned.to_radians()) * dir(side))),
            Some(Grab::Widget) => Some(CursorIcon::ResizeNwSe),
            Some(Grab::Turn) => Some(CursorIcon::Alias),
            Some(Grab::Point(_) | Grab::Bend(..)) => Some(CursorIcon::PointingHand),
            Some(_) => None,
            None => hover.map(|_| CursorIcon::Move),
        };
        if let Some(c) = cursor {
            ui.ctx().set_cursor_icon(c);
        }
        self.bars(ui, area, doc, sel, grid, &mut out);
        out
    }

    /// The path being drawn, and the line to where the next point would be.
    fn draw_pen(&self, painter: &egui::Painter, next: Option<Pos2>, screen: &impl Fn(Pos2) -> Pos2) {
        let Some(pen) = &self.pen else { return };
        let line = Stroke::new(1.5_f32, ACCENT);
        let mut part = pen.clone();
        painter.line(part.outline().into_iter().map(screen).collect(), line);
        if let (Some(n), None, Some(last)) = (next, &self.drag, pen.nodes.last().copied()) {
            part = Part { nodes: vec![last, Node::corner(n)], closed: false };
            painter.line(part.outline().into_iter().map(screen).collect(), Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.6)));
        }
        for (i, n) in pen.nodes.iter().enumerate() {
            if i + 1 == pen.nodes.len() {
                for h in [n.into, n.out].into_iter().flatten() {
                    painter.line_segment([screen(n.p), screen(h)], Stroke::new(1.0_f32, ACCENT));
                    painter.circle_filled(screen(h), 3.5, ACCENT);
                }
            }
            let on = i == 0 && pen.nodes.len() > 1;
            painter.rect(Rect::from_center_size(screen(n.p), Vec2::splat(8.0)), 1.0, if on { ACCENT } else { Color32::WHITE }, Stroke::new(1.5_f32, if on { Color32::WHITE } else { ACCENT }), StrokeKind::Middle);
        }
    }

    /// The tools at the top of the page, zoom and grid at the bottom.
    fn bars(&mut self, ui: &mut egui::Ui, area: Rect, doc: &mut DocumentMut, sel: &mut Vec<usize>, grid: &mut bool, out: &mut Out) {
        let bar = |ui: &mut egui::Ui, rect: Rect, add: &mut dyn FnMut(&mut egui::Ui)| {
            let p = ui::palette();
            ui.painter().rect(rect, 8.0, p.background, Stroke::new(1.0_f32, p.border), StrokeKind::Inside);
            // Between the buttons nothing under the bar is clicked.
            ui.interact(rect, ui.id().with(("bar", rect.top() as i32)), Sense::click_and_drag());
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(4.0)).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                add(ui);
            });
        };
        let top = Rect::from_center_size(pos2(area.center().x, area.top() + 44.0), vec2(6.0 * 34.0 - 2.0 + 8.0, 40.0));
        bar(ui, top, &mut |ui| {
            for (tool, key, c, name) in tools() {
                if ui::tool_button(ui, c, self.tool == tool, &format!("{name} ({})", key.name())).clicked() {
                    out.changed |= self.set_tool(tool, doc, sel);
                }
            }
        });
        let tip = match self.tool {
            Tool::Pen if self.pen.is_some() => t("Enter termina. Clique no primeiro ponto para fechar.", "Enter finishes. Click the first point to close it."),
            _ if self.points => t("Dois cliques na linha: novo ponto. Dois cliques no ponto: curva ou canto. Esc sai.", "Double-click the line: new point. Double-click a point: curve or corner. Esc leaves."),
            _ => "",
        };
        if !tip.is_empty() {
            let g = ui.painter().layout(tip.into(), egui::FontId::proportional(12.5), Color32::WHITE, area.width() - 40.0);
            let back = Rect::from_center_size(pos2(area.center().x, top.bottom() + 8.0 + g.size().y / 2.0), g.size() + vec2(16.0, 6.0));
            ui.painter().rect_filled(back, 6.0, Color32::from_black_alpha(150));
            ui.painter().galley(back.min + vec2(8.0, 3.0), g, Color32::WHITE);
        }
        let low = Rect::from_min_size(area.right_bottom() - vec2(212.0, 50.0), vec2(200.0, 40.0));
        let percent = format!("{}%", (self.shown.0 * 100.0).round());
        bar(ui, low, &mut |ui| {
            if ui::tool_button(ui, icon::GRID, *grid, t("Grade e réguas: tudo se encaixa de 10 em 10 pixels (G)", "Grid and rulers: everything snaps every 10 pixels (G)")).clicked() {
                *grid = !*grid;
            }
            if ui::tool_button(ui, icon::MINUS, false, t("Afastar (Ctrl -)", "Zoom out (Ctrl -)")).clicked() {
                self.zoom_by(1.0 / 1.25);
            }
            let (r, _) = ui.allocate_exact_size(vec2(54.0, 32.0), Sense::hover());
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, &percent, egui::FontId::proportional(13.0), ui::palette().foreground);
            if ui::tool_button(ui, icon::PLUS, false, t("Aproximar (Ctrl +, ou Ctrl e a roda do mouse)", "Zoom in (Ctrl +, or Ctrl and the mouse wheel)")).clicked() {
                self.zoom_by(1.25);
            }
            if ui::tool_button(ui, icon::MAXIMIZE, false, t("Ver o widget inteiro (Ctrl 0)", "See the whole widget (Ctrl 0)")).clicked() {
                self.reset_view();
            }
        });
    }
}

/// How far the arrow keys pressed now move something (Shift: 10 pixels).
pub fn arrows_pressed(ctx: &egui::Context) -> Vec2 {
    ctx.input(|n| {
        let far = if n.modifiers.shift { 10.0 } else { 1.0 };
        let k = |k: Key| n.key_pressed(k) as i32 as f32 * far;
        vec2(k(Key::ArrowRight) - k(Key::ArrowLeft), k(Key::ArrowDown) - k(Key::ArrowUp))
    })
}

fn menu(ui: &mut egui::Ui, any: bool, path: bool) -> Option<Ask> {
    let mut ask = None;
    ui.set_width(230.0);
    let mut item = |ui: &mut egui::Ui, on: bool, c: char, text: &str, a: Ask| {
        if ui.add_enabled_ui(on, |ui| ui::item(ui, c, text)).inner.clicked() && on {
            ask = Some(a);
            ui.close();
        }
    };
    if path {
        item(ui, true, icon::SPLINE, t("Editar pontos (Enter)", "Edit points (Enter)"), Ask::Points);
        ui::menu_separator(ui);
    }
    item(ui, any, icon::COPY, t("Copiar (Ctrl+C)", "Copy (Ctrl+C)"), Ask::Copy);
    item(ui, true, icon::PASTE, t("Colar (Ctrl+V)", "Paste (Ctrl+V)"), Ask::Paste);
    item(ui, any, icon::COPY_PLUS, t("Duplicar (Ctrl+D)", "Duplicate (Ctrl+D)"), Ask::Op(Op::Duplicate));
    item(ui, any, icon::TRASH, t("Excluir (Delete)", "Delete (Delete)"), Ask::Op(Op::Delete));
    ui::menu_separator(ui);
    item(ui, any, icon::FRONT, t("Trazer para a frente (Home)", "Bring to front (Home)"), Ask::Op(Op::ToFront));
    item(ui, any, icon::BACK, t("Enviar para trás (End)", "Send to back (End)"), Ask::Op(Op::ToBack));
    ask
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton};
    use std::path::Path;

    /// The canvas in a window of 800x600, with a widget of 200x100 shown 2.5 times larger.
    struct Desk {
        ctx: egui::Context,
        canvas: Canvas,
        pv: Preview,
        doc: DocumentMut,
        sel: Vec<usize>,
        grid: bool,
        mods: Modifiers,
        time: f64,
        ask: Option<Ask>,
    }

    impl Desk {
        fn new(elements: &str) -> Desk {
            let ctx = egui::Context::default();
            ui::fonts(&ctx, Vec::new());
            ui::style(&ctx);
            let doc = format!("name = 't'\nwidth = 200\nheight = 100\n{elements}").parse().unwrap();
            let mut d = Desk { ctx, canvas: Canvas::default(), pv: Preview::new(), doc, sel: vec![], grid: false, mods: Modifiers::NONE, time: 0.0, ask: None };
            d.frame(vec![]);
            d.frame(vec![]);
            d
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let input = egui::RawInput { events, modifiers: self.mods, time: Some(self.time), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))), ..Default::default() };
            let Desk { ctx, canvas, pv, doc, sel, grid, ask, .. } = self;
            let _ = ctx.clone().run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    pv.set(doc, Path::new("t.toml"));
                    *ask = canvas.show(ui, pv, doc, sel, &[], grid).ask;
                });
            });
        }

        /// Where a point of the widget is in the window.
        fn at(&self, x: f32, y: f32) -> Pos2 {
            self.canvas.shown.1 + vec2(x, y) * self.canvas.shown.0
        }

        fn button(&mut self, p: Pos2, pressed: bool) {
            self.frame(vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: self.mods }]);
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.time += 1.0; // not a double click
            self.frame(vec![Event::PointerMoved(from)]);
            self.button(from, true);
            self.frame(vec![Event::PointerMoved(from + (to - from) / 2.0)]);
            self.frame(vec![Event::PointerMoved(to)]);
            self.frame(vec![Event::PointerMoved(to)]);
            self.button(to, false);
            self.frame(vec![]);
        }

        fn click(&mut self, p: Pos2) {
            self.time += 1.0;
            self.frame(vec![Event::PointerMoved(p)]);
            self.button(p, true);
            self.button(p, false);
        }

        fn double_click(&mut self, p: Pos2) {
            self.click(p);
            self.button(p, true);
            self.button(p, false);
        }

        fn key(&mut self, key: Key) -> Option<bool> {
            let input = egui::RawInput { events: vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: self.mods }], modifiers: self.mods, ..Default::default() };
            let Desk { ctx, canvas, doc, sel, .. } = self;
            let mut out = None;
            let _ = ctx.clone().run(input, |ctx| out = canvas.keys(ctx, doc, sel));
            self.frame(vec![]);
            out
        }

        fn n(&self, i: usize, k: &str) -> i64 {
            element(&self.doc, i).unwrap()[k].as_integer().unwrap()
        }

        fn d(&self, i: usize) -> &str {
            element(&self.doc, i).unwrap()["d"].as_str().unwrap()
        }
    }

    const TWO: &str = "[[element]]\ntype = 'rect'\nx = 20\ny = 20\nw = 40\nh = 30\ncolor = '#FF0000'\n[[element]]\ntype = 'rect'\nx = 103\ny = 53\nw = 50\nh = 20\ncolor = '#00FF00'\n";

    #[test]
    fn select_move_and_resize() {
        let mut d = Desk::new(TWO);
        assert!((d.canvas.shown.0 - 2.5).abs() < 0.01);
        d.click(d.at(40.0, 35.0));
        assert_eq!(d.sel, [0]);
        // To 102: it snaps to the other's edge at 103.
        d.drag(d.at(40.0, 35.0), d.at(122.0, 36.0));
        assert_eq!((d.n(0, "x"), d.sel.clone()), (103, vec![0]));
        d.mods = Modifiers::ALT;
        d.drag(d.at(123.0, 35.0), d.at(122.0, 31.0));
        assert_eq!((d.n(0, "x"), d.n(0, "y")), (102, 16));
        // The top left handle sits just outside the corner.
        let corner = d.at(102.0, 16.0) - vec2(5.0, 5.0);
        d.drag(corner, corner + vec2(25.0, 12.5));
        assert_eq!([d.n(0, "x"), d.n(0, "y"), d.n(0, "w"), d.n(0, "h")], [112, 21, 30, 25]);
        // Empty space: the widget, and its own corner.
        d.click(d.at(10.0, 90.0));
        assert!(d.sel.is_empty());
        d.drag(d.at(200.0, 100.0), d.at(220.0, 130.0));
        assert_eq!((d.doc["width"].as_integer(), d.doc["height"].as_integer()), (Some(220), Some(130)));
    }

    #[test]
    fn several_at_once() {
        let mut d = Desk::new(TWO);
        d.drag(d.at(5.0, 5.0), d.at(110.0, 60.0)); // a box that touches both
        assert_eq!(d.sel, [0, 1]);
        d.mods = Modifiers::ALT;
        d.drag(d.at(40.0, 35.0), d.at(50.0, 40.0));
        assert_eq!([d.n(0, "x"), d.n(0, "y"), d.n(1, "x"), d.n(1, "y")], [30, 25, 113, 58]);
        // Together they are 133 x 53: a corner makes all of them larger.
        let corner = d.at(163.0, 78.0) + vec2(5.0, 5.0);
        d.drag(corner, corner + vec2(13.3 * 2.5, 0.0));
        assert_eq!([d.n(0, "x"), d.n(0, "w"), d.n(1, "x"), d.n(1, "w")], [30, 44, 121, 55]);
        d.mods = Modifiers::SHIFT;
        d.click(d.at(50.0, 40.0));
        assert_eq!(d.sel, [1]);
        d.click(d.at(50.0, 40.0));
        assert_eq!(d.sel, [1, 0]);
        // Locked: the mouse goes through.
        d.mods = Modifiers::NONE;
        element_mut(&mut d.doc, 0).unwrap()["locked"] = value(true);
        d.click(d.at(50.0, 40.0));
        assert!(d.sel.is_empty());
        d.drag(d.at(50.0, 40.0), d.at(160.0, 90.0));
        assert_eq!((d.n(0, "x"), d.sel.clone()), (30, vec![1]));
    }

    #[test]
    fn turning() {
        let mut d = Desk::new(TWO);
        d.click(d.at(40.0, 35.0));
        let knob = d.at(40.0, 20.0) - vec2(0.0, 27.0);
        d.drag(knob, d.at(40.0, 35.0) + vec2(70.0, 1.0)); // from the top to the right
        assert_eq!(d.n(0, "rotate"), 90);
        // Now it stands: 30 wide and 40 high around the same middle.
        d.click(d.at(10.0, 90.0));
        d.click(d.at(40.0, 53.0));
        assert_eq!(d.sel, [0]);
        d.click(d.at(10.0, 90.0));
        d.click(d.at(58.0, 35.0));
        assert!(d.sel.is_empty());
    }

    #[test]
    fn drawing_shapes() {
        let mut d = Desk::new(TWO);
        d.mods = Modifiers::ALT;
        let (a, b) = (d.at(10.0, 60.0), d.at(70.0, 90.0));
        d.key(Key::R);
        d.mods = Modifiers::ALT;
        assert_eq!(d.canvas.tool, Tool::Rect);
        d.drag(a, b);
        assert_eq!(([d.n(2, "x"), d.n(2, "y"), d.n(2, "w"), d.n(2, "h")], d.sel.clone(), d.canvas.tool), ([10, 60, 60, 30], vec![2], Tool::Select));
        d.key(Key::O);
        d.drag(a, b);
        assert_eq!((d.n(3, "x"), d.n(3, "y")), (10, 60));
        assert!(d.d(3).starts_with("M30 0 C") && d.d(3).ends_with("Z"), "{}", d.d(3));
        d.key(Key::L);
        d.mods = Modifiers::ALT | Modifiers::SHIFT;
        d.drag(a, a + vec2(100.0, 8.0)); // Shift: straight
        assert_eq!(d.d(4), "M0 0 L40 0");
        // Its ends can be pulled right away.
        d.mods = Modifiers::ALT;
        d.drag(a + vec2(100.0, 0.0), a + vec2(100.0, 50.0));
        assert_eq!(d.d(4), "M0 0 L40 20");
        // A click is enough too.
        d.key(Key::T);
        d.click(d.at(100.0, 30.0));
        assert_eq!((d.n(5, "x"), element(&d.doc, 5).unwrap()["type"].as_str()), (100, Some("text")));
    }

    #[test]
    fn the_pen() {
        let mut d = Desk::new("");
        d.key(Key::P);
        d.mods = Modifiers::ALT;
        for (x, y) in [(20.0, 20.0), (60.0, 20.0), (60.0, 50.0), (90.0, 90.0)] {
            d.click(d.at(x, y));
        }
        assert!(element(&d.doc, 0).is_none(), "nothing in the file until it is finished");
        d.mods = Modifiers::COMMAND;
        assert_eq!(d.key(Key::Z), Some(false)); // the last point only
        d.mods = Modifiers::NONE;
        d.click(d.at(20.0, 20.0));
        assert_eq!((d.d(0), d.n(0, "x"), d.sel.clone()), ("M0 0 L40 0 L40 30 Z", 20, vec![0]));
        assert!(element(&d.doc, 0).unwrap().contains_key("color"));
        // Curves, finished with Enter.
        d.key(Key::P);
        d.mods = Modifiers::ALT;
        d.click(d.at(100.0, 50.0));
        d.drag(d.at(140.0, 50.0), d.at(140.0, 70.0));
        d.mods = Modifiers::NONE;
        assert_eq!(d.key(Key::Enter), Some(true));
        assert!(d.d(1).contains("C0 ") || d.d(1).contains('C'), "{}", d.d(1));
        assert!(element(&d.doc, 1).unwrap().contains_key("border"));
        // One point is no shape.
        d.key(Key::P);
        d.click(d.at(100.0, 50.0));
        assert_eq!((d.key(Key::Escape), d.canvas.pen.is_none()), (Some(false), true));
        assert!(element(&d.doc, 2).is_none());
    }

    #[test]
    fn editing_points() {
        let mut d = Desk::new("[[element]]\ntype = 'path'\nx = 20\ny = 20\nd = 'M0 0L40 0L40 40L0 40Z'\ncolor = '#FF0000'\n");
        d.double_click(d.at(40.0, 40.0));
        assert!(d.canvas.points && d.sel == [0]);
        d.mods = Modifiers::ALT;
        d.drag(d.at(60.0, 60.0), d.at(80.0, 70.0));
        assert_eq!(d.d(0), "M0 0 L40 0 L60 50 L0 40 Z");
        d.double_click(d.at(40.0, 20.0)); // on a line: a new point
        assert_eq!(d.d(0), "M0 0 L20 0 L40 0 L60 50 L0 40 Z");
        d.mods = Modifiers::NONE;
        assert_eq!(d.key(Key::ArrowUp), Some(true)); // that point
        assert_eq!((d.n(0, "y"), d.d(0)), (19, "M0 1 L20 0 L40 1 L60 51 L0 41 Z"));
        assert_eq!(d.key(Key::Delete), Some(true));
        assert_eq!(d.d(0), "M0 0 L40 0 L60 50 L0 40 Z");
        d.double_click(d.at(60.0, 20.0)); // on a point: round
        assert!(d.d(0).contains('C'), "{}", d.d(0));
        assert_eq!((d.key(Key::Escape), d.canvas.points), (Some(false), false));
        assert_eq!(d.key(Key::Delete), None); // now it is the element's turn
    }

    #[test]
    fn zoom_keeps_the_point_under_the_mouse() {
        let mut d = Desk::new(TWO);
        let p = d.at(50.0, 30.0);
        d.frame(vec![Event::PointerMoved(p)]);
        d.frame(vec![Event::Zoom(2.0)]);
        d.frame(vec![]);
        assert!((d.canvas.shown.0 - 5.0).abs() < 0.05, "{}", d.canvas.shown.0);
        assert!((d.at(50.0, 30.0) - p).length() < 1.0);
        for _ in 0..40 {
            d.frame(vec![Event::Zoom(3.0)]);
        }
        assert_eq!(d.canvas.shown.0, 32.0);
        d.canvas.reset_view();
        d.frame(vec![]);
        assert!((d.canvas.shown.0 - 2.5).abs() < 0.01);
    }

    #[test]
    fn clicks_reach_what_is_behind() {
        assert_eq!([pick(&[2, 0], None), pick(&[2, 0], Some(2)), pick(&[2, 0], Some(0)), pick(&[0], Some(2)), pick(&[], Some(0))], [Some(2), Some(0), Some(2), Some(0), None]);
    }
}
