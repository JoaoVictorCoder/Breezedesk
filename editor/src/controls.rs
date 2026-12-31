//! The controls that edit settings: friendly names, the right control for each
//! kind of value, and plain fields for anything the editor does not know.

use crate::fields::{self, Ctx, Field, Group, Kind};
use crate::i18n::t;
use eframe::egui::{self, RichText};
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table, Value};

/// Options shared by every control.
pub struct Opts<'a> {
    /// Show `update_ms` instead of "Update every".
    pub technical: bool,
    /// The widgets folder: picked files inside it are stored as relative paths.
    pub dir: &'a Path,
}

enum Edit {
    Set(Value),
    Remove,
}

/// `#RRGGBB` / `#RRGGBBAA` as separate (unmultiplied) bytes.
pub fn parse_color(s: &str) -> Option<[u8; 4]> {
    let h = s.trim().strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some([b(0)?, b(2)?, b(4)?, 255]),
        8 => Some([b(0)?, b(2)?, b(4)?, b(6)?]),
        _ => None,
    }
}

pub fn color_hex([r, g, b, a]: [u8; 4]) -> String {
    if a == 255 { format!("#{r:02X}{g:02X}{b:02X}") } else { format!("#{r:02X}{g:02X}{b:02X}{a:02X}") }
}

// Color and alpha are converted separately: going through egui's premultiplied
// Color32 would change the color of translucent values.
fn to_hsva([r, g, b, a]: [u8; 4]) -> egui::ecolor::Hsva {
    let mut h = egui::ecolor::Hsva::from_srgb([r, g, b]);
    h.a = a as f32 / 255.0;
    h
}

fn from_hsva(h: egui::ecolor::Hsva) -> [u8; 4] {
    let [r, g, b] = h.to_srgb();
    [r, g, b, (h.a.clamp(0.0, 1.0) * 255.0).round() as u8]
}

/// Color picker for a hex color in `text`. Works on unmultiplied values, so a
/// translucent color keeps its hue. Returns true if changed.
fn color_button(ui: &mut egui::Ui, text: &mut String) -> bool {
    let Some(c) = parse_color(text) else { return false };
    let mut hsva = to_hsva(c);
    if egui::color_picker::color_edit_button_hsva(ui, &mut hsva, egui::color_picker::Alpha::OnlyBlend).changed() {
        let new = from_hsva(hsva);
        if new != c {
            *text = color_hex(new);
            return true;
        }
    }
    false
}

/// Replaces a value but keeps its comments/spacing.
pub fn set_value(slot: &mut Value, mut new: Value) {
    *new.decor_mut() = slot.decor().clone();
    *slot = new;
}

fn num(v: &Value) -> Option<f64> {
    v.as_float().or_else(|| v.as_integer().map(|i| i as f64))
}

/// A number typed as text stays a number in the file.
fn expr_value(text: &str) -> Value {
    let s = text;
    // Only real numbers: "inf" or "nan" could be variable names.
    if !s.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) {
        return text.into();
    }
    // Converted only when the number reads back exactly as typed, so typing
    // "100 - cpu" or "0.5" is not cut short on the way ("100 " → 100, "0." → 0.0).
    if let Ok(i) = text.parse::<i64>() {
        if i.to_string() == text {
            return i.into();
        }
    }
    if let Ok(f) = text.parse::<f64>() {
        let v = Value::from(f);
        if f.is_finite() && v.to_string().trim() == text {
            return v;
        }
    }
    text.into()
}

