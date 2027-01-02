//! The editor's look: shadcn/ui components from the `egui-shadcn` crate, with
//! its dark theme, the Inter font and Lucide icons. Everything the editor shows
//! goes through these few functions, so the crate is used in one place only.
//!
//! What the crate does not do well is settled here too: it gives screen readers
//! no names, and clicks on its `select` also reach what is behind the list, so
//! `select` is its button plus its dropdown menu (a real egui popup).

use eframe::egui::{self, Color32, FontFamily, FontId, Response, RichText, Stroke, Ui, WidgetInfo, WidgetType};
use egui_shadcn as sc;
pub use sc::ButtonVariant as Variant;
use std::sync::LazyLock;

/// Lucide icons, the ones in `assets/lucide.ttf` (see `assets/README.md`).
pub mod icon {
    pub const PLUS: char = '\u{e13d}';
    pub const UNDO: char = '\u{e2a1}';
    pub const REDO: char = '\u{e2a0}';
    pub const SAVE: char = '\u{e14d}';
    pub const COPY: char = '\u{e09e}';
    pub const TRASH: char = '\u{e18e}';
    pub const MENU: char = '\u{e115}';
    pub const CHEVRON_DOWN: char = '\u{e06d}';
    pub const CHEVRON_RIGHT: char = '\u{e06f}';
    pub const CHEVRON_LEFT: char = '\u{e06e}';
    pub const X: char = '\u{e1b2}';
    pub const FRONT: char = '\u{e4ef}';
    pub const BACK: char = '\u{e4f3}';
    pub const FOLDER: char = '\u{e247}';
    pub const FILE_CODE: char = '\u{e0c3}';
    pub const PACKAGE: char = '\u{e268}';
    pub const INFO: char = '\u{e0f9}';
    pub const WARNING: char = '\u{e193}';
    pub const GALLERY: char = '\u{e0ff}';
    pub const SUN: char = '\u{e178}';
    pub const MOON: char = '\u{e11e}';
    pub const DROPLETS: char = '\u{e0b5}';
    pub const BAN: char = '\u{e051}';
    pub const EYE: char = '\u{e0ba}';
    pub const EYE_OFF: char = '\u{e0bb}';
    pub const PLAY: char = '\u{e13c}';
    pub const POWER: char = '\u{e140}';
    pub const REFRESH: char = '\u{e145}';
    pub const LOG: char = '\u{e45f}';
    pub const MONITOR: char = '\u{e11d}';
    pub const POINTER: char = '\u{e1c3}';
    pub const SQUARE: char = '\u{e167}';
    pub const CIRCLE: char = '\u{e076}';
    pub const SLASH: char = '\u{e51d}';
    pub const PEN: char = '\u{e131}';
    pub const TYPE: char = '\u{e198}';
    pub const SPLINE: char = '\u{e38b}';
    pub const MINUS: char = '\u{e11c}';
    pub const MAXIMIZE: char = '\u{e112}';
    pub const GRID: char = '\u{e0e9}';
    pub const LOCK: char = '\u{e10b}';
    pub const UNLOCK: char = '\u{e10c}';
    pub const PASTE: char = '\u{e3e8}';
    pub const COPY_PLUS: char = '\u{e3fd}';
    pub const KEYBOARD: char = '\u{e284}';
    pub const ALIGN_LEFT: char = '\u{e271}';
    pub const ALIGN_CENTER: char = '\u{e26d}';
    pub const ALIGN_RIGHT: char = '\u{e26f}';
    pub const ALIGN_TOP: char = '\u{e270}';
    pub const ALIGN_MIDDLE: char = '\u{e26c}';
    pub const ALIGN_BOTTOM: char = '\u{e26e}';
    pub const SPREAD_X: char = '\u{e03c}';
    pub const SPREAD_Y: char = '\u{e27e}';
    pub const FLIP_X: char = '\u{e35d}';
    pub const FLIP_Y: char = '\u{e35f}';
    pub const IMAGE: char = '\u{e0f6}';
    pub const GRAPH: char = '\u{e2a5}';
    pub const GAUGE: char = '\u{e1bf}';
    pub const CALENDAR: char = '\u{e063}';
    pub const FIELD: char = '\u{e265}';
    pub const SPECTRUM: char = '\u{e068}';
    pub const BAR: char = '\u{e376}';

