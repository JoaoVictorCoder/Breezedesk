//! The middle of the editor: the widget itself. Click an element to select it,
//! drag to move, pull a handle to resize. The changes go to the TOML document.

use crate::i18n::t;
use crate::preview::Preview;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use toml_edit::{value, DocumentMut, Table};

pub const ACCENT: Color32 = Color32::from_rgb(56, 152, 255);
const GUIDE: Color32 = Color32::from_rgb(255, 92, 170);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Handle {
    Move,
    Right,
    Bottom,
    Corner,
    /// The widget's own corner.
    Widget,
}

/// A drag in progress: everything is computed from where it began, so rounding never adds up.
struct Drag {
    handle: Handle,
    from: Pos2,
    rect: Rect,
    start: Table,
    moved: bool,
}

#[derive(Default)]
pub struct Canvas {
    drag: Option<Drag>,
}

fn num(tb: &Table, k: &str) -> Option<f64> {
    tb.get(k).and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
}

/// Whole pixels, keeping the comments around the number.
fn set_num(tb: &mut Table, k: &str, n: f64) {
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

/// Moves an element `by` pixels from where `start` had it.
pub fn move_by(tb: &mut Table, start: &Table, by: Vec2) {
    for (k, d) in [("x", by.x), ("y", by.y)] {
        set_num(tb, k, num(start, k).unwrap_or(0.0) + d as f64);
    }
    // The point it turns around goes along.
    let center: Vec<f64> = start.get("rotate_center").and_then(|i| i.as_array()).into_iter().flatten().filter_map(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64))).collect();
    if let [x, y] = center[..] {
        tb["rotate_center"] = value(toml_edit::Array::from_iter([(x + by.x as f64).round() as i64, (y + by.y as f64).round() as i64]));
    }
}

/// The handles that make sense for an element.
fn handles(tb: &Table) -> &'static [Handle] {
    match tb.get("type").and_then(|v| v.as_str()).unwrap_or("") {
        "text" if tb.contains_key("wrap") || tb.contains_key("max_width") => &[Handle::Corner, Handle::Right],
        "text" | "ring" | "image" => &[Handle::Corner],
        _ => &[Handle::Corner, Handle::Right, Handle::Bottom],
    }
}

/// Resizes an element that was drawn at `rect` when the drag began.
pub fn resize(tb: &mut Table, start: &Table, rect: Rect, handle: Handle, by: Vec2) {
    let (dx, dy) = (by.x as f64, by.y as f64);
    match start.get("type").and_then(|v| v.as_str()).unwrap_or("") {
        "text" if handle == Handle::Right => {
            let k = if start.contains_key("wrap") { "wrap" } else { "max_width" };
            set_num(tb, k, (num(start, k).unwrap_or(rect.width() as f64) + dx).max(20.0));
        }
        "text" => {
            let h = rect.height().max(1.0) as f64;
            set_num(tb, "size", (num(start, "size").unwrap_or(14.0) * (h + dy) / h).clamp(6.0, 400.0));
        }
        "ring" => set_num(tb, "radius", (num(start, "radius").unwrap_or(30.0) + dx.max(dy)).max(4.0)),
        "image" => {
            // With only one side in the file, the other follows the picture's shape.
            let (w, h) = (start.contains_key("w"), start.contains_key("h"));
            if w || !h {
                set_num(tb, "w", (rect.width() as f64 + dx).max(4.0));
            }
            if h {
                set_num(tb, "h", (rect.height() as f64 + dy).max(4.0));
            }
        }
        _ => {
            if handle != Handle::Bottom {
                set_num(tb, "w", (num(start, "w").unwrap_or(0.0) + dx).max(1.0));
            }
            if handle != Handle::Right {
                set_num(tb, "h", (num(start, "h").unwrap_or(0.0) + dy).max(1.0));
            }
        }
    }
}

