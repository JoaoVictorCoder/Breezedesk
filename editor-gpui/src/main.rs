//! Experiment: the Breezedesk Editor on GPUI (gpui-kit). Not shipped.
//!
//! It shares the field list and the translations with the real editor (editor/src),
//! lists the widgets of a folder, edits their settings and saves right away, with
//! undo. Missing: creating widgets and elements, packages, presets, color picker.
//!
//! Usage: breezedesk-editor-gpui [WIDGETS_FOLDER]

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../editor/src/fields.rs"]
#[allow(dead_code)]
mod fields;
#[path = "../../editor/src/i18n.rs"]
#[allow(dead_code)]
mod i18n;

use fields::{Ctx, Group, Kind};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Selectable, Sizable, Theme, ThemeMode};
use gpui_kit::*;
use i18n::t;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, Table, Value};

/// Where a table is in the file.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Widget,
    Background,
    Element(usize),
}

fn table(doc: &DocumentMut, place: Place) -> Option<&Table> {
    match place {
        Place::Widget => Some(doc.as_table()),
        Place::Background => doc.get("background")?.as_table(),
        Place::Element(i) => doc.get("element")?.as_array_of_tables()?.get(i),
    }
}

fn table_mut(doc: &mut DocumentMut, place: Place) -> Option<&mut Table> {
    match place {
        Place::Widget => Some(doc.as_table_mut()),
        Place::Background => doc.get_mut("background")?.as_table_mut(),
        Place::Element(i) => doc.get_mut("element")?.as_array_of_tables_mut()?.get_mut(i),
    }
}

/// Text typed in a field, as the kind of value the file had. None: not valid (yet).
fn typed(old: &Value, kind: Kind, text: &str) -> Option<Value> {
    let number = || text.parse::<i64>().map(Value::from).ok().or_else(|| text.parse::<f64>().ok().filter(|f| f.is_finite()).map(Value::from));
    match (old, kind) {
        (Value::Integer(_) | Value::Float(_), Kind::Data | Kind::Expr) => Some(number().unwrap_or_else(|| text.into())),
        (Value::Integer(_), Kind::Int | Kind::Opacity255 | Kind::Millis) => text.parse::<i64>().ok().map(Value::from),
        (Value::Integer(_) | Value::Float(_), _) => number(),
        (Value::String(_), _) => Some(text.into()),
        _ => text.parse::<Value>().ok(),
    }
}

fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => s.value().clone(),
        other => other.to_string().trim().to_string(),
    }
}

/// Sets a value, keeping the comments around it.
fn set(doc: &mut DocumentMut, place: Place, key: &str, mut v: Value) {
    let Some(tb) = table_mut(doc, place) else { return };
    match tb.get_mut(key).and_then(|i| i.as_value_mut()) {
        Some(slot) => {
            *v.decor_mut() = slot.decor().clone();
            *slot = v;
        }
        None => tb[key] = Item::Value(v),
    }
}

struct Row {
    place: Place,
    key: String,
    label: String,
    group: &'static str,
    kind: Kind,
    /// None for switches and choices, which have no text.
    input: Option<Entity<InputState>>,
}

struct Editor {
    files: Vec<PathBuf>,
    selected: usize,
    doc: Option<DocumentMut>,
    place: Place,
    rows: Vec<Row>,
    undo: Vec<String>,
    status: String,
    subs: Vec<Subscription>,
}