    /// All of them, to check the font.
    #[cfg(test)]
    pub const ALL: &[char] = &[
        PLUS, UNDO, REDO, SAVE, COPY, TRASH, MENU, CHEVRON_DOWN, CHEVRON_RIGHT, CHEVRON_LEFT, X, FRONT, BACK, FOLDER, FILE_CODE, PACKAGE, INFO, WARNING, GALLERY, SUN, MOON, DROPLETS, BAN, EYE, EYE_OFF,
        PLAY, POWER, REFRESH, LOG, MONITOR, POINTER, SQUARE, CIRCLE, SLASH, PEN, TYPE, SPLINE, MINUS, MAXIMIZE, GRID, LOCK, UNLOCK, PASTE, COPY_PLUS, KEYBOARD, ALIGN_LEFT, ALIGN_CENTER, ALIGN_RIGHT, ALIGN_TOP,
        ALIGN_MIDDLE, ALIGN_BOTTOM, SPREAD_X, SPREAD_Y, FLIP_X, FLIP_Y, IMAGE, GRAPH, GAUGE, CALENDAR, FIELD, SPECTRUM, BAR,
    ];
}

static THEME: LazyLock<sc::Theme> = LazyLock::new(sc::Theme::default);

/// A switch that is off is drawn in the color of borders, which can hardly be
/// seen on this background: a lighter one.
static SWITCH: LazyLock<sc::Theme> = LazyLock::new(|| {
    let mut t = sc::Theme::default();
    t.palette.input = sc::mix(t.palette.background, t.palette.foreground, 0.28);
    t
});

pub fn palette() -> &'static sc::ColorPalette {
    &THEME.palette
}

/// Height of a button, a field or a list: they line up when side by side.
pub const HEIGHT: f32 = 32.0;

// ------------------------------------------------------------------ setup

/// The crate's colors for everything egui draws itself: labels, number fields,
/// tooltips, popups, scroll bars and the color picker.
pub fn style(ctx: &egui::Context) {
    let p = palette();
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        for (kind, size) in [(egui::TextStyle::Body, 14.0), (egui::TextStyle::Button, 14.0), (egui::TextStyle::Heading, 18.0), (egui::TextStyle::Monospace, 13.0), (egui::TextStyle::Small, 12.5)] {
            if let Some(f) = s.text_styles.get_mut(&kind) {
                f.size = size;
            }
        }
        if let Some(f) = s.text_styles.get_mut(&egui::TextStyle::Heading) {
            f.family = medium();
        }
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.window_margin = egui::Margin::same(14);
        let v = &mut s.visuals;
        v.panel_fill = p.background;
        v.window_fill = p.popover;
        v.window_stroke = Stroke::new(1.0_f32, p.border);
        v.window_corner_radius = 10.0.into();
        v.menu_corner_radius = 8.0.into();
        v.faint_bg_color = p.card;
        v.extreme_bg_color = p.background;
        v.weak_text_color = Some(p.muted_foreground);
        v.hyperlink_color = p.foreground;
        v.selection.bg_fill = p.accent;
        v.selection.stroke = Stroke::new(1.0_f32, p.accent_foreground);
        v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(90) };
        v.window_shadow = v.popup_shadow;
        let states = [(&mut v.widgets.noninteractive, p.background, p.border), (&mut v.widgets.inactive, p.background, p.input), (&mut v.widgets.hovered, p.accent, p.input), (&mut v.widgets.active, p.accent, p.ring), (&mut v.widgets.open, p.accent, p.input)];
        for (w, fill, line) in states {
            w.corner_radius = 6.0.into();
            w.expansion = 0.0;
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0_f32, line);
            w.fg_stroke = Stroke::new(1.0_f32, p.foreground);
        }
    });
}

