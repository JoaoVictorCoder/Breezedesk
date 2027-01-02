//! Starting points: ready-made widgets for "New widget" and good-looking
//! elements for "Add element".

use crate::i18n::t;
use crate::ui::icon;
use toml_edit::{value, Table};

pub struct Template {
    pub id: &'static str,
    pub title: &'static str,
    pub description: &'static str,
}

pub fn widget_templates() -> Vec<Template> {
    let tp = |id, title, description| Template { id, title, description };
    vec![
        tp("clock", t("Relógio", "Clock"), t("Hora grande e a data embaixo.", "Big time with the date below.")),
        tp("system", t("Uso do PC", "PC usage"), t("CPU e memória RAM com barras.", "CPU and RAM with bars.")),
        tp("gauge", t("Medidor de CPU", "CPU gauge"), t("Um medidor circular com a porcentagem no meio.", "A circular gauge with the percentage inside.")),
        tp("media", t("Música", "Music"), t("O que está tocando, com tocar/pausar e próxima.", "What is playing, with play/pause and next.")),
        tp("calendar", t("Calendário", "Calendar"), t("O mês atual com o dia de hoje destacado.", "The current month with today highlighted.")),
        tp("todo", t("Lista de tarefas", "To-do list"), t("Digite tarefas, marque as feitas. A lista fica guardada.", "Type tasks, check them off. The list is remembered.")),
        tp("note", t("Lembrete", "Note"), t("Um bloco com o seu próprio texto.", "A card with your own text.")),
        tp("blank", t("Em branco", "Blank"), t("Só o fundo, para montar do zero.", "Just the background, to build from scratch.")),
    ]
}

/// The TOML of a template, with this name.
pub fn widget_toml(id: &str, name: &str) -> String {
    let body = widget_toml_raw(id);
    // The name is set through toml_edit, which escapes anything a user can type.
    match body.parse::<toml_edit::DocumentMut>() {
        Ok(mut doc) => {
            let decor = doc["name"].as_value().map(|v| v.decor().clone());
            let mut v = toml_edit::Value::from(name);
            if let Some(d) = decor {
                *v.decor_mut() = d;
            }
            doc["name"] = toml_edit::Item::Value(v);
            doc.to_string()
        }
        Err(_) => body,
    }
}

/// The to-do list's script, shared with the example widget. It has no texts to
/// translate, and each widget keeps its own list.
const TODO_LUA: (&str, &str) = ("todo.lua", include_str!("../../widgets/todo.lua"));

/// Files a template needs besides its .toml: (name, contents).
pub fn extra_files(id: &str) -> &'static [(&'static str, &'static str)] {
    if id == "todo" { &[TODO_LUA] } else { &[] }
}

/// The example to-do widget, with its texts in the editor's language.
fn todo_toml() -> String {
    let texts = [
        ("title = \"Tasks\"", "title = \"Tarefas\""),
        ("hint = \"Add a task...\"", "hint = \"Nova tarefa...\""),
        ("empty = \"Nothing to do. Enjoy!\"", "empty = \"Nada para fazer. Aproveite!\""),
        ("left = \"to do\"", "left = \"a fazer\""),
        ("clear = \"Clear done\"", "clear = \"Limpar feitas\""),
    ];
    let mut s = include_str!("../../widgets/todo.toml").replace("\r\n", "\n");
    for (en, pt) in texts {
        s = s.replacen(en, t(pt, en), 1);
    }
    s.replacen("x = 680\ny = 340", "x = 200\ny = 200", 1)
}

