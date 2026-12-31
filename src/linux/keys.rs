//! Keyboard for `input` fields on Linux: keyboard layouts (Wayland), accents
//! typed with dead keys or Compose (both backends) and the editing keys.
//!
//! Uses the system's libxkbcommon, loaded only when a text field is first used.
//! Without it, X11 still types everything but dead-key accents.

use crate::input::Key;
use std::ffi::{CStr, CString};
use std::os::fd::{AsRawFd, OwnedFd};
use xkbcommon_dl::*;

/// Longest text pasted at once (bytes).
pub const MAX_PASTE: usize = 64 * 1024;

pub enum Typed {
    Key(Key),
    /// Ctrl+V: the backend asks for the clipboard.
    Paste,
    Nothing,
}

/// Dead keys and Compose sequences, as set for the user's locale.
pub struct Compose(*mut xkb_compose_state);

impl Compose {
    pub fn new() -> Compose {
        let none = Compose(std::ptr::null_mut());
        let (Some(xkb), Some(comp)) = (xkbcommon_option(), xkbcommon_compose_option()) else { return none };
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty());
        // The C locale has no sequences at all: use a common one.
        let locale = locale.filter(|l| l != "C" && l != "POSIX").unwrap_or_else(|| "en_US.UTF-8".into());
        unsafe {
            let ctx = (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            if ctx.is_null() {
                return none;
            }
            let mut state = std::ptr::null_mut();
            for name in [locale.as_str(), "en_US.UTF-8"] {
                let Ok(name) = CString::new(name) else { continue };
                let table = (comp.xkb_compose_table_new_from_locale)(ctx, name.as_ptr(), xkb_compose_compile_flags::XKB_COMPOSE_COMPILE_NO_FLAGS);
                if !table.is_null() {
                    state = (comp.xkb_compose_state_new)(table, xkb_compose_state_flags::XKB_COMPOSE_STATE_NO_FLAGS);
                    (comp.xkb_compose_table_unref)(table); // the state keeps it
                    break;
                }
            }
            (xkb.xkb_context_unref)(ctx);
            Compose(state)
        }
    }

    /// Feeds a key. Some(text): it was part of a sequence ("" = not finished).
    fn feed(&mut self, sym: u32) -> Option<String> {
        let comp = xkbcommon_compose_option().filter(|_| !self.0.is_null())?;
        unsafe {
            if (comp.xkb_compose_state_feed)(self.0, sym) != xkb_compose_feed_result::XKB_COMPOSE_FEED_ACCEPTED {
                return None; // a modifier
            }
            match (comp.xkb_compose_state_get_status)(self.0) {
                xkb_compose_status::XKB_COMPOSE_COMPOSED => {
                    let mut buf = [0u8; 64];
                    (comp.xkb_compose_state_get_utf8)(self.0, buf.as_mut_ptr().cast(), buf.len());
                    (comp.xkb_compose_state_reset)(self.0);
                    CStr::from_bytes_until_nul(&buf).ok().map(|s| s.to_string_lossy().into_owned())
                }
                xkb_compose_status::XKB_COMPOSE_COMPOSING | xkb_compose_status::XKB_COMPOSE_CANCELLED => Some(String::new()),
                _ => None,
            }
        }
    }
}

impl Drop for Compose {
    fn drop(&mut self) {
        if let Some(comp) = xkbcommon_compose_option().filter(|_| !self.0.is_null()) {
            unsafe { (comp.xkb_compose_state_unref)(self.0) };
        }
    }
}

