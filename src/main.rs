#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Elsewhere (macOS...) only `--preview` exists, so the interactive parts are unused there.
#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

#[cfg(windows)]
mod tray;
mod update;
#[cfg(windows)]
mod win;
#[cfg(target_os = "linux")]
mod linux;

// Imported here so the window code can call them `crate::config` and so on.
#[allow(unused_imports)]
use breezedesk_engine::{actions, audio, config, desk, expr, input, locale, log, media, metrics, package, render, snap, sysfont, web, widget};
use std::path::{Path, PathBuf};

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Command line: `breezedesk [widgets-folder] [--preview] [--install-package file.breeze]`.
/// A `.breeze` file given alone (double-click, drag onto the exe) is installed.
struct Args {
    dir: Option<PathBuf>,
    preview: bool,
    package: Option<PathBuf>,
    /// Linux: a command for the running instance (`--toggle`, `--reload`...).
    command: Option<String>,
}

const HELP: &str = "Breezedesk: lightweight desktop widgets.

Usage: breezedesk [widgets-folder] [options]

  --preview                 render each widget to preview-<name>.png and exit
  --install-package FILE    install a .breeze widget package
  --version                 print the version

Linux, to control the running Breezedesk (also handy as keyboard shortcuts):
  --show  --hide  --toggle  --toggle-widget NAME  --reload  --lock
  --editor  --gallery  --folder  --check-update  --status  --quit
";

fn parse_args(mut it: impl Iterator<Item = String>) -> Args {
    let mut a = Args { dir: None, preview: false, package: None, command: None };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--preview" => a.preview = true,
            "--install-package" => a.package = it.next().map(PathBuf::from),
            "--help" | "-h" => {
                print!("{HELP}");
                std::process::exit(0);
            }
            "--version" | "-V" => {
                println!("breezedesk {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--toggle-widget" => a.command = it.next().map(|w| format!("toggle:{w}")),
            "--show" | "--hide" | "--toggle" | "--reload" | "--lock" | "--editor" | "--gallery" | "--folder" | "--examples"
            | "--log" | "--autostart" | "--auto-update" | "--check-update" | "--update" | "--status" | "--quit" | "--exit" => {
                a.command = Some(arg.trim_start_matches('-').to_string());
            }
            _ if arg.starts_with("--") => {}
            _ if package::is_package(Path::new(&arg)) => {
                a.package = Some(PathBuf::from(arg));
            }
            _ => a.dir = Some(PathBuf::from(arg)),
        }
    }
    a
}

/// Widgets folder:
/// 1. the folder given on the command line;
/// 2. `widgets\` next to the executable, if it exists (portable copy, zip);
/// 3. `%APPDATA%\Breezedesk\widgets` (installed copy; survives updates), or
///    `~/.config/breezedesk/widgets` on Linux.
fn widgets_dir(arg: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = arg {
        return dir;
    }
    let portable = exe_dir().join("widgets");
    if portable.exists() {
        return portable;
    }
    #[cfg(target_os = "linux")]
    let dir = linux::sys::config_home().join("breezedesk").join("widgets");
    #[cfg(not(target_os = "linux"))]
    let dir = {
        let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) else { return portable };
        let dir = appdata.join("Breezedesk").join("widgets");
        // The project used to be called Plume: bring its widgets and settings over.
        let old = appdata.join("Plume");
        if !dir.exists() && old.join("widgets").exists() && !appdata.join("Breezedesk").exists() {
            let _ = std::fs::rename(&old, appdata.join("Breezedesk"));
        }
        dir
    };
    if !dir.exists() {
        // First run: write the examples.
        install_examples(&dir);
    }
    dir
}

/// Writes the example widgets that are missing (never overwrites). Returns how many.
pub fn install_examples(dir: &Path) -> usize {
    let mut n = 0;
    for (name, bytes) in config::EXAMPLES {
        let path = dir.join(name);
        if path.exists() {
            continue;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::write(&path, bytes).is_ok() {
            n += 1;
        }
    }
    n
}

/// `breezedesk --preview [folder]` renders each widget to a PNG (works on any OS).
fn preview(dir: &Path) {
    let (mut cfgs, errors) = config::load_dir(dir);
    // Previews neither show nor change what the widgets saved.
    cfgs.iter_mut().for_each(|c| c.data_name = None);
    for e in errors {
        eprintln!("error: {e}");
    }
    let mut m = metrics::Metrics::new();
    let web = web::Web::default();
    let mut widgets: Vec<widget::Widget> = cfgs
        .into_iter()
        .map(|c| {
            let (w, errors) = widget::Widget::new(c, &m);
            errors.iter().for_each(|e| eprintln!("error: {e}"));
            w
        })
        .collect();
    for w in &mut widgets {
        for job in w.web_jobs(&m, &web) {
            web.fetch_now(&job);
        }
    }
    let secs: u32 = std::env::var("BREEZEDESK_PREVIEW_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(5);
    m.refresh();
    for _ in 0..secs {
        std::thread::sleep(std::time::Duration::from_millis(950));
        m.refresh();
        for w in &mut widgets {
            w.update(&m, &web);
        }
    }
    let (mut fonts, mut images) = (render::Fonts::default(), render::Images::default());
    for mut w in widgets {
        let scale: f32 = std::env::var("BREEZEDESK_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0) * w.cfg.scale;
        let (pw, ph) = ((w.cfg.width as f32 * scale).round() as u32, (w.cfg.height as f32 * scale).round() as u32);
        let Some(mut pm) = tiny_skia::Pixmap::new(pw.max(1), ph.max(1)) else { continue };
        render::render(&mut w, &mut pm, &m, &web, &mut fonts, &mut images, scale, render::Layer::All);
        let out = format!("preview-{}.png", w.cfg.name);
        pm.save_png(&out).expect("failed to save png");
        println!("{out}");
    }
}

/// Installs a `.breeze` package after asking. Returns true if Breezedesk should
/// start afterwards (it was not running yet).
fn install_package(file: &Path, dir: &Path) -> bool {
    let pkg = match package::Package::open(file) {
        Ok(p) => p,
        Err(e) => {
            message(&format!("Could not open {}:\n\n{e}", file.display()), false);
            return false;
        }
    };
    let names = pkg.widgets().join(", ");
    let conflicts = pkg.conflicts(dir);
    let n = pkg.files.len();
    let mut text = format!("Install these widgets?\n\n{names}\n\n{n} file{} will go to {}", if n == 1 { "" } else { "s" }, dir.display());
    if !conflicts.is_empty() {
        text.push_str(&format!("\n\nThese files will be replaced:\n{}", conflicts.join("\n")));
    }
    text.push_str("\n\nWidgets can open programs and websites when you click them, and run Lua scripts (without file access). Only install packages you trust.");
    if !message(&text, true) {
        return false;
    }
    match pkg.install(dir) {
        Ok(_) => !breezedesk_running(),
        Err(e) => {
            message(&format!("Installation failed:\n\n{e}"), false);
            false
        }
    }
}

/// Shows a message; with `ask`, Yes/No (returns true for Yes).
#[cfg(windows)]
fn message(text: &str, ask: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (t, c) = (w(text), w("Breezedesk"));
    let flags = if ask { MB_YESNO | MB_ICONQUESTION } else { MB_OK | MB_ICONWARNING };
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), flags) == IDYES }
}