/// Inter and the icons come first; `system` fonts (symbols) after egui's own.
pub fn fonts(ctx: &egui::Context, system: Vec<(String, Vec<u8>)>) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, data: egui::FontData| {
        fonts.font_data.insert(name.to_string(), std::sync::Arc::new(data));
    };
    add("inter", egui::FontData::from_static(include_bytes!("../assets/Inter-Regular.ttf")));
    add("inter-medium", egui::FontData::from_static(include_bytes!("../assets/Inter-Medium.ttf")));
    add("lucide", egui::FontData::from_static(include_bytes!("../assets/lucide.ttf")));
    // Icons stand on the line of the text: moved down when mixed with it, to be centered.
    let tweak = egui::FontTweak { y_offset_factor: 0.12, ..Default::default() };
    add("lucide-inline", egui::FontData::from_static(include_bytes!("../assets/lucide.ttf")).tweak(tweak));
    let names: Vec<String> = system.iter().map(|(n, _)| n.clone()).collect();
    for (name, bytes) in system {
        add(&name, egui::FontData::from_owned(bytes));
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts.families.entry(family).or_default().extend(names.iter().cloned());
    }
    let rest = fonts.families[&FontFamily::Proportional].clone();
    let with = |first: &str| [first.to_string(), "lucide-inline".to_string()].into_iter().chain(rest.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, with("inter"));
    fonts.families.insert(medium(), with("inter-medium"));
    fonts.families.insert(icons(), vec!["lucide".into()]);
    ctx.set_fonts(fonts);
}

fn medium() -> FontFamily {
    FontFamily::Name("medium".into())
}

fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

/// Text a little heavier than the rest: titles, buttons.
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(medium()).color(palette().foreground)
}

pub fn paint_icon(p: &egui::Painter, c: char, center: egui::Pos2, size: f32, color: Color32) {
    p.text(center, egui::Align2::CENTER_CENTER, c, FontId::new(size, icons()), color);
}

/// What a screen reader says about a control.
fn named(ui: &Ui, r: Response, kind: WidgetType, name: &str) -> Response {
    let on = ui.is_enabled();
    r.widget_info(|| WidgetInfo::labeled(kind, on, name));
    r
}

// ------------------------------------------------------------------ buttons

/// `ui.add(Button::new("Copy").icon(icon::COPY))`. Outlined unless told otherwise.
pub struct Button<'a> {
    text: &'a str,
    icon: Option<char>,
    after: Option<char>,
    variant: Variant,
    width: f32,
    large: bool,
    spread: bool,
}

impl<'a> Button<'a> {
    pub fn new(text: &'a str) -> Self {
        Button { text, icon: None, after: None, variant: Variant::Outline, width: 0.0, large: false, spread: false }
    }
    /// The button for the main thing to do.
    pub fn main(text: &'a str) -> Self {
        Button { variant: Variant::Default, large: true, ..Button::new(text) }
    }
    pub fn ghost(self) -> Self {
        Button { variant: Variant::Ghost, ..self }
    }
    pub fn icon(self, c: char) -> Self {
        Button { icon: Some(c), ..self }
    }
    pub fn width(self, width: f32) -> Self {
        Button { width, ..self }
    }
    /// Text on the left and `c` at the right end, like the trigger of a list.
    fn spread(self, c: char) -> Self {
        Button { after: Some(c), spread: true, ..self }
    }
}

impl egui::Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let paint = |c: char| move |p: &egui::Painter, at: egui::Pos2, size: f32, color: Color32| paint_icon(p, c, at, size, color);
        let (before, after) = (self.icon.map(paint), self.after.map(paint));
        let text = if self.spread { RichText::new(self.text) } else { RichText::new(self.text).family(medium()) };
        let size = if self.large { sc::ButtonSize::Default } else { sc::ButtonSize::Sm };
        let mut b = sc::Button::new(text).variant(self.variant).size(size).min_width(self.width);
        if self.spread {
            b = b.justify(sc::ButtonJustify::Between);
        }
        if let Some(i) = &before {
            b = b.icon(i);
        }
        if let Some(i) = &after {
            b = b.trailing_icon(i);
        }
        // Disabled buttons are faded by egui (`add_enabled`), not by the crate as well.
        let r = b.show(ui, &THEME);
        named(ui, r, WidgetType::Button, self.text).on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// A small button with just an icon. `name` is its tooltip.
pub fn icon_button(ui: &mut Ui, c: char, name: &str) -> Response {
    let paint = move |p: &egui::Painter, at: egui::Pos2, size: f32, color: Color32| paint_icon(p, c, at, size, color);
    let r = sc::Button::new("").variant(Variant::Ghost).size(sc::ButtonSize::IconSm).icon(&paint).show(ui, &THEME);
    named(ui, r, WidgetType::Button, name).on_hover_text(name)
}