fn widget_toml_raw(id: &str) -> String {
    if id == "todo" {
        return todo_toml();
    }
    let name = "widget";
    let head = |w: i32, h: i32, update: i32| {
        format!(
            "# {}\nname = \"{name}\"\nx = 200\ny = 200\nwidth = {w}\nheight = {h}\nupdate_ms = {update}\n\n\
             [background]\ncolor = \"#0E0F14B0\"\nradius = 14\nborder = \"#FFFFFF22\"\n",
            t("Criado com o Breezedesk Editor.", "Created with Breezedesk Editor.")
        )
    };
    let body = match id {
        "clock" => format!(
            "{}\n[[element]]\ntype = \"text\"\nx = 140\ny = 10\nsize = 56\nalign = \"center\"\ntext = \"{{time('%H:%M')}}\"\n\n\
             [[element]]\ntype = \"text\"\nx = 140\ny = 82\nsize = 16\nalign = \"center\"\ncolor = \"#FFFFFFAA\"\ntext = \"{{time('%A, %d/%m')}}\"\n",
            head(280, 120, 1000)
        ),
        "system" => format!(
            "{}\n[[element]]\ntype = \"text\"\nx = 16\ny = 12\nsize = 15\ntext = \"CPU\"\n\n\
             [[element]]\ntype = \"text\"\nx = 264\ny = 12\nsize = 15\nalign = \"right\"\ntext = \"{{cpu}}%\"\n\n\
             [[element]]\ntype = \"bar\"\nx = 16\ny = 36\nw = 248\nh = 8\nradius = 4\nvalue = \"cpu\"\ncolor = \"#5AC8FA\"\nanimate = 300\n\n\
             [[element]]\ntype = \"text\"\nx = 16\ny = 56\nsize = 15\ntext = \"{}\"\n\n\
             [[element]]\ntype = \"text\"\nx = 264\ny = 56\nsize = 15\nalign = \"right\"\ntext = \"{{ram_used}} / {{ram_total}} GB\"\n\n\
             [[element]]\ntype = \"bar\"\nx = 16\ny = 80\nw = 248\nh = 8\nradius = 4\nvalue = \"ram\"\ncolor = \"#A78BFA\"\nanimate = 300\n",
            head(280, 104, 1000),
            t("Memória", "Memory")
        ),
        "gauge" => format!(
            "{}\n[[element]]\ntype = \"ring\"\nx = 80\ny = 80\nradius = 56\nthickness = 10\nvalue = \"cpu\"\ncolor = \"#5AC8FA\"\nanimate = 300\n\n\
             [[element]]\ntype = \"text\"\nx = 80\ny = 56\nsize = 30\nalign = \"center\"\nbold = true\ntext = \"{{cpu}}%\"\n\n\
             [[element]]\ntype = \"text\"\nx = 80\ny = 94\nsize = 13\nalign = \"center\"\ncolor = \"#FFFFFFAA\"\ntext = \"CPU\"\n",
            head(160, 160, 1000)
        ),
        "media" => format!(
            "{}\n[[element]]\ntype = \"rect\"\nx = 16\ny = 16\nw = 72\nh = 72\nradius = 10\ncolor = \"#FFFFFF14\"\n\n\
             [[element]]\ntype = \"text\"\nx = 52\ny = 34\nsize = 26\nalign = \"center\"\ncolor = \"#FFFFFF55\"\ntext = \"♪\"\n\n\
             [[element]]\ntype = \"image\"\nx = 16\ny = 16\nw = 72\nh = 72\nradius = 10\npath = \"{{media_cover}}\"\n\n\
             [[element]]\ntype = \"text\"\nx = 104\ny = 16\nsize = 16\nbold = true\ntext = \"{{media_active ? trunc(media_title, 24) : '{}'}}\"\n\n\
             [[element]]\ntype = \"text\"\nx = 104\ny = 40\nsize = 13\ncolor = \"#FFFFFFAA\"\ntext = \"{{trunc(media_artist, 30)}}\"\n\n\
             [[element]]\ntype = \"bar\"\nx = 104\ny = 66\nw = 200\nh = 4\nradius = 2\nvalue = \"media_progress\"\ncolor = \"#FFFFFFDD\"\n\n\
             [[element]]\ntype = \"text\"\nx = 104\ny = 74\nsize = 18\ntext = \"⏮\"\nhover_color = \"#5AC8FA\"\non_click = \"!media:prev\"\n\n\
             [[element]]\ntype = \"text\"\nx = 140\ny = 74\nsize = 18\ntext = \"{{media_playing ? '⏸' : '▶'}}\"\nhover_color = \"#5AC8FA\"\non_click = \"!media:playpause\"\n\n\
             [[element]]\ntype = \"text\"\nx = 176\ny = 74\nsize = 18\ntext = \"⏭\"\nhover_color = \"#5AC8FA\"\non_click = \"!media:next\"\n",
            head(320, 104, 500),
            t("Nada tocando", "Nothing playing")
        ),
        "calendar" => format!(
            "{}\n[[element]]\ntype = \"calendar\"\nx = 12\ny = 12\nw = 236\nh = 196\nsize = 13\ntoday_color = \"#5AC8FA\"\n",
            head(260, 220, 60000)
        ),
        "note" => format!(
            "{}\n[[element]]\ntype = \"text\"\nx = 16\ny = 14\nsize = 17\nbold = true\ntext = \"{}\"\n\n\
             [[element]]\ntype = \"text\"\nx = 16\ny = 42\nsize = 14\nwrap = 228\nmax_lines = 5\ncolor = \"#FFFFFFCC\"\ntext = \"{}\"\n",
            head(260, 140, 60000),
            t("Lembrete", "Note"),
            t("Escreva aqui o que você não quer esquecer.", "Write here what you don't want to forget.")
        ),
        _ => head(240, 120, 1000),
    };
    body
}

