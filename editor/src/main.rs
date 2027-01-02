//! Breezedesk Editor: edit widgets visually instead of writing TOML by hand.
//!
//! It edits the same `.toml` files Breezedesk reads, keeping their comments and
//! layout (toml_edit). Breezedesk reloads a widget as soon as its file is saved, so
//! with "Auto-save" on, changes show up on the desktop while you drag values.
//!
//! The widget itself is in the middle, drawn by Breezedesk's own engine
//! (preview.rs), and is edited with the mouse (canvas.rs), like a drawing: shapes,
//! points (nodes.rs), layers (layers.rs). The panel beside it
//! shows the few settings that matter for what is selected (panel.rs), with
//! friendly names and the right control (fields.rs, controls.rs). Anything else,
//! even what the editor does not know, is under "More options".

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod canvas;
mod controls;
mod fields;
mod geometry;
mod i18n;
mod layers;
mod nodes;
mod panel;
mod preview;
mod templates;
mod ui;

use breezedesk_engine::package;
use canvas::Canvas;
use controls::Opts;
use eframe::egui::{self, Color32, RichText};
use i18n::t;
use layers::Layers;
use panel::{Ask, Op};
use preview::Preview;
use ui::icon;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use toml_edit::{value, DocumentMut, Table};

// ------------------------------------------------------------------ files

struct WidgetFile {
    path: PathBuf,
    doc: Option<DocumentMut>,
    /// The file as read, for files that could not be parsed.
    raw: String,
    error: Option<String>,
    dirty: bool,
    modified: Option<SystemTime>,
}

impl WidgetFile {
    fn load(path: PathBuf) -> WidgetFile {
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string());
        match raw.clone().and_then(|s| s.parse::<DocumentMut>().map_err(|e| e.to_string())) {
            Ok(doc) => WidgetFile { path, doc: Some(doc), raw: String::new(), error: None, dirty: false, modified },
            Err(e) => WidgetFile { path, doc: None, raw: raw.unwrap_or_default(), error: Some(e), dirty: false, modified },
        }
    }

    fn name(&self) -> String {
        self.doc
            .as_ref()
            .and_then(|d| d.get("name").and_then(|n| n.as_str()).map(str::to_string))
            .unwrap_or_else(|| self.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
    }

    fn enabled(&self) -> bool {
        self.doc.as_ref().and_then(|d| d.get("enabled").and_then(|e| e.as_bool())).unwrap_or(true)
    }

    /// The file's content as it is in the editor.
    fn text(&self) -> String {
        match &self.doc {
            Some(d) => d.to_string(),
            None => self.raw.clone(),
        }
    }

    fn save(&mut self) -> Result<(), String> {
        if let Some(doc) = &self.doc {
            std::fs::write(&self.path, doc.to_string()).map_err(|e| e.to_string())?;
            self.dirty = false;
            self.modified = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        }
        Ok(())
    }
}

fn list_widgets_paths(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect())
        .unwrap_or_default();
    paths.sort();
    paths
}

/// Same folder Breezedesk uses (see Breezedesk's main.rs).
fn default_dir() -> PathBuf {
    if let Some(arg) = std::env::args().nth(1) {
        return PathBuf::from(arg);
    }
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let portable = exe_dir.join("widgets");
    if portable.exists() {
        return portable;
    }
    #[cfg(not(windows))]
    {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
        if let Some(c) = config {
            return c.join("breezedesk").join("widgets");
        }
    }
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("Breezedesk").join("widgets")).unwrap_or(portable)
}

/// Linux: the running Breezedesk, controlled through `breezedesk --command`
/// (there is no tray on GNOME without an extension, so the editor offers
/// the same switches).
#[cfg(not(windows))]
mod control {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn exe() -> PathBuf {
        let here = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("breezedesk")));
        here.filter(|p| p.exists()).unwrap_or_else(|| PathBuf::from("breezedesk"))
    }

    pub fn send(cmd: &str) -> Option<String> {
        let out = std::process::Command::new(exe()).arg(format!("--{cmd}")).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    pub fn start(dir: &std::path::Path) {
        use std::process::Stdio;
        let _ = std::process::Command::new(exe()).arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }

    /// Status of the running instance (None = not running), refreshed in the background.
    #[derive(Clone, Default)]
    pub struct Status(pub Arc<Mutex<Option<serde_json::Value>>>);

    impl Status {
        pub fn watch(ctx: eframe::egui::Context) -> Status {
            let st = Status::default();
            let s = st.clone();
            std::thread::spawn(move || loop {
                let v = send("status").and_then(|t| serde_json::from_str(&t).ok());
                *s.0.lock().unwrap() = v;
                ctx.request_repaint();
                std::thread::sleep(Duration::from_secs(2));
            });
            st
        }

        pub fn get(&self) -> Option<serde_json::Value> {
            self.0.lock().unwrap().clone()
        }

        /// Sends a command and refreshes right away.
        pub fn run(&self, cmd: &str) {
            let s = self.clone();
            let cmd = cmd.to_string();
            std::thread::spawn(move || {
                send(&cmd);
                std::thread::sleep(Duration::from_millis(150));
                *s.0.lock().unwrap() = send("status").and_then(|t| serde_json::from_str(&t).ok());
            });
        }
    }
}

/// Opens a file, a folder or a web address.
fn open_external(path: impl AsRef<std::ffi::OsStr>) {
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(path.as_ref()).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(path.as_ref()).spawn();
}

fn gallery_hint() -> &'static str {
    t("Abre a galeria no navegador. Baixe um widget e dê dois cliques no arquivo para instalar.", "Opens the gallery in your browser. Download a widget and double-click the file to install it.")
}

/// Opens the website's widget gallery. Returns true if clicked.
fn gallery_button(ui: &mut egui::Ui) -> bool {
    let clicked = ui
        .add(ui::Button::new(t("Baixar mais widgets", "Get more widgets")).icon(icon::GALLERY))
        .on_hover_text(gallery_hint())
        .clicked();
    if clicked {
        open_external(package::GALLERY_URL);
    }
    clicked
}

/// Moves a deleted widget to `.deleted` in the widgets folder instead of
/// destroying it (Breezedesk only reads the folder itself, not sub-folders).
fn move_to_deleted(dir: &Path, path: &Path) -> std::io::Result<()> {
    move_to_deleted_with(dir, path, None)
}

/// Same, keeping `text` (the editor's unsaved version) as the copy when given.
fn move_to_deleted_with(dir: &Path, path: &Path, text: Option<&str>) -> std::io::Result<()> {
    let bin = dir.join(".deleted");
    std::fs::create_dir_all(&bin)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut dest = bin.join(format!("{stem}-{secs}.toml"));
    let mut n = 2;
    while dest.exists() {
        dest = bin.join(format!("{stem}-{secs}-{n}.toml"));
        n += 1;
    }
    if let Some(text) = text {
        std::fs::write(&dest, text)?;
        return std::fs::remove_file(path);
    }
    std::fs::rename(path, &dest).or_else(|_| std::fs::copy(path, &dest).and_then(|_| std::fs::remove_file(path)))
}

/// A file name and a widget name that are not taken yet.
fn unique_names(dir: &Path, wanted: &str, taken: &[String]) -> (PathBuf, String) {
    let mut slug: String = wanted
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ã' | 'â' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'õ' | 'ô' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        })
        .collect();
    slug = slug.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
    if slug.is_empty() {
        slug = "widget".into();
    }
    let mut n = 1;
    loop {
        let (file, name) = if n == 1 { (slug.clone(), wanted.trim().to_string()) } else { (format!("{slug}-{n}"), format!("{} {n}", wanted.trim())) };
        let path = dir.join(format!("{file}.toml"));
        if !path.exists() && !taken.contains(&name) {
            return (path, name);
        }
        n += 1;
    }
}

// ------------------------------------------------------------------ settings

/// The editor's own settings, kept next to Breezedesk's state file.
#[derive(Clone)]
struct Settings {
    /// "auto", "pt" or "en".
    language: String,
    technical: bool,
    welcomed: bool,
    auto_save: bool,
    /// Grid and rulers over the widget.
    grid: bool,
}

impl Settings {
    fn path(dir: &Path) -> PathBuf {
        // A dot file: Breezedesk ignores it, so saving it does not reload the widgets.
        dir.join(".breezedesk-editor.json")
    }

