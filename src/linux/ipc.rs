//! Control socket (`$XDG_RUNTIME_DIR/breezedesk.sock`): lets `breezedesk
//! --toggle`, `--reload`, the editor... talk to the running instance. One
//! command per connection, one line of answer. Next to it, `breezedesk.lock`
//! (an `flock`) makes sure only one instance runs per graphical session.

use super::{Cmd, Remote};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;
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

/// Takes the single-instance lock. `Ok(None)`: another Breezedesk holds it.
///
/// `flock` rather than a PID file: the kernel drops the lock when the process
/// dies, crash or `kill -9` included, so a stale lock can't block the next
/// start. The file is opened with O_CLOEXEC (Rust's default), so programs we
/// start (the editor, `xdg-open`, widget actions) don't inherit and keep it.
/// The file itself is never deleted: unlinking it while another copy waits on
/// it would let two copies lock two different files.
pub fn lock() -> std::io::Result<Option<File>> {
    let path = socket_path().with_extension("lock");
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let file = File::options().read(true).write(true).create(true).truncate(false).open(&path)?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Some(file));
    }
    let e = std::io::Error::last_os_error();
    if e.kind() == std::io::ErrorKind::WouldBlock { Ok(None) } else { Err(e) }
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

pub const COMMANDS: &str = "show, activate, hide, toggle, toggle:<widget>, reload, lock, editor, gallery, folder, examples, log, autostart, auto-update, check-update, update, status, quit";

pub(super) fn parse(line: &str) -> Option<Cmd> {
    let (name, arg) = line.split_once(':').map_or((line, ""), |(a, b)| (a, b));
    Some(match (name, arg) {
        ("show", _) => Cmd::Show,
        ("activate", _) => Cmd::Activate,
        ("hide", _) => Cmd::Hide,
        ("toggle", "") => Cmd::Toggle,
        ("toggle", w) => Cmd::ToggleWidget(w.to_string()),
        ("reload", _) => Cmd::Reload,
        ("lock", _) => Cmd::Lock,
        ("editor", _) => Cmd::Editor,
        ("gallery", _) => Cmd::Gallery,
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

/// Starts listening (in a thread). Removes a stale socket left by a crash
/// (safe: only the holder of the instance lock gets here).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_command_exists() {
        for c in COMMANDS.split(", ").filter(|c| *c != "status") {
            assert!(parse(c).is_some(), "{c}");
        }
        assert!(matches!(parse("toggle:a:b"), Some(Cmd::ToggleWidget(w)) if w == "a:b"));
        assert!(parse("").is_none() && parse("Show").is_none());
    }

    /// What a client gets for a line, and the commands that reached the app.
    fn ask(line: &str, status: &str) -> (String, usize) {
        use std::os::fd::AsRawFd;
        let wake = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let remote = Remote { tx, wake: wake.as_raw_fd() };
        let (mut client, server) = UnixStream::pair().unwrap();
        client.write_all(line.as_bytes()).unwrap();
        let status = status.to_string();
        let app = std::thread::spawn(move || {
            rx.iter()
                .map(|c| {
                    if let Cmd::Status(answer) = c {
                        answer.send(status.clone()).unwrap();
                    }
                })
                .count()
        });
        serve(server, &remote);
        drop(remote);
        let mut out = String::new();
        BufReader::new(client).read_line(&mut out).unwrap();
        (out.trim_end().to_string(), app.join().unwrap())
    }

    #[test]
    fn answers() {
        assert_eq!(ask("ping\n", ""), ("pong".into(), 0));
        assert_eq!(ask("reload\n", ""), ("ok".into(), 1));
        assert_eq!(ask("status\n", "{}"), ("{}".into(), 1));
        let (answer, sent) = ask("dance\n", "");
        assert!(answer.starts_with("error: unknown command") && sent == 0, "{answer}");
    }
}
