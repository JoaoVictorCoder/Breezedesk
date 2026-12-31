//! Installed fonts found by family name ("Noto Sans", "Segoe UI"...), so a
//! widget may say `font = "Cantarell"`, and widgets written on Windows
//! (`font = "C:/Windows/Fonts/segoeui.ttf"`) still look right elsewhere.

use fontdb::{Database, Family, Query, Source, Stretch, Style, Weight};
use std::sync::OnceLock;

fn db() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut d = Database::new();
        d.load_system_fonts();
        if let Some(home) = std::env::var_os("HOME") {
            d.load_fonts_dir(std::path::Path::new(&home).join(".local/share/fonts"));
        }
        d
    })
}

/// Font key used by the renderer: a path, plus "#index" inside a collection.
fn key(path: &std::path::Path, index: u32) -> String {
    let p = path.to_string_lossy();
    if index == 0 { p.into_owned() } else { format!("{p}#{index}") }
}

const SANS: &[&str] = &["Noto Sans", "Cantarell", "Ubuntu", "Inter", "DejaVu Sans", "Liberation Sans", "sans-serif"];
const MONO: &[&str] = &["Noto Sans Mono", "DejaVu Sans Mono", "Liberation Mono", "Ubuntu Mono", "monospace"];
const SERIF: &[&str] = &["Noto Serif", "DejaVu Serif", "Liberation Serif", "serif"];
const SYMBOLS: &[&str] = &["Noto Sans Symbols 2", "Noto Sans Symbols", "DejaVu Sans", "Symbola", "FreeSerif"];

/// Families to try for a font spec: a family name, or a Windows font file
/// mapped to its family and to similar free fonts.
fn families(spec: &str) -> Vec<String> {
    let file = spec.rsplit(['/', '\\']).next().unwrap_or(spec).to_lowercase();
    let stem = file.split('.').next().unwrap_or(&file).to_string();
    if !spec.contains(['/', '\\']) && !file.ends_with(".ttf") && !file.ends_with(".otf") && !file.ends_with(".ttc") {
        // A family name.
        let mut v = vec![spec.to_string()];
        v.extend(SANS.iter().map(|s| s.to_string()));
        return v;
    }
    // By how the name starts: arial, arialbd, ariali...
    let (name, similar): (&str, &[&str]) = match stem.as_str() {
        s if s.starts_with("segoeui") || s.starts_with("segui") && !s.contains("sym") && !s.contains("emj") => ("Segoe UI", SANS),
        s if s.starts_with("seguisym") || s.starts_with("seguiemj") => ("Segoe UI Symbol", SYMBOLS),
        s if s.starts_with("arial") => ("Arial", &["Liberation Sans", "Arimo", "Noto Sans", "DejaVu Sans", "sans-serif"]),
        s if s.starts_with("calibri") => ("Calibri", &["Carlito", "Noto Sans", "sans-serif"]),
        s if s.starts_with("tahoma") || s.starts_with("verdana") => ("Verdana", &["DejaVu Sans", "Noto Sans", "sans-serif"]),
        s if s.starts_with("consola") || s.starts_with("cour") || s.starts_with("lucon") || s.starts_with("cascadia") => ("Consolas", MONO),
        s if s.starts_with("times") || s.starts_with("georgia") || s.starts_with("cambria") => ("Times New Roman", SERIF),
        _ => ("", SANS),
    };
    std::iter::once(name).filter(|n| !n.is_empty()).chain(similar.iter().copied()).map(str::to_string).collect()
}

fn family(name: &str) -> Family<'_> {
    match name {
        "sans-serif" => Family::SansSerif,
        "serif" => Family::Serif,
        "monospace" => Family::Monospace,
        n => Family::Name(n),
    }
}

/// Finds an installed font for `spec` (a missing file, or a family name).
/// Returns (font key, synthesize bold).
pub fn resolve(spec: &str, bold: bool, italic: bool) -> Option<(String, bool)> {
    let names = families(spec);
    let db = db();
    for name in &names {
        let fam = [family(name)];
        let q = Query {
            families: &fam,
            weight: if bold { Weight::BOLD } else { Weight::NORMAL },
            stretch: Stretch::Normal,
            style: if italic { Style::Italic } else { Style::Normal },
        };
        let Some(id) = db.query(&q) else { continue };
        let face = db.face(id)?;
        let (path, index) = match &face.source {
            Source::File(p) => (p.clone(), face.index),
            Source::SharedFile(p, _) => (p.clone(), face.index),
            Source::Binary(_) => continue,
        };
        let synth = bold && face.weight.0 < 600;
        return Some((key(&path, index), synth));
    }
    None
}

/// Extra fonts for characters the main font lacks (symbols, other scripts).
pub fn fallbacks() -> Vec<String> {
    let mut out = Vec::new();
    let more = ["Noto Sans CJK SC", "Noto Sans CJK JP", "Noto Sans Arabic", "Noto Sans Hebrew", "Noto Sans Math"];
    for name in SANS.iter().chain(SYMBOLS).chain(more.iter()) {
        if let Some((k, _)) = resolve(name, false, false) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

/// Whether an installed font (a key from `resolve`) has a character, checked
/// without loading it (fonts are memory-mapped). `None` if it is not a known font.
pub fn covers(font_key: &str, ch: char) -> Option<bool> {
    let (file, index) = match font_key.rsplit_once('#') {
        Some((f, i)) if i.parse::<u32>().is_ok() => (f, i.parse().unwrap_or(0)),
        _ => (font_key, 0),
    };
    let db = db();
    let id = db
        .faces()
        .find(|f| f.index == index && matches!(&f.source, Source::File(p) | Source::SharedFile(p, _) if p.as_path() == std::path::Path::new(file)))?
        .id;
    db.with_face_data(id, |data, i| ttf_parser::Face::parse(data, i).ok().map(|f| f.glyph_index(ch).is_some())).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_fonts_have_a_counterpart() {
        for (file, first) in [
            ("C:/Windows/Fonts/segoeui.ttf", "Segoe UI"),
            ("C:/Windows/Fonts/segoeuib.ttf", "Segoe UI"),
            ("C:/Windows/Fonts/seguisb.ttf", "Segoe UI"),
            ("C:/Windows/Fonts/seguisym.ttf", "Segoe UI Symbol"),
            ("C:/Windows/Fonts/seguiemj.ttf", "Segoe UI Symbol"),
            ("C:\\Windows\\Fonts\\arial.ttf", "Arial"),
            ("C:/Windows/Fonts/arialbd.ttf", "Arial"),
            ("C:/Windows/Fonts/calibri.ttf", "Calibri"),
            ("C:/Windows/Fonts/verdana.ttf", "Verdana"),
            ("C:/Windows/Fonts/consola.ttf", "Consolas"),
            ("C:/Windows/Fonts/CascadiaMono.ttf", "Consolas"),
            ("C:/Windows/Fonts/georgia.ttf", "Times New Roman"),
            ("my-font.ttf", SANS[0]),
        ] {
            assert_eq!(families(file)[0], first, "{file}");
        }
        // A family name is tried as it is, then the usual ones.
        assert_eq!(families("Cantarell Light")[..2], ["Cantarell Light", SANS[0]]);
    }

    #[test]
    fn collection_keys() {
        let p = std::path::Path::new("/f/a.ttc");
        assert_eq!((key(p, 0), key(p, 2)), ("/f/a.ttc".into(), "/f/a.ttc#2".into()));
        assert_eq!(covers("/no/such/font.ttf", 'a'), None);
    }
}