/// Edits a table with friendly, grouped controls. `skip`: settings shown
/// somewhere else already. Returns true if changed.
pub fn edit_table(ui: &mut egui::Ui, table: &mut Table, ctx: Ctx, known: &[&str], skip: &[&str], o: &Opts, id: &str) -> bool {
    let mut changed = false;
    let unknown: Vec<String> = table
        .iter()
        .filter(|(k, i)| i.is_value() && fields::info(ctx, k).is_none() && !is_alias_in_use(table, ctx, k))
        .map(|(k, _)| k.to_string())
        .collect();
    let fields: Vec<(&str, Field)> = known.iter().filter_map(|k| Some((*k, fields::info(ctx, k)?))).filter(|(k, _)| *k != "type" && !skip.contains(k)).collect();

    for group in [Group::Content, Group::Layout, Group::Look, Group::Interaction, Group::Advanced] {
        let in_group: Vec<&(&str, Field)> = fields.iter().filter(|(_, f)| f.group == group).collect();
        if in_group.is_empty() && !(group == Group::Advanced && !unknown.is_empty()) {
            continue;
        }
        let set = in_group.iter().filter(|(k, _)| table.contains_key(k)).count() + if group == Group::Advanced { unknown.len() } else { 0 };
        let title = if set > 0 { format!("{} ({set})", group.title()) } else { group.title().to_string() };
        egui::CollapsingHeader::new(title).id_salt((id, group as u8, "h")).show(ui, |ui| {
            for (key, field) in &in_group {
                changed |= field_row(ui, table, ctx, key, field, o, id);
            }
            if group == Group::Advanced {
                for key in &unknown {
                    changed |= raw_row(ui, table, key, id);
                }
            }
        });
    }
    changed
}

/// Edits one known setting. Returns true if changed.
pub fn edit_field(ui: &mut egui::Ui, table: &mut Table, ctx: Ctx, key: &str, o: &Opts, id: &str) -> bool {
    fields::info(ctx, key).is_some_and(|f| field_row(ui, table, ctx, key, &f, o, id))
}

fn label_ui(ui: &mut egui::Ui, key: &str, field: &Field, present: bool, o: &Opts) {
    let text = if o.technical { RichText::new(key).monospace() } else { RichText::new(field.label) };
    let text = if present { text } else { text.color(ui.visuals().weak_text_color()) };
    let mut hint = String::new();
    if !field.help.is_empty() {
        hint.push_str(field.help);
        hint.push_str("\n\n");
    }
    if o.technical {
        hint.push_str(field.label);
    } else {
        hint.push_str(&format!("{} {key}", t("No arquivo:", "In the file:")));
    }
    if !present {
        hint.push_str(t("\n(valor padrão: ainda não está no arquivo)", "\n(default value: not in the file yet)"));
    }
    ui.label(text).on_hover_text(hint);
}

/// Old names Breezedesk still reads (`source` for `value`, `max_width` for `wrap`).
fn alias(key: &str) -> Option<&'static str> {
    match key {
        "value" => Some("source"),
        "wrap" => Some("max_width"),
        _ => None,
    }
}

/// `k` is an old name used in place of a setting the editor shows.
fn is_alias_in_use(table: &Table, ctx: Ctx, k: &str) -> bool {
    let canonical = match k {
        "source" => "value",
        "max_width" => "wrap",
        _ => return false,
    };
    matches!(ctx, Ctx::Element(t) if fields::type_keys(t).contains(&canonical)) && !table.contains_key(canonical)
}

