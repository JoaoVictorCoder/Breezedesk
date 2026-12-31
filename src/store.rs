//! What a widget remembers between runs: values kept with `!save:name=...`,
//! `breezedesk.save(...)` or an `input` with `save = true` (platform independent).
//!
//! One JSON file per widget, in `<widgets folder>/.data/<name of the .toml>.json`.
//! The app chooses the path, so scripts still have no file access. The folder
//! starts with a dot: it does not trigger the auto-reload and is not loaded.

use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const DIR: &str = ".data";
/// Most a widget can keep (a script bug must not fill the disk).
const MAX_BYTES: usize = 1024 * 1024;
/// Values that change all the time are written at most this often.
const MIN_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Store {
    /// None: kept in memory only (previews, tests).
    path: Option<PathBuf>,
    data: Map<String, Json>,
    dirty: bool,
    written: Option<Instant>,
}

impl Store {
    pub fn open(dir: &Path, widget: &str) -> Store {
        let path = dir.join(DIR).join(format!("{widget}.json"));
        let mut st = Store::default();
        match std::fs::read_to_string(&path) {
            Ok(s) => match serde_json::from_str(&s) {
                Ok(Json::Object(m)) => st.data = m,
                _ => {
                    // Keep the damaged file: the next save would replace it.
                    let bad = path.with_extension("json.bad");
                    crate::log::log(format!("[{widget}] saved data is damaged, moved to {}", bad.display()));
                    let _ = std::fs::rename(&path, bad);
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                // It exists but can't be read now: do not overwrite it later.
                crate::log::log(format!("[{widget}] cannot read saved data, changes will not be kept: {e}"));
                return st;
            }
        }
        st.path = Some(path);
        st
    }

    pub fn get(&self, name: &str) -> Option<&Json> {
        self.data.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Json)> {
        self.data.iter()
    }

    /// Keeps a value (`null` forgets it).
    pub fn set(&mut self, name: &str, v: Json) -> Result<(), String> {
        if self.data.get(name).unwrap_or(&Json::Null) == &v {
            return Ok(());
        }
        let old = if v.is_null() { self.data.remove(name) } else { self.data.insert(name.to_string(), v) };
        if serde_json::to_vec(&self.data).map_or(0, |b| b.len()) > MAX_BYTES {
            match old {
                Some(o) => self.data.insert(name.to_string(), o),
                None => self.data.remove(name),
            };
            return Err(format!("cannot save {name:?}: a widget can keep at most 1 MB"));
        }
        self.dirty = true;
        self.flush_due();
        Ok(())
    }

    /// Writes changes, unless the last write was a moment ago (the app calls
    /// this again every second).
    pub fn flush_due(&mut self) {
        if self.dirty && self.written.is_none_or(|t| t.elapsed() >= MIN_INTERVAL) {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        self.written = Some(Instant::now());
        let Some(path) = &self.path else { return };
        // Written aside and renamed, so a crash never leaves half a file.
        let tmp = path.with_extension("json.tmp");
        let write = || -> std::io::Result<()> {
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(&tmp, serde_json::to_vec_pretty(&self.data)?)?;
            std::fs::rename(&tmp, path)
        };
        match write() {
            Ok(()) => self.dirty = false,
            Err(e) => crate::log::log(format!("could not save {}: {e}", path.display())), // tried again later
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_values_between_runs() {
        let dir = std::env::temp_dir().join(format!("breezedesk-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Store::open(&dir, "a b.1 ção");
        s.set("tasks", json!([{ "text": "x" }])).unwrap();
        s.set("n", json!(1)).unwrap(); // too soon after the first write: waits
        s.set("gone", json!(1)).unwrap();
        s.set("gone", Json::Null).unwrap();
        drop(s); // ...but closing writes everything
        assert!(dir.join(DIR).join("a b.1 ção.json").exists());
        let s = Store::open(&dir, "a b.1 ção");
        assert_eq!(s.get("tasks").unwrap()[0]["text"], "x");
        assert_eq!(s.get("n"), Some(&json!(1)));
        assert_eq!(s.get("gone"), None);
        drop(s);

        // A damaged file is set aside, not lost.
        let p = dir.join(DIR).join("bad.json");
        std::fs::write(&p, "{oops").unwrap();
        assert_eq!(Store::open(&dir, "bad").iter().count(), 0);
        assert!(p.with_extension("json.bad").exists());

        // Too much data is refused and the old value stays.
        let mut s = Store::default();
        s.set("v", json!("ok")).unwrap();
        assert!(s.set("v", json!("x".repeat(MAX_BYTES))).is_err());
        assert_eq!(s.get("v"), Some(&json!("ok")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unchanged_values_are_not_written() {
        let mut s = Store::default();
        s.set("a", Json::Null).unwrap(); // forgetting what was never kept
        assert!(!s.dirty && s.written.is_none());
        s.set("a", json!(1)).unwrap();
        let t = s.written;
        s.set("a", json!(1)).unwrap();
        assert!(t.is_some() && s.written == t);
        // A new value that does not fit leaves nothing behind.
        assert!(s.set("big", json!("x".repeat(MAX_BYTES))).is_err());
        assert_eq!(s.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn only_objects_are_loaded() {
        let dir = std::env::temp_dir().join(format!("breezedesk-store-list-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(DIR)).unwrap();
        std::fs::write(dir.join(DIR).join("w.json"), "[1, 2]").unwrap();
        assert_eq!(Store::open(&dir, "w").iter().count(), 0);
        assert!(dir.join(DIR).join("w.json.bad").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
