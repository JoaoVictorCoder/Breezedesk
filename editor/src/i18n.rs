//! Editor language: Portuguese or English, picked from the system language
//! (Windows display language, or LANGUAGE / LC_ALL / LC_MESSAGES / LANG elsewhere) and
//! changeable in the editor's menu.

use std::sync::atomic::{AtomicBool, Ordering};

static PT: AtomicBool = AtomicBool::new(false);

/// Tests that depend on the language run one at a time (it is global).
#[cfg(test)]
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// `pt` when the editor is in Portuguese, `en` otherwise.
pub fn t(pt: &'static str, en: &'static str) -> &'static str {
    if is_pt() { pt } else { en }
}

pub fn is_pt() -> bool {
    PT.load(Ordering::Relaxed)
}

/// "auto", "pt" or "en".
pub fn set(choice: &str) {
    let pt = match choice {
        "pt" => true,
        "en" => false,
        _ => system_is_pt(),
    };
    PT.store(pt, Ordering::Relaxed);
}

/// The Windows display language (not the regional format).
#[cfg(windows)]
fn system_is_pt() -> bool {
    const LANG_PORTUGUESE: u16 = 0x16;
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    id & 0x3ff == LANG_PORTUGUESE
}

#[cfg(not(windows))]
fn system_is_pt() -> bool {
    // LANGUAGE is a list ("pt_BR:en"); the others are one locale. "C.UTF-8" is no language.
    let first = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .flat_map(|s| s.split(':').map(str::to_string).collect::<Vec<_>>())
        .find(|s| !s.is_empty() && s != "C" && s != "POSIX" && !s.starts_with("C."));
    first.is_some_and(|n| n.to_lowercase().starts_with("pt"))
}