/// Like `icon_button`, as low as a line of text: it does not make the line taller.
pub fn clear_button(ui: &mut Ui, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
    let hot = r.hovered() || r.has_focus();
    if hot {
        ui.painter().rect_filled(rect, 4.0, palette().accent);
    }
    paint_icon(ui.painter(), icon::X, rect.center(), 14.0, if hot { palette().foreground } else { palette().muted_foreground });
    named(ui, r, WidgetType::Button, tip).on_hover_text(tip)
}

/// A square button of a tool bar: pressed while `on`.
pub fn tool_button(ui: &mut Ui, c: char, on: bool, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::click());
    let p = palette();
    let (fill, ink) = if on { (p.primary, p.primary_foreground) } else if r.hovered() || r.has_focus() { (p.accent, p.foreground) } else { (Color32::TRANSPARENT, p.foreground) };
    ui.painter().rect_filled(rect, 6.0, fill);
    paint_icon(ui.painter(), c, rect.center(), 17.0, if ui.is_enabled() { ink } else { p.muted_foreground });
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, on, tip));
    r.on_hover_text(tip)
}

fn focus_id() -> egui::Id {
    egui::Id::new("focus-text")
}

/// The text of the selected element should be ready to type in.
pub fn focus_text(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(focus_id(), true));
}

/// Whether that was asked for since the last time.
pub fn wants_text(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(focus_id())).is_some()
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let r = ui
        .scope(|ui| {
            // No room for the crate's own label: it stays empty.
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().interact_size.x = 0.0;
            sc::switch_with_options(ui, &SWITCH, on, "", sc::SwitchOptions { size: sc::SwitchSize::Size1, ..Default::default() })
        })
        .inner;
    let (enabled, now) = (ui.is_enabled(), *on);
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, now, name));
    r
}

/// Buttons side by side, one of them pressed. Returns the one just chosen.
pub fn toggle_group(ui: &mut Ui, options: &[&str], current: Option<usize>) -> Option<usize> {
    let mut pick = None;
    sc::toggle_group(ui, sc::ToggleGroupProps { variant: sc::ToggleVariant::Outline, size: sc::ControlSize::Sm }, |ui, group| {
        for (i, text) in options.iter().enumerate() {
            let mut on = current == Some(i);
            // A place of its own: the crate's animation would mix up the buttons.
            let r = ui.push_id(i, |ui| if i + 1 == options.len() { sc::toggle_group_item_last(ui, &THEME, group, &mut on, *text) } else { sc::toggle_group_item(ui, &THEME, group, &mut on, *text) }).inner;
            if r.clicked() {
                pick = Some(i);
            }
        }
    });
    pick
}

// ------------------------------------------------------------------ fields

/// True when `rect` is what the mouse is over: not a menu or a dialog above it,
/// and not something beside the page it was scrolled out of.
fn under_mouse(ui: &Ui, rect: egui::Rect) -> bool {
    ui.ctx().pointer_hover_pos().is_some_and(|p| rect.intersect(ui.clip_rect()).contains(p) && ui.ctx().layer_id_at(p).is_none_or(|l| l == ui.layer_id()))
}