/// What a key does in a text field.
pub fn translate(compose: &mut Compose, sym: u32, ctrl: bool, alt: bool) -> Typed {
    use xkbcommon_dl::keysyms as k;
    Typed::Key(match sym {
        k::BackSpace => Key::Backspace(ctrl),
        k::Delete | k::KP_Delete => Key::Delete(ctrl),
        k::Left | k::KP_Left => Key::Left(ctrl),
        k::Right | k::KP_Right => Key::Right(ctrl),
        k::Home | k::KP_Home => Key::Home,
        k::End | k::KP_End => Key::End,
        k::Return | k::KP_Enter => Key::Enter,
        k::Escape => Key::Escape,
        k::Insert if !ctrl && !alt => return Typed::Nothing,
        k::v | k::V if ctrl => return Typed::Paste,
        _ if ctrl || alt => return Typed::Nothing, // shortcuts are not text
        _ => match compose.feed(sym) {
            Some(s) if s.is_empty() => return Typed::Nothing,
            Some(s) => Key::Text(s),
            None => match keysym_char(sym) {
                Some(c) => Key::Text(c.to_string()),
                None => return Typed::Nothing,
            },
        },
    })
}

fn keysym_char(sym: u32) -> Option<char> {
    let c = xkeysym::Keysym::from(sym).key_char()?;
    (!c.is_control()).then_some(c)
}

/// X11: which of a key's symbols is typed with this modifier state. The server
/// lists them as group 1 (plain, Shift), group 2 (plain, Shift), then the
/// AltGr pair of each group.
pub fn pick_symbol(syms: &[u32], state: u16) -> Option<u32> {
    let on = |bit: u16| state & bit != 0;
    let (shift, caps, num, altgr) = (on(1), on(2), on(0x10), on(0x80));
    let group = ((state >> 13) & 3).min(1) as usize;
    let at = |i: usize| syms.get(i).copied().filter(|s| *s != 0);
    let pair = |g: usize| if altgr { 4 + g * 2 } else { g * 2 };
    let base = [pair(group), pair(0), group * 2, 0].into_iter().find(|&b| at(b).is_some())?;
    // Keypad digits: Num Lock works like Shift.
    let keypad = at(base + 1).is_some_and(|s| (0xff80..=0xffbd).contains(&s));
    let second = if keypad { shift != num } else { shift };
    let sym = at(base + usize::from(second)).or(at(base))?;
    if caps && !keypad {
        // Caps Lock only changes letters, and undoes Shift.
        if let (Some(a), Some(b)) = (at(base), at(base + 1)) {
            let upper = |s: u32| keysym_char(s).map(|c| c.to_uppercase().to_string());
            if a != b && upper(a).is_some() && upper(a) == keysym_char(b).map(|c| c.to_string()) {
                return Some(if shift { a } else { b });
            }
        }
    }
    Some(sym)
}

/// Wayland: the keyboard layout sent by the compositor, and its state.
pub struct Layout {
    keymap: *mut xkb_keymap,
    state: *mut xkb_state,
}

impl Layout {
    pub fn from_fd(fd: OwnedFd, size: usize) -> Option<Layout> {
        let xkb = xkbcommon_option()?;
        unsafe {
            // Private: the compositor may share one read-only file with everyone.
            let map = libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ, libc::MAP_PRIVATE, fd.as_raw_fd(), 0);
            if map == libc::MAP_FAILED {
                return None;
            }
            let ctx = (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            let mut keymap = std::ptr::null_mut();
            if !ctx.is_null() {
                let (fmt, flags) = (xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1, xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS);
                keymap = (xkb.xkb_keymap_new_from_buffer)(ctx, map.cast(), size.saturating_sub(1), fmt, flags); // without the final NUL
                (xkb.xkb_context_unref)(ctx);
            }
            libc::munmap(map, size);
            if keymap.is_null() {
                return None;
            }
            Some(Layout { keymap, state: (xkb.xkb_state_new)(keymap) })
        }
    }

    pub fn modifiers(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        if let Some(xkb) = xkbcommon_option() {
            unsafe { (xkb.xkb_state_update_mask)(self.state, depressed, latched, locked, 0, 0, group) };
        }
    }