    fn load(dir: &Path) -> Settings {
        let v: serde_json::Value = std::fs::read_to_string(Settings::path(dir)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Settings {
            language: v["language"].as_str().unwrap_or("auto").to_string(),
            technical: v["technical_names"].as_bool().unwrap_or(false),
            welcomed: v["welcomed"].as_bool().unwrap_or(false),
            auto_save: v["auto_save"].as_bool().unwrap_or(true),
            grid: v["grid"].as_bool().unwrap_or(false),
        }
    }

    fn save(&self, dir: &Path) {
        let v = serde_json::json!({
            "language": self.language,
            "technical_names": self.technical,
            "welcomed": self.welcomed,
            "auto_save": self.auto_save,
            "grid": self.grid,
        });
        let _ = std::fs::write(Settings::path(dir), serde_json::to_string_pretty(&v).unwrap_or_default());
    }
}

// ------------------------------------------------------------------ undo

/// One undoable change to one file: its content before and after
/// (None = the file did not exist).
struct Step {
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
}

// ------------------------------------------------------------------ app

#[derive(PartialEq)]
enum Dialog {
    None,
    Welcome,
    NewWidget,
    AddElement,
    Shortcuts,
}

struct Editor {
    dir: PathBuf,
    files: Vec<WidgetFile>,
    selected: usize,
    settings: Settings,
    last_change: Option<Instant>,
    last_disk_check: Instant,
    status: String,
    /// Offer "Undo" in the status bar (right after a delete, until the next change).
    status_undo: bool,
    /// File edited last, so its step goes on top when several files change at once.
    last_edited: Option<PathBuf>,
    new_var: String,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Last committed content of each file (the "before" of the next step).
    baseline: HashMap<PathBuf, String>,
    dialog: Dialog,
    /// The selected elements (none: the widget itself).
    sel: Vec<usize>,
    canvas: Canvas,
    layers: Layers,
    preview: Preview,
    #[cfg(not(windows))]
    control: Option<control::Status>,
}

impl Editor {
    fn new(dir: PathBuf) -> Editor {
        let settings = Settings::load(&dir);
        i18n::set(&settings.language);
        let mut e = Editor {
            status: String::new(),
            status_undo: false,
            last_edited: None,
            files: Vec::new(),
            selected: 0,
            dialog: if settings.welcomed { Dialog::None } else { Dialog::Welcome },
            settings,
            last_change: None,
            last_disk_check: Instant::now(),
            new_var: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            baseline: HashMap::new(),
            sel: Vec::new(),
            canvas: Canvas::default(),
            layers: Layers::default(),
            preview: Preview::new(),
            dir,
            #[cfg(not(windows))]
            control: None,
        };
        e.reload_list();
        e.status = format!("{} {}", e.files.len(), t("widgets nesta pasta.", "widgets in this folder."));
        e
    }

    /// Re-reads the folder. Files with unsaved changes are kept as they are.
    fn reload_list(&mut self) {
        let current = self.files.get(self.selected).map(|f| f.path.clone());
        let mut old: HashMap<PathBuf, WidgetFile> = self.files.drain(..).map(|f| (f.path.clone(), f)).collect();
        let mut files = Vec::new();
        for p in list_widgets_paths(&self.dir) {
            let f = match old.remove(&p) {
                Some(f) if f.dirty => f,
                _ => WidgetFile::load(p),
            };
            if !f.dirty {
                self.set_baseline_from_disk(&f.path, f.text());
            }
            files.push(f);
        }
        self.files = files;
        self.selected = current.and_then(|p| self.files.iter().position(|f| f.path == p)).unwrap_or(0);
    }

    /// Records the content of a file read from disk. If it changed outside the
    /// editor, its old undo steps no longer apply and are dropped (undoing
    /// them would overwrite the outside change).
    fn set_baseline_from_disk(&mut self, path: &Path, text: String) {
        if self.baseline.get(path).is_some_and(|old| *old != text) {
            self.undo.retain(|s| s.path != path);
            self.redo.retain(|s| s.path != path);
        }
        self.baseline.insert(path.to_path_buf(), text);
    }

    /// Shows another widget.
    fn open(&mut self, i: usize) {
        self.selected = i;
        self.sel.clear();
        self.canvas.cancel();
        self.canvas.reset_view();
        self.layers = Layers::default();
        self.status_undo = false;
    }

    fn select_path(&mut self, path: &Path) {
        if let Some(i) = self.files.iter().position(|f| f.path == path) {
            self.selected = i;
        }
    }

    fn save_all(&mut self) {
        self.save_where(|_| true);
    }

    /// Auto-save skips what Breezedesk can't read, so a widget does not vanish
    /// from the desktop while something is half typed.
    fn save_good(&mut self) {
        let dir = self.dir.clone();
        let good = |f: &WidgetFile| preview::parse(&f.text(), &dir).is_ok();
        self.save_where(good);
        if self.files.iter().any(|f| f.dirty) {
            self.status = t("Ainda não salvo: falta completar ou corrigir algo.", "Not saved yet: something is incomplete or wrong.").into();
        }
    }

    fn save_where(&mut self, wanted: impl Fn(&WidgetFile) -> bool) {
        let mut n = 0;
        for f in self.files.iter_mut().filter(|f| f.dirty && wanted(f)) {
            match f.save() {
                Ok(()) => n += 1,
                Err(e) => self.status = format!("{} {}: {e}", t("Não foi possível salvar", "Could not save"), f.path.display()),
            }
        }
        if n > 0 {
            self.status = t("Tudo salvo.", "All saved.").into();
            self.status_undo = false;
        }
    }

    fn changed(&mut self) {
        if let Some(f) = self.files.get_mut(self.selected) {
            f.dirty = true;
            self.last_edited = Some(f.path.clone());
        }
        self.status_undo = false;
        self.last_change = Some(Instant::now());
    }

    /// Turns the edits made since the last call into undo steps.
    fn commit_undo(&mut self) {
        let mut steps = Vec::new();
        for f in &self.files {
            if f.doc.is_none() {
                continue;
            }
            let now = f.text();
            match self.baseline.get(&f.path) {
                Some(before) if *before != now => {
                    steps.push(Step { path: f.path.clone(), before: Some(before.clone()), after: Some(now.clone()) });
                    self.baseline.insert(f.path.clone(), now);
                }
                Some(_) => {}
                None => {
                    self.baseline.insert(f.path.clone(), now);
                }
            }
        }
        if !steps.is_empty() {
            // The file edited last is undone first.
            steps.sort_by_key(|s| Some(&s.path) == self.last_edited.as_ref());
            self.undo.extend(steps);
            self.redo.clear();
            self.status_undo = false;
        }
        self.trim_undo();
    }

    fn push_step(&mut self, step: Step) {
        self.undo.push(step);
        self.redo.clear();
        self.trim_undo();
    }

    /// Each step keeps two copies of a file: keep the last 300.
    fn trim_undo(&mut self) {
        let extra = self.undo.len().saturating_sub(300);
        self.undo.drain(..extra);
    }

    /// Puts a file in a given state: new content, or deleted.
    fn apply(&mut self, path: &Path, state: Option<&String>) -> Result<(), String> {
        match state {
            Some(text) => {
                let write_now = self.settings.auto_save || !self.files.iter().any(|f| f.path == path);
                if write_now {
                    std::fs::write(path, text).map_err(|e| e.to_string())?;
                }
                if let Some(f) = self.files.iter_mut().find(|f| f.path == path) {
                    match text.parse::<DocumentMut>() {
                        Ok(doc) => {
                            f.doc = Some(doc);
                            f.error = None;
                        }
                        Err(e) => {
                            f.doc = None;
                            f.raw = text.clone();
                            f.error = Some(e.to_string());
                        }
                    }
                    // Not written yet (auto-save off): stays to be saved.
                    f.dirty = !write_now;
                    if write_now {
                        f.modified = std::fs::metadata(&f.path).and_then(|m| m.modified()).ok();
                    }
                }
                self.baseline.insert(path.to_path_buf(), text.clone());
                self.reload_list();
                self.select_path(path);
            }
            None => {
                // Already gone (removed outside the editor): nothing left to do.
                match move_to_deleted(&self.dir, path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound && path.exists() => return Err(e.to_string()),
                    _ => {}
                }
                self.baseline.remove(path);
                self.files.retain(|f| f.path != path);
                self.reload_list();
            }
        }
        Ok(())
    }

    fn undo(&mut self) {
        self.layers = Layers::default();
        self.commit_undo();
        let Some(step) = self.undo.pop() else {
            self.status = t("Nada para desfazer.", "Nothing to undo.").into();
            return;
        };
        self.status_undo = false;
        if let Err(e) = self.apply(&step.path, step.before.as_ref()) {
            self.status = format!("{} {e}", t("Não foi possível desfazer:", "Could not undo:"));
            self.undo.push(step);
            return;
        }
        self.status = t("Desfeito.", "Undone.").into();
        self.redo.push(step);
    }

    fn redo(&mut self) {
        // Edits made since the undo replace what could be redone.
        self.commit_undo();
        let Some(step) = self.redo.pop() else { return };
        if let Err(e) = self.apply(&step.path, step.after.as_ref()) {
            self.status = format!("{} {e}", t("Não foi possível refazer:", "Could not redo:"));
            self.redo.push(step);
            return;
        }
        self.status = t("Refeito.", "Redone.").into();
        self.undo.push(step);
    }