/// Two things the crate gets wrong around a field: what comes next would be
/// placed over its lower edge, so its room is set apart first; and it takes the
/// focus when its place is clicked even if a menu is above it, but not when the
/// click is on its border.
fn field(ui: &mut Ui, size: egui::Vec2, show: impl FnOnce(&mut Ui) -> Response) -> Response {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let before = ui.memory(|m| m.focused());
    let mut inside = ui.new_child(egui::UiBuilder::new().id_salt("field").max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    let r = show(&mut inside);
    if ui.is_enabled() && ui.input(|i| i.pointer.primary_clicked()) {
        if under_mouse(ui, rect) {
            r.request_focus();
        } else if before != Some(r.id) {
            ui.memory_mut(|m| m.surrender_focus(r.id));
        }
    }
    r
}

pub fn input(ui: &mut Ui, id: &str, text: &mut String, width: f32, hint: &str) -> Response {
    field(ui, egui::vec2(width, HEIGHT), |ui| sc::Input::new(id).width(width).placeholder(hint).show(ui, &THEME, text))
}

/// A field for a few lines of text.
pub fn textarea(ui: &mut Ui, id: &str, text: &mut String, width: f32) -> Response {
    let height = sc::TextareaSize::default().line_height() * 2.0 + sc::TextareaSize::default().padding().y * 2.0;
    field(ui, egui::vec2(width, height), |ui| {
        let p = sc::TextareaProps::new(id, text).rows(2).width(width).resize(sc::TextareaResize::None);
        sc::textarea_with_props(ui, &THEME, p)
    })
}

/// A number: drag it or click to type.
pub fn number(ui: &mut Ui, dv: egui::DragValue<'_>) -> Response {
    ui.add_sized([72.0, HEIGHT], dv)
}

/// A slider over the usual values, and the number beside it, which can be
/// typed beyond them. Returns true if changed.
pub fn slider(ui: &mut Ui, n: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64, suffix: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let mut v = vec![*n as f32];
        let width = (ui.available_width() - 88.0).clamp(60.0, 300.0);
        // The thumb hangs over the ends of the track.
        ui.add_space(8.0);
        let r = sc::slider_with_props(ui, &THEME, sc::SliderProps::new("slider", &mut v).min(*range.start() as f32).max(*range.end() as f32).step(step as f32).width(width - 8.0));
        // `v` comes back inside the range even if nobody touched it, and a click
        // does not count as a change for the crate: look at what happened instead.
        // (Space on a focused slider is a "click" too, wherever the mouse is.)
        if r.changed() || (r.clicked() && r.contains_pointer()) {
            *n = ((v[0] as f64 / step).round() * step * 100.0).round() / 100.0;
            changed = true;
        }
        // The crate fills the track only between two thumbs: fill it up to this one.
        let size = sc::SliderSize::default();
        let at = ((v[0] as f64 - range.start()) / (range.end() - range.start())) as f32;
        let end = r.rect.left() + r.rect.width() * at - size.thumb_size() / 2.0;
        if end > r.rect.left() {
            let fill = egui::Rect::from_x_y_ranges(r.rect.left()..=end, r.rect.center().y - size.track_size() / 2.0..=r.rect.center().y + size.track_size() / 2.0);
            ui.painter().rect_filled(fill, size.track_size() / 2.0, palette().primary);
        }
        let now = *n;
        r.widget_info(|| WidgetInfo::slider(true, now, ""));
        ui.add_space(4.0);
        let dv = egui::DragValue::new(n).speed(step).suffix(suffix).custom_formatter(|n, _| ((n * 100.0).round() / 100.0).to_string());
        changed |= ui.add_sized([64.0, HEIGHT], dv).changed();
    });
    changed
}

/// A list to choose from, closed until clicked. `add` fills it with `option`s.
pub fn select<R>(ui: &mut Ui, shown: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let text = fit(ui, shown, width - 46.0);
    let trigger = ui.add(Button::new(&text).width(width).spread(icon::CHEVRON_DOWN));
    trigger.widget_info(|| {
        let mut info = WidgetInfo::new(WidgetType::ComboBox);
        info.current_text_value = Some(shown.to_string());
        info
    });
    menu(ui, &trigger, width - 10.0, add)
}

/// Shortens a text that does not fit (the crate's buttons grow instead).
fn fit(ui: &Ui, text: &str, width: f32) -> String {
    let wide = |s: &str| ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(13.0), Color32::WHITE).size().x;
    if wide(text) <= width {
        return text.to_string();
    }
    let mut n = text.chars().count();
    loop {
        n = n.saturating_sub(1);
        let s = format!("{}…", text.chars().take(n).collect::<String>().trim_end());
        if n == 0 || wide(&s) <= width {
            return s;
        }
    }
}

// ------------------------------------------------------------------ menus

/// The menu of `trigger`, when open. Any click closes it.
pub fn menu<R>(ui: &mut Ui, trigger: &Response, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    sc::dropdown_menu(ui, &THEME, sc::DropdownMenuProps::new(trigger).width(width), |ui| {
        ui.set_max_width(width.max(120.0));
        egui::ScrollArea::vertical().max_height(440.0).show(ui, add).inner
    })
}

pub fn item(ui: &mut Ui, c: char, text: &str) -> Response {
    let c = c.to_string();
    let r = sc::dropdown_menu_item(ui, &THEME, sc::DropdownMenuItemProps::new(text).icon(&c).inset(true));
    named(ui, r, WidgetType::Button, text)
}