pub struct ElementCard {
    pub ty: &'static str,
    pub title: &'static str,
    pub description: &'static str,
}

pub fn element_cards() -> Vec<ElementCard> {
    let c = |ty, title, description| ElementCard { ty, title, description };
    vec![
        c("text", t("Texto", "Text"), t("Qualquer texto: hora, data, CPU, música...", "Any text: time, date, CPU, music...")),
        c("bar", t("Barra de progresso", "Progress bar"), t("Uma barra que enche conforme um valor (CPU, RAM...).", "A bar that fills with a value (CPU, RAM...).")),
        c("ring", t("Medidor circular", "Circular gauge"), t("Um anel que enche conforme um valor.", "A ring that fills with a value.")),
        c("graph", t("Gráfico", "Graph"), t("Uma linha com o histórico de um valor.", "A line with the history of a value.")),
        c("image", t("Imagem", "Image"), t("Uma foto, ícone ou a capa da música.", "A picture, icon or the music cover.")),
        c("rect", t("Retângulo", "Rectangle"), t("Uma forma colorida, para fundos e divisórias.", "A colored shape, for backgrounds and dividers.")),
        c("path", t("Forma livre", "Free shape"), t("Estrela, seta, ícone... Você muda os pontos.", "A star, an arrow, an icon... You change its points.")),
        c("spectrum", t("Visualizador de áudio", "Audio visualizer"), t("Barras que dançam com o som do PC.", "Bars that dance to the PC's sound.")),
        c("input", t("Campo de texto", "Text field"), t("Um campo para digitar, que pode lembrar o texto.", "A field to type in, that can remember its text.")),
        c("calendar", t("Calendário", "Calendar"), t("O mês atual com o dia de hoje destacado.", "The current month with today highlighted.")),
    ]
}

/// Friendly name of an element type.
pub fn type_name(ty: &str) -> &'static str {
    element_cards().into_iter().find(|c| c.ty == ty).map(|c| c.title).unwrap_or("?")
}

pub fn type_icon(ty: &str) -> char {
    match ty {
        "text" => icon::TYPE,
        "bar" => icon::BAR,
        "ring" => icon::GAUGE,
        "graph" => icon::GRAPH,
        "image" => icon::IMAGE,
        "path" => icon::SPLINE,
        "spectrum" => icon::SPECTRUM,
        "input" => icon::FIELD,
        "calendar" => icon::CALENDAR,
        _ => icon::SQUARE,
    }
}

