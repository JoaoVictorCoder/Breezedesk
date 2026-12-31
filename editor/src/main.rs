//! Breezedesk Editor: edit widgets visually instead of writing TOML by hand.
//!
//! It edits the same `.toml` files Breezedesk reads, keeping their comments and
//! layout (toml_edit). Breezedesk reloads a widget as soon as its file is saved, so
//! with "Auto-save" on, changes show up on the desktop while you drag values.
//!
//! Settings get friendly names, hints and the right control (fields.rs,
//! controls.rs); anything the editor does not know is still shown and edited
//! as a plain value, so advanced users lose nothing.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src/package.rs"]
mod package;

mod controls;
mod fields;
mod i18n;
mod templates;

use controls::Opts;
use eframe::egui::{self, Color32, RichText};
use fields::Ctx;
use i18n::t;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use toml_edit::{value, ArrayOfTables, DocumentMut, Item, Table};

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

/// Opens the website's widget gallery. Returns true if clicked.
fn gallery_button(ui: &mut egui::Ui) -> bool {
    let clicked = ui
        .button(t("Baixar mais widgets...", "Get more widgets..."))
        .on_hover_text(t("Abre a galeria no navegador. Baixe um widget e dê dois cliques no arquivo para instalar.", "Opens the gallery in your browser. Download a widget and double-click the file to install it."))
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
        }
    }

    fn save(&self, dir: &Path) {
        let v = serde_json::json!({
            "language": self.language,
            "technical_names": self.technical,
            "welcomed": self.welcomed,
            "auto_save": self.auto_save,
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
    new_name: String,
    /// Element to open (just added).
    open_element: Option<usize>,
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
            new_name: String::new(),
            open_element: None,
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

    fn select_path(&mut self, path: &Path) {
        if let Some(i) = self.files.iter().position(|f| f.path == path) {
            self.selected = i;
        }
    }

    fn save_all(&mut self) {
        let mut n = 0;
        for f in self.files.iter_mut().filter(|f| f.dirty) {
            match f.save() {
                Ok(()) => n += 1,
                Err(e) => self.status = format!("{} {}: {e}", t("Não foi possível salvar", "Could not save"), f.path.display()),
            }
        }
        if n > 0 {
            self.status = t("Salvo. As mudanças já aparecem na área de trabalho.", "Saved. The changes are already on the desktop.").into();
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
                self.status = format!("{} \"{name}\". {}", t("Widget criado:", "Widget created:"), t("Ele já está na área de trabalho.", "It is already on the desktop."));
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
    let ty = tb.get("type").and_then(|v| v.as_str()).unwrap_or("?");
    let detail = match ty {
        "bar" | "ring" | "graph" => tb.get("value").or_else(|| tb.get("source")).map(|v| {
            let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string().trim().to_string());
            fields::preset_label(fields::DATA, s.trim()).map(str::to_string).unwrap_or(s)
        }),
        _ => ["text", "path"].iter().find_map(|k| tb.get(k).and_then(|v| v.as_str()).map(str::to_string)),
    }
    .unwrap_or_default();
    let detail: String = detail.replace('\n', " ").chars().take(40).collect();
    let name = templates::type_name(ty);
    let name = if name == "?" { ty } else { name };
    if detail.is_empty() { name.to_string() } else { format!("{name}:  {detail}") }
}

/// Element list with move/duplicate/remove buttons. Returns true if changed.
fn edit_elements(ui: &mut egui::Ui, doc: &mut DocumentMut, o: &Opts, open: &mut Option<usize>) -> bool {
    let mut changed = false;
    let mut action: Option<(usize, i32)> = None; // (index, -1 up / +1 down / 0 delete / 2 duplicate)
    if let Some(aot) = doc.get_mut("element").and_then(|i| i.as_array_of_tables_mut()) {
        let n = aot.len();
        for (i, tb) in aot.iter_mut().enumerate() {
            let ty = tb.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let mut header = egui::CollapsingHeader::new(element_title(tb)).id_salt(("el", i));
            if *open == Some(i) {
                header = header.open(Some(true));
            }
            header.show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new(t("Subir", "Up"))).on_hover_text(t("Subir (fica atrás dos seguintes)", "Move up (drawn behind the next ones)")).clicked() {
                        action = Some((i, -1));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new(t("Descer", "Down"))).on_hover_text(t("Descer (fica na frente dos anteriores)", "Move down (drawn over the previous ones)")).clicked() {
                        action = Some((i, 1));
                    }
                    if ui.button(t("Duplicar", "Duplicate")).clicked() {
                        action = Some((i, 2));
                    }
                    if ui.button(t("Excluir", "Delete")).on_hover_text(t("Ctrl+Z desfaz", "Ctrl+Z undoes it")).clicked() {
                        action = Some((i, 0));
                    }
                });
                ui.add_space(4.0);
                let mut known: Vec<&str> = fields::type_keys(&ty).to_vec();
                known.extend_from_slice(fields::COMMON_KEYS);
                changed |= controls::edit_table(ui, tb, Ctx::Element(&ty), &known, o, &format!("element-{i}"));
            });
        }
    }
    if open.is_some() {
        *open = None;
    }
    if let Some((i, op)) = action {
        if let Some(aot) = doc.get_mut("element").and_then(|i| i.as_array_of_tables_mut()) {
            let mut tables: Vec<Table> = aot.iter().cloned().collect();
            match op {
                0 => {
                    tables.remove(i);
                }
                2 => {
                    let mut c = tables[i].clone();
                    if let Some(y) = c.get("y").and_then(|v| v.as_integer()) {
                        c["y"] = value(y + 10);
                    } else if let Some(y) = c.get("y").and_then(|v| v.as_float()) {
                        c["y"] = value(y + 10.0);
                    }
                    tables.insert(i + 1, c);
                    *open = Some(i + 1);
                }
                d => tables.swap(i, (i as i32 + d) as usize),
            }
            aot.clear();
            for tb in tables {
                aot.push(tb);
            }
            changed = true;
        }
    }
    changed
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
    if !doc.contains_key("element") {
        doc["element"] = Item::ArrayOfTables(ArrayOfTables::new());
    }
    let aot = doc.get_mut("element").and_then(|i| i.as_array_of_tables_mut())?;
    aot.push(el);
    Some(aot.len() - 1)
}