/// A line of a list; the current one has a check mark.
pub fn option(ui: &mut Ui, on: bool, text: &str) -> Response {
    let r = sc::dropdown_menu_checkbox_item(ui, &THEME, sc::DropdownMenuCheckboxItemProps::new(text, on));
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, enabled, on, text));
    r
}

pub fn menu_label(ui: &mut Ui, text: &str) {
    sc::dropdown_menu_label(ui, &THEME, sc::DropdownMenuLabelProps::new(text));
}

pub fn menu_separator(ui: &mut Ui) {
    sc::dropdown_menu_separator(ui, &THEME);
}

// ------------------------------------------------------------------ blocks

pub fn separator(ui: &mut Ui) {
    sc::separator(ui, &THEME, sc::SeparatorProps::default().gap(0.0));
}

/// A title that opens and closes what is under it.
pub fn collapsible(ui: &mut Ui, id: impl std::hash::Hash, title: &str, add: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id(id);
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let was = open;
    let c = if open { icon::CHEVRON_DOWN } else { icon::CHEVRON_RIGHT };
    sc::collapsible(ui, &THEME, sc::CollapsibleProps::new(id, &mut open), |ui, state| {
        let width = ui.available_width();
        state.trigger(ui, |ui| {
            let r = ui.add(Button::new(title).ghost().width(width).spread(c));
            r.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, was, title));
            r
        });
        state.content(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 12, right: 0, top: 2, bottom: 6 }).show(ui, add);
        });
    });
    ui.data_mut(|d| d.insert_temp(id, open));
}

/// Something is wrong: what, and the details.
pub fn alert(ui: &mut Ui, title: &str, details: &str) {
    let p = palette();
    egui::Frame::NONE.fill(p.card).stroke(Stroke::new(1.0_f32, p.border)).corner_radius(8.0).inner_margin(12.0).show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.label(RichText::new(icon::WARNING).family(icons()).size(16.0).color(p.destructive));
            ui.vertical(|ui| {
                ui.add(egui::Label::new(strong(title).color(p.destructive)).wrap());
                ui.add(egui::Label::new(RichText::new(details).small().color(p.muted_foreground)).wrap());
            });
        });
    });
}

pub fn badge(ui: &mut Ui, text: &str) {
    sc::badge(ui, &THEME, sc::BadgeProps::new(text).variant(sc::BadgeVariant::Secondary));
}