/// A new element that looks good right away, placed at `y` in a widget `width` wide.
/// Images get their file from the caller.
pub fn new_element(ty: &str, y: i64, width: i64) -> Table {
    let mut tb = Table::new();
    let x = 16i64;
    let w = (width - 2 * x).max(40);
    tb["type"] = value(ty);
    match ty {
        "text" => {
            tb["text"] = value(t("Novo texto", "New text"));
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["size"] = value(18i64);
            tb["color"] = value("#FFFFFF");
        }
        "bar" => {
            tb["value"] = value("cpu");
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["w"] = value(w);
            tb["h"] = value(8i64);
            tb["radius"] = value(4i64);
            tb["color"] = value("#5AC8FA");
            tb["animate"] = value(300i64);
        }
        "ring" => {
            tb["value"] = value("cpu");
            tb["x"] = value(x + 32);
            tb["y"] = value(y + 32);
            tb["radius"] = value(32i64);
            tb["thickness"] = value(6i64);
            tb["color"] = value("#5AC8FA");
            tb["animate"] = value(300i64);
        }
        "graph" => {
            tb["value"] = value("cpu");
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["w"] = value(w);
            tb["h"] = value(40i64);
            tb["color"] = value("#5AC8FA");
            tb["fill"] = value("#5AC8FA30");
            tb["line_width"] = value(2i64);
        }
        "image" => {
            tb["path"] = value("");
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["w"] = value(64i64);
            tb["h"] = value(64i64);
            tb["radius"] = value(8i64);
        }
        "rect" => {
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["w"] = value(w);
            tb["h"] = value(2i64);
            tb["color"] = value("#FFFFFF30");
        }
        "path" => {
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["d"] = value("M32 0 L42 20 L64 23 L48 39 L52 61 L32 51 L12 61 L16 39 L0 23 L22 20 Z");
            tb["color"] = value("#FBBF24");
        }
        "spectrum" => {
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["w"] = value(w);
            tb["h"] = value(40i64);
            tb["bars"] = value(32i64);
            tb["gap"] = value(2i64);
            tb["radius"] = value(2i64);
            tb["color"] = value("#5AC8FA");
        }
        "input" => {
            // A name of its own, so two fields do not share their text by accident.
            tb["variable"] = value(format!("note{y}"));
            tb["placeholder"] = value(t("Escreva aqui...", "Type here..."));
            tb["save"] = value(true);
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["w"] = value(w);
            tb["h"] = value(32i64);
            tb["radius"] = value(8i64);
        }
        "calendar" => {
            tb["x"] = value(x);
            tb["y"] = value(y);
            tb["w"] = value(220i64);
            tb["h"] = value(180i64);
            tb["size"] = value(13i64);
            tb["today_color"] = value("#5AC8FA");
        }
        _ => {}
    }
    tb
}

/// A small widget with one element, for its picture in "Add".
pub fn element_sample(ty: &str) -> String {
    let mut doc: toml_edit::DocumentMut = "name = \"sample\"\nwidth = 200\nheight = 100\n".parse().unwrap_or_default();
    let mut list = toml_edit::ArrayOfTables::new();
    let mut add = |f: &dyn Fn(&mut Table)| {
        let mut el = new_element(ty, 40, 200);
        f(&mut el);
        list.push(el);
    };
    match ty {
        "bar" => add(&|e| e["value"] = value(65i64)),
        "graph" => add(&|e| {
            e["y"] = value(20i64);
            e["h"] = value(60i64);
            e["value"] = value(50i64);
        }),
        "ring" => add(&|e| {
            e["x"] = value(100i64);
            e["y"] = value(50i64);
            e["value"] = value(65i64);
        }),
        "rect" => add(&|e| {
            e["y"] = value(25i64);
            e["h"] = value(50i64);
            e["radius"] = value(10i64);
            e["color"] = value("#A78BFA");
        }),
        "calendar" => add(&|e| {
            for (k, v) in [("x", 20i64), ("y", 2), ("w", 160), ("h", 96), ("size", 9)] {
                e[k] = value(v);
            }
        }),
        "path" => add(&|e| {
            e["x"] = value(68i64);
            e["y"] = value(19i64);
        }),
        "input" => add(&|e| e["y"] = value(34i64)),
        // Nothing to show without a file or sound: drawn with other elements.
        "image" | "spectrum" => {
            let shapes: &[[i64; 5]] = if ty == "image" {
                &[[60, 14, 80, 72, 10], [72, 26, 16, 16, 8], [72, 58, 56, 16, 6]]
            } else {
                &[[20, 60, 12, 30, 2], [38, 40, 12, 50, 2], [56, 22, 12, 68, 2], [74, 48, 12, 42, 2], [92, 34, 12, 56, 2], [110, 14, 12, 76, 2], [128, 44, 12, 46, 2], [146, 58, 12, 32, 2], [164, 72, 12, 18, 2]]
            };
            for (i, s) in shapes.iter().enumerate() {
                let mut el = new_element("rect", 0, 200);
                for (k, v) in ["x", "y", "w", "h", "radius"].into_iter().zip(s) {
                    el[k] = value(*v);
                }
                el["color"] = value(if ty == "spectrum" || i == 0 { "#5AC8FA" } else { "#FFFFFFDD" });
                list.push(el);
            }
        }
        _ => add(&|e| e["y"] = value(36i64)),
    }
    doc["element"] = toml_edit::Item::ArrayOfTables(list);
    doc.to_string()
}

