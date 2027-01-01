//! The right side of the editor: the few settings that matter for what is
//! selected, in plain words. Everything else is one click away in "More options".

use crate::canvas;
use crate::controls::{self, Opts};
use crate::fields::{self, Ctx};
use crate::i18n::t;
use crate::templates;
use crate::ui::{self, icon};
use eframe::egui::{self, RichText};
use toml_edit::{value, ArrayOfTables, DocumentMut, Item, Table, Value};

/// What the panel asks the editor to do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    AddElement,
    Select(Option<usize>),
    Element(usize, Op),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Op {
    Delete,
    Duplicate,
    /// Drawn before / after its neighbour.
    Back,
    Front,
}

/// The settings a beginner needs for each type of element, in order.
fn essentials(ty: &str) -> &'static [&'static str] {
    match ty {
        "text" => &["text", "size", "color", "align", "bold", "on_click"],
        "bar" => &["value", "color", "background", "radius"],
        "ring" => &["value", "color", "background", "thickness"],
        "graph" => &["value", "color", "fill"],
        "image" => &["path", "radius", "opacity", "on_click"],
        "rect" => &["color", "radius", "on_click"],
        "spectrum" => &["color", "bars"],
        "input" => &["placeholder", "save", "size", "color", "background"],
        "calendar" => &["size", "color", "today_color", "monday_first"],
        _ => &[],
    }
}

/// Changes the order or the number of elements. Returns the one to select.
pub fn element_op(doc: &mut DocumentMut, i: usize, op: Op) -> Option<usize> {
    let aot = doc.get_mut("element").and_then(|e| e.as_array_of_tables_mut())?;
    let mut all: Vec<Table> = aot.iter().cloned().collect();
    if i >= all.len() {
        return None;
    }
    let sel = match op {
        Op::Delete => {
            all.remove(i);
            None
        }
        Op::Duplicate => {
            let mut c = all[i].clone();
            canvas::move_by(&mut c, &all[i], egui::vec2(10.0, 10.0));
            all.insert(i + 1, c);
            Some(i + 1)
        }
        Op::Back if i > 0 => {
            all.swap(i, i - 1);
            Some(i - 1)
        }
        Op::Front if i + 1 < all.len() => {
            all.swap(i, i + 1);
            Some(i + 1)
        }
        _ => return Some(i),
    };
    // toml_edit writes tables by their place in the original file, which would
    // undo a swap: with the same place, they are written in this order.
    let place = all.iter().filter_map(|t| t.position()).min();
    aot.clear();
    for mut tb in all {
        if let Some(p) = place {
            tb.set_position(p);
        }
        aot.push(tb);
    }
    sel
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    Dark,
    Light,
    Glass,
    None,
}

/// Paints the background in one of the ready styles, and the texts so they can
/// still be read on it (white ↔ dark, other colors stay).
pub fn apply_style(doc: &mut DocumentMut, style: Style) {
    let (color, blur) = match style {
        Style::Dark => ("#0E0F14B0", "none"),
        Style::Light => ("#F6F7FAE6", "none"),
        Style::Glass => ("#0E0F1455", "blur"),
        Style::None => ("", "none"),
    };
    if style == Style::None {
        doc.remove("background");
    } else {
        with_background(doc, |bg| {
            put(bg, "color", color.into());
            if blur != "none" || bg.contains_key("blur") {
                put(bg, "blur", blur.into());
            }
            if style == Style::Light || bg.contains_key("border") {
                put(bg, "border", if style == Style::Light { "#0000001A" } else { "#FFFFFF22" }.into());
            }
        });
    }
    for el in doc.get_mut("element").and_then(|e| e.as_array_of_tables_mut()).into_iter().flat_map(|a| a.iter_mut()) {
        contrast(el, style == Style::Light);
    }
}