fn field_row(ui: &mut egui::Ui, table: &mut Table, ctx: Ctx, name: &str, field: &Field, o: &Opts, id: &str) -> bool {
    // A file using an old name is edited under that name, never duplicated.
    let key = match alias(name) {
        Some(old) if !table.contains_key(name) && table.contains_key(old) => old,
        _ => name,
    };
    let present = table.get(key).is_some_and(|i| i.is_value());
    if table.get(key).is_some_and(|i| !i.is_value()) {
        return false; // a sub-table with a setting's name: leave it alone
    }
    let default = fields::engine_default(ctx, name);
    let current = table.get(key).and_then(|i| i.as_value()).cloned().or_else(|| default.clone());
    let mut edit = None;
    // Small controls sit beside their name; the others get a line of their own.
    let beside = current.is_none() && field.kind != Kind::Action || matches!(current, Some(Value::Boolean(_)));
    ui.push_id((id, key), |ui| {
        ui.horizontal(|ui| {
            label_ui(ui, key, field, present, o);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if present && !field.required {
                    let tip = if default.is_some() { t("Voltar ao padrão", "Back to default") } else { t("Remover", "Remove") };
                    if ui.add(egui::Button::new("×").small().frame(false)).on_hover_text(tip).clicked() {
                        edit = Some(Edit::Remove);
                    }
                }
                match &current {
                    Some(v) if beside => edit = control(ui, key, field.kind, v, o).or(edit.take()),
                    // Optional and unset (e.g. a border): one click adds it.
                    None if beside && ui.button(t("+ Adicionar", "+ Add")).clicked() => {
                        edit = match field.kind {
                            // An empty file name would be a real (broken) value: pick the file first.
                            Kind::File(exts) => pick_file(exts, t("Arquivo", "File"), o, true).map(|p| Edit::Set(p.into())),
                            _ => Some(Edit::Set(fields::starter_value(name, field.kind))),
                        };
                    }
                    _ => {}
                }
            });
        });
        if !beside {
            let v = current.unwrap_or_else(|| Value::from(""));
            edit = control(ui, key, field.kind, &v, o).or(edit.take());
        }
    });
    ui.add_space(4.0);
    let mut changed = false;
    // Clearing an optional file setting removes it ("" would be loaded as a path).
    if let Some(Edit::Set(Value::String(s))) = &edit {
        if s.value().trim().is_empty() && !field.required && matches!(field.kind, Kind::File(_) | Kind::Font) {
            edit = Some(Edit::Remove);
        }
    }
    match edit {
        Some(Edit::Set(v)) => {
            match table.get_mut(key).and_then(|i| i.as_value_mut()) {
                Some(slot) => set_value(slot, v),
                None => table[key] = Item::Value(v),
            }
            changed = true;
        }
        Some(Edit::Remove) => {
            table.remove(key);
            changed = true;
        }
        None => {}
    }
    changed
}

/// A setting the editor does not know: edited as a plain value.
fn raw_row(ui: &mut egui::Ui, table: &mut Table, key: &str, id: &str) -> bool {
    let Some(v) = table.get_mut(key).and_then(|i| i.as_value_mut()) else { return false };
    let mut changed = false;
    let mut remove = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).monospace());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            remove = ui.add(egui::Button::new("×").small().frame(false)).on_hover_text(t("Remover", "Remove")).clicked();
        });
    });
    ui.push_id((id, key, "raw"), |ui| {
        if let Some(n) = raw(ui, key, v) {
            set_value(v, n);
            changed = true;
        }
    });
    if remove {
        table.remove(key);
        changed = true;
    }
    changed
}

/// Plain values (variables...): name, value, remove. Returns true if changed.
pub fn edit_plain_table(ui: &mut egui::Ui, table: &mut Table, id: &str) -> bool {
    let mut changed = false;
    let keys: Vec<String> = table.iter().filter(|(_, i)| i.is_value()).map(|(k, _)| k.to_string()).collect();
    for key in &keys {
        changed |= raw_row(ui, table, key, id);
    }
    changed
}