/// Bottom edge of an element (to place new ones below it).
pub fn bottom(tb: &Table) -> f64 {
    let n = |k: &str| tb.get(k).and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)));
    let y = n("y").unwrap_or(0.0);
    match tb.get("type").and_then(|v| v.as_str()) {
        Some("text") => {
            let typed = tb.get("text").and_then(|v| v.as_str()).map(|s| s.lines().count().max(1) as f64).unwrap_or(1.0);
            // Wrapped text without a limit: assume a few lines.
            let wrapped = if tb.contains_key("wrap") || tb.contains_key("max_width") { 3.0 } else { 1.0 };
            let lines = n("max_lines").unwrap_or(typed.max(wrapped));
            y + n("size").unwrap_or(14.0) * 1.4 * lines
        }
        Some("ring") => y + n("radius").unwrap_or(0.0),
        Some("path") => y + crate::geometry::path(tb).and_then(|d| Some(d.build(0.0, 0.0)?.bounds().bottom() as f64)).unwrap_or(0.0).max(0.0),
        // Without a height the image keeps its own size: guess from the width.
        Some("image") => y + n("h").or(n("w")).unwrap_or(64.0),
        _ => y + n("h").unwrap_or(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_are_valid_toml() {
        let _lang = crate::i18n::test_lock();
        for lang in ["pt", "en"] {
            crate::i18n::set(lang);
            for tp in widget_templates() {
                let s = widget_toml(tp.id, "Meu \"widget\" \u{7}");
                let doc: toml_edit::DocumentMut = s.parse().unwrap_or_else(|e| panic!("{}: {e}\n{s}", tp.id));
                assert!(tp.id != "todo" || doc["variables"]["title"].as_str() == Some(t("Tarefas", "Tasks")));
                assert_eq!(doc["name"].as_str(), Some("Meu \"widget\" \u{7}"));
                if let Ok(dir) = std::env::var("DUMP_TEMPLATES") {
                    std::fs::write(format!("{dir}/{}-{lang}.toml", tp.id), widget_toml(tp.id, &format!("{}-{lang}", tp.id))).unwrap();
                }
            }
        }
    }

    #[test]
    fn new_elements_only_use_known_settings() {
        for c in element_cards() {
            let el = new_element(c.ty, 20, 240);
            for (k, _) in el.iter() {
                assert!(
                    k == "type" || crate::fields::type_keys(c.ty).contains(&k) || crate::fields::COMMON_KEYS.contains(&k),
                    "{}: {k}",
                    c.ty
                );
            }
        }
    }

    #[test]
    fn new_elements_go_below() {
        let b = |s: &str| bottom(s.parse::<toml_edit::DocumentMut>().unwrap().as_table());
        assert_eq!(b("type = 'rect'\ny = 10\nh = 20"), 30.0);
        assert_eq!(b("type = 'ring'\ny = 50\nradius = 40"), 90.0); // y is the center
        assert_eq!(b("type = 'image'\ny = 1\nw = 30"), 31.0);
        assert_eq!(b("type = 'image'\ny = 1\nw = 30\nh = 5.5"), 6.5);
        assert!(b("type = 'text'\ny = 0\nsize = 10\ntext = \"a\\nb\"") > b("type = 'text'\ny = 0\nsize = 10\ntext = 'a'"));
        assert_eq!(b(""), 0.0);
    }
}