    fn new_widget(&mut self, template: &str, wanted: &str) {
        self.commit_undo();
        let taken: Vec<String> = self.files.iter().map(|f| f.name()).collect();
        let (path, name) = unique_names(&self.dir, wanted, &taken);
        let body = templates::widget_toml(template, &name);
        // Before the widget, which is loaded as soon as it appears.
        for (file, text) in templates::extra_files(template) {
            let p = self.dir.join(file);
            if !p.exists() {
                if let Err(e) = std::fs::write(&p, text) {
                    self.status = format!("{} {e}", t("Não foi possível criar o widget:", "Could not create the widget:"));
                    return;
                }
            }
        }
        match std::fs::write(&path, &body) {
            Ok(()) => {
                self.baseline.insert(path.clone(), body.clone());
                self.push_step(Step { path: path.clone(), before: None, after: Some(body) });
                self.reload_list();
                self.select_path(&path);
                self.sel.clear();
                self.status = format!("{} \"{name}\". {}", t("Widget criado:", "Widget created:"), t("Clique nas partes dele para mudar.", "Click its parts to change them."));
            }
            Err(e) => self.status = format!("{} {e}", t("Não foi possível criar o widget:", "Could not create the widget:")),
        }
    }

    fn delete_selected(&mut self) {
        self.commit_undo();
        let Some(f) = self.files.get(self.selected) else { return };
        let (path, text, name) = (f.path.clone(), f.text(), f.name());
        match move_to_deleted_with(&self.dir, &path, Some(&text)) {
            Ok(()) => {
                self.push_step(Step { path: path.clone(), before: Some(text), after: None });
                self.baseline.remove(&path);
                self.files.retain(|f| f.path != path);
                self.reload_list();
                self.sel.clear();
                self.status = format!("{} \"{name}\".", t("Widget excluído:", "Widget deleted:"));
                self.status_undo = true;
            }
            Err(e) => self.status = format!("{} {e}", t("Não foi possível excluir:", "Could not delete:")),
        }
    }

    fn duplicate_selected(&mut self) {
        self.commit_undo();
        let Some(f) = self.files.get(self.selected) else { return };
        let Some(mut doc) = f.doc.clone() else { return };
        let taken: Vec<String> = self.files.iter().map(|f| f.name()).collect();
        let (path, name) = unique_names(&self.dir, &format!("{} {}", f.name(), t("cópia", "copy")), &taken);
        doc["name"] = value(name.clone());
        for k in ["x", "y"] {
            if let Some(n) = doc.get(k).and_then(|v| v.as_integer()) {
                doc[k] = value(n + 30);
            }
        }
        let body = doc.to_string();
        match std::fs::write(&path, &body) {
            Ok(()) => {
                self.baseline.insert(path.clone(), body.clone());
                self.push_step(Step { path: path.clone(), before: None, after: Some(body) });
                self.reload_list();
                self.select_path(&path);
                self.sel.clear();
                self.status = format!("{} \"{name}\".", t("Cópia criada:", "Copy created:"));
            }
            Err(e) => self.status = format!("{} {e}", t("Não foi possível duplicar:", "Could not duplicate:")),
        }
    }

    fn install_package(&mut self) {
        let Some(file) = rfd::FileDialog::new().add_filter(t("Pacote do Breezedesk", "Breezedesk package"), &[package::EXT, package::OLD_EXT]).pick_file() else { return };
        let pkg = match package::Package::open(&file) {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("{} {e}", t("Não foi possível abrir o pacote:", "Could not open the package:"));
                return;
            }
        };
        let conflicts = pkg.conflicts(&self.dir);
        let mut text = format!("{} {}?", t("Instalar", "Install"), pkg.widgets().join(", "));
        if !conflicts.is_empty() {
            text.push_str(&format!("\n\n{}\n{}", t("Estes arquivos serão substituídos:", "These files will be replaced:"), conflicts.join("\n")));
        }
        text.push_str(t(
            "\n\nWidgets podem abrir programas e sites quando clicados. Só instale pacotes em que você confia.",
            "\n\nWidgets can open programs and websites when clicked. Only install packages you trust.",
        ));
        let ok = rfd::MessageDialog::new()
            .set_title(t("Instalar pacote de widgets", "Install widget package"))
            .set_description(text)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if ok != rfd::MessageDialogResult::Yes {
            return;
        }
        self.commit_undo();
        let result = pkg.install(&self.dir);
        self.status = match &result {
            Ok(n) => format!("{n} {}", t("arquivos instalados.", "files installed.")),
            Err(e) => format!("{} {e}", t("A instalação falhou:", "Installation failed:")),
        };
        // Replaced widgets are read again: unsaved edits must not overwrite them.
        for f in self.files.iter_mut().filter(|_| result.is_ok()) {
            let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if conflicts.iter().any(|c| c.replace('\\', "/") == name) {
                f.dirty = false;
            }
        }
        self.reload_list();
    }

    fn export_package(&mut self) {
        // The package is made from the file on disk: save unsaved edits first.
        if let Some(f) = self.files.get_mut(self.selected).filter(|f| f.dirty) {
            if let Err(e) = f.save() {
                self.status = format!("{} {e}", t("Não foi possível salvar:", "Could not save:"));
                return;
            }
        }
        let Some(f) = self.files.get(self.selected) else { return };
        let Some(rel) = f.path.file_name().map(PathBuf::from) else { return };
        let Some(out) = rfd::FileDialog::new()
            .add_filter(t("Pacote do Breezedesk", "Breezedesk package"), &[package::EXT])
            .set_file_name(format!("{}.{}", f.name(), package::EXT))
            .save_file()
        else {
            return;
        };
        self.status = match package::create(&self.dir, &[rel], &out) {
            Ok(n) => format!("{n} {} {}", t("arquivos exportados para", "files exported to"), out.display()),
            Err(e) => format!("{} {e}", t("A exportação falhou:", "Export failed:")),
        };
    }

    /// Picks up changes made to the files by other programs.
    fn check_disk(&mut self) {
        if self.last_disk_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_disk_check = Instant::now();
        let on_disk: Vec<PathBuf> = list_widgets_paths(&self.dir);
        if on_disk.len() != self.files.len() || on_disk.iter().zip(&self.files).any(|(p, f)| *p != f.path) {
            self.reload_list();
            return;
        }
        let mut reloaded = Vec::new();
        for f in self.files.iter_mut().filter(|f| !f.dirty) {
            let m = std::fs::metadata(&f.path).and_then(|m| m.modified()).ok();
            if m != f.modified {
                *f = WidgetFile::load(f.path.clone());
                reloaded.push((f.path.clone(), f.text()));
            }
        }
        for (path, text) in reloaded {
            self.set_baseline_from_disk(&path, text);
        }
    }

    fn save_settings(&self) {
        self.settings.save(&self.dir);
    }
}

// ------------------------------------------------------------------ elements

fn element_title(tb: &Table) -> String {
    if let Some(name) = tb.get("name").and_then(|v| v.as_str()).filter(|n| !n.trim().is_empty()) {
        return name.trim().into();
    }
    let ty = tb.get("type").and_then(|v| v.as_str()).unwrap_or("?");
    let detail = match ty {
        "bar" | "ring" | "graph" => tb.get("value").or_else(|| tb.get("source")).map(|v| {
            let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string().trim().to_string());
            fields::preset_label(fields::DATA, s.trim()).map(str::to_string).unwrap_or(s)
        }),
        _ => ["text", "path"].iter().find_map(|k| tb.get(k).and_then(|v| v.as_str())).map(|s| fields::insert_label(s).unwrap_or(s).to_string()),
    }
    .unwrap_or_default();
    let detail: String = detail.replace('\n', " ").chars().take(40).collect();
    let name = templates::type_name(ty);
    let name = if name == "?" { ty } else { name };
    if detail.is_empty() { name.to_string() } else { format!("{name}:  {detail}") }
}

/// What each element is called in the editor. Texts read as they are shown now.
fn titles(doc: &DocumentMut, preview: &Preview) -> Vec<String> {
    let one = |tb: &Table| {
        let shown = tb.get("text").and_then(|v| v.as_str()).filter(|s| s.contains('{') && fields::insert_label(s).is_none()).and_then(|s| preview.render_text(s));
        match shown.filter(|s| !s.trim().is_empty()) {
            Some(s) => {
                let mut copy = tb.clone();
                copy["text"] = value(s);
                element_title(&copy)
            }
            None => element_title(tb),
        }
    };
    doc.get("element").and_then(|e| e.as_array_of_tables()).into_iter().flatten().map(one).collect()
}