/// Linux: a dialog through zenity or kdialog when there is one, else the terminal.
#[cfg(not(windows))]
fn message(text: &str, ask: bool) -> bool {
    use std::process::Command;
    let tools: [(&str, Vec<&str>); 2] = [
        ("zenity", if ask { vec!["--question", "--no-wrap", "--title=Breezedesk", "--text"] } else { vec!["--warning", "--no-wrap", "--title=Breezedesk", "--text"] }),
        ("kdialog", if ask { vec!["--title", "Breezedesk", "--yesno"] } else { vec!["--title", "Breezedesk", "--sorry"] }),
    ];
    let graphical = std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
    if graphical {
        for (tool, args) in tools {
            if let Ok(st) = Command::new(tool).args(&args).arg(text).status() {
                return st.success();
            }
        }
    }
    eprintln!("{text}");
    if !ask {
        return false;
    }
    eprint!("[y/N] ");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).is_ok() && line.trim().eq_ignore_ascii_case("y")
}

/// True if Breezedesk is already running (it will reload the widgets by itself).
#[cfg(windows)]
fn breezedesk_running() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (class, title) = (w("BreezedeskWidget"), w("BreezedeskTray"));
    !unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) }.is_null()
}

#[cfg(target_os = "linux")]
fn breezedesk_running() -> bool {
    linux::running()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn breezedesk_running() -> bool {
    true
}

fn main() {
    let a = parse_args(std::env::args().skip(1));
    #[cfg(target_os = "linux")]
    if let Some(cmd) = &a.command {
        match linux::command(cmd) {
            Ok(answer) => {
                println!("{answer}");
                return;
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    let dir = widgets_dir(a.dir);
    if a.preview {
        preview(&dir);
        return;
    }
    if let Some(file) = a.package {
        if !install_package(&file, &dir) {
            return;
        }
    }
    #[cfg(windows)]
    win::run(dir);
    #[cfg(target_os = "linux")]
    linux::run(dir);
    #[cfg(not(any(windows, target_os = "linux")))]
    eprintln!("Widgets only run on Windows and Linux. Use --preview to render PNGs.");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Args {
        parse_args(s.split_whitespace().map(str::to_string))
    }

    #[test]
    fn command_line() {
        let a = args("");
        assert!(a.dir.is_none() && a.package.is_none() && a.command.is_none() && !a.preview);
        let a = args("my-widgets --preview");
        assert!(a.preview && a.dir == Some("my-widgets".into()));
        // A package given alone is installed, not taken for the widgets folder.
        assert_eq!(args("x.breeze").package, Some("x.breeze".into()));
        assert_eq!(args("--install-package y.zip").package, Some("y.zip".into()));
        assert!(args("--unknown").dir.is_none());
        assert_eq!(args("--toggle-widget clock").command.as_deref(), Some("toggle:clock"));
    }

    /// Every command in the help text is understood here and by the running app.
    #[cfg(target_os = "linux")]
    #[test]
    fn help_lists_real_commands() {
        let text = HELP.split("Linux, to control").nth(1).unwrap();
        let flags: Vec<&str> = text.split_whitespace().filter(|w| w.starts_with("--")).collect();
        assert!(flags.contains(&"--gallery") && flags.len() > 8, "{flags:?}");
        for f in flags {
            let cmd = args(&format!("{f} clock")).command.unwrap_or_else(|| panic!("{f} is not accepted"));
            assert!(linux::understands(&cmd), "{cmd}");
        }
    }

    #[test]
    fn examples_are_never_overwritten() {
        let d = std::env::temp_dir().join(format!("breezedesk-examples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(install_examples(&d), config::EXAMPLES.len());
        std::fs::write(d.join("clock.toml"), "mine").unwrap();
        std::fs::remove_file(d.join("todo.lua")).unwrap();
        assert_eq!(install_examples(&d), 1);
        assert_eq!(std::fs::read_to_string(d.join("clock.toml")).unwrap(), "mine");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