/// Small push that lines `r` up with an edge or the middle of the others, when
/// closer than `near`. Returns the push and the lines to show.
pub fn line_up(r: Rect, others: &[Rect], near: f32) -> (Vec2, Option<f32>, Option<f32>) {
    let axis = |mine: [f32; 3], theirs: Vec<f32>| {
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
    let x = axis([r.left(), r.center().x, r.right()], others.iter().flat_map(|o| [o.left(), o.center().x, o.right()]).collect());
    let y = axis([r.top(), r.center().y, r.bottom()], others.iter().flat_map(|o| [o.top(), o.center().y, o.bottom()]).collect());
    (vec2(x.map_or(0.0, |b| b.0), y.map_or(0.0, |b| b.0)), x.map(|b| b.1), y.map(|b| b.1))
}

/// The element a click selects: the topmost one, or the next one below when it
/// is selected already (so one behind another can be reached).
pub fn pick(rects: &[Option<Rect>], p: Pos2, slack: f32, now: Option<usize>) -> Option<usize> {
    let hits: Vec<usize> = (0..rects.len()).rev().filter(|&i| rects[i].is_some_and(|r| r.expand(slack).contains(p))).collect();
    match now.and_then(|n| hits.iter().position(|&i| i == n)) {
        Some(at) => hits.get((at + 1) % hits.len()).copied(),
        None => hits.first().copied(),
    }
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

impl Canvas {
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn cancel(&mut self) {
        self.drag = None;
    }

    /// Draws the widget and handles the mouse. Returns true if the document changed.
    pub fn show(&mut self, ui: &mut egui::Ui, pv: &mut Preview, doc: &mut DocumentMut, sel: &mut Option<usize>, titles: &[String]) -> bool {
        let (area, resp) = ui.allocate_exact_size(ui.available_size().max(vec2(50.0, 50.0)), Sense::click_and_drag());
        wallpaper(ui, area);
        let painter = ui.painter().with_clip_rect(area);
        let Some(size) = pv.size() else {
            painter.text(area.center(), egui::Align2::CENTER_CENTER, t("Não dá para mostrar este widget ainda.", "This widget can't be shown yet."), egui::FontId::proportional(16.0), Color32::WHITE);
            return false;
        };
        let room = (area.size() - vec2(80.0, 80.0)).max(vec2(40.0, 40.0));
        // While resizing the widget the zoom must stand still under the mouse.
        let key = ui.id().with("zoom");
        let fit = (room.x / size.x).min(room.y / size.y).clamp(0.05, 2.5);
        let held = self.drag.as_ref().is_some_and(|d| d.handle == Handle::Widget);
        let (zoom, origin) = ui.data(|d| d.get_temp::<(f32, Pos2)>(key)).filter(|_| held).unwrap_or((fit, area.center() - size * fit / 2.0));
        ui.data_mut(|d| d.insert_temp(key, (zoom, origin)));
        let to_screen = |r: Rect| Rect::from_min_max(origin + r.min.to_vec2() * zoom, origin + r.max.to_vec2() * zoom);
        let to_widget = |p: Pos2| ((p - origin) / zoom).to_pos2();

        let whole = Rect::from_min_size(Pos2::ZERO, size);
        if let Some(tex) = pv.texture(ui.ctx(), zoom * ui.ctx().pixels_per_point()) {
            painter.image(tex, to_screen(whole), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        painter.rect_stroke(to_screen(whole).expand(1.0), 0.0, Stroke::new(1.0_f32, Color32::from_white_alpha(if sel.is_none() { 120 } else { 45 })), StrokeKind::Outside);

        let rects: Vec<Option<Rect>> = (0..pv.count()).map(|i| pv.bounds(i)).collect();
        if sel.is_some_and(|i| i >= rects.len()) {
            *sel = None;
        }
        let selected = sel.and_then(|i| Some((i, rects[i]?)));
        // Handles sit just outside, so a thin bar can still be grabbed in the middle.
        let mut grips: Vec<(Handle, Pos2)> = Vec::new();
        if let Some((i, r)) = selected {
            let s = to_screen(r).expand(5.0);
            for h in element(doc, i).map_or(&[][..], handles) {
                grips.push((*h, match h {
                    Handle::Right => s.right_center(),
                    Handle::Bottom => s.center_bottom(),
                    _ => s.right_bottom(),
                }));
            }
        } else {
            grips.push((Handle::Widget, to_screen(whole).right_bottom()));
        }

        let mouse = resp.hover_pos();
        let grip_at = |p: Pos2| grips.iter().find(|(_, g)| g.distance(p) <= 11.0).map(|(h, _)| *h);
        let slack = 4.0 / zoom;
        let under = |p: Pos2| pick(&rects, to_widget(p), slack, None);

        let mut changed = false;
        if resp.drag_started_by(egui::PointerButton::Primary) {
            let from = ui.input(|i| i.pointer.press_origin()).or(mouse).unwrap_or_default();
            let at = to_widget(from);
            self.drag = match grip_at(from) {
                Some(Handle::Widget) => Some(Drag { handle: Handle::Widget, from: at, rect: whole, start: Table::new(), moved: false }),
                Some(h) => selected.and_then(|(i, rect)| Some(Drag { handle: h, from: at, rect, start: element(doc, i)?.clone(), moved: false })),
                None => {
                    // The selected element moves even when something covers it.
                    if !selected.is_some_and(|(_, r)| r.expand(slack).contains(at)) {
                        *sel = under(from);
                    }
                    sel.and_then(|i| Some(Drag { handle: Handle::Move, from: at, rect: rects[i]?, start: element(doc, i)?.clone(), moved: false }))
                }
            };
        }
        let mut guides = (None, None);
        if let (Some(d), Some(p)) = (&mut self.drag, ui.input(|i| i.pointer.interact_pos())) {
            let mut by = to_widget(p) - d.from;
            if d.handle == Handle::Move && !ui.input(|i| i.modifiers.alt) {
                let mut others: Vec<Rect> = rects.iter().enumerate().filter(|(i, _)| Some(*i) != *sel).filter_map(|(_, r)| *r).collect();
                others.push(whole);
                let (push, x, y) = line_up(d.rect.translate(by), &others, 5.0 / zoom);
                by += push;
                guides = (x, y);
            }
            d.moved |= by.length() * zoom > 2.0;
            if d.moved && resp.dragged() {
                let before = doc.to_string();
                match (d.handle, *sel) {
                    (Handle::Widget, _) => {
                        set_num(doc.as_table_mut(), "width", (d.rect.width() + by.x).max(16.0) as f64);
                        set_num(doc.as_table_mut(), "height", (d.rect.height() + by.y).max(16.0) as f64);
                    }
                    (h, Some(i)) => {
                        if let Some(tb) = element_mut(doc, i) {
                            if h == Handle::Move { move_by(tb, &d.start, by) } else { resize(tb, &d.start, d.rect, h, by) }
                        }
                    }
                    _ => {}
                }
                changed = doc.to_string() != before;
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None;
        }
        if resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos().filter(|p| grip_at(*p).is_none()) {
                *sel = pick(&rects, to_widget(p), slack, *sel);
            }
        }

        // Outlines, over the picture.
        for (at, vertical) in [(guides.0, true), (guides.1, false)] {
            if let Some(v) = at.filter(|_| self.drag.is_some()) {
                let s = to_screen(whole);
                let line = if vertical { [pos2(origin.x + v * zoom, s.top() - 14.0), pos2(origin.x + v * zoom, s.bottom() + 14.0)] } else { [pos2(s.left() - 14.0, origin.y + v * zoom), pos2(s.right() + 14.0, origin.y + v * zoom)] };
                painter.line_segment(line, Stroke::new(1.0_f32, GUIDE));
            }
        }
        let hover = mouse.filter(|_| self.drag.is_none()).and_then(|p| if grip_at(p).is_some() { None } else { under(p) });
        if let Some((i, r)) = hover.filter(|h| Some(*h) != *sel).and_then(|i| Some((i, rects[i]?))) {
            painter.rect_stroke(to_screen(r).expand(3.0), 3.0, Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.8)), StrokeKind::Outside);
            if let Some(title) = titles.get(i) {
                let at = to_screen(r).left_top() - vec2(3.0, 8.0);
                let text = painter.layout_no_wrap(title.clone(), egui::FontId::proportional(12.0), Color32::WHITE);
                let back = Rect::from_min_size(at - vec2(0.0, text.size().y), text.size()).expand2(vec2(5.0, 2.0));
                painter.rect_filled(back, 4.0, ACCENT);
                painter.galley(back.min + vec2(5.0, 2.0), text, Color32::WHITE);
            }
        }
        if let Some(r) = sel.and_then(|i| pv.bounds(i)) {
            painter.rect_stroke(to_screen(r).expand(5.0), 3.0, Stroke::new(2.0_f32, ACCENT), StrokeKind::Middle);
        }
        for (_, g) in &grips {
            painter.circle(*g, 6.0, Color32::WHITE, Stroke::new(2.0_f32, ACCENT));
        }
        let cursor = match self.drag.as_ref().map(|d| d.handle).or_else(|| mouse.and_then(grip_at)) {
            Some(Handle::Move) => Some(egui::CursorIcon::Grabbing),
            Some(Handle::Right) => Some(egui::CursorIcon::ResizeHorizontal),
            Some(Handle::Bottom) => Some(egui::CursorIcon::ResizeVertical),
            Some(_) => Some(egui::CursorIcon::ResizeNwSe),
            None => hover.map(|_| egui::CursorIcon::Grab),
        };
        if let Some(c) = cursor {
            ui.ctx().set_cursor_icon(c);
        }
        changed
    }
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
    fn each_type_resizes_its_own_way() {
        let go = |s: &str, h: Handle, by: Vec2| {
            let start = tb(s);
            let mut t = start.clone();
            resize(&mut t, &start, r(0.0, 0.0, 100.0, 20.0), h, by);
            t.to_string()
        };
        assert_eq!(go("type = 'rect'\nw = 10\nh = 5\n", Handle::Corner, vec2(5.0, 5.0)), "type = 'rect'\nw = 15\nh = 10\n");
        assert_eq!(go("type = 'bar'\nw = 10\nh = 5\n", Handle::Right, vec2(5.0, 5.0)), "type = 'bar'\nw = 15\nh = 5\n");
        assert_eq!(go("type = 'bar'\nw = 10\nh = 5\n", Handle::Bottom, vec2(5.0, -50.0)), "type = 'bar'\nw = 10\nh = 1\n");
        assert_eq!(go("type = 'ring'\nradius = 30\n", Handle::Corner, vec2(4.0, 9.0)), "type = 'ring'\nradius = 39\n");
        assert_eq!(go("type = 'text'\nsize = 14\n", Handle::Corner, vec2(0.0, 20.0)), "type = 'text'\nsize = 28\n");
        assert_eq!(go("type = 'text'\nmax_width = 50\n", Handle::Right, vec2(9.0, 0.0)), "type = 'text'\nmax_width = 59\n");
        // A picture with its own size gets a width; its height follows.
        assert_eq!(go("type = 'image'\n", Handle::Corner, vec2(10.0, 0.0)), "type = 'image'\nw = 110\n");
        assert_eq!(go("type = 'image'\nh = 20\n", Handle::Corner, vec2(10.0, 10.0)), "type = 'image'\nh = 30\n");
    }

    #[test]
    fn lining_up() {
        let whole = r(0.0, 0.0, 200.0, 100.0);
        // Near the middle of the widget, horizontally only.
        assert_eq!(line_up(r(73.0, 20.0, 50.0, 10.0), &[whole], 4.0), (vec2(2.0, 0.0), Some(100.0), None));
        // The nearest line wins.
        let (push, x, _) = line_up(r(41.0, 20.0, 10.0, 10.0), &[r(40.0, 60.0, 30.0, 10.0), r(43.0, 80.0, 5.0, 5.0)], 4.0);
        assert_eq!((push.x, x), (-0.5, Some(45.5)));
        assert_eq!(line_up(r(20.0, 20.0, 10.0, 10.0), &[whole], 4.0), (Vec2::ZERO, None, None));
    }

    #[test]
    fn clicks_reach_what_is_behind() {
        let rects = [Some(r(0.0, 0.0, 100.0, 100.0)), None, Some(r(10.0, 10.0, 20.0, 20.0))];
        let p = pos2(15.0, 15.0);
        assert_eq!(pick(&rects, p, 0.0, None), Some(2));
        assert_eq!(pick(&rects, p, 0.0, Some(2)), Some(0));
        assert_eq!(pick(&rects, p, 0.0, Some(0)), Some(2));
        assert_eq!(pick(&rects, pos2(50.0, 50.0), 0.0, Some(2)), Some(0));
        assert_eq!(pick(&rects, pos2(150.0, 50.0), 0.0, Some(0)), None); // empty space: the widget
    }
}