/// A text field that keeps its width inside grids (egui would shrink it to
/// the column width of the previous frame).
fn sized(edit: egui::TextEdit<'_>, w: f32) -> egui::TextEdit<'_> {
    edit.desired_width(w).min_size(egui::vec2(w, 0.0))
}

fn text_width(ui: &egui::Ui) -> f32 {
    (ui.available_width() - 8.0).clamp(80.0, 420.0)
}

/// Settings that are easier to judge by eye: a slider over the usual values
/// (others can still be typed).
fn slider_range(key: &str) -> Option<std::ops::RangeInclusive<f64>> {
    Some(match key {
        "size" => 6.0..=96.0,
        "radius" => 0.0..=100.0,
        "thickness" => 1.0..=40.0,
        "border_width" | "line_width" => 0.0..=10.0,
        "bars" => 4.0..=96.0,
        _ => return None,
    })
}

/// Colors that look good on most widgets.
const SWATCHES: [[u8; 3]; 10] = [
    [255, 255, 255],
    [26, 28, 34],
    [90, 200, 250],
    [56, 152, 255],
    [167, 139, 250],
    [244, 114, 182],
    [248, 113, 113],
    [251, 191, 36],
    [74, 222, 128],
    [45, 212, 191],
];

/// One click colors. A translucent color stays as translucent as it was.
fn swatches(ui: &mut egui::Ui, text: &mut String) -> bool {
    let now = parse_color(text);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for [r, g, b] in SWATCHES {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
            let on = now.is_some_and(|c| c[..3] == [r, g, b]);
            let ring = if on || resp.hovered() { egui::Stroke::new(2.0, crate::canvas::ACCENT) } else { egui::Stroke::new(1.0, egui::Color32::from_white_alpha(50)) };
            ui.painter().circle(rect.center(), 9.5, egui::Color32::from_rgb(r, g, b), ring);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *text = color_hex([r, g, b, now.map_or(255, |c| c[3])]);
                changed = true;
            }
        }
    });
    changed
}