/// Adds an element below the others, growing the widget if needed.
/// Returns its index, or None if cancelled (no image picked).
fn add_element(doc: &mut DocumentMut, ty: &str, dir: &Path) -> Option<usize> {
    let width = doc.get("width").and_then(|v| v.as_integer()).unwrap_or(240);
    let bottom = doc
        .get("element")
        .and_then(|i| i.as_array_of_tables())
        .map(|a| a.iter().map(templates::bottom).fold(0.0, f64::max))
        .unwrap_or(0.0);
    let y = if bottom <= 0.0 { 14 } else { bottom.ceil() as i64 + 8 };
    let mut el = templates::new_element(ty, y, width);
    if ty == "image" {
        let file = rfd::FileDialog::new().add_filter(t("Imagens", "Images"), fields::IMAGES).set_directory(dir).pick_file()?;
        let rel = file.strip_prefix(dir).ok().map(|p| p.to_string_lossy().replace('\\', "/"));
        el["path"] = value(rel.unwrap_or_else(|| file.to_string_lossy().replace('\\', "/")));
    }
    let new_bottom = templates::bottom(&el).ceil() as i64 + 14;
    if let Some(h) = doc.get("height").and_then(|v| v.as_integer()) {
        if new_bottom > h {
            doc["height"] = value(new_bottom);
        }
    }
    panel::push(doc, el)
}

// ------------------------------------------------------------------ dialogs

