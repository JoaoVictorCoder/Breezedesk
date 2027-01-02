//! The list of layers: every element of the widget, the one in front at the top.
//! Click to select, drag to change the order, double-click to rename.

use crate::geometry::{self as geo, element};
use crate::i18n::t;
use crate::panel::Ask;
use crate::templates;
use crate::ui::{self, icon};
use eframe::egui::{self, vec2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};
use toml_edit::{DocumentMut, Table};

/// Whether an element is shown. None: it depends on an expression.
pub fn shown(tb: &Table) -> Option<bool> {
    let Some(v) = tb.get("visible") else { return Some(true) };
    match v.as_str().map(str::trim) {
        Some("true" | "1") => Some(true),
        Some("false" | "0") => Some(false),
        Some(_) => None,
        None => Some(v.as_bool().unwrap_or(true)),
    }
}

#[derive(Default)]
pub struct Layers {
    /// Being renamed, and the text so far.
    renaming: Option<(usize, String)>,
}

impl Layers {
    pub fn show(&mut self, ui: &mut egui::Ui, doc: &DocumentMut, sel: &[usize], titles: &[String]) -> Option<Ask> {
        let mut ask = None;
        ui.spacing_mut().item_spacing.y = 1.0;
        for (i, title) in titles.iter().enumerate().rev() {
            let Some(tb) = element(doc, i) else { continue };
            if let Some((_, text)) = self.renaming.as_mut().filter(|r| r.0 == i) {
                let r = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(vec2(8.0, 5.0)));
                let end = r.lost_focus();
                if end {
                    let text = text.trim().to_string();
                    ask = (!ui.input(|i| i.key_pressed(egui::Key::Escape))).then_some(Ask::Name(i, text));
                    self.renaming = None;
                } else {
                    r.request_focus();
                }
                continue;
            }
            ask = self.line(ui, tb, i, title, sel).or(ask);
        }
        ask
    }

    fn line(&mut self, ui: &mut egui::Ui, tb: &Table, i: usize, title: &str, sel: &[usize]) -> Option<Ask> {
        let mut ask = None;
        let p = ui::palette();
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click_and_drag());
        let on = sel.contains(&i);
        let hot = ui.rect_contains_pointer(rect) && !r.dragged();
        if on || hot {
            ui.painter().rect_filled(rect, 6.0, if on { p.accent } else { p.accent.gamma_multiply(0.5) });
        }
        let (show, lock) = (shown(tb), geo::locked(tb));
        // The two switches: only where the mouse is, or when not as usual.
        let mut right = rect.right() - 4.0;
        for (c, always, tip, what) in [
            (
                if show == Some(false) { icon::EYE_OFF } else { icon::EYE },
                show != Some(true),
                match show {
                    Some(true) => t("Esconder do widget", "Hide from the widget"),
                    Some(false) => t("Mostrar no widget", "Show in the widget"),
                    None => t("Aparece conforme uma condição (Mais opções > Avançado)", "Shown depending on a condition (More options > Advanced)"),
                },
                Ask::Show(i),
            ),
            (if lock { icon::LOCK } else { icon::UNLOCK }, lock, if lock { t("Destravar", "Unlock") } else { t("Travar: o mouse não pega no desenho", "Lock: the mouse can't grab it in the picture") }, Ask::Lock(i)),
        ] {
            if !(hot || always) {
                continue;
            }
            let at = Rect::from_min_size(egui::pos2(right - 24.0, rect.top() + 2.0), vec2(24.0, 24.0));
            right -= 24.0;
            let b = ui.interact(at, r.id.with(c), Sense::click());
            let ink = if b.hovered() && (c == icon::LOCK || c == icon::UNLOCK || show.is_some()) { p.foreground } else { p.muted_foreground };
            ui::paint_icon(ui.painter(), c, at.center(), 14.0, ink);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
            if b.on_hover_text(tip).clicked() {
                ask = Some(what);
            }
        }
        let ink = if show == Some(false) { p.muted_foreground } else { p.foreground };
        ui::paint_icon(ui.painter(), templates::type_icon(geo::kind(tb)), egui::pos2(rect.left() + 15.0, rect.center().y), 14.0, p.muted_foreground);
        let text = egui::text::LayoutJob::simple_singleline(title.into(), FontId::proportional(13.0), ink);
        let text = ui.fonts_mut(|f| f.layout_job(egui::text::LayoutJob { wrap: egui::text::TextWrapping::truncate_at_width(right - rect.left() - 32.0), ..text }));
        ui.painter().galley(egui::pos2(rect.left() + 28.0, rect.center().y - text.size().y / 2.0), text, Color32::WHITE);
        r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, title));

        if r.double_clicked() {
            let name = tb.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            self.renaming = Some((i, name));
        } else if r.clicked() {
            let many = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            let mut new: Vec<usize> = if many { sel.iter().copied().filter(|s| *s != i).collect() } else { vec![] };
            if !(many && on) {
                new.push(i);
            }
            ask = Some(Ask::Select(new));
        }
        r.dnd_set_drag_payload(i);
        if let Some(from) = r.dnd_hover_payload::<usize>().filter(|f| **f != i) {
            // It takes this place: in front of it when it comes from behind.
            let y = if *from < i { rect.top() } else { rect.bottom() };
            ui.painter().hline(rect.x_range(), y, Stroke::new(2.0_f32, crate::canvas::ACCENT));
        }
        if let Some(from) = r.dnd_release_payload::<usize>().filter(|f| **f != i) {
            ask = Some(Ask::Move(*from, i));
        }
        if r.dragged() {
            ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0_f32, p.ring), StrokeKind::Inside);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        ask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_shown() {
        let go = |s: &str| shown(s.parse::<DocumentMut>().unwrap().as_table());
        assert_eq!([go(""), go("visible = true"), go("visible = false"), go("visible = '0'"), go("visible = 'media_active'")], [Some(true), Some(true), Some(false), Some(false), None]);
    }
}