impl Editor {
    fn new(dir: &Path, window: &mut Window, cx: &mut Context<Self>) -> Editor {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect()).unwrap_or_default();
        files.sort();
        let status = format!("{} {}", files.len(), t("widgets nesta pasta.", "widgets in this folder."));
        let mut e = Editor { files, selected: 0, doc: None, place: Place::Widget, rows: Vec::new(), undo: Vec::new(), status, subs: Vec::new() };
        e.open(0, window, cx);
        e
    }

    fn open(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = i;
        self.place = Place::Widget;
        self.undo.clear();
        self.doc = None;
        if let Some(p) = self.files.get(i) {
            match std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|s| s.parse().map_err(|e: toml_edit::TomlError| e.to_string())) {
                Ok(d) => self.doc = Some(d),
                Err(e) => self.status = e,
            }
        }
        self.build(window, cx);
    }

    /// The rows of the page shown. GPUI text fields keep their own state, so they are made once here.
    fn build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rows.clear();
        self.subs.clear();
        cx.notify();
        let Some(tb) = self.doc.as_ref().and_then(|d| table(d, self.place)) else { return };
        let ty = tb.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let (ctx, mut keys): (Ctx, Vec<&str>) = match self.place {
            Place::Widget => (Ctx::Widget, fields::WIDGET_KEYS.to_vec()),
            Place::Background => (Ctx::Background, fields::BACKGROUND_KEYS.to_vec()),
            Place::Element(_) => (Ctx::Element(&ty), [fields::type_keys(&ty), fields::COMMON_KEYS].concat()),
        };
        // Settings the editor does not know are shown too.
        keys.extend(tb.iter().filter(|(k, i)| i.is_value() && fields::info(ctx, k).is_none()).map(|(k, _)| k));
        let mut rows = Vec::new();
        for group in [Group::Content, Group::Layout, Group::Look, Group::Interaction, Group::Advanced] {
            for key in &keys {
                let f = fields::info(ctx, key);
                if *key == "type" || f.as_ref().map_or(Group::Advanced, |f| f.group) != group {
                    continue;
                }
                let Some(v) = tb.get(key).and_then(|i| i.as_value()).cloned().or_else(|| fields::engine_default(ctx, key)) else { continue };
                let kind = f.as_ref().map_or(Kind::Plain, |f| f.kind);
                rows.push((key.to_string(), f.map_or(key.to_string(), |f| f.label.to_string()), group.title(), kind, v));
            }
        }
        for (n, (key, label, group, kind, v)) in rows.into_iter().enumerate() {
            let input = (!v.is_bool() && !matches!(kind, Kind::Choice(_))).then(|| {
                let st = cx.new(|cx| InputState::new(window, cx).default_value(shown(&v)));
                self.subs.push(cx.subscribe(&st, move |e: &mut Self, st, ev: &InputEvent, cx| {
                    if matches!(ev, InputEvent::Change) {
                        let text = st.read(cx).value().to_string();
                        e.typed(n, &text, cx);
                    }
                }));
                st
            });
            self.rows.push(Row { place: self.place, key, label, group, kind, input });
        }
    }

    /// The value in the file, or Breezedesk's default.
    fn value(&self, row: &Row) -> Option<Value> {
        let tb = table(self.doc.as_ref()?, row.place)?;
        let ty = tb.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let ctx = match row.place {
            Place::Widget => Ctx::Widget,
            Place::Background => Ctx::Background,
            Place::Element(_) => Ctx::Element(ty),
        };
        tb.get(&row.key).and_then(|i| i.as_value()).cloned().or_else(|| fields::engine_default(ctx, &row.key))
    }

    fn typed(&mut self, n: usize, text: &str, cx: &mut Context<Self>) {
        let Some(old) = self.rows.get(n).and_then(|r| self.value(r)) else { return };
        if shown(&old) == text {
            return;
        }
        match typed(&old, self.rows[n].kind, text) {
            Some(v) => self.change(n, v, cx),
            None => {
                self.status = t("Valor inválido: não foi salvo.", "Invalid value: not saved.").into();
                cx.notify();
            }
        }
    }

    fn change(&mut self, n: usize, v: Value, cx: &mut Context<Self>) {
        let (place, key) = (self.rows[n].place, self.rows[n].key.clone());
        let Some(doc) = &mut self.doc else { return };
        self.undo.push(doc.to_string());
        set(doc, place, &key, v);
        self.save(cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = &self.doc {
            self.status = match std::fs::write(&self.files[self.selected], d.to_string()) {
                Ok(()) => t("Salvo.", "Saved.").into(),
                Err(e) => e.to_string(),
            };
        }
        cx.notify();
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.undo.pop().and_then(|s| s.parse().ok()) {
            self.doc = Some(d);
            self.save(cx);
            self.build(window, cx);
        }
    }

    fn row(&self, n: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = &self.rows[n];
        let v = self.value(r)?;
        let control = match (&r.input, r.kind) {
            (Some(st), _) => Input::new(st).small().into_any_element(),
            (None, Kind::Choice(list)) => {
                let now = shown(&v);
                let one = |(i, (val, pt, en)): (usize, &(&'static str, &'static str, &'static str))| {
                    let val = *val;
                    let b = Button::new(("choice", n * 100 + i)).small().label(t(pt, en)).selected(now == val);
                    b.on_click(cx.listener(move |e, _, _, cx| e.change(n, val.into(), cx)))
                };
                div().flex().flex_wrap().gap_1().children(list.iter().enumerate().map(one)).into_any_element()
            }
            _ => Switch::new(("switch", n)).checked(v.as_bool().unwrap_or(false)).on_change(cx.listener(move |e, on: &bool, _, cx| e.change(n, (*on).into(), cx))).into_any_element(),
        };
        let label = div().w(px(230.)).flex_none().text_sm().child(r.label.clone());
        Some(div().flex().items_center().gap_3().child(label).child(div().w(px(380.)).child(control)).into_any_element())
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let files = self.files.iter().enumerate().map(|(i, p)| {
            let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            Button::new(("file", i)).ghost().small().label(name).selected(i == self.selected).on_click(cx.listener(move |e, _, w, cx| e.open(i, w, cx)))
        });
        let mut places = vec![(t("Widget", "Widget").to_string(), Place::Widget)];
        if let Some(d) = &self.doc {
            if table(d, Place::Background).is_some() {
                places.push((t("Fundo", "Background").into(), Place::Background));
            }
            for (i, el) in d.get("element").and_then(|e| e.as_array_of_tables()).into_iter().flatten().enumerate() {
                places.push((format!("{} {}", i + 1, el.get("type").and_then(|v| v.as_str()).unwrap_or("?")), Place::Element(i)));
            }
        }
        let tabs = places.into_iter().enumerate().map(|(i, (name, place))| {
            Button::new(("place", i)).small().label(name).selected(place == self.place).on_click(cx.listener(move |e, _, w, cx| {
                e.place = place;
                e.build(w, cx);
            }))
        });
        let (tabs, files): (Vec<_>, Vec<_>) = (tabs.collect(), files.collect());
        let mut page = Vec::new();
        let mut group = "";
        for n in 0..self.rows.len() {
            if self.rows[n].group != group {
                group = self.rows[n].group;
                page.push(div().pt_3().text_sm().font_weight(FontWeight::BOLD).text_color(cx.theme().muted_foreground).child(group).into_any_element());
            }
            page.extend(self.row(n, cx));
        }
        let border = cx.theme().border;
        let undo = Button::new("undo").small().label(t("Desfazer", "Undo")).disabled(self.undo.is_empty()).on_click(cx.listener(|e, _, w, cx| e.undo(w, cx)));
        let bar = div().flex().items_center().gap_3().p_2().border_t_1().border_color(border).text_sm().child(undo).child(self.status.clone());
        let list = div().w(px(200.)).flex_none().h_full().border_r_1().border_color(border).child(div().flex().flex_col().items_start().gap_1().p_2().size_full().overflow_y_scrollbar().children(files));
        let body = div().flex_1().min_w_0().h_full().flex().flex_col().p_3().gap_2().child(div().flex().flex_wrap().gap_1().children(tabs));
        let body = body.child(div().flex_1().min_h_0().child(div().flex().flex_col().gap_2().size_full().overflow_y_scrollbar().children(page)));
        div().size_full().flex().flex_col().bg(cx.theme().background).text_color(cx.theme().foreground).child(div().flex_1().min_h_0().flex().child(list).child(body)).child(bar)
    }
}

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "widgets".into()));
    i18n::set("auto");
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(900.), px(640.)), cx);
        let titlebar = TitlebarOptions { title: Some("Breezedesk Editor (GPUI)".into()), ..Default::default() };
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), titlebar: Some(titlebar), ..Default::default() };
        gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Editor::new(&dir, window, cx))).detach_and_log_err(cx);
    });
}
