//! Linux desktop integration: settings, autostart, notifications, opening
//! files/programs and media/volume keys.

use crate::actions::MediaKey;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// `$XDG_CONFIG_HOME` (usually ~/.config).
pub fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".config"))
}

/// `$XDG_DATA_HOME` (usually ~/.local/share).
pub fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/share"))
}

/// Where install.sh puts the program.
pub fn install_dir() -> PathBuf {
    data_home().join("breezedesk")
}

/// True when running from the folder install.sh installs to (it can update itself).
pub fn is_installed() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let dir = install_dir();
    exe.starts_with(&dir) || std::fs::canonicalize(&dir).is_ok_and(|d| exe.starts_with(d))
}

// ---------------------------------------------------------------- settings

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Settings {
    #[serde(default = "yes")]
    pub auto_update: bool,
    #[serde(default)]
    pub lock_positions: bool,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Settings { auto_update: true, lock_positions: false }
    }
}

fn settings_path() -> PathBuf {
    config_home().join("breezedesk").join("settings.toml")
}

pub fn settings() -> Settings {
    std::fs::read_to_string(settings_path()).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    let p = settings_path();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, format!("# Breezedesk settings\n{}", toml::to_string(s).unwrap_or_default()));
}

// ---------------------------------------------------------------- autostart

fn autostart_file() -> PathBuf {
    config_home().join("autostart").join("breezedesk.desktop")
}

pub fn autostart_enabled() -> bool {
    std::fs::read_to_string(autostart_file()).is_ok_and(|s| !s.lines().any(|l| l.trim() == "Hidden=true"))
}

/// The command that starts this program (the launcher in ~/.local/bin when installed).
fn exec_command() -> String {
    let link = home().join(".local/bin/breezedesk");
    let exe = if is_installed() && link.exists() { link } else { std::env::current_exe().unwrap_or(link) };
    let s = exe.to_string_lossy();
    if s.contains([' ', '"', '\\']) { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")) } else { s.into_owned() }
}

pub fn set_autostart(on: bool) {
    let f = autostart_file();
    if !on {
        let _ = std::fs::remove_file(f);
        return;
    }
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let body = format!(
        "[Desktop Entry]\nType=Application\nName=Breezedesk\nComment=Desktop widgets\nExec={}\nIcon=breezedesk\nTerminal=false\nX-GNOME-Autostart-enabled=true\nX-KDE-autostart-after=panel\n",
        exec_command()
    );
    let _ = std::fs::write(f, body);
}

// ------------------------------------------------------------ notifications

/// Desktop notification (org.freedesktop.Notifications), sent in the background.
pub fn notify(title: &str, text: &str, warning: bool) {
    crate::log::log(format!("{title}: {text}"));
    let (title, text) = (title.to_string(), text.to_string());
    std::thread::spawn(move || {
        let send = || -> zbus::Result<()> {
            use std::collections::HashMap;
            use zbus::zvariant::Value;
            let conn = zbus::blocking::Connection::session()?;
            let mut hints: HashMap<&str, Value> = HashMap::new();
            hints.insert("urgency", Value::U8(if warning { 2 } else { 1 }));
            hints.insert("desktop-entry", Value::from("breezedesk"));
            conn.call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &("Breezedesk", 0u32, "breezedesk", title.as_str(), text.as_str(), Vec::<&str>::new(), hints, -1i32),
            )?;
            Ok(())
        };
        if let Err(e) = send() {
            crate::log::log(format!("notification: {e}"));
        }
    });
}

// ------------------------------------------------------------ opening things

/// Starts a program without waiting for it (and without leaving zombies).
pub fn spawn(program: &str, args: &[String]) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Detach: a short-lived child that starts the program and exits.
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
            true
        }
        Err(e) => {
            crate::log::log(format!("could not start {program:?}: {e}"));
            false
        }
    }
}

fn in_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let p = PathBuf::from(name);
        return is_executable(&p).then_some(p);
    }
    std::env::var_os("PATH")?.to_str()?.split(':').map(|d| Path::new(d).join(name)).find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Windows programs used by widgets written on Windows, and their Linux counterparts.
fn windows_alias(target: &str) -> Option<Vec<&'static str>> {
    let t = target.to_lowercase();
    let t = t.rsplit(['\\', '/']).next().unwrap_or(&t).trim_end_matches(".exe").to_string();
    Some(match t.as_str() {
        "explorer" => vec!["xdg-open:~"],
        "notepad" => vec!["gnome-text-editor", "kate", "kwrite", "cosmic-edit", "gedit", "mousepad", "xed", "pluma"],
        "calc" => vec!["gnome-calculator", "kcalc", "kalk", "qalculate-gtk", "galculator", "mate-calc"],
        "cmd" | "powershell" | "wt" => vec!["x-terminal-emulator", "kgx", "gnome-terminal", "konsole", "cosmic-term", "kitty", "alacritty", "foot", "xterm"],
        "taskmgr" => vec!["gnome-system-monitor", "plasma-systemmonitor", "resources", "cosmic-system-monitor", "htop"],
        "control" => vec!["gnome-control-center", "systemsettings", "cosmic-settings"],
        "mspaint" => vec!["pinta", "kolourpaint", "drawing", "gimp"],
        _ => return None,
    })
}

