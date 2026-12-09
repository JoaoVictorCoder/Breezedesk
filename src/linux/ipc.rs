//! Control socket (`$XDG_RUNTIME_DIR/breezedesk.sock`): keeps a single
//! instance running and lets `breezedesk --toggle`, `--reload`, the editor...
//! talk to it. One command per connection, one line of answer.

use super::{Cmd, Remote};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("breezedesk-{}", unsafe { libc::getuid() })));
    let name = match std::env::var("WAYLAND_DISPLAY").or_else(|_| std::env::var("DISPLAY")) {
        // One instance per graphical session.
        Ok(d) if !d.is_empty() => format!("breezedesk-{}.sock", d.replace(['/', ':'], "_")),
        _ => "breezedesk.sock".to_string(),
    };
    dir.join(name)
}

/// Sends a command to the running instance and returns its answer.
pub fn send(cmd: &str) -> Result<String, String> {
    let mut s = UnixStream::connect(socket_path()).map_err(|e| format!("Breezedesk is not running ({e})"))?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    writeln!(s, "{cmd}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    let line = line.trim_end().to_string();
    match line.strip_prefix("error: ") {
        Some(e) => Err(e.to_string()),
        None => Ok(line),
    }
}

pub fn cleanup() {
    let _ = std::fs::remove_file(socket_path());
}

pub const COMMANDS: &str = "show, hide, toggle, toggle:<widget>, reload, lock, editor, folder, examples, log, autostart, auto-update, check-update, update, status, quit";

fn parse(line: &str) -> Option<Cmd> {
    let (name, arg) = line.split_once(':').map_or((line, ""), |(a, b)| (a, b));
    Some(match (name, arg) {
        ("show", _) => Cmd::Show,
        ("hide", _) => Cmd::Hide,
        ("toggle", "") => Cmd::Toggle,
        ("toggle", w) => Cmd::ToggleWidget(w.to_string()),
        ("reload", _) => Cmd::Reload,
        ("lock", _) => Cmd::Lock,
        ("editor", _) => Cmd::Editor,
        ("folder", _) => Cmd::OpenFolder,
        ("examples", _) => Cmd::Examples,
        ("log", _) => Cmd::OpenLog,
        ("autostart", _) => Cmd::Autostart,
        ("auto-update", _) => Cmd::AutoUpdate,
        ("check-update", _) => Cmd::CheckUpdate,
        ("update", _) => Cmd::Update,
        ("quit" | "exit", _) => Cmd::Quit,
        _ => return None,
    })
}

fn serve(stream: UnixStream, remote: &Remote) {
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() {
        return;
    }
    let line = line.trim();
    let answer = match line {
        "ping" => "pong".to_string(),
        "status" => {
            let (tx, rx) = std::sync::mpsc::channel();
            remote.send(Cmd::Status(tx));
            rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| "error: no answer".into())
        }
        _ => match parse(line) {
            Some(cmd) => {
                remote.send(cmd);
                "ok".to_string()
            }
            None => format!("error: unknown command {line:?} (commands: {COMMANDS})"),
        },
    };
    let mut s = &stream;
    let _ = writeln!(s, "{answer}");
}

/// Starts listening (in a thread). Removes a stale socket left by a crash.
pub fn listen(remote: Remote) -> Option<()> {
    let path = socket_path();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            crate::log::log(format!("control socket {}: {e}", path.display()));
            return None;
        }
    };
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let r = remote.clone();
            std::thread::spawn(move || serve(s, &r));
        }
    });
    Some(())
}