/// A new element comes in the colors for a dark widget: fix them on a light one.
pub fn match_background(doc: &mut DocumentMut, i: usize) {
    let bg = doc.get("background").and_then(|b| b.get("color")).and_then(|c| c.as_str()).and_then(controls::parse_color);
    let light = bg.is_some_and(|[r, g, b, a]| a > 110 && r as u32 * 3 + g as u32 * 6 + b as u32 > 1600);
    if let Some(el) = canvas::element_mut(doc, i).filter(|_| light) {
        contrast(el, true);
    }
}

/// Turns white into dark (or back) in the colors of an element.
fn contrast(el: &mut Table, light: bool) {
    let (from, to) = if light { ([255, 255, 255], [26, 28, 34]) } else { ([26, 28, 34], [255, 255, 255]) };
    for key in ["color", "background", "border", "fill", "dim_color", "placeholder_color"] {
        let Some(v) = el.get_mut(key).and_then(|i| i.as_value_mut()) else { continue };
        if let Some(c) = v.as_str().and_then(controls::parse_color).filter(|c| c[..3] == from) {
            controls::set_value(v, controls::color_hex([to[0], to[1], to[2], c[3]]).into());
        }
    }
    // White when the file says nothing: that would vanish on a light background.
    if light {
        let missing: &[(&str, &str)] = match el.get("type").and_then(|v| v.as_str()).unwrap_or("") {
            "text" => &[("color", "#1A1C22")],
            "calendar" => &[("color", "#1A1C22"), ("dim_color", "#1A1C226E")],
            "input" => &[("color", "#1A1C22"), ("placeholder_color", "#1A1C2280"), ("background", "#1A1C2214")],
            "bar" | "ring" => &[("background", "#1A1C2228")],
            _ => &[],
        };
        for (k, c) in missing {
            if !el.contains_key(k) {
                el[k] = value(*c);
            }
        }
    }
}

fn put(tb: &mut Table, key: &str, v: Value) {
    match tb.get_mut(key).and_then(|i| i.as_value_mut()) {
        Some(slot) => controls::set_value(slot, v),
        None => tb[key] = Item::Value(v),
    }
}

/// Runs `f` on the background, adding one if needed. `background = { ... }`
/// is written back inline, and only when something changed.
fn with_background<R>(doc: &mut DocumentMut, f: impl FnOnce(&mut Table) -> R) -> R {
    if let Some(inline) = doc.get("background").and_then(|i| i.as_inline_table()).cloned() {
        let mut tb = inline.into_table();
        let before = tb.to_string();
        let r = f(&mut tb);
        if tb.to_string() != before {
            doc["background"] = Item::Value(Value::InlineTable(tb.into_inline_table()));
        }
        return r;
    }
    if !doc.get("background").is_some_and(|i| i.is_table()) {
        let mut tb = Table::new();
        tb["color"] = value("#0E0F14B0");
        tb["radius"] = value(12i64);
        doc["background"] = Item::Table(tb);
    }
    f(doc["background"].as_table_mut().expect("just made a table"))
}

fn section(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(ui::strong(text));
    ui.add_space(2.0);
}

/// A line of a list, as wide as the list, with its text on the left.
pub fn row(ui: &mut egui::Ui, on: bool, text: RichText) -> egui::Response {
    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| ui.add(egui::Button::selectable(on, text).truncate())).inner
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).small().weak()).wrap());
}