/// A choice shown as a picture on a small desktop, with its name below.
fn card(ui: &mut egui::Ui, picture: Option<(egui::TextureId, egui::Vec2)>, title: &str, description: &str) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(CARD, 188.0), egui::Sense::click());
    let on = r.hovered() || r.has_focus();
    let p = ui.painter().with_clip_rect(rect.expand(2.0));
    p.rect_filled(rect, 10.0, if on { ui::palette().accent } else { ui::palette().card });
    let desk = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 116.0)).shrink(6.0);
    p.rect_filled(desk, 7.0, Color32::from_rgb(52, 62, 104));
    if let Some((tex, size)) = picture {
        let k = ((desk.width() - 16.0) / size.x).min((desk.height() - 16.0) / size.y).min(1.0);
        let at = egui::Rect::from_center_size(desk.center(), size * k);
        p.image(tex, at, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    }
    let text = |s: &str, size: f32, color: Color32| ui.painter().layout(s.to_string(), egui::FontId::proportional(size), color, rect.width() - 20.0);
    p.galley(desk.left_bottom() + egui::vec2(4.0, 6.0), text(title, 15.0, ui.visuals().strong_text_color()), Color32::WHITE);
    p.galley(desk.left_bottom() + egui::vec2(4.0, 27.0), text(description, 12.5, ui.visuals().weak_text_color()), Color32::WHITE);
    p.rect_stroke(rect, 10.0, egui::Stroke::new(1.0_f32, if on { ui::palette().ring } else { ui::palette().border }), egui::StrokeKind::Inside);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Keys and mouse: (keys, Portuguese, English).
const SHORTCUTS: &[(&str, &str, &str)] = &[
    ("V  R  O  L  P  T", "Selecionar, retângulo, elipse, linha, caneta, texto", "Select, rectangle, ellipse, line, pen, text"),
    ("Shift + clique / click", "Seleciona mais de um. Arraste no vazio para pegar vários", "Selects more than one. Drag on empty space to take several"),
    ("Ctrl + A", "Seleciona tudo", "Selects everything"),
    ("2x", "Dois cliques: editar os pontos de uma forma, ou o texto", "Double-click: edit the points of a shape, or the text"),
    ("Shift", "Ao arrastar: reto, quadrado ou de 15 em 15 graus. Nas alças: mantém a proporção (em imagens, solta)", "While dragging: straight, square or every 15 degrees. On handles: keeps the proportions (on pictures, frees them)"),
    ("Alt", "Ao arrastar: sem encaixar em nada", "While dragging: does not snap to anything"),
    ("Ctrl + C  X  V  D", "Copiar, recortar, colar (também em outro widget), duplicar", "Copy, cut, paste (in another widget too), duplicate"),
    ("← ↑ → ↓", "Move 1 pixel (com Shift, 10)", "Moves 1 pixel (with Shift, 10)"),
    ("Page Up / Page Down", "Uma camada para frente / para trás", "One layer forward / backward"),
    ("Home / End", "Na frente de tudo / atrás de tudo", "In front of / behind everything"),
    ("Ctrl + mouse, Ctrl + / -", "Aproximar e afastar. Ctrl 0 mostra o widget inteiro", "Zoom in and out. Ctrl 0 shows the whole widget"),
    ("Space", "Espaço ou botão do meio, e arraste: move a vista", "Space or the middle button, and drag: moves the view"),
    ("G", "Grade e réguas", "Grid and rulers"),
    ("Ctrl + Z / Y / S", "Desfazer, refazer, salvar", "Undo, redo, save"),
];

const CARD: f32 = 208.0;

/// Cards in as many columns as fit the window. Returns the index of the clicked one.
fn cards(ui: &mut egui::Ui, n: usize, mut one: impl FnMut(&mut egui::Ui, usize) -> egui::Response) -> Option<usize> {
    let screen = ui.ctx().content_rect().size();
    let columns = (((screen.x - 80.0) / (CARD + 10.0)) as usize).clamp(2, 4);
    let mut pick = None;
    egui::ScrollArea::vertical().max_height((screen.y - 220.0).max(200.0)).show(ui, |ui| {
        egui::Grid::new("cards").num_columns(columns).spacing([10.0, 10.0]).show(ui, |ui| {
            for i in 0..n {
                if one(ui, i).clicked() {
                    pick = Some(i);
                }
                if i % columns == columns - 1 {
                    ui.end_row();
                }
            }
        });
    });
    pick
}

impl Editor {
    fn dialogs(&mut self, ctx: &egui::Context) {
        match self.dialog {
            Dialog::None => self.preview.drop_thumbs(),
            Dialog::Welcome => {
                let title = t("Bem-vindo ao Breezedesk Editor", "Welcome to Breezedesk Editor");
                let about = t("Crie e mude os widgets da sua área de trabalho, sem escrever código.", "Create and change your desktop widgets, without writing code.");
                let (picked, close) = ui::dialog(ctx, "welcome", title, about, t("Fechar", "Close"), |ui| {
                    ui.set_width(480.0);
                    for (n, pt, en) in [
                        ("1", "Escolha um modelo pronto: relógio, uso do PC, música...", "Pick a ready-made template: clock, PC usage, music..."),
                        ("2", "Clique em uma parte do desenho para mudar texto, cor e tamanho. Arraste para mudar de lugar.", "Click a part of the picture to change its text, color and size. Drag it to move it."),
                        ("3", "Tudo é salvo sozinho. Errou? Ctrl+Z desfaz.", "Everything is saved by itself. Made a mistake? Ctrl+Z undoes it."),
                    ] {
                        ui.horizontal(|ui| {
                            ui::badge(ui, n);
                            ui.add(egui::Label::new(t(pt, en)).wrap());
                        });
                    }
                    ui.add_space(12.0);
                    let mut go = None;
                    ui.horizontal(|ui| {
                        if ui.add(ui::Button::main(t("Criar meu primeiro widget", "Create my first widget"))).clicked() {
                            go = Some(true);
                        }
                        if ui.add(ui::Button::new(t("Só explorar", "Just look around")).ghost()).clicked() {
                            go = Some(false);
                        }
                    });
                    go
                });
                if let Some(go) = picked.or(close.then_some(false)) {
                    self.settings.welcomed = true;
                    self.save_settings();
                    self.dialog = if go { Dialog::NewWidget } else { Dialog::None };
                }
            }
            Dialog::NewWidget => {
                let list = templates::widget_templates();
                let mut cancel = false;
                let preview = &mut self.preview;
                let title = t("Que widget você quer?", "Which widget do you want?");
                let about = t("Escolha um para começar. Dá para mudar tudo depois.", "Pick one to start with. You can change everything afterwards.");
                let (picked, close) = ui::dialog(ctx, "new-widget", title, about, t("Fechar", "Close"), |ui| {
                    let pick = cards(ui, list.len(), |ui, i| {
                        let tp = &list[i];
                        let id = format!("{}-{}", tp.id, i18n::is_pt());
                        let pic = preview.thumb(ui.ctx(), &id, || templates::widget_toml(tp.id, tp.id));
                        card(ui, pic, tp.title, tp.description)
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.add(ui::Button::new(t("Cancelar", "Cancel")).ghost()).clicked() {
                            cancel = true;
                        }
                        cancel |= gallery_button(ui);
                    });
                    pick
                });
                if let Some(i) = picked {
                    self.new_widget(list[i].id, list[i].title);
                    self.dialog = Dialog::None;
                } else if close || cancel {
                    self.dialog = Dialog::None;
                }
            }
            Dialog::Shortcuts => {
                let title = t("Atalhos", "Shortcuts");
                let about = t("Para trabalhar mais rápido. Tudo também está nos botões e menus.", "To work faster. Everything is also in the buttons and menus.");
                let (_, close) = ui::dialog(ctx, "shortcuts", title, about, t("Fechar", "Close"), |ui| {
                    ui.set_width(600.0);
                    egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 180.0).max(200.0)).show(ui, |ui| {
                        egui::Grid::new("keys").num_columns(2).spacing([18.0, 7.0]).show(ui, |ui| {
                            for (keys, pt, en) in SHORTCUTS {
                                ui.label(ui::strong(*keys));
                                ui.add(egui::Label::new(t(pt, en)).wrap());
                                ui.end_row();
                            }
                        });
                    });
                });
                if close {
                    self.dialog = Dialog::None;
                }
            }
            Dialog::AddElement => {
                let list = templates::element_cards();
                let mut cancel = false;
                let preview = &mut self.preview;
                let title = t("O que você quer adicionar?", "What do you want to add?");
                let about = t("Entra embaixo do que já existe. Depois é só arrastar.", "It goes below what is already there. Then just drag it.");
                let (picked, close) = ui::dialog(ctx, "add-element", title, about, t("Fechar", "Close"), |ui| {
                    let pick = cards(ui, list.len(), |ui, i| {
                        let c = &list[i];
                        let id = format!("new-{}-{}", c.ty, i18n::is_pt());
                        let pic = preview.thumb(ui.ctx(), &id, || templates::element_sample(c.ty));
                        card(ui, pic, c.title, c.description)
                    });
                    ui.add_space(8.0);
                    cancel = ui.add(ui::Button::new(t("Cancelar", "Cancel")).ghost()).clicked();
                    pick
                });
                if let Some(i) = picked {
                    self.dialog = Dialog::None;
                    let dir = self.dir.clone();
                    let doc = self.files.get_mut(self.selected).and_then(|f| f.doc.as_mut());
                    if let Some(new) = doc.and_then(|d| add_element(d, list[i].ty, &dir).inspect(|n| panel::match_background(d, *n))) {
                        self.sel = vec![new];
                        self.canvas.cancel();
                        self.status = format!("{} {}.", t("Adicionado:", "Added:"), list[i].title);
                        self.changed();
                    }
                } else if close || cancel {
                    self.dialog = Dialog::None;
                }
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.add_enabled(!self.undo.is_empty() || self.last_change.is_some(), ui::Button::new(t("Desfazer", "Undo")).ghost().icon(icon::UNDO)).on_hover_text("Ctrl+Z").clicked() {
                self.undo();
            }
            if ui.add_enabled(!self.redo.is_empty(), ui::Button::new(t("Refazer", "Redo")).ghost().icon(icon::REDO)).on_hover_text("Ctrl+Y").clicked() {
                self.redo();
            }
            // Without auto-save, or when it is waiting for something to be fixed.
            let dirty = self.files.iter().any(|f| f.dirty);
            if (!self.settings.auto_save || dirty && self.last_change.is_none()) && ui.add_enabled(dirty, ui::Button::new(t("Salvar", "Save")).icon(icon::SAVE)).on_hover_text("Ctrl+S").clicked() {
                self.save_all();
            }
            ui.add_space(4.0);
            ui.label(RichText::new(&self.status).weak());
            if self.status_undo && ui.add(ui::Button::new(t("Desfazer", "Undo")).icon(icon::UNDO)).clicked() {
                self.undo();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b = ui.add(ui::Button::new("Menu").icon(icon::MENU));
                ui::menu(ui, &b, 300.0, |ui| self.menu(ui));
                #[cfg(not(windows))]
                self.control_menu(ui);
            });
        });
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        if ui::item(ui, icon::GALLERY, t("Baixar mais widgets...", "Get more widgets...")).on_hover_text(gallery_hint()).clicked() {
            open_external(package::GALLERY_URL);
        }
        if ui::item(ui, icon::PACKAGE, t("Instalar pacote (.breeze)...", "Install package (.breeze)...")).clicked() {
            self.install_package();
        }
        if ui::item(ui, icon::FOLDER, t("Abrir a pasta dos widgets", "Open the widgets folder")).clicked() {
            open_external(&self.dir);
        }
        if let Some(f) = self.files.get(self.selected) {
            if ui::item(ui, icon::FILE_CODE, t("Abrir no editor de texto", "Open in a text editor"))
                .on_hover_text(t("Para usuários avançados: edite o arquivo .toml deste widget diretamente.", "For advanced users: edit this widget's .toml file directly."))
                .clicked()
            {
                open_external(&f.path);
            }
        }
        if ui::item(ui, icon::INFO, t("Mostrar a introdução", "Show the introduction")).clicked() {
            self.dialog = Dialog::Welcome;
        }
        if ui::item(ui, icon::KEYBOARD, t("Atalhos", "Shortcuts")).clicked() {
            self.dialog = Dialog::Shortcuts;
        }
        ui::menu_separator(ui);
        let auto = ui::option(ui, self.settings.auto_save, t("Salvar automaticamente", "Auto-save"))
            .on_hover_text(t("Salva enquanto você edita: as mudanças aparecem na área de trabalho na hora.", "Saves while you edit: changes appear on the desktop right away."));
        let technical = ui::option(ui, self.settings.technical, t("Mostrar nomes técnicos", "Show technical names"))
            .on_hover_text(t("Mostra os nomes usados no arquivo .toml (ex.: update_ms).", "Shows the names used in the .toml file (e.g. update_ms)."));
        if auto.clicked() || technical.clicked() {
            self.settings.auto_save ^= auto.clicked();
            self.settings.technical ^= technical.clicked();
            self.save_settings();
        }
        ui::menu_separator(ui);
        ui::menu_label(ui, t("Idioma", "Language"));
        for (code, label) in [("auto", t("Automático (do sistema)", "Automatic (system)")), ("pt", "Português"), ("en", "English")] {
            if ui::option(ui, self.settings.language == code, label).clicked() {
                self.settings.language = code.into();
                i18n::set(code);
                self.save_settings();
            }
        }
    }

    fn widget_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        if ui.add(ui::Button::main(t("Novo widget", "New widget")).icon(icon::PLUS).width(ui.available_width())).clicked() {
            self.dialog = Dialog::NewWidget;
        }
        ui.add_space(10.0);
        ui.label(RichText::new(t("Meus widgets", "My widgets")).small().weak());
        ui.add_space(2.0);
        let mut toggled = None;
        let mut open = None;
        egui::ScrollArea::vertical().id_salt("files").max_height(if self.sel_doc().is_some() { ((ui.available_height() - 50.0) * 0.42).max(80.0) } else { (ui.available_height() - 50.0).max(80.0) }).auto_shrink([false, true]).show(ui, |ui| {
            for (i, f) in self.files.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut on = f.enabled();
                    let tip = if on { t("Aparece na área de trabalho. Clique para esconder.", "Shown on the desktop. Click to hide.") } else { t("Escondido. Clique para mostrar.", "Hidden. Click to show.") };
                    if ui.add_enabled_ui(f.doc.is_some(), |ui| ui::switch(ui, &mut on, &f.name())).inner.on_hover_text(tip).changed() {
                        toggled = Some((i, on));
                    }
                    let text = if f.error.is_some() {
                        RichText::new(format!("{} ({})", f.name(), t("erro", "error"))).color(Color32::LIGHT_RED)
                    } else if !f.enabled() {
                        RichText::new(f.name()).weak()
                    } else {
                        RichText::new(f.name())
                    };
                    if panel::row(ui, i == self.selected, text).clicked() {
                        open = Some(i);
                    }
                });
            }
        });
        if let Some(i) = open.filter(|i| *i != self.selected) {
            self.open(i);
        } else if open.is_some() {
            self.sel.clear();
        }
        if let Some((i, on)) = toggled {
            if i != self.selected {
                self.open(i);
            }
            if let Some(doc) = self.files[i].doc.as_mut() {
                doc["enabled"] = value(on);
            }
            self.changed();
        }
        ui.add_space(4.0);
        ui.add_enabled_ui(!self.files.is_empty(), |ui| {
            ui.horizontal(|ui| {
                if ui.add(ui::Button::new(t("Copiar", "Copy")).ghost()).on_hover_text(t("Cria uma cópia deste widget.", "Makes a copy of this widget.")).clicked() {
                    self.duplicate_selected();
                }
                if ui.add(ui::Button::new(t("Enviar", "Share")).ghost()).on_hover_text(t("Cria um arquivo .breeze para compartilhar este widget.", "Creates a .breeze file to share this widget.")).clicked() {
                    self.export_package();
                }
                if ui.add(ui::Button::new(t("Excluir", "Delete")).ghost()).on_hover_text(t("Dá para desfazer com Ctrl+Z. Uma cópia fica na pasta .deleted.", "Ctrl+Z undoes it. A copy is kept in the .deleted folder.")).clicked() {
                    self.delete_selected();
                }
            });
        });
        self.layer_list(ui);
    }

    fn sel_doc(&self) -> Option<&DocumentMut> {
        self.files.get(self.selected)?.doc.as_ref()
    }

    /// The parts of the widget, under the list of widgets.
    fn layer_list(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.files.get(self.selected).and_then(|f| f.doc.as_ref()) else { return };
        let titles = titles(doc, &self.preview);
        ui.add_space(6.0);
        ui::separator(ui);
        ui.add_space(6.0);
        let mut ask = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Partes do widget", "Parts of the widget")).small().weak())
                .on_hover_text(t("O que está em cima na lista fica na frente. Arraste para mudar a ordem; dois cliques para dar um nome.", "What is higher in the list is in front. Drag to change the order; double-click to name it."));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(ui::Button::new(t("Adicionar", "Add")).icon(icon::PLUS)).clicked() {
                    ask = Some(Ask::AddElement);
                }
            });
        });
        let (layers, sel) = (&mut self.layers, &self.sel);
        egui::ScrollArea::vertical().id_salt(("layers", self.selected)).auto_shrink([false, false]).show(ui, |ui| ask = layers.show(ui, doc, sel, &titles).or(ask.take()));
        if let Some(a) = ask {
            self.answer(a, ui.ctx());
        }
    }

    /// No widget yet, or one that can't be edited here. True if one can.
    fn empty_page(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(file) = self.files.get(self.selected) else {
            ui.add_space(ui.available_height() * 0.3);
            ui.vertical_centered(|ui| {
                ui.heading(t("Você ainda não tem widgets", "You don't have widgets yet"));
                ui.label(t("Escolha um modelo pronto e mude o que quiser.", "Pick a ready-made one and change what you like."));
                ui.add_space(10.0);
                if ui.add(ui::Button::main(t("Novo widget", "New widget")).icon(icon::PLUS).width(200.0)).clicked() {
                    self.dialog = Dialog::NewWidget;
                }
                ui.add_space(6.0);
                gallery_button(ui);
            });
            return false;
        };
        let Some(e) = &file.error else { return true };
        ui.heading(file.name());
        ui::alert(ui, t("Este arquivo tem um erro. Corrija no editor de texto ou use Desfazer.", "This file has an error. Fix it in a text editor or use Undo."), e);
        if ui.add(ui::Button::new(t("Abrir no editor de texto", "Open in a text editor")).icon(icon::FILE_CODE)).clicked() {
            open_external(&file.path);
        }
        false
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        let dir = self.dir.clone();
        let o = Opts { technical: self.settings.technical, dir: &dir };
        let mut ask = None;
        let mut changed = false;
        let sel = self.sel.clone();
        let (new_var, error) = (&mut self.new_var, &self.preview.error);
        if let Some(doc) = self.files.get_mut(self.selected).and_then(|f| f.doc.as_mut()) {
            let shape = if let [i] = sel[..] { self.preview.shape(i) } else { None };
            // Each page scrolls on its own, and starts at its top.
            egui::ScrollArea::vertical().id_salt(("panel", self.selected, &sel)).auto_shrink([false, false]).show(ui, |ui| {
                // Room for the scroll bar, which is drawn over the page.
                ui.set_max_width(ui.available_width() - 10.0);
                ui.add_space(8.0);
                if let Some(e) = error {
                    ui::alert(ui, t("O desenho não mostra a última mudança: algo está incompleto ou errado.", "The picture does not show the last change: something is incomplete or wrong."), e);
                    ui.add_space(6.0);
                }
                changed = match sel[..] {
                    [] => panel::widget(ui, doc, &o, new_var),
                    [i] => panel::element(ui, doc, i, shape, &o, &mut ask),
                    _ => panel::many(ui, doc, &sel, &o, &mut ask),
                };
                ui.add_space(30.0);
            });
        }
        if changed {
            self.changed();
        }
        if let Some(a) = ask {
            self.answer(a, ui.ctx());
        }
    }

    /// Does what a button, a menu or a key asked for.
    fn answer(&mut self, ask: Ask, ctx: &egui::Context) {
        let Some(doc) = self.files.get_mut(self.selected).and_then(|f| f.doc.as_mut()) else { return };
        let before = doc.to_string();
        match ask {
            Ask::AddElement => self.dialog = Dialog::AddElement,
            Ask::Select(new) => {
                self.sel = new;
                self.canvas.cancel();
            }
            Ask::Points => self.canvas.points = !self.canvas.points,
            Ask::Op(op) => {
                self.sel = panel::element_op(doc, &self.sel, op);
                self.canvas.cancel();
            }
            Ask::Align(how) => {
                let page = egui::Rect::from_min_size(egui::Pos2::ZERO, self.preview.size().unwrap_or_default());
                let these: Vec<(usize, egui::Rect)> = self.sel.iter().filter_map(|i| Some((*i, self.preview.shape(*i)?.around()))).collect();
                let boxes: Vec<egui::Rect> = these.iter().map(|b| b.1).collect();
                for ((i, _), by) in these.iter().zip(geometry::align(&boxes, page, how)) {
                    if let Some(tb) = geometry::element_mut(doc, *i) {
                        geometry::move_by(tb, &tb.clone(), by);
                    }
                }
            }
            Ask::Flip(sideways) => {
                if let [i] = self.sel[..] {
                    if let (Some(s), Some(tb)) = (self.preview.shape(i), geometry::element_mut(doc, i)) {
                        geometry::flip(tb, s.rect, sideways);
                    }
                }
            }
            Ask::Copy => {
                let text = panel::copy(doc, &self.sel);
                if !text.is_empty() {
                    ctx.copy_text(text);
                }
            }
            // The text comes later, as a paste event.
            Ask::Paste => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            Ask::Move(from, to) => {
                self.sel = panel::reorder(doc, from, to).into_iter().collect();
                self.canvas.cancel();
            }
            Ask::Show(i) => {
                if let Some(tb) = geometry::element_mut(doc, i) {
                    match layers::shown(tb) {
                        Some(true) => tb["visible"] = value(false),
                        Some(false) => _ = tb.remove("visible"),
                        None => {} // an expression is not thrown away by a click
                    }
                }
            }
            Ask::Lock(i) => {
                if let Some(tb) = geometry::element_mut(doc, i) {
                    if geometry::locked(tb) {
                        tb.remove("locked");
                    } else {
                        tb["locked"] = value(true);
                    }
                }
            }
            Ask::Name(i, name) => {
                if let Some(tb) = geometry::element_mut(doc, i) {
                    if name.is_empty() {
                        tb.remove("name");
                    } else if tb.get("name").and_then(|v| v.as_str()) != Some(&name) {
                        tb["name"] = value(name);
                    }
                }
            }
        }
        if doc.to_string() != before {
            self.changed();
        }
    }

    fn paste(&mut self, text: &str) {
        let Some(doc) = self.files.get_mut(self.selected).and_then(|f| f.doc.as_mut()) else { return };
        let new = panel::paste(doc, text);
        if new.is_empty() {
            self.status = t("Nada para colar: copie um elemento primeiro.", "Nothing to paste: copy an element first.").into();
            return;
        }
        self.sel = new;
        self.canvas.cancel();
        self.changed();
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let Some(file) = self.files.get_mut(self.selected) else { return };
        let Some(doc) = file.doc.as_mut() else { return };
        self.preview.set(doc, &file.path);
        let titles = titles(doc, &self.preview);
        let grid = self.settings.grid;
        let out = self.canvas.show(ui, &mut self.preview, doc, &mut self.sel, &titles, &mut self.settings.grid);
        if out.changed {
            self.changed();
            // Drawn again without waiting for the next mouse move.
            ui.ctx().request_repaint();
        }
        if grid != self.settings.grid {
            self.save_settings();
        }
        if let Some(a) = out.ask {
            self.answer(a, ui.ctx());
        }
    }

    /// Keys for the drawing, when no field is being typed in. True if one was used.
    fn canvas_keys(&mut self, ctx: &egui::Context) -> bool {
        use egui::Key;
        let Some(doc) = self.files.get_mut(self.selected).and_then(|f| f.doc.as_mut()) else { return false };
        if let Some(changed) = self.canvas.keys(ctx, doc, &mut self.sel) {
            if changed {
                self.changed();
            }
            return true;
        }
        let n = doc.get("element").and_then(|e| e.as_array_of_tables()).map_or(0, |a| a.len());
        let free: Vec<usize> = (0..n).filter(|i| geometry::element(doc, *i).is_some_and(|tb| !geometry::locked(tb))).collect();
        let hit = |k: Key| ctx.input(|i| i.key_pressed(k) && !i.modifiers.command);
        let with_ctrl = |k: Key| ctx.input(|i| i.modifiers.command && i.key_pressed(k));
        let (mut copy, mut cut, mut pasted) = (false, false, None);
        ctx.input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Copy => copy = true,
                    egui::Event::Cut => cut = true,
                    egui::Event::Paste(s) => pasted = Some(s.clone()),
                    _ => {}
                }
            }
        });
        if let Some(text) = pasted {
            self.paste(&text);
            return true;
        }
        if with_ctrl(Key::A) {
            self.sel = free;
            return true;
        }
        if hit(Key::G) {
            self.settings.grid ^= true;
            self.save_settings();
            return true;
        }
        if self.sel.is_empty() {
            return false;
        }
        if copy || cut {
            self.answer(Ask::Copy, ctx);
        }
        let op = [
            (cut || hit(Key::Delete) || hit(Key::Backspace), Op::Delete),
            (with_ctrl(Key::D), Op::Duplicate),
            (hit(Key::PageUp), Op::Front),
            (hit(Key::PageDown), Op::Back),
            (hit(Key::Home), Op::ToFront),
            (hit(Key::End), Op::ToBack),
        ];
        if let Some((_, op)) = op.into_iter().find(|o| o.0) {
            self.answer(Ask::Op(op), ctx);
            return true;
        }
        if hit(Key::Escape) {
            self.sel.clear();
            return true;
        }
        let by = canvas::arrows_pressed(ctx);
        if by == egui::Vec2::ZERO {
            return copy;
        }
        if let Some(doc) = self.files.get_mut(self.selected).and_then(|f| f.doc.as_mut()) {
            for i in self.sel.iter().filter(|i| free.contains(i)) {
                if let Some(tb) = geometry::element_mut(doc, *i) {
                    geometry::move_by(tb, &tb.clone(), by);
                }
            }
        }
        self.changed();
        true
    }
}