/// A window over the editor. Returns what `add` returned, and true if it was
/// dismissed (Esc, a click outside or the X).
pub fn dialog<R>(ctx: &egui::Context, id: &str, title: &str, description: &str, close: &str, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let t = sc::dialog_tokens_with_options(&THEME, sc::DialogSize::Size3, false);
    let frame = egui::Frame::NONE.fill(t.background).stroke(t.border).corner_radius(t.layout.rounding).inner_margin(t.layout.padding);
    let mut x = false;
    let r = egui::Modal::new(egui::Id::new(id)).frame(frame).backdrop_color(Color32::from_black_alpha(150)).show(ctx, |ui| {
        let top = ui.cursor().min;
        ui.heading(title);
        ui.label(RichText::new(description).color(palette().muted_foreground));
        ui.add_space(10.0);
        let r = add(ui);
        let corner = egui::Rect::from_min_size(egui::pos2(ui.min_rect().right() - 26.0, top.y - 6.0), egui::vec2(HEIGHT, HEIGHT));
        x = ui.scope_builder(egui::UiBuilder::new().max_rect(corner), |ui| icon_button(ui, icon::X, close).clicked()).inner;
        r
    });
    let dismissed = x || r.should_close();
    (r.inner, dismissed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs one frame with the editor's fonts and look.
    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, mut add: impl FnMut(&mut Ui)) {
        let input = egui::RawInput { events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 400.0))), ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| add(ui));
        });
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        fonts(&ctx, Vec::new());
        style(&ctx);
        ctx
    }

    fn click(at: egui::Pos2) -> [Vec<egui::Event>; 3] {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)]]
    }

    /// Every icon is in the font (a missing one would show as an empty box).
    #[test]
    fn icons_are_in_the_font() {
        let ctx = context();
        frame(&ctx, vec![], |ui| {
            for &c in icon::ALL {
                assert!(ui.fonts_mut(|f| f.has_glyph(&FontId::new(14.0, icons()), c)), "{:x}", c as u32);
            }
        });
    }

    /// A value outside the slider's range is only changed by the user.
    #[test]
    fn sliders_leave_untouched_values_alone() {
        let ctx = context();
        let mut n = 250.25;
        let mut rect = egui::Rect::NOTHING;
        for _ in 0..3 {
            frame(&ctx, vec![], |ui| {
                rect = ui.scope(|ui| assert!(!slider(ui, &mut n, 0.0..=100.0, 1.0, ""))).response.rect;
            });
        }
        assert_eq!(n, 250.25);
        let mut changed = false;
        for events in click(egui::pos2(rect.left() + 100.0, rect.center().y)) {
            frame(&ctx, events, |ui| changed |= slider(ui, &mut n, 0.0..=100.0, 1.0, ""));
        }
        assert!(changed && n < 100.0 && n.fract() == 0.0, "{n}");
    }

    /// Choosing from a list neither presses nor focuses what is behind it.
    #[test]
    fn lists_keep_their_clicks() {
        let ctx = context();
        let (mut chosen, mut behind, mut trigger, mut line) = (0, false, egui::Rect::NOTHING, egui::Rect::NOTHING);
        let mut text = String::new();
        let mut focused = false;
        let mut go = |events: Vec<egui::Event>, chosen: &mut i32, line: &mut egui::Rect, trigger: &mut egui::Rect| {
            frame(&ctx, events, |ui| {
                *trigger = ui
                    .scope(|ui| {
                        select(ui, "one", 200.0, |ui| {
                            for i in 0..3 {
                                let r = option(ui, i == 0, "x");
                                if i == 1 {
                                    *line = r.rect;
                                }
                                if r.clicked() {
                                    *chosen = i;
                                }
                            }
                        })
                    })
                    .response
                    .rect;
                focused |= input(ui, "behind", &mut text, 200.0, "").has_focus();
                for _ in 0..3 {
                    behind |= ui.add(Button::new("behind").width(200.0)).clicked();
                }
            });
        };
        go(vec![], &mut chosen, &mut line, &mut trigger);
        for e in click(trigger.center()) {
            go(e, &mut chosen, &mut line, &mut trigger);
        }
        for _ in 0..3 {
            go(vec![], &mut chosen, &mut line, &mut trigger);
        }
        assert!(line.is_positive(), "the list is open");
        for e in click(line.center()) {
            go(e, &mut chosen, &mut line, &mut trigger);
        }
        go(vec![], &mut chosen, &mut line, &mut trigger);
        assert_eq!((chosen, behind, focused), (1, false, false));
    }

    /// Click anywhere in a field, type, and what follows stays below it.
    #[test]
    fn fields_take_text() {
        let ctx = context();
        let (mut one, mut many, mut rects) = (String::new(), String::from("a"), Vec::new());
        let mut go = |events: Vec<egui::Event>, one: &mut String, many: &mut String| {
            frame(&ctx, events, |ui| {
                let top = ui.cursor().top();
                input(ui, "one", one, 200.0, "hint");
                let middle = ui.cursor().top();
                textarea(ui, "many", many, 200.0);
                rects = vec![top, middle, ui.cursor().top()];
            });
            rects.clone()
        };
        go(vec![], &mut one, &mut many);
        let r = go(vec![], &mut one, &mut many);
        assert!(r[1] - r[0] >= HEIGHT && r[2] - r[1] >= 50.0, "{r:?}");
        for (y, text) in [(r[1] - 10.0, "é1"), (r[2] - 12.0, "b")] {
            for e in click(egui::pos2(150.0, y)) {
                go(e, &mut one, &mut many);
            }
            go(vec![], &mut one, &mut many);
            go(vec![egui::Event::Text(text.into())], &mut one, &mut many);
        }
        assert_eq!((one.as_str(), many.as_str()), ("é1", "ab"));
    }

    #[test]
    fn long_names_are_shortened() {
        let ctx = context();
        frame(&ctx, vec![], |ui| {
            assert_eq!(fit(ui, "ok", 100.0), "ok");
            let s = fit(ui, "ação muito comprida mesmo", 60.0);
            assert!(s.ends_with('…') && s.starts_with("a"), "{s}");
            assert_eq!(fit(ui, "ação", 0.0), "…");
        });
    }
}