/// Settings of element `i`. Returns true if changed.
pub fn element(ui: &mut egui::Ui, doc: &mut DocumentMut, i: usize, o: &Opts, ask: &mut Option<Ask>) -> bool {
    let n = doc.get("element").and_then(|e| e.as_array_of_tables()).map_or(0, |a| a.len());
    let Some(tb) = canvas::element_mut(doc, i) else {
        hint(ui, t("Este elemento foi escrito de um jeito que só o editor de texto muda.", "This element is written in a way only a text editor can change."));
        return false;
    };
    let ty = tb.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string();
    if ui.add(ui::Button::new(t("Voltar ao widget", "Back to the widget")).ghost().icon(icon::CHEVRON_LEFT)).clicked() {
        *ask = Some(Ask::Select(None));
    }
    let name = templates::type_name(&ty);
    ui.heading(if name == "?" { ty.as_str() } else { name });
    ui.horizontal(|ui| {
        if ui.add(ui::Button::new(t("Duplicar", "Duplicate")).icon(icon::COPY)).on_hover_text("Ctrl+D").clicked() {
            *ask = Some(Ask::Element(i, Op::Duplicate));
        }
        if ui.add(ui::Button::new(t("Excluir", "Delete")).icon(icon::TRASH)).on_hover_text(t("Tecla Delete. Ctrl+Z desfaz.", "Delete key. Ctrl+Z undoes it.")).clicked() {
            *ask = Some(Ask::Element(i, Op::Delete));
        }
    });
    ui.add_space(8.0);
    let id = format!("element-{i}");
    let ctx = Ctx::Element(&ty);
    let simple = essentials(&ty);
    let mut changed = false;
    for key in simple {
        changed |= controls::edit_field(ui, tb, ctx, key, o, &id);
    }
    ui.add_space(6.0);
    ui::separator(ui);
    ui::collapsible(ui, (&id, "more"), t("Mais opções", "More options"), |ui| {
        if n > 1 {
            ui.horizontal(|ui| {
                if ui.add_enabled(i + 1 < n, ui::Button::new(t("Para frente", "Forward")).icon(icon::FRONT)).clicked() {
                    *ask = Some(Ask::Element(i, Op::Front));
                }
                if ui.add_enabled(i > 0, ui::Button::new(t("Para trás", "Backward")).icon(icon::BACK)).clicked() {
                    *ask = Some(Ask::Element(i, Op::Back));
                }
            });
        }
        let mut known: Vec<&str> = fields::type_keys(&ty).to_vec();
        known.extend_from_slice(fields::COMMON_KEYS);
        changed |= controls::edit_table(ui, tb, ctx, &known, simple, o, &id);
    });
    changed
}

/// Settings of the whole widget. Returns true if changed.
pub fn widget(ui: &mut egui::Ui, doc: &mut DocumentMut, o: &Opts, new_var: &mut String, ask: &mut Option<Ask>, titles: &[String]) -> bool {
    let mut changed = false;
    ui.heading(t("Widget", "Widget"));
    hint(ui, t("Clique em algo no desenho para mudar só aquela parte.", "Click something in the picture to change just that part."));
    ui.add_space(6.0);
    changed |= controls::edit_field(ui, doc.as_table_mut(), Ctx::Widget, "name", o, "widget");

    section(ui, t("Estilo do fundo", "Background style"));
    let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
    for pair in [[(Style::Dark, icon::MOON, t("Escuro", "Dark")), (Style::Light, icon::SUN, t("Claro", "Light"))], [(Style::Glass, icon::DROPLETS, t("Vidro", "Glass")), (Style::None, icon::BAN, t("Sem fundo", "None"))]] {
        ui.horizontal(|ui| {
            for (style, c, label) in pair {
                if ui.add(ui::Button::new(label).icon(c).width(half)).clicked() {
                    apply_style(doc, style);
                    changed = true;
                }
            }
        });
    }
    ui.add_space(4.0);
    let has = doc.get("background").is_some_and(|i| i.is_table() || i.is_inline_table());
    let simple = ["color", "radius"];
    if has {
        for key in simple {
            changed |= with_background(doc, |bg| controls::edit_field(ui, bg, Ctx::Background, key, o, "background"));
        }
    }
    changed |= controls::edit_field(ui, doc.as_table_mut(), Ctx::Widget, "opacity", o, "widget");

    section(ui, t("Partes do widget", "Parts of the widget"));
    if !titles.is_empty() {
        ui::card(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("parts").max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, title) in titles.iter().enumerate() {
                    if row(ui, false, title.into()).clicked() {
                        *ask = Some(Ask::Select(Some(i)));
                    }
                }
            });
        });
        ui.add_space(2.0);
    }
    if ui.add(ui::Button::new(t("Adicionar", "Add")).icon(icon::PLUS)).clicked() {
        *ask = Some(Ask::AddElement);
    }

    ui.add_space(6.0);
    ui::separator(ui);
    ui::collapsible(ui, "widget-more", t("Mais opções", "More options"), |ui| {
        changed |= controls::edit_table(ui, doc.as_table_mut(), Ctx::Widget, fields::WIDGET_KEYS, &["name", "opacity"], o, "widget");
        if has {
            ui::collapsible(ui, "background", t("Fundo", "Background"), |ui| {
                changed |= with_background(doc, |bg| controls::edit_table(ui, bg, Ctx::Background, fields::BACKGROUND_KEYS, &simple, o, "background"));
            });
        }
        ui::collapsible(ui, "variables", t("Variáveis", "Variables"), |ui| changed |= variables(ui, doc, new_var));
        ui::collapsible(ui, "internet", t("Dados da internet", "Internet data"), |ui| changed |= internet(ui, doc, o));
    });
    changed
}