impl eframe::App for Editor {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.check_disk();
        let typing = ctx.wants_keyboard_input();
        let (save, undo, redo) = ctx.input(|i| {
            let c = i.modifiers.command;
            (
                c && i.key_pressed(egui::Key::S),
                c && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                c && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
            )
        });
        if save {
            self.save_all();
        }
        // Zoom the widget, not the whole window as egui does by itself.
        let zoom = ctx.input_mut(|i| {
            let mut ctrl = |k| i.consume_key(egui::Modifiers::COMMAND, k);
            let (near, far, all) = (ctrl(egui::Key::Plus) | ctrl(egui::Key::Equals), ctrl(egui::Key::Minus), ctrl(egui::Key::Num0));
            if all { Some(0.0) } else if near { Some(1.25) } else if far { Some(0.8) } else { None }
        });
        match zoom {
            Some(0.0) => self.canvas.reset_view(),
            Some(k) => self.canvas.zoom_by(k),
            None => {}
        }
        if !typing && self.dialog == Dialog::None && !self.canvas.dragging() {
            // The pen takes Ctrl+Z to remove its last point.
            if !self.canvas_keys(ctx) {
                if undo {
                    self.undo();
                } else if redo {
                    self.redo();
                }
            }
        }
        // A drag is one step to undo, however long it takes.
        if self.last_change.is_some_and(|t| t.elapsed() > Duration::from_millis(400)) && !self.canvas.dragging() {
            self.last_change = None;
            self.commit_undo();
            if self.settings.auto_save {
                self.save_good();
            }
        }
        ctx.request_repaint_after(Duration::from_millis(300));

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(4.0);
            self.toolbar(ui);
            ui.add_space(4.0);
        });
        let side = egui::Frame::NONE.fill(ui::palette().background).inner_margin(egui::Margin::symmetric(12, 4));
        egui::SidePanel::left("files").resizable(true).default_width(236.0).width_range(224.0..=340.0).frame(side).show(ctx, |ui| self.widget_list(ui));
        if self.files.get(self.selected).is_some_and(|f| f.doc.is_some()) {
            egui::SidePanel::right("panel").resizable(true).default_width(350.0).width_range(320.0..=480.0).frame(side).show(ctx, |ui| self.side_panel(ui));
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| self.canvas(ui));
        } else {
            self.preview.clear();
            egui::CentralPanel::default().show(ctx, |ui| self.empty_page(ui));
        }
        self.dialogs(ctx);
    }

    /// Closed right after a change: do not lose it.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.settings.auto_save {
            self.save_good();
        }
    }
}