fn control(ui: &mut egui::Ui, key: &str, kind: Kind, v: &Value, o: &Opts) -> Option<Edit> {
    let set = |v: Value| Some(Edit::Set(v));
    match (kind, v) {
        (Kind::Bool, Value::Boolean(b)) => {
            let mut x = *b.value();
            if ui.checkbox(&mut x, "").changed() {
                return set(x.into());
            }
            None
        }
        (Kind::Int | Kind::Float, Value::Integer(_) | Value::Float(_)) => {
            let mut n = num(v).unwrap_or(0.0);
            if let Some(range) = slider_range(key) {
                let whole = !matches!(v, Value::Float(_));
                let step = if range.end() - range.start() <= 10.0 { 0.5 } else { 1.0 };
                let s = egui::Slider::new(&mut n, range).clamping(egui::SliderClamping::Never).step_by(step);
                let s = s.custom_formatter(|n, _| ((n * 100.0).round() / 100.0).to_string());
                if ui.add(s).changed() {
                    return set(if n.fract() == 0.0 && whole { (n as i64).into() } else { n.into() });
                }
                return None;
            }
            // Pixel-like values drag one by one and stay whole numbers; a typed
            // decimal (0.5) is kept where the setting accepts one.
            let float = matches!(v, Value::Float(_)) || kind == Kind::Float;
            let mut dv = egui::DragValue::new(&mut n).speed(if key == "scale" { 0.05 } else { 1.0 });
            dv = if float { dv.max_decimals(2) } else { dv.fixed_decimals(0) };
            if matches!(key, "width" | "height" | "w" | "h" | "size" | "radius" | "thickness" | "bars" | "max_lines" | "interval" | "animate") {
                dv = dv.range(0.0..=f64::MAX);
            }
            if key == "scale" {
                dv = dv.range(0.1..=10.0);
            }
            // Only limits dragging: a value already in the file is left alone.
            dv = dv.clamp_existing_to_range(false);
            if ui.add(dv).changed() {
                let whole = n.fract() == 0.0 && !matches!(v, Value::Float(_));
                return set(if float && !whole { n.into() } else { (n.round() as i64).into() });
            }
            None
        }
        (Kind::Opacity255, Value::Integer(i)) => {
            let mut pct = (*i.value() as f64 * 100.0 / 255.0).round();
            if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix(" %").integer().clamping(egui::SliderClamping::Never)).changed() {
                return set(((pct * 255.0 / 100.0).round() as i64).clamp(0, 255).into());
            }
            None
        }
        (Kind::Opacity1, Value::Integer(_) | Value::Float(_)) => {
            let mut pct = (num(v).unwrap_or(1.0) * 100.0).round();
            if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix(" %").integer().clamping(egui::SliderClamping::Never)).changed() {
                return set((pct / 100.0).clamp(0.0, 1.0).into());
            }
            None
        }
        (Kind::Millis, Value::Integer(i)) => {
            let mut s = *i.value() as f64 / 1000.0;
            let r = ui.add(egui::DragValue::new(&mut s).speed(0.05).range(0.016..=86400.0).clamp_existing_to_range(false).max_decimals(3).suffix(" s"));
            if r.changed() {
                return set(((s * 1000.0).round().max(16.0) as i64).into());
            }
            None
        }
        (Kind::Color, Value::String(s)) => {
            let mut text = s.value().clone();
            let mut changed = swatches(ui, &mut text);
            // An expression needs the room; a plain color does not.
            let width = if parse_color(&text).is_some() { 110.0 } else { text_width(ui) };
            ui.horizontal(|ui| {
                changed |= color_button(ui, &mut text);
                changed |= ui
                    .add(sized(egui::TextEdit::singleline(&mut text), width))
                    .on_hover_text(t("#RRGGBB ou #RRGGBBAA (AA = transparência), ou uma expressão.", "#RRGGBB or #RRGGBBAA (AA = transparency), or an expression."))
                    .changed();
            });
            changed.then(|| Edit::Set(text.into()))
        }
        (Kind::Choice(opts), Value::String(s)) => {
            let mut cur = s.value().clone();
            if key == "align" {
                let mut changed = false;
                ui.horizontal(|ui| {
                    for (val, pt, en) in opts {
                        changed |= ui.selectable_value(&mut cur, val.to_string(), t(pt, en)).changed();
                    }
                });
                return changed.then(|| Edit::Set(cur.into()));
            }
            let shown = fields::preset_label(opts, &cur).map(str::to_string).unwrap_or_else(|| cur.clone());
            let mut changed = false;
            egui::ComboBox::from_id_salt("choice").selected_text(shown).show_ui(ui, |ui| {
                for (val, pt, en) in opts {
                    changed |= ui.selectable_value(&mut cur, val.to_string(), t(pt, en)).changed();
                }
            });
            changed.then(|| Edit::Set(cur.into()))
        }
        (Kind::Template, Value::String(s)) => {
            let mut text = s.value().clone();
            let mut changed = false;
            let mut own = true;
            // Text that is just one piece of data: shown by its name, not as code.
            if key == "text" {
                let own_id = ui.scope_id().with("own-text");
                let preset = fields::insert_label(&text);
                own = preset.is_none() || ui.data(|d| d.get_temp(own_id)).unwrap_or(false);
                let shown = preset.filter(|_| !own).unwrap_or(t("Meu próprio texto", "My own text"));
                egui::ComboBox::from_id_salt("text-kind").width(text_width(ui)).selected_text(shown).show_ui(ui, |ui| {
                    if ui.selectable_label(own, t("Meu próprio texto", "My own text")).clicked() {
                        own = true;
                    }
                    ui.separator();
                    for (ins, pt, en) in fields::INSERTS {
                        if ui.selectable_label(preset == Some(t(pt, en)) && !own, t(pt, en)).clicked() {
                            text = ins.to_string();
                            changed = true;
                            own = false;
                        }
                    }
                });
                ui.data_mut(|d| d.insert_temp(own_id, own));
            }
            if own {
                let edit = if key == "text" { egui::TextEdit::multiline(&mut text).desired_rows(2) } else { egui::TextEdit::singleline(&mut text) };
                changed |= ui.add(sized(edit, text_width(ui))).changed();
                if key != "url" {
                    ui.menu_button(t("+ Inserir dado", "+ Insert data"), |ui| {
                        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                            for (ins, pt, en) in fields::INSERTS {
                                if ui.button(t(pt, en)).on_hover_text(*ins).clicked() {
                                    if !text.is_empty() && !text.ends_with(' ') {
                                        text.push(' ');
                                    }
                                    text.push_str(ins);
                                    changed = true;
                                    ui.close();
                                }
                            }
                        });
                    })
                    .response
                    .on_hover_text(t("Adiciona ao texto um dado que se atualiza sozinho.", "Adds data that updates by itself to the text."));
                }
                if key == "text" && text.contains('{') {
                    ui.label(RichText::new(t("O que está entre { } é um dado que se atualiza sozinho.", "What is between { } is data that updates by itself.")).small().weak());
                }
            }
            changed.then(|| Edit::Set(text.into()))
        }
        (Kind::Data, Value::String(_) | Value::Integer(_) | Value::Float(_)) => {
            let mut text = match v {
                Value::String(s) => s.value().clone(),
                other => other.to_string().trim().to_string(),
            };
            let mut changed = false;
            let own_id = ui.scope_id().with("own-data");
            let preset = fields::preset_label(fields::DATA, text.trim());
            let mut own = preset.is_none() || ui.data(|d| d.get_temp(own_id)).unwrap_or(false);
            let shown = preset.filter(|_| !own).unwrap_or(t("Outro (escrever)", "Other (type it)"));
            egui::ComboBox::from_id_salt("data").width(text_width(ui)).selected_text(shown).show_ui(ui, |ui| {
                for (val, pt, en) in fields::DATA {
                    if ui.selectable_label(!own && text.trim() == *val, t(pt, en)).clicked() {
                        text = val.to_string();
                        changed = true;
                        own = false;
                    }
                }
                if ui.selectable_label(own, t("Outro (escrever)", "Other (type it)")).clicked() {
                    own = true;
                }
            });
            ui.data_mut(|d| d.insert_temp(own_id, own));
            if own {
                changed |= ui
                    .add(sized(egui::TextEdit::singleline(&mut text), text_width(ui)).font(egui::TextStyle::Monospace))
                    .on_hover_text(t("Expressão (para usuários avançados), ex.: cpu_core(0) ou ram_used * 10", "Expression (for advanced users), e.g. cpu_core(0) or ram_used * 10"))
                    .changed();
            }
            changed.then(|| Edit::Set(expr_value(&text)))
        }
        (Kind::Expr, Value::String(_) | Value::Integer(_) | Value::Float(_) | Value::Boolean(_)) => {
            let mut text = match v {
                Value::String(s) => s.value().clone(),
                other => other.to_string().trim().to_string(),
            };
            if ui.add(sized(egui::TextEdit::singleline(&mut text), 160.0).font(egui::TextStyle::Monospace)).changed() {
                return set(expr_value(&text));
            }
            None
        }
        (Kind::Action, Value::String(s)) => action(ui, s.value(), o),
        (Kind::File(exts), Value::String(s)) => file(ui, s.value(), exts, t("Arquivo", "File"), o, true),
        (Kind::Font, Value::String(s)) => file(ui, s.value(), fields::FONTS, t("Fonte", "Font"), o, false),
        (Kind::Plain, Value::String(s)) => {
            let mut text = s.value().clone();
            if ui.add(sized(egui::TextEdit::singleline(&mut text), text_width(ui))).changed() {
                return set(text.into());
            }
            None
        }
        // The value is not the usual kind (e.g. an expression where a number is
        // expected): edit it as it is.
        _ => {
            let mut copy = v.clone();
            raw(ui, key, &mut copy).map(Edit::Set)
        }
    }
}