    fn active(&self, name: &CStr) -> bool {
        xkbcommon_option().is_some_and(|xkb| unsafe {
            (xkb.xkb_state_mod_name_is_active)(self.state, name.as_ptr(), xkb_state_component::XKB_STATE_MODS_EFFECTIVE) > 0
        })
    }

    /// (symbol, Ctrl, Alt) of a key now (`code` as sent by Wayland).
    pub fn key(&self, code: u32) -> Option<(u32, bool, bool)> {
        let sym = unsafe { (xkbcommon_option()?.xkb_state_key_get_one_sym)(self.state, code + 8) };
        Some((sym, self.active(c"Control"), self.active(c"Mod1")))
    }

    pub fn repeats(&self, code: u32) -> bool {
        xkbcommon_option().is_some_and(|xkb| unsafe { (xkb.xkb_keymap_key_repeats)(self.keymap, code + 8) != 0 })
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        if let Some(xkb) = xkbcommon_option() {
            unsafe {
                (xkb.xkb_state_unref)(self.state);
                (xkb.xkb_keymap_unref)(self.keymap);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_symbols() {
        // Brazilian "a": a A a A ae AE; "1": 1 ! 1 ! onesuperior exclamdown
        let a = [0x61, 0x41, 0x61, 0x41, 0xe6, 0xc6];
        let one = [0x31, 0x21, 0x31, 0x21, 0xb9, 0xa1];
        assert_eq!(pick_symbol(&a, 0), Some(0x61));
        assert_eq!(pick_symbol(&a, 1), Some(0x41));
        assert_eq!(pick_symbol(&a, 2), Some(0x41)); // Caps Lock
        assert_eq!(pick_symbol(&a, 3), Some(0x61)); // Caps Lock + Shift
        assert_eq!(pick_symbol(&one, 2), Some(0x31)); // Caps Lock leaves digits alone
        assert_eq!(pick_symbol(&one, 0x80), Some(0xb9)); // AltGr
        assert_eq!(pick_symbol(&one, 1), Some(0x21));
        // Second layout (Russian), and a key it does not define.
        assert_eq!(pick_symbol(&[0x61, 0x41, 0x6c6, 0x6e6], 1 << 13), Some(0x6c6));
        assert_eq!(pick_symbol(&[0x61, 0x41, 0, 0], 1 << 13), Some(0x61));
        // Keypad 7: Home / 7 with Num Lock
        assert_eq!(pick_symbol(&[0xff95, 0xffb7], 0), Some(0xff95));
        assert_eq!(pick_symbol(&[0xff95, 0xffb7], 0x10), Some(0xffb7));
        assert_eq!(pick_symbol(&[0, 0], 0), None);
    }

    #[test]
    fn keys_in_a_text_field() {
        use xkbcommon_dl::keysyms as k;
        let mut c = Compose::new();
        let mut t = |sym: u32, ctrl: bool, alt: bool| translate(&mut c, sym, ctrl, alt);
        assert!(matches!(t(k::BackSpace, true, false), Typed::Key(Key::Backspace(true))));
        assert!(matches!(t(k::KP_Left, false, false), Typed::Key(Key::Left(false))));
        assert!(matches!(t(k::KP_Enter, false, false), Typed::Key(Key::Enter)));
        assert!(matches!(t(k::Escape, false, false), Typed::Key(Key::Escape)));
        assert!(matches!(t(k::v, true, false), Typed::Paste));
        assert!(matches!(t(k::a, false, false), Typed::Key(Key::Text(s)) if s == "a"));
        assert!(matches!(t(k::ccedilla, false, false), Typed::Key(Key::Text(s)) if s == "ç"));
        // Shortcuts and keys that type nothing.
        for (sym, ctrl, alt) in [(k::a, true, false), (k::a, false, true), (k::F1, false, false), (k::Insert, false, false), (k::Shift_L, false, false)] {
            assert!(matches!(t(sym, ctrl, alt), Typed::Nothing), "{sym:#x}");
        }
    }
}
