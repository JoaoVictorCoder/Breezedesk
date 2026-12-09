//! Editor language: Portuguese or English, picked from the system language
//! (Windows display language, or LC_ALL / LC_MESSAGES / LANG elsewhere) and
//! changeable in the editor's menu.

use std::sync::atomic::{AtomicBool, Ordering};

static PT: AtomicBool = AtomicBool::new(false);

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

fn system_is_pt() -> bool {
    system_name().is_some_and(|n| n.to_lowercase().starts_with("pt"))
}

#[cfg(windows)]
fn system_name() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
}

#[cfg(not(windows))]
fn system_name() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty() && s != "C" && s != "POSIX"))
}