fn variables(ui: &mut egui::Ui, doc: &mut DocumentMut, new_var: &mut String) -> bool {
    let mut changed = false;
    hint(ui, t("Valores que você reaproveita: crie \"cor\" e use {cor} em qualquer campo.", "Values you reuse: create \"accent\" and use {accent} in any field."));
    if let Some(vars) = doc.get_mut("variables").and_then(|i| i.as_table_mut()) {
        changed |= controls::edit_plain_table(ui, vars, "variables");
    }
    ui.horizontal(|ui| {
        ui::input(ui, "new-variable", new_var, 150.0, t("nome da variável", "variable name"));
        let name = new_var.trim().to_string();
        let exists = doc.get("variables").and_then(|i| i.as_table()).is_some_and(|v| v.contains_key(&name));
        if ui.add_enabled(!name.is_empty() && !exists, ui::Button::new(t("Adicionar", "Add")).icon(icon::PLUS)).clicked() {
            if !doc.contains_key("variables") {
                doc["variables"] = Item::Table(Table::new());
            }
            if let Some(vars) = doc.get_mut("variables").and_then(|i| i.as_table_mut()) {
                vars[&name] = value("");
            }
            new_var.clear();
            changed = true;
        }
    });
    changed
}

fn internet(ui: &mut egui::Ui, doc: &mut DocumentMut, o: &Opts) -> bool {
    let mut changed = false;
    hint(ui, t("Baixa dados de um site (API JSON ou notícias RSS). Use {nome.campo} nos textos.", "Downloads data from a website (JSON API or RSS news). Use {name.field} in texts."));
    let mut remove = None;
    if let Some(aot) = doc.get_mut("web").and_then(|i| i.as_array_of_tables_mut()) {
        for (i, tb) in aot.iter_mut().enumerate() {
            ui.push_id(("web", i), |ui| {
                changed |= controls::edit_table(ui, tb, Ctx::Web, fields::WEB_KEYS, &[], o, &format!("web-{i}"));
                if ui.add(ui::Button::new(t("Remover esta fonte", "Remove this source")).icon(icon::TRASH)).clicked() {
                    remove = Some(i);
                }
            });
            ui.add_space(6.0);
            ui::separator(ui);
            ui.add_space(6.0);
        }
        if let Some(i) = remove {
            aot.remove(i);
            changed = true;
        }
    }
    if ui.add(ui::Button::new(t("Adicionar fonte de dados", "Add data source")).icon(icon::PLUS)).clicked() {
        if !doc.contains_key("web") {
            doc["web"] = Item::ArrayOfTables(ArrayOfTables::new());
        }
        if let Some(aot) = doc.get_mut("web").and_then(|i| i.as_array_of_tables_mut()) {
            let mut tb = Table::new();
            tb["name"] = value("data");
            tb["url"] = value("https://");
            tb["interval"] = value(600i64);
            tb["format"] = value("json");
            aot.push(tb);
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "name = 'w'\n\n# first\n[[element]]\ntype = 'text'\nx = 1\ny = 1\ntext = 'a'\n\n[[element]]\ntype = 'text'\nx = 2\ny = 2\ntext = 'b'\ncolor = '#FFFFFFAA'\n";

    fn texts(d: &DocumentMut) -> String {
        // Read back from the file: what counts is the order Breezedesk sees.
        let d: DocumentMut = d.to_string().parse().unwrap();
        d["element"].as_array_of_tables().unwrap().iter().map(|t| t["text"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn element_operations() {
        let mut d: DocumentMut = DOC.parse().unwrap();
        assert_eq!((element_op(&mut d, 0, Op::Front), texts(&d).as_str()), (Some(1), "ba"));
        assert!(d.to_string().contains("# first"));
        assert_eq!((element_op(&mut d, 1, Op::Front), texts(&d).as_str()), (Some(1), "ba")); // already in front
        assert_eq!((element_op(&mut d, 1, Op::Back), texts(&d).as_str()), (Some(0), "ab"));
        assert_eq!((element_op(&mut d, 0, Op::Duplicate), texts(&d).as_str()), (Some(1), "aab"));
        assert_eq!(canvas::element(&d, 1).unwrap()["x"].as_integer(), Some(11));
        assert_eq!((element_op(&mut d, 0, Op::Delete), texts(&d).as_str()), (None, "ab"));
        assert_eq!(element_op(&mut d, 9, Op::Delete), None);
    }

    #[test]
    fn styles_keep_texts_readable() {
        let mut d: DocumentMut = DOC.parse().unwrap();
        apply_style(&mut d, Style::Light);
        let color = |d: &DocumentMut, i: usize| canvas::element(d, i).unwrap()["color"].as_str().unwrap().to_string();
        assert_eq!((color(&d, 0).as_str(), color(&d, 1).as_str()), ("#1A1C22", "#1A1C22AA"));
        assert_eq!(d["background"]["color"].as_str(), Some("#F6F7FAE6"));
        // Something added later follows it too.
        d["element"].as_array_of_tables_mut().unwrap().push(templates::new_element("bar", 9, 200));
        match_background(&mut d, 2);
        assert_eq!(canvas::element(&d, 2).unwrap()["background"].as_str(), Some("#1A1C2228"));
        apply_style(&mut d, Style::Glass);
        assert_eq!((color(&d, 0).as_str(), color(&d, 1).as_str(), d["background"]["blur"].as_str()), ("#FFFFFF", "#FFFFFFAA", Some("blur")));
        apply_style(&mut d, Style::Dark);
        assert_eq!(d["background"]["blur"].as_str(), Some("none"));
        apply_style(&mut d, Style::None);
        assert!(!d.contains_key("background"));
    }

    #[test]
    fn inline_backgrounds_stay_inline() {
        let mut d: DocumentMut = "background = { color = '#000000', radius = 3 }\n".parse().unwrap();
        with_background(&mut d, |_| ());
        assert_eq!(d.to_string(), "background = { color = '#000000', radius = 3 }\n");
        with_background(&mut d, |bg| put(bg, "radius", 9i64.into()));
        assert!(d["background"].is_inline_table() && d["background"]["radius"].as_integer() == Some(9));
    }

    #[test]
    fn essentials_are_real_settings() {
        for c in templates::element_cards() {
            assert!(!essentials(c.ty).is_empty(), "{}", c.ty);
            for k in essentials(c.ty) {
                assert!(fields::info(Ctx::Element(c.ty), k).is_some(), "{} {k}", c.ty);
            }
        }
    }
}