/// `relative`: store files inside the widgets folder as relative paths
/// (images and scripts are resolved from the widget's folder; fonts are not).
fn pick_file(exts: &[&str], name: &str, o: &Opts, relative: bool) -> Option<String> {
    let start = o.dir.to_path_buf();
    let mut dlg = rfd::FileDialog::new().set_directory(&start);
    if !exts.contains(&"*") {
        dlg = dlg.add_filter(name, exts);
    }
    let file = dlg.pick_file()?;
    let rel = file.strip_prefix(o.dir).ok().filter(|_| relative).map(|p| p.to_string_lossy().replace('\\', "/"));
    Some(rel.unwrap_or_else(|| file.to_string_lossy().replace('\\', "/")))
}

fn file(ui: &mut egui::Ui, current: &str, exts: &[&str], name: &str, o: &Opts, relative: bool) -> Option<Edit> {
    let mut text = current.to_string();
    let mut changed = false;
    ui.horizontal(|ui| {
        changed |= ui.add(sized(egui::TextEdit::singleline(&mut text), text_width(ui) - 110.0).hint_text(t("nenhum arquivo", "no file"))).changed();
        if ui.button(t("Procurar...", "Browse...")).clicked() {
            if let Some(p) = pick_file(exts, name, o, relative) {
                text = p;
                changed = true;
            }
        }
    });
    changed.then(|| Edit::Set(text.into()))
}