// ------------------------------------------------------------------ dialogs

fn card(ui: &mut egui::Ui, title: &str, description: &str) -> egui::Response {
    let frame = egui::Frame::group(ui.style()).inner_margin(10.0).corner_radius(8.0).fill(ui.visuals().faint_bg_color);
    let r = frame
        .show(ui, |ui| {
            ui.set_width(210.0);
            ui.set_min_height(60.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).strong().size(15.0));
                ui.add(egui::Label::new(RichText::new(description).weak()).wrap());
            });
        })
        .response;
    let r = r.interact(egui::Sense::click());
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_stroke(r.rect, 8.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
    }
    r
}

impl Editor {
    fn dialogs(&mut self, ctx: &egui::Context) {
        match self.dialog {
            Dialog::None => {}
            Dialog::Welcome => {
                let r = egui::Modal::new(egui::Id::unique("welcome")).show(ctx, |ui| {
                    ui.set_width(480.0);
                    ui.heading(t("Bem-vindo ao Breezedesk Editor", "Welcome to Breezedesk Editor"));
                    ui.add_space(6.0);
                    ui.label(t("Aqui você cria e muda os widgets da sua área de trabalho, sem escrever código.", "Here you create and change your desktop widgets, without writing code."));
                    ui.add_space(8.0);
                    for (n, pt, en) in [
                        ("1", "Clique em \"+ Novo widget\" e escolha um modelo (relógio, uso do PC, música...).", "Click \"+ New widget\" and pick a template (clock, PC usage, music...)."),
                        ("2", "Mude textos, cores e tamanhos nos campos. Passe o mouse sobre um nome para ver o que ele faz.", "Change texts, colors and sizes in the fields. Hover a name to see what it does."),
                        ("3", "As mudanças aparecem na hora na área de trabalho. Errou? Ctrl+Z desfaz.", "Changes appear on the desktop right away. Made a mistake? Ctrl+Z undoes it."),
                    ] {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(n).strong().size(18.0).color(Color32::from_rgb(90, 200, 250)));
                            ui.add(egui::Label::new(t(pt, en)).wrap());
                        });
                    }
                    ui.add_space(10.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(t(
                                "Usuários avançados: todos os campos do arquivo continuam disponíveis em \"Avançado\", e \"Mais opções\" mostra os nomes técnicos.",
                                "Advanced users: every setting of the file is still under \"Advanced\", and \"More options\" shows the technical names.",
                            ))
                            .small()
                            .weak(),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    let mut go = None;
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new(t("Criar meu primeiro widget", "Create my first widget")).strong())).clicked() {
                            go = Some(true);
                        }
                        if ui.button(t("Só explorar", "Just look around")).clicked() {
                            go = Some(false);
                        }
                    });
                    go
                });
                let close = r.should_close();
                if let Some(go) = r.inner.or(close.then_some(false)) {
                    self.settings.welcomed = true;
                    self.save_settings();
                    self.dialog = if go { Dialog::NewWidget } else { Dialog::None };
                }
            }
            Dialog::NewWidget => {
                let mut pick = None;
                let mut close = false;
                let r = egui::Modal::new(egui::Id::unique("new-widget")).show(ctx, |ui| {
                    ui.heading(t("Novo widget", "New widget"));
                    ui.label(t("Escolha um modelo. Depois você pode mudar tudo.", "Pick a template. You can change everything afterwards."));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(t("Nome:", "Name:"));
                        ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text(t("ex.: Meu relógio", "e.g. My clock")).desired_width(220.0));
                    });
                    ui.add_space(6.0);
                    egui::Grid::new("templates").num_columns(3).spacing([8.0, 8.0]).show(ui, |ui| {
                        for (i, tp) in templates::widget_templates().iter().enumerate() {
                            if card(ui, tp.title, tp.description).clicked() {
                                pick = Some((tp.id, tp.title));
                            }
                            if i % 3 == 2 {
                                ui.end_row();
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(t("Cancelar", "Cancel")).clicked() {
                            close = true;
                        }
                        close |= gallery_button(ui);
                    });
                });
                if let Some((id, title)) = pick {
                    let name = if self.new_name.trim().is_empty() { title.to_string() } else { self.new_name.trim().to_string() };
                    self.new_widget(id, &name);
                    self.new_name.clear();
                    self.dialog = Dialog::None;
                } else if close || r.should_close() {
                    self.dialog = Dialog::None;
                }
            }
            Dialog::AddElement => {
                let mut pick = None;
                let mut close = false;
                let r = egui::Modal::new(egui::Id::unique("add-element")).show(ctx, |ui| {
                    ui.heading(t("Adicionar elemento", "Add element"));
                    ui.label(t("O elemento entra embaixo dos outros; depois é só ajustar.", "The element goes below the others; then just adjust it."));
                    ui.add_space(6.0);
                    egui::Grid::new("cards").num_columns(2).spacing([8.0, 8.0]).show(ui, |ui| {
                        for (i, c) in templates::element_cards().iter().enumerate() {
                            if card(ui, c.title, c.description).clicked() {
                                pick = Some(c.ty);
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                    ui.add_space(6.0);
                    if ui.button(t("Cancelar", "Cancel")).clicked() {
                        close = true;
                    }
                });
                if let Some(ty) = pick {
                    self.dialog = Dialog::None;
                    let dir = self.dir.clone();
                    let mut added = None;
                    if let Some(doc) = self.files.get_mut(self.selected).and_then(|f| f.doc.as_mut()) {
                        added = add_element(doc, ty, &dir);
                    }
                    if let Some(i) = added {
                        self.open_element = Some(i);
                        self.status = format!("{} {}.", t("Adicionado:", "Added:"), templates::type_name(ty));
                        self.changed();
                    }
                } else if close || r.should_close() {
                    self.dialog = Dialog::None;
                }
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Breezedesk Editor");
            ui.separator();
            if ui.add_enabled(!self.undo.is_empty() || self.last_change.is_some(), egui::Button::new(t("Desfazer", "Undo"))).on_hover_text("Ctrl+Z").clicked() {
                self.undo();
            }
            if ui.add_enabled(!self.redo.is_empty(), egui::Button::new(t("Refazer", "Redo"))).on_hover_text("Ctrl+Y").clicked() {
                self.redo();
            }
            ui.separator();
            let dirty = self.files.iter().any(|f| f.dirty);
            if (!self.settings.auto_save || dirty) && ui.add_enabled(dirty, egui::Button::new(t("Salvar", "Save"))).on_hover_text("Ctrl+S").clicked() {
                self.save_all();
            }
            if ui
                .checkbox(&mut self.settings.auto_save, t("Salvar automaticamente", "Auto-save"))
                .on_hover_text(t("Salva enquanto você edita: as mudanças aparecem na área de trabalho na hora.", "Saves while you edit: changes appear on the desktop right away."))
                .changed()
            {
                self.save_settings();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(t("Mais opções", "More options"), |ui| {
                    if ui.button(t("Abrir a pasta dos widgets", "Open the widgets folder")).clicked() {
                        open_external(&self.dir);
                        ui.close();
                    }
                    if ui.button(t("Instalar pacote (.breeze)...", "Install package (.breeze)...")).clicked() {
                        ui.close();
                        self.install_package();
                    }
                    if gallery_button(ui) {
                        ui.close();
                    }
                    ui.separator();
                    if ui
                        .checkbox(&mut self.settings.technical, t("Mostrar nomes técnicos", "Show technical names"))
                        .on_hover_text(t("Mostra os nomes usados no arquivo .toml (ex.: update_ms).", "Shows the names used in the .toml file (e.g. update_ms)."))
                        .changed()
                    {
                        self.save_settings();
                    }
                    ui.menu_button(t("Idioma", "Language"), |ui| {
                        for (code, label) in [("auto", t("Automático (do sistema)", "Automatic (system)")), ("pt", "Português"), ("en", "English")] {
                            if ui.selectable_label(self.settings.language == code, label).clicked() {
                                self.settings.language = code.into();
                                i18n::set(code);
                                self.save_settings();
                                ui.close();
                            }
                        }
                    });
                    if ui.button(t("Mostrar a introdução", "Show the introduction")).clicked() {
                        self.dialog = Dialog::Welcome;
                        ui.close();
                    }
                });
            });
        });
        #[cfg(not(windows))]
        self.control_bar(ui);
    }

    fn widget_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        if ui.add_sized([ui.available_width(), 32.0], egui::Button::new(RichText::new(t("+ Novo widget", "+ New widget")).strong())).clicked() {
            self.dialog = Dialog::NewWidget;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(t("Meus widgets", "My widgets")).strong());
        ui.label(RichText::new(t("A caixinha liga e desliga o widget.", "The checkbox turns a widget on and off.")).small().weak());
        ui.separator();
        let mut toggled = None;
        egui::ScrollArea::vertical().max_height((ui.available_height() - 110.0).max(80.0)).show(ui, |ui| {
            for (i, f) in self.files.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut on = f.enabled();
                    let tip = if on { t("Ligado: clique para desligar", "On: click to turn off") } else { t("Desligado: clique para ligar", "Off: click to turn on") };
                    if f.doc.is_some() && ui.checkbox(&mut on, "").on_hover_text(tip).changed() {
                        toggled = Some((i, on));
                    }
                    let label = format!("{}{}", f.name(), if f.dirty { " •" } else { "" });
                    let text = if f.error.is_some() {
                        RichText::new(format!("{label} ({})", t("erro", "error"))).color(Color32::LIGHT_RED)
                    } else if !f.enabled() {
                        RichText::new(label).weak()
                    } else {
                        RichText::new(label)
                    };
                    if ui.selectable_label(i == self.selected, text).clicked() {
                        self.selected = i;
                        self.status_undo = false;
                    }
                });
            }
        });
        if let Some((i, on)) = toggled {
            self.selected = i;
            if let Some(doc) = self.files[i].doc.as_mut() {
                doc["enabled"] = value(on);
            }
            self.changed();
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let any = !self.files.is_empty();
            if ui
                .add_enabled(any, egui::Button::new(t("Excluir widget", "Delete widget")))
                .on_hover_text(t("Dá para desfazer com Ctrl+Z. Uma cópia fica na pasta .deleted.", "Ctrl+Z undoes it. A copy is kept in the .deleted folder."))
                .clicked()
            {
                self.delete_selected();
            }
            if ui
                .add_enabled(any, egui::Button::new(t("Exportar como pacote...", "Export as package...")))
                .on_hover_text(t("Cria um arquivo .breeze para compartilhar este widget.", "Creates a .breeze file to share this widget."))
                .clicked()
            {
                self.export_package();
            }
            if ui.add_enabled(any, egui::Button::new(t("Duplicar widget", "Duplicate widget"))).clicked() {
                self.duplicate_selected();
            }
        });
    }

    fn widget_page(&mut self, ui: &mut egui::Ui) {
        let dir = self.dir.clone();
        let o = Opts { technical: self.settings.technical, dir: &dir };
        let mut open_add = false;
        let mut open = self.open_element.take();
        let Some(file) = self.files.get_mut(self.selected) else {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.heading(t("Você ainda não tem widgets", "You don't have widgets yet"));
                ui.label(t("Crie o primeiro a partir de um modelo: leva só um clique.", "Create the first one from a template: it takes one click."));
                ui.add_space(10.0);
                if ui.add(egui::Button::new(RichText::new(t("+ Novo widget", "+ New widget")).size(18.0)).min_size(egui::vec2(200.0, 40.0))).clicked() {
                    self.dialog = Dialog::NewWidget;
                }
                ui.add_space(6.0);
                gallery_button(ui);
            });
            return;
        };
        ui.horizontal(|ui| {
            ui.heading(file.name());
            if ui
                .small_button(t("Abrir no editor de texto", "Open in a text editor"))
                .on_hover_text(t("Para usuários avançados: edite o arquivo .toml diretamente.", "For advanced users: edit the .toml file directly."))
                .clicked()
            {
                open_external(&file.path);
            }
        });
        ui.label(RichText::new(file.path.display().to_string()).small().weak());
        if let Some(e) = &file.error {
            ui.add_space(6.0);
            ui.colored_label(Color32::LIGHT_RED, format!("{}\n{e}", t("Este arquivo tem um erro. Corrija no editor de texto ou use Desfazer:", "This file has an error. Fix it in a text editor or use Undo:")));
            return;
        }
        let Some(doc) = file.doc.as_mut() else { return };
        let mut changed = false;
        let big = |s: &str| RichText::new(s.to_string()).strong().size(16.0);
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::CollapsingHeader::new(big(t("Widget", "Widget"))).default_open(true).show(ui, |ui| {
                changed |= controls::edit_table(ui, doc.as_table_mut(), Ctx::Widget, fields::WIDGET_KEYS, &o, "widget");
            });
            egui::CollapsingHeader::new(big(t("Fundo", "Background"))).default_open(true).show(ui, |ui| {
                let inline = doc.get("background").and_then(|i| i.as_inline_table()).cloned();
                let mut has = doc.get("background").is_some_and(|i| i.is_table()) || inline.is_some();
                if ui
                    .checkbox(&mut has, t("Mostrar um fundo", "Show a background"))
                    .on_hover_text(t("Sem fundo, só os elementos aparecem.", "Without a background, only the elements are shown."))
                    .changed()
                {
                    if has {
                        let mut tb = Table::new();
                        tb["color"] = value("#0E0F14B0");
                        tb["radius"] = value(12i64);
                        doc["background"] = Item::Table(tb);
                    } else {
                        doc.remove("background");
                    }
                    changed = true;
                }
                if let Some(bg) = doc.get_mut("background").and_then(|i| i.as_table_mut()) {
                    changed |= controls::edit_table(ui, bg, Ctx::Background, fields::BACKGROUND_KEYS, &o, "background");
                } else if let Some(inline) = inline.filter(|_| has) {
                    // `background = { ... }`: edited as a table, written back inline,
                    // and the file is left as it is until something changes.
                    let mut tb = inline.into_table();
                    if controls::edit_table(ui, &mut tb, Ctx::Background, fields::BACKGROUND_KEYS, &o, "background") {
                        doc["background"] = Item::Value(toml_edit::Value::InlineTable(tb.into_inline_table()));
                        changed = true;
                    }
                }
            });
            egui::CollapsingHeader::new(big(t("Elementos", "Elements"))).default_open(true).show(ui, |ui| {
                ui.label(RichText::new(t("O que aparece dentro do widget. Clique em um para mudar.", "What is shown inside the widget. Click one to change it.")).small().weak());
                changed |= edit_elements(ui, doc, &o, &mut open);
                ui.add_space(4.0);
                if ui.add(egui::Button::new(RichText::new(t("+ Adicionar elemento", "+ Add element")).strong()).min_size(egui::vec2(180.0, 28.0))).clicked() {
                    open_add = true;
                }
            });
            egui::CollapsingHeader::new(big(t("Variáveis", "Variables"))).show(ui, |ui| {
                ui.label(RichText::new(t("Valores que você reaproveita: crie \"cor\" e use {cor} em qualquer campo.", "Values you reuse: create \"accent\" and use {accent} in any field.")).small().weak());
                if let Some(vars) = doc.get_mut("variables").and_then(|i| i.as_table_mut()) {
                    changed |= controls::edit_plain_table(ui, vars, "variables");
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_var).hint_text(t("nome da variável", "variable name")).desired_width(160.0));
                    let name = self.new_var.trim().to_string();
                    let exists = doc.get("variables").and_then(|i| i.as_table()).is_some_and(|v| v.contains_key(&name));
                    if ui.add_enabled(!name.is_empty() && !exists, egui::Button::new(t("+ Adicionar", "+ Add"))).clicked() {
                        if !doc.contains_key("variables") {
                            doc["variables"] = Item::Table(Table::new());
                        }
                        if let Some(vars) = doc.get_mut("variables").and_then(|i| i.as_table_mut()) {
                            vars[&name] = value("");
                        }
                        self.new_var.clear();
                        changed = true;
                    }
                });
            });
            egui::CollapsingHeader::new(big(t("Dados da internet", "Internet data"))).show(ui, |ui| {
                ui.label(
                    RichText::new(t("Baixa dados de um site (API JSON ou notícias RSS). Use {nome.campo} nos textos.", "Downloads data from a website (JSON API or RSS news). Use {name.field} in texts."))
                        .small()
                        .weak(),
                );
                let mut remove = None;
                if let Some(aot) = doc.get_mut("web").and_then(|i| i.as_array_of_tables_mut()) {
                    for (i, tb) in aot.iter_mut().enumerate() {
                        ui.push_id(("web", i), |ui| {
                            changed |= controls::edit_table(ui, tb, Ctx::Web, fields::WEB_KEYS, &o, &format!("web-{i}"));
                            if ui.small_button(t("Remover esta fonte", "Remove this source")).clicked() {
                                remove = Some(i);
                            }
                        });
                        ui.separator();
                    }
                    if let Some(i) = remove {
                        aot.remove(i);
                        changed = true;
                    }
                }
                if ui.button(t("+ Adicionar fonte de dados", "+ Add data source")).clicked() {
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
            });
            ui.add_space(30.0);
        });
        if changed {
            file.dirty = true;
            self.last_edited = Some(file.path.clone());
            self.last_change = Some(Instant::now());
            self.status_undo = false;
        }
        if open_add {
            self.dialog = Dialog::AddElement;
        }
        // A duplicated element asks to be opened on the next frame.
        if self.open_element.is_none() {
            self.open_element = open;
        }
    }
}