#[cfg(not(windows))]
impl Editor {
    /// The switches of the tray menu (GNOME has no tray without an extension).
    fn control_menu(&mut self, ui: &mut egui::Ui) {
        let ctrl = self.control.get_or_insert_with(|| control::Status::watch(ui.ctx().clone())).clone();
        let Some(st) = ctrl.get() else {
            if ui.add(ui::Button::new(t("Iniciar o Breezedesk", "Start Breezedesk")).icon(icon::PLAY)).on_hover_text(t("O Breezedesk não está rodando: os widgets não aparecem na área de trabalho.", "Breezedesk is not running: the widgets are not on the desktop.")).clicked() {
                control::start(&self.dir);
            }
            return;
        };
        let b = ui.add(ui::Button::new("Breezedesk").icon(icon::MONITOR));
        ui::menu(ui, &b, 250.0, |ui| {
            let flag = |k: &str| st[k].as_bool().unwrap_or(false);
            ui::menu_label(ui, &format!("Breezedesk {} ({})", st["version"].as_str().unwrap_or(""), st["backend"].as_str().unwrap_or("")));
            let (eye, text) = if flag("hidden") { (icon::EYE, t("Mostrar widgets", "Show widgets")) } else { (icon::EYE_OFF, t("Esconder widgets", "Hide widgets")) };
            if ui::item(ui, eye, text).clicked() {
                ctrl.run("toggle");
            }
            ui::menu_separator(ui);
            for (key, label, cmd) in [
                ("locked", t("Travar posições", "Lock positions"), "lock"),
                ("autostart", t("Iniciar com o sistema", "Start on login"), "autostart"),
                ("auto_update", t("Atualizações automáticas", "Automatic updates"), "auto-update"),
            ] {
                if ui::option(ui, flag(key), label).clicked() {
                    ctrl.run(cmd);
                }
            }
            ui::menu_separator(ui);
            let update = st["update"].as_str().map(|v| format!("{} {v}", t("Atualizar para", "Update to")));
            let cmd = if update.is_some() { "update" } else { "check-update" };
            if ui::item(ui, icon::REFRESH, update.as_deref().unwrap_or(t("Procurar atualizações", "Check for updates"))).clicked() {
                ctrl.run(cmd);
            }
            if ui::item(ui, icon::LOG, t("Abrir log", "Open log")).clicked() {
                ctrl.run("log");
            }
            if ui::item(ui, icon::POWER, t("Fechar o Breezedesk", "Quit Breezedesk")).clicked() {
                ctrl.run("quit");
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let dir = default_dir();
    let _ = std::fs::create_dir_all(&dir);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1180.0, 760.0]).with_min_inner_size([860.0, 520.0]).with_title("Breezedesk Editor"),
        ..Default::default()
    };
    eframe::run_native(
        "Breezedesk Editor",
        options,
        Box::new(move |cc| {
            fonts(&cc.egui_ctx);
            ui::style(&cc.egui_ctx);
            Ok(Box::new(Editor::new(dir)))
        }),
    )
}

/// Widgets often use symbols (♪ ⏯ ☀ ↓ ↑...) that the built-in fonts lack:
/// borrow them from the system's fonts, so texts look the same as on the desktop.
fn fonts(ctx: &egui::Context) {
    let candidates: &[&str] = if cfg!(windows) {
        &["C:/Windows/Fonts/seguisym.ttf", "C:/Windows/Fonts/seguiemj.ttf"]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
            "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
        ]
    };
    let found = candidates.iter().filter_map(|path| Some((format!("system:{path}"), std::fs::read(path).ok()?))).collect();
    ui::fonts(ctx, found);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let d = std::env::temp_dir().join(format!("breezedesk-editor-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            // English, whatever the machine uses.
            Settings { language: "en".into(), technical: false, welcomed: true, auto_save: true, grid: false }.save(&d);
            Folder(d)
        }
        fn write(&self, file: &str, text: &str) {
            std::fs::write(self.0.join(file), text).unwrap();
        }
        fn read(&self, file: &str) -> Option<String> {
            std::fs::read_to_string(self.0.join(file)).ok()
        }
        fn deleted(&self) -> usize {
            std::fs::read_dir(self.0.join(".deleted")).map_or(0, |d| d.count())
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const CLOCK: &str = "# my clock\nname = \"clock\"\nx = 10\nwidth = 100\nheight = 50\n";

    /// Changes a number of the selected widget, like the controls do.
    fn edit(e: &mut Editor, key: &str, n: i64) {
        e.files[e.selected].doc.as_mut().unwrap()[key] = value(n);
        e.changed();
    }

    #[test]
    fn auto_save_waits_for_a_widget_that_works() {
        let _lang = i18n::test_lock();
        let d = Folder::new("half-typed");
        d.write("clock.toml", CLOCK);
        let mut e = Editor::new(d.0.clone());
        e.files[0].doc.as_mut().unwrap()["width"] = value("");
        e.changed();
        e.save_good();
        assert_eq!(d.read("clock.toml").as_deref(), Some(CLOCK));
        assert!(e.files[0].dirty && e.status.starts_with("Not saved yet"), "{}", e.status);
        edit(&mut e, "width", 200);
        e.save_good();
        assert_eq!(d.read("clock.toml"), Some(CLOCK.replace("width = 100", "width = 200")));
        assert_eq!(e.status, "All saved.");
    }

    #[test]
    fn undo_and_redo() {
        let _lang = i18n::test_lock();
        let d = Folder::new("undo");
        d.write("clock.toml", CLOCK);
        let mut e = Editor::new(d.0.clone());
        e.undo();
        assert_eq!(e.status, "Nothing to undo.");
        edit(&mut e, "x", 20);
        e.save_all();
        e.commit_undo();
        edit(&mut e, "x", 30);
        e.save_all();
        let changed = CLOCK.replace("x = 10", "x = 30"); // the comment stays
        assert_eq!(d.read("clock.toml"), Some(changed.clone()));
        e.undo();
        e.undo();
        assert_eq!(d.read("clock.toml").as_deref(), Some(CLOCK));
        e.redo();
        e.redo();
        e.redo(); // nothing left
        assert_eq!(d.read("clock.toml"), Some(changed));
        // A new edit replaces what could be redone.
        e.undo();
        edit(&mut e, "x", 99);
        e.redo();
        assert!(e.files[0].text().contains("x = 99") && e.redo.is_empty());
    }

    #[test]
    fn undo_without_auto_save_does_not_touch_the_file() {
        let _lang = i18n::test_lock();
        let d = Folder::new("manual");
        d.write("clock.toml", CLOCK);
        let mut e = Editor::new(d.0.clone());
        e.settings.auto_save = false;
        edit(&mut e, "x", 20);
        e.save_all();
        let saved = d.read("clock.toml");
        e.undo();
        assert_eq!((e.files[0].text().as_str(), d.read("clock.toml")), (CLOCK, saved));
        assert!(e.files[0].dirty);
        e.save_all();
        assert_eq!(d.read("clock.toml").as_deref(), Some(CLOCK));
    }

    #[test]
    fn deleting_can_be_undone() {
        let _lang = i18n::test_lock();
        let d = Folder::new("delete");
        d.write("clock.toml", CLOCK);
        let mut e = Editor::new(d.0.clone());
        edit(&mut e, "x", 77); // not saved yet: must not be lost
        e.delete_selected();
        assert_eq!((d.read("clock.toml"), e.files.len(), d.deleted()), (None, 0, 1));
        e.delete_selected(); // nothing selected
        e.undo();
        assert_eq!((d.read("clock.toml"), e.files.len()), (Some(CLOCK.replace("x = 10", "x = 77")), 1));
        // Two in the same second do not overwrite each other.
        e.delete_selected();
        e.undo();
        e.delete_selected();
        assert_eq!(d.deleted(), 3);
    }

    #[test]
    fn new_and_copied_widgets_get_their_own_names() {
        let _lang = i18n::test_lock();
        let d = Folder::new("new");
        let mut e = Editor::new(d.0.clone());
        e.new_widget("clock", "Meu Relógio");
        e.new_widget("clock", "Meu Relógio");
        e.new_widget("clock", "!!!");
        let names = |e: &Editor| e.files.iter().map(|f| (f.path.file_name().unwrap().to_string_lossy().into_owned(), f.name())).collect::<Vec<_>>();
        let want = [("meu-relogio-2.toml", "Meu Relógio 2"), ("meu-relogio.toml", "Meu Relógio"), ("widget.toml", "!!!")];
        assert_eq!(names(&e), want.map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!(e.files[e.selected].name(), "!!!"); // the new one is shown
        let x = |e: &Editor| e.files[e.selected].doc.as_ref().unwrap()["x"].as_integer().unwrap();
        let before = x(&e);
        e.duplicate_selected();
        assert_eq!((e.files[e.selected].name().as_str(), x(&e)), ("!!! copy", before + 30));
        e.undo();
        assert_eq!(e.files.len(), 3);
        // The to-do list brings its script, but keeps one that was changed.
        d.write("todo.lua", "-- mine");
        e.new_widget("todo", "Tasks");
        assert_eq!(d.read("todo.lua").as_deref(), Some("-- mine"));
    }

    #[test]
    fn broken_files_are_left_alone() {
        let _lang = i18n::test_lock();
        let d = Folder::new("broken");
        d.write("bad.toml", "name = ");
        d.write("clock.toml", CLOCK);
        d.write("notes.txt", "x");
        let mut e = Editor::new(d.0.clone());
        assert_eq!(e.files.len(), 2);
        assert!(e.files[0].error.is_some() && e.files[0].name() == "bad" && e.files[0].enabled());
        e.changed(); // the broken one is selected
        e.save_all();
        e.duplicate_selected();
        assert_eq!((d.read("bad.toml").as_deref(), e.files.len()), (Some("name = "), 2));
        e.delete_selected();
        e.undo();
        assert_eq!(d.read("bad.toml").as_deref(), Some("name = "));
    }

    #[test]
    fn changes_made_outside() {
        let _lang = i18n::test_lock();
        let d = Folder::new("outside");
        d.write("a.toml", CLOCK);
        d.write("clock.toml", CLOCK);
        let mut e = Editor::new(d.0.clone());
        e.select_path(&d.0.join("clock.toml"));
        edit(&mut e, "x", 20);
        e.save_all();
        e.commit_undo();
        assert_eq!(e.undo.len(), 1);
        // Another program changes the file: its old steps would overwrite that.
        let theirs = CLOCK.replace("x = 10", "x = 5");
        d.write("clock.toml", &theirs);
        e.reload_list();
        assert!(e.undo.is_empty() && e.selected == 1);
        e.undo();
        assert_eq!(d.read("clock.toml"), Some(theirs));
        // Unsaved edits survive a reload of the folder.
        edit(&mut e, "x", 42);
        d.write("b.toml", CLOCK);
        e.reload_list();
        assert_eq!((e.files.len(), e.selected), (3, 2));
        assert!(e.files[2].dirty && e.files[2].text().contains("x = 42"));
    }

    #[test]
    fn undo_history_is_limited() {
        let _lang = i18n::test_lock();
        let d = Folder::new("limit");
        d.write("clock.toml", CLOCK);
        let mut e = Editor::new(d.0.clone());
        for i in 0..310 {
            edit(&mut e, "x", 1000 + i);
            e.commit_undo();
        }
        assert_eq!(e.undo.len(), 300);
        assert!(e.undo[299].after.as_ref().unwrap().contains("x = 1309")); // the newest stay
    }

    #[test]
    fn settings_are_remembered() {
        let d = Folder::new("settings");
        let s = Settings { language: "pt".into(), technical: true, welcomed: true, auto_save: false, grid: true };
        s.save(&d.0);
        let s = Settings::load(&d.0);
        assert!(s.language == "pt" && s.technical && s.welcomed && !s.auto_save && s.grid);
        for text in ["", "{}", "[1]", "broken"] {
            d.write(".breezedesk-editor.json", text);
            let s = Settings::load(&d.0);
            assert!(s.language == "auto" && !s.technical && !s.welcomed && s.auto_save, "{text}");
        }
    }

    #[test]
    fn adding_elements_grows_the_widget() {
        let mut doc: DocumentMut = CLOCK.parse().unwrap();
        for (i, ty) in ["text", "bar", "ring", "input", "calendar"].into_iter().enumerate() {
            assert_eq!(add_element(&mut doc, ty, Path::new("")), Some(i));
        }
        let els: Vec<&Table> = doc["element"].as_array_of_tables().unwrap().iter().collect();
        let height = doc["height"].as_integer().unwrap() as f64;
        let mut last = 0.0;
        for el in els {
            let b = templates::bottom(el);
            assert!(b > last && b <= height, "{el}");
            last = b;
        }
        assert!(doc.to_string().starts_with("# my clock"));
        // Tall enough already: the size chosen by the user stays.
        let mut doc: DocumentMut = CLOCK.replace("height = 50", "height = 900").parse().unwrap();
        add_element(&mut doc, "text", Path::new(""));
        assert_eq!(doc["height"].as_integer(), Some(900));
    }

    #[test]
    fn element_titles() {
        let _lang = i18n::test_lock();
        i18n::set("en");
        let title = |s: &str| element_title(s.parse::<DocumentMut>().unwrap().as_table());
        assert!(title("type = 'bar'\nvalue = 'cpu'").ends_with(":  CPU usage (%)"));
        assert!(title("type = 'bar'\nsource = 'x * 2'").ends_with(":  x * 2"));
        assert!(title("type = 'text'\ntext = \"a\\nb\"").ends_with(":  a b"));
        assert_eq!(title("type = 'hologram'"), "hologram");
        assert!(title(&format!("type = 'text'\ntext = '{}'", "é".repeat(100))).chars().count() < 60);
    }
}