/// Splits a command line on spaces, keeping "quoted parts" together.
fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut any) = (Vec::new(), String::new(), None, false);
    for c in s.chars() {
        match (c, quote) {
            ('"' | '\'', None) => {
                quote = Some(c);
                any = true;
            }
            (c, Some(q)) if c == q => quote = None,
            (c, None) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            _ => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Opens a URL, file or folder with its default application, or starts a program.
pub fn open(target: &str, args: Option<&str>) {
    let args: Vec<String> = args.map(split_args).unwrap_or_default();
    if let Some(list) = windows_alias(target) {
        for p in list {
            if let Some(dir) = p.strip_prefix("xdg-open:") {
                let d = if dir == "~" { home() } else { PathBuf::from(dir) };
                spawn("xdg-open", &[d.to_string_lossy().into_owned()]);
                return;
            }
            if in_path(p).is_some() {
                spawn(p, &args);
                return;
            }
        }
    }
    let path = Path::new(target);
    let document = target.contains("://") || (path.exists() && !is_executable(path)) || target.starts_with("mailto:");
    if document && args.is_empty() {
        spawn("xdg-open", &[target.to_string()]);
        return;
    }
    if let Some(exe) = in_path(target) {
        spawn(&exe.to_string_lossy(), &args);
        return;
    }
    // "program --arg" written without quotes.
    let mut parts = split_args(target);
    if parts.len() > 1 {
        if let Some(exe) = in_path(&parts[0]) {
            parts.remove(0);
            parts.extend(args);
            spawn(&exe.to_string_lossy(), &parts);
            return;
        }
    }
    spawn("xdg-open", &[target.to_string()]);
}

// --------------------------------------------------------------- media keys

fn first_ok(cmds: &[&[&str]]) {
    for c in cmds {
        if in_path(c[0]).is_some() {
            let args: Vec<String> = c[1..].iter().map(|s| s.to_string()).collect();
            spawn(c[0], &args);
            return;
        }
    }
    crate::log::log("volume: neither wpctl, pactl nor amixer was found");
}

pub fn media_key(key: MediaKey) {
    match key {
        MediaKey::PlayPause => crate::media::player_command("PlayPause"),
        MediaKey::Next => crate::media::player_command("Next"),
        MediaKey::Prev => crate::media::player_command("Previous"),
        MediaKey::Stop => crate::media::player_command("Stop"),
        MediaKey::VolumeUp => first_ok(&[
            &["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+"],
            &["pactl", "set-sink-volume", "@DEFAULT_SINK@", "+5%"],
            &["amixer", "-q", "sset", "Master", "5%+"],
        ]),
        MediaKey::VolumeDown => first_ok(&[
            &["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"],
            &["pactl", "set-sink-volume", "@DEFAULT_SINK@", "-5%"],
            &["amixer", "-q", "sset", "Master", "5%-"],
        ]),
        MediaKey::Mute => first_ok(&[
            &["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"],
            &["pactl", "set-sink-mute", "@DEFAULT_SINK@", "toggle"],
            &["amixer", "-q", "sset", "Master", "toggle"],
        ]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_and_aliases() {
        assert_eq!(split_args(r#"--a "b c" 'd' """#), ["--a", "b c", "d", ""]);
        assert!(windows_alias("C:\\Windows\\notepad.exe").is_some());
        assert!(windows_alias("calc.exe").is_some());
        assert!(windows_alias("firefox").is_none());
    }

    #[test]
    fn settings_files() {
        let s: Settings = toml::from_str("lock_positions = true").unwrap(); // from an older version
        assert!(s.auto_update && s.lock_positions);
        let s: Settings = toml::from_str(&toml::to_string(&Settings { auto_update: false, lock_positions: false }).unwrap()).unwrap();
        assert!(!s.auto_update && !s.lock_positions);
    }

    #[test]
    fn programs() {
        assert!(in_path("sh").is_some() && in_path("/bin/sh").is_some());
        assert!(in_path("no-such-program").is_none() && in_path("/bin").is_none());
        assert_eq!(split_args("  a   b "), ["a", "b"]);
        assert!(split_args("").is_empty());
        assert_eq!(split_args("--x='a b'c"), ["--x=a bc"]);
    }
}