impl eframe::App for Editor {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.check_disk();
        let typing = ctx.egui_wants_keyboard_input();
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
        if !typing && self.dialog == Dialog::None {
            if undo {
                self.undo();
            } else if redo {
                self.redo();
            }
        }
        if self.last_change.is_some_and(|t| t.elapsed() > Duration::from_millis(400)) {
            self.last_change = None;
            self.commit_undo();
            if self.settings.auto_save {
                self.save_all();
            }
        }
        ctx.request_repaint_after(Duration::from_millis(300));

        egui::Panel::top("toolbar").show(root, |ui| self.toolbar(ui));
        egui::Panel::bottom("status").show(root, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                if self.status_undo && ui.small_button(t("Desfazer", "Undo")).clicked() {
                    self.undo();
                }
            });
        });
        egui::Panel::left("files").resizable(true).default_size(230.0).show(root, |ui| self.widget_list(ui));
        egui::CentralPanel::default().show(root, |ui| self.widget_page(ui));
        self.dialogs(&ctx);
    }
}

#[cfg(not(windows))]
impl Editor {
    /// Second toolbar row: the switches of the tray menu.
    fn control_bar(&mut self, ui: &mut egui::Ui) {
        let ctrl = self.control.get_or_insert_with(|| control::Status::watch(ui.ctx().clone())).clone();
        ui.horizontal(|ui| {
            let Some(st) = ctrl.get() else {
                ui.label(RichText::new(t("O Breezedesk não está rodando.", "Breezedesk is not running.")).weak());
                if ui.button(t("Iniciar o Breezedesk", "Start Breezedesk")).clicked() {
                    control::start(&self.dir);
                }
                return;
            };
            let flag = |k: &str| st[k].as_bool().unwrap_or(false);
            let version = st["version"].as_str().unwrap_or("");
            ui.label(RichText::new(format!("Breezedesk {version} ({})", st["backend"].as_str().unwrap_or(""))).weak());
            ui.separator();
            if ui.button(if flag("hidden") { t("Mostrar widgets", "Show widgets") } else { t("Esconder widgets", "Hide widgets") }).clicked() {
                ctrl.run("toggle");
            }
            let toggle = |ui: &mut egui::Ui, key: &str, label: &str, cmd: &str| {
                let mut on = flag(key);
                if ui.checkbox(&mut on, label).changed() {
                    ctrl.run(cmd);
                }
            };
            toggle(ui, "locked", t("Travar posições", "Lock positions"), "lock");
            toggle(ui, "autostart", t("Iniciar com o sistema", "Start on login"), "autostart");
            toggle(ui, "auto_update", t("Atualizações automáticas", "Automatic updates"), "auto-update");
            ui.separator();
            match st["update"].as_str() {
                Some(v) => {
                    if ui.button(format!("{} {v}", t("Atualizar para", "Update to"))).clicked() {
                        ctrl.run("update");
                    }
                }
                None => {
                    if ui.button(t("Procurar atualizações", "Check for updates")).clicked() {
                        ctrl.run("check-update");
                    }
                }
            }
            if ui.button(t("Abrir log", "Open log")).clicked() {
                ctrl.run("log");
            }
            if ui.button(t("Fechar o Breezedesk", "Quit Breezedesk")).clicked() {
                ctrl.run("quit");
            }
        });
    }
}