/// Picks an action from a list; the text field stays for anything else.
fn action(ui: &mut egui::Ui, current: &str, o: &Opts) -> Option<Edit> {
    let mut text = current.to_string();
    let mut changed = false;
    let mut remove = false;
    // "Custom" chosen: keep the text field visible even for a preset action.
    let custom_id = ui.scope_id().with("custom-action");
    let mut custom = ui.data(|d| d.get_temp::<bool>(custom_id)).unwrap_or(false);
    let is_site = text.starts_with("http://") || text.starts_with("https://");
    let shown = if text.is_empty() {
        t("Nada", "Nothing")
    } else if let Some(l) = fields::ACTIONS.iter().find(|(a, _, _)| *a == text && *a != "https://").map(|(_, pt, en)| t(pt, en)) {
        l
    } else if is_site {
        t("Abrir um site", "Open a website")
    } else {
        t("Personalizado", "Custom")
    };
    ui.vertical(|ui| {
        egui::ComboBox::from_id_salt("action").width(text_width(ui)).selected_text(shown).show_ui(ui, |ui| {
            if ui.selectable_label(text.is_empty() && !custom, t("Nada", "Nothing")).clicked() {
                remove = !text.is_empty();
                custom = false;
            }
            for (a, pt, en) in fields::ACTIONS {
                if ui.selectable_label(false, t(pt, en)).clicked() {
                    if *a == "https://" {
                        // Wait for the address: an empty "https://" would be a broken click.
                        custom = true;
                    } else {
                        text = a.to_string();
                        changed = true;
                        custom = false;
                    }
                }
            }
            if ui.selectable_label(false, t("Abrir um programa ou arquivo...", "Open a program or file...")).clicked() {
                if let Some(p) = pick_file(&["*"], t("Todos os arquivos", "All files"), o, true) {
                    text = if p.contains(' ') { format!("\"{p}\"") } else { p };
                    changed = true;
                    custom = true;
                }
            }
            if ui.selectable_label(false, t("Personalizado (escrever a ação)", "Custom (type the action)")).clicked() {
                custom = true;
            }
        });
        if custom || is_site || (!text.is_empty() && shown == t("Personalizado", "Custom")) {
            // Nothing is written until something is typed.
            changed |= ui
                .add(sized(egui::TextEdit::singleline(&mut text).hint_text(t("https://... ou !media:stop", "https://... or !media:stop")), text_width(ui)))
                .on_hover_text(t("Site, programa, pasta, ou ação como !media:next, !set:var=valor, !lua:função", "Website, program, folder, or an action like !media:next, !set:var=value, !lua:function"))
                .changed();
        }
    });
    ui.data_mut(|d| d.insert_temp(custom_id, custom));
    if remove || (changed && text.is_empty()) {
        return Some(Edit::Remove);
    }
    changed.then(|| Edit::Set(text.into()))
}