fn main() -> eframe::Result<()> {
    let dir = default_dir();
    let _ = std::fs::create_dir_all(&dir);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 760.0]).with_min_inner_size([760.0, 480.0]).with_title("Breezedesk Editor"),
        ..Default::default()
    };
    eframe::run_native(
        "Breezedesk Editor",
        options,
        Box::new(move |cc| {
            add_symbol_fonts(&cc.egui_ctx);
            Ok(Box::new(Editor::new(dir)))
        }),
    )
}

/// Widgets often use symbols (♪ ⏯ ☀ ↓ ↑...) that egui's built-in font lacks:
/// borrow them from the system's fonts, so texts look the same as on the desktop.
fn add_symbol_fonts(ctx: &egui::Context) {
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
    let mut fonts = egui::FontDefinitions::default();
    let mut added = false;
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let name = format!("system:{path}");
            fonts.font_data.insert(name.clone(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(name.clone());
            }
            added = true;
        }
    }
    if added {
        ctx.set_fonts(fonts);
    }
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
            Settings { language: "en".into(), technical: false, welcomed: true, auto_save: true }.save(&d);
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
        let s = Settings { language: "pt".into(), technical: true, welcomed: true, auto_save: false };
        s.save(&d.0);
        let s = Settings::load(&d.0);
        assert!(s.language == "pt" && s.technical && s.welcomed && !s.auto_save);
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