/// Any value, edited as it is: numbers, booleans, text, or TOML for lists.
fn raw(ui: &mut egui::Ui, key: &str, v: &mut Value) -> Option<Value> {
    match v {
        Value::Integer(i) => {
            let mut n = *i.value();
            ui.add(egui::DragValue::new(&mut n)).changed().then(|| n.into())
        }
        Value::Float(f) => {
            let mut n = *f.value();
            ui.add(egui::DragValue::new(&mut n).speed(0.1)).changed().then(|| n.into())
        }
        Value::Boolean(b) => {
            let mut x = *b.value();
            ui.checkbox(&mut x, "").changed().then(|| x.into())
        }
        Value::String(s) => {
            let mut text = s.value().clone();
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= color_button(ui, &mut text);
                let w = text_width(ui);
                let edit = if text.contains('\n') { egui::TextEdit::multiline(&mut text).desired_rows(2) } else { egui::TextEdit::singleline(&mut text) };
                changed |= ui.add(sized(edit, w)).changed();
            });
            let _ = key;
            changed.then(|| text.into())
        }
        other => {
            // Lists and inline tables: edited as TOML text.
            let mut text = other.to_string().trim().to_string();
            let r = ui.add(sized(egui::TextEdit::singleline(&mut text), text_width(ui)).font(egui::TextStyle::Monospace));
            if r.changed() {
                if let Ok(doc) = format!("x = {text}").parse::<DocumentMut>() {
                    return doc.get("x").and_then(|i| i.as_value()).cloned();
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_typed_as_text_stay_numbers() {
        assert_eq!(expr_value("100").as_integer(), Some(100));
        assert_eq!(expr_value("-2.5").as_float(), Some(-2.5));
        assert_eq!(expr_value("ram_total").as_str(), Some("ram_total"));
        assert_eq!(expr_value("nan").as_str(), Some("nan"));
        assert_eq!(expr_value("inf").as_str(), Some("inf"));
        assert_eq!(expr_value("1e999").as_str(), Some("1e999"));
        assert_eq!(expr_value("100 ").as_str(), Some("100 "));
        assert_eq!(expr_value("0.").as_str(), Some("0."));
        assert_eq!(expr_value("0.5").as_float(), Some(0.5));
    }

    #[test]
    fn translucent_colors_keep_their_hue() {
        let c = parse_color("#5AC8FA10").unwrap();
        assert_eq!(c, [0x5A, 0xC8, 0xFA, 0x10]);
        assert_eq!(color_hex(c), "#5AC8FA10");
        assert_eq!(from_hsva(to_hsva(c)), c);
        let clear = parse_color("#10101800").unwrap();
        assert_eq!(from_hsva(to_hsva(clear)), clear);
    }

    #[test]
    fn old_names_are_not_listed_twice() {
        let doc: DocumentMut = "type = \"bar\"\nsource = \"cpu\"\n".parse().unwrap();
        assert!(is_alias_in_use(doc.as_table(), Ctx::Element("bar"), "source"));
        let doc: DocumentMut = "type = \"bar\"\nsource = \"cpu\"\nvalue = \"ram\"\n".parse().unwrap();
        assert!(!is_alias_in_use(doc.as_table(), Ctx::Element("bar"), "source"));
        // A text has no "value": its "source" stays visible under Advanced.
        let doc: DocumentMut = "type = \"text\"\nsource = \"cpu\"\n".parse().unwrap();
        assert!(!is_alias_in_use(doc.as_table(), Ctx::Element("text"), "source"));
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color(" #ff8000 "), Some([255, 128, 0, 255]));
        assert_eq!(color_hex([255, 128, 0, 255]), "#FF8000");
        for s in ["", "FF8000", "#FFF", "#GG0000", "#ÿÿÿ", "accent"] {
            assert_eq!(parse_color(s), None, "{s}");
        }
    }

    #[test]
    fn editing_keeps_comments() {
        let mut doc: DocumentMut = "width = 10 # wide\n# note\nheight = 5\n".parse().unwrap();
        set_value(doc["width"].as_value_mut().unwrap(), 20i64.into());
        assert_eq!(doc.to_string(), "width = 20 # wide\n# note\nheight = 5\n");
    }
}
