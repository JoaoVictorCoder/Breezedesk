//! X11 backend: one ARGB (32-bit, transparent) window per widget.
//!
//! Used on GNOME (through XWayland: GNOME has no layer-shell) and in X11
//! sessions. Windows are undecorated, on every workspace, out of the taskbar
//! and the window switcher, kept below normal windows ("bottom"/"normal"
//! widgets) or above them ("top").

use super::keys::{self, Compose};
use super::{Backend, Event, Pointer, Spec};
use crate::config::ZOrder;
use crate::input::Key;
use crate::snap::Rect;
use std::collections::HashMap;
use std::os::fd::{AsRawFd, RawFd};
use tiny_skia::Pixmap;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event as XEvent;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_STATE,
        _NET_WM_STATE_BELOW,
        _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_STICKY,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_DESKTOP,
        _NET_WORKAREA,
        _MOTIF_WM_HINTS,
        _KDE_NET_WM_BLUR_BEHIND_REGION,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        RESOURCE_MANAGER,
        UTF8_STRING,
        CLIPBOARD,
        BREEZEDESK_PASTE,
        _NET_WM_USER_TIME,
    }
}

struct Win {
    win: Window,
    gc: Gcontext,
    spec: Spec,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    visible: bool,
    /// Last frame (BGRA), drawn again on Expose.
    frame: Vec<u8>,
}

pub struct X11 {
    conn: RustConnection,
    root: Window,
    visual: Visualid,
    colormap: Colormap,
    atoms: Atoms,
    hand: Cursor,
    ibeam: Cursor,
    /// Accents being typed (started with the first text field).
    compose: Option<Compose>,
    /// Time of the last click or key (asked for by focus and paste requests).
    time: Timestamp,
    scale: f32,
    has_shape: bool,
    wins: HashMap<usize, Win>,
    by_xid: HashMap<Window, usize>,
    pending: Vec<Event>,
    /// Monitors (pixels), and the desktop's usable area (without panels).
    monitors: Vec<Rect>,
    workarea: Option<Rect>,
}

/// `Xft.dpi` from the X resources (set by GNOME/KDE for display scaling).
fn xft_scale(conn: &RustConnection, root: Window, atoms: &Atoms) -> f32 {
    if let Some(s) = std::env::var("BREEZEDESK_SCALE").ok().and_then(|s| s.parse::<f32>().ok()) {
        return s.clamp(0.5, 4.0);
    }
    let res = conn
        .get_property(false, root, atoms.RESOURCE_MANAGER, AtomEnum::STRING, 0, 1 << 20)
        .ok()
        .and_then(|c| c.reply().ok());
    let Some(res) = res else { return 1.0 };
    String::from_utf8_lossy(&res.value)
        .lines()
        .find_map(|l| l.strip_prefix("Xft.dpi:").and_then(|v| v.trim().parse::<f32>().ok()))
        .map_or(1.0, |dpi| (dpi / 96.0).clamp(0.5, 4.0))
}

impl X11 {
    pub fn open() -> Result<X11, String> {
        let (conn, screen_num) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let screen = conn.setup().roots[screen_num].clone();
        let root = screen.root;
        // A 32-bit TrueColor visual: windows with per-pixel transparency.
        let visual = screen
            .allowed_depths
            .iter()
            .filter(|d| d.depth == 32)
            .flat_map(|d| d.visuals.iter())
            .find(|v| v.class == VisualClass::TRUE_COLOR)
            .map(|v| v.visual_id)
            .ok_or("no 32-bit visual (transparency needs a compositing desktop)")?;
        let colormap = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual).map_err(|e| e.to_string())?;
        let atoms = Atoms::new(&conn).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
        // Hand cursor from the standard cursor font.
        let font = conn.generate_id().map_err(|e| e.to_string())?;
        conn.open_font(font, b"cursor").map_err(|e| e.to_string())?;
        let hand = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_glyph_cursor(hand, font, font, 60, 61, 0, 0, 0, 0xffff, 0xffff, 0xffff).map_err(|e| e.to_string())?;
        let ibeam = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_glyph_cursor(ibeam, font, font, 152, 153, 0, 0, 0, 0xffff, 0xffff, 0xffff).map_err(|e| e.to_string())?;
        conn.close_font(font).ok();
        let has_shape = conn.extension_information(shape::X11_EXTENSION_NAME).ok().flatten().is_some();
        // Hear about scaling (resources) and monitor changes.
        conn.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))
            .map_err(|e| e.to_string())?;
        let has_randr = conn.extension_information(x11rb::protocol::randr::X11_EXTENSION_NAME).ok().flatten().is_some();
        if has_randr {
            let _ = conn.randr_select_input(root, x11rb::protocol::randr::NotifyMask::SCREEN_CHANGE);
        }
        let scale = xft_scale(&conn, root, &atoms);
        let mut x = X11 {
            conn,
            root,
            visual,
            colormap,
            atoms,
            hand,
            ibeam,
            compose: None,
            time: x11rb::CURRENT_TIME,
            scale,
            has_shape,
            wins: HashMap::new(),
            by_xid: HashMap::new(),
            pending: Vec::new(),
            monitors: Vec::new(),
            workarea: None,
        };
        x.read_monitors();
        x.conn.flush().map_err(|e| e.to_string())?;
        Ok(x)
    }

    fn read_monitors(&mut self) {
        let mons = self.conn.randr_get_monitors(self.root, true).ok().and_then(|c| c.reply().ok());
        self.monitors = mons
            .map(|m| m.monitors.iter().map(|m| Rect { x: m.x as i32, y: m.y as i32, w: m.width as i32, h: m.height as i32 }).collect())
            .unwrap_or_default();
        if self.monitors.is_empty() {
            if let Ok(Ok(g)) = self.conn.get_geometry(self.root).map(|c| c.reply()) {
                self.monitors.push(Rect { x: 0, y: 0, w: g.width as i32, h: g.height as i32 });
            }
        }
        let wa = self
            .conn
            .get_property(false, self.root, self.atoms._NET_WORKAREA, AtomEnum::CARDINAL, 0, 4)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect::<Vec<u32>>()));
        self.workarea = wa.filter(|v| v.len() == 4).map(|v| Rect { x: v[0] as i32, y: v[1] as i32, w: v[2] as i32, h: v[3] as i32 });
    }

    fn set_atoms(&self, win: Window, prop: Atom, kind: impl Into<Atom>, values: &[u32]) {
        let _ = self.conn.change_property32(PropMode::REPLACE, win, prop, kind, values);
    }

    fn draw(&self, w: &Win) {
        if w.frame.len() != (w.w * w.h * 4) as usize || !w.visible {
            return;
        }
        // Several PutImage requests if the frame is bigger than one request may be.
        let max = self.conn.maximum_request_bytes().saturating_sub(64).max(4096);
        let row = (w.w * 4) as usize;
        let rows = (max / row).max(1) as u32;
        let mut y = 0;
        while y < w.h {
            let n = rows.min(w.h - y);
            let data = &w.frame[y as usize * row..(y + n) as usize * row];
            let _ = self.conn.put_image(ImageFormat::Z_PIXMAP, w.win, w.gc, w.w as u16, n as u16, 0, y as i16, 0, 32, data);
            y += n;
        }
    }

    /// The symbol a key gives with these modifiers, from the server's keyboard
    /// mapping. (On GNOME, XWayland keeps that one up to date with the layout;
    /// `_XKB_RULES_NAMES` is not.)
    fn keysym(&self, code: Keycode, state: u16) -> Option<u32> {
        let map = self.conn.get_keyboard_mapping(code, 1).ok()?.reply().ok()?;
        keys::pick_symbol(&map.keysyms, state)
    }

    /// Our window → (widget id, window).
    fn find(&self, xid: Window) -> Option<(usize, &Win)> {
        let id = *self.by_xid.get(&xid)?;
        Some((id, self.wins.get(&id)?))
    }

    fn convert(&mut self, ev: XEvent) {
        match ev {
            XEvent::MotionNotify(e) => {
                if let Some((id, _)) = self.find(e.event) {
                    let free = u16::from(e.state) & u16::from(KeyButMask::SHIFT) != 0;
                    self.pending.push(Event::Motion {
                        id,
                        x: e.event_x as f64,
                        y: e.event_y as f64,
                        root: (e.root_x as i32, e.root_y as i32),
                        free,
                    });
                }
            }
            XEvent::LeaveNotify(e) => {
                if let Some((id, _)) = self.find(e.event) {
                    self.pending.push(Event::Leave { id });
                }
            }
            XEvent::EnterNotify(e) => {
                if let Some((id, _)) = self.find(e.event) {
                    let root = (e.root_x as i32, e.root_y as i32);
                    self.pending.push(Event::Motion { id, x: e.event_x as f64, y: e.event_y as f64, root, free: false });
                }
            }
            XEvent::ButtonPress(e) | XEvent::ButtonRelease(e) => {
                let pressed = e.response_type & 0x7f == BUTTON_PRESS_EVENT;
                let Some((id, _)) = self.find(e.event) else { return };
                self.time = e.time;
                let (x, y) = (e.event_x as f64, e.event_y as f64);
                match e.detail {
                    1..=3 => self.pending.push(Event::Button { id, x, y, root: (e.root_x as i32, e.root_y as i32), button: e.detail as u32, pressed }),
                    4 | 5 if pressed => self.pending.push(Event::Scroll { id, x, y, up: e.detail == 4 }),
                    _ => {}
                }
            }
            XEvent::KeyPress(e) => {
                let Some((id, _)) = self.find(e.event) else { return };
                self.time = e.time;
                let state = u16::from(e.state);
                let Some(sym) = self.keysym(e.detail, state) else { return };
                let (ctrl, alt) = (state & u16::from(KeyButMask::CONTROL) != 0, state & u16::from(KeyButMask::MOD1) != 0);
                match keys::translate(self.compose.get_or_insert_with(Compose::new), sym, ctrl, alt) {
                    keys::Typed::Key(key) => self.pending.push(Event::Key { id, key }),
                    keys::Typed::Paste => {
                        // The answer comes as a SelectionNotify event.
                        let a = &self.atoms;
                        let _ = self.conn.convert_selection(e.event, a.CLIPBOARD, a.UTF8_STRING, a.BREEZEDESK_PASTE, e.time);
                    }
                    keys::Typed::Nothing => {}
                }
            }
            XEvent::SelectionNotify(e) if e.property != x11rb::NONE => {
                let Some((id, _)) = self.find(e.requestor) else { return };
                let max = (keys::MAX_PASTE / 4) as u32;
                let reply = self.conn.get_property(true, e.requestor, e.property, AtomEnum::ANY, 0, max).ok().and_then(|c| c.reply().ok());
                // (Very long texts come in pieces, with another type: ignored.)
                if let Some(r) = reply.filter(|r| r.type_ == self.atoms.UTF8_STRING) {
                    self.pending.push(Event::Key { id, key: Key::Text(String::from_utf8_lossy(&r.value).into_owned()) });
                }
            }
            // (Grabs, e.g. the window switcher or a shortcut, give the focus back.)
            XEvent::FocusOut(e) if e.mode != NotifyMode::GRAB && e.detail != NotifyDetail::INFERIOR => {
                if let Some((id, _)) = self.find(e.event) {
                    self.compose = None;
                    self.pending.push(Event::Unfocused { id });
                }
            }
            XEvent::Expose(e) => {
                if e.count == 0 {
                    if let Some((_, w)) = self.find(e.window) {
                        self.draw(w);
                    }
                }
            }
            XEvent::ConfigureNotify(e) => {
                // Synthetic events (from the window manager) carry the real position.
                if e.response_type & 0x80 != 0 {
                    if let Some(id) = self.by_xid.get(&e.window).copied() {
                        if let Some(w) = self.wins.get_mut(&id) {
                            w.x = e.x as i32;
                            w.y = e.y as i32;
                        }
                    }
                }
            }
            XEvent::PropertyNotify(e) if e.window == self.root => {
                if e.atom == self.atoms.RESOURCE_MANAGER {
                    let s = xft_scale(&self.conn, self.root, &self.atoms);
                    if (s - self.scale).abs() > 1e-3 {
                        self.scale = s;
                        let ids: Vec<usize> = self.wins.keys().copied().collect();
                        for id in ids {
                            self.resize(id);
                            self.pending.push(Event::Rescale { id });
                        }
                    }
                } else if e.atom == self.atoms._NET_WORKAREA {
                    self.read_monitors();
                }
            }
            XEvent::RandrScreenChangeNotify(_) => {
                self.read_monitors();
                self.pending.push(Event::Outputs);
            }
            _ => {}
        }
    }

    /// Applies the current scale to a window's size.
    fn resize(&mut self, id: usize) {
        let scale = self.scale;
        let Some(w) = self.wins.get_mut(&id) else { return };
        w.w = ((w.spec.size.0 as f32 * scale).round() as u32).max(1);
        w.h = ((w.spec.size.1 as f32 * scale).round() as u32).max(1);
        w.frame.clear();
        let _ = self.conn.configure_window(w.win, &ConfigureWindowAux::new().width(w.w).height(w.h));
        let hints = size_hints(w.x, w.y, w.w, w.h);
        let _ = hints.set_normal_hints(&self.conn, w.win);
        if w.spec.blur.is_some() {
            self.set_blur(id);
        }
    }

    /// KWin's blur behind the window (X11 sessions of Plasma), as rounded as possible.
    fn set_blur(&self, id: usize) {
        let Some(w) = self.wins.get(&id) else { return };
        let Some(r) = w.spec.blur else { return };
        let rects = super::rounded_rects(w.w as i32, w.h as i32, r * self.scale);
        let values: Vec<u32> = rects.iter().flat_map(|&(x, y, w, h)| [x as u32, y as u32, w as u32, h as u32]).collect();
        self.set_atoms(w.win, self.atoms._KDE_NET_WM_BLUR_BEHIND_REGION, AtomEnum::CARDINAL, &values);
    }
}

fn size_hints(x: i32, y: i32, w: u32, h: u32) -> x11rb::properties::WmSizeHints {
    let mut hints = x11rb::properties::WmSizeHints::new();
    hints.position = Some((x11rb::properties::WmSizeHintsSpecification::UserSpecified, x, y));
    hints.min_size = Some((w as i32, h as i32));
    hints.max_size = Some((w as i32, h as i32));
    hints
}

impl Backend for X11 {
    fn name(&self) -> &'static str {
        "X11"
    }

    fn fd(&self) -> RawFd {
        self.conn.stream().as_raw_fd()
    }

    fn prepare(&mut self) -> bool {
        let _ = self.conn.flush();
        // Events read while waiting for replies are already queued.
        while let Ok(Some(ev)) = self.conn.poll_for_event() {
            self.convert(ev);
        }
        let _ = self.conn.flush();
        !self.pending.is_empty()
    }

    fn dispatch(&mut self, _readable: bool, out: &mut Vec<Event>) {
        while let Ok(Some(ev)) = self.conn.poll_for_event() {
            self.convert(ev);
        }
        out.append(&mut self.pending);
    }

    fn create(&mut self, id: usize, spec: &Spec) -> bool {
        let Ok(win) = self.conn.generate_id() else { return false };
        let (x, y) = spec.pos;
        let (w, h) = (((spec.size.0 as f32 * self.scale).round() as u32).max(1), ((spec.size.1 as f32 * self.scale).round() as u32).max(1));
        let keyboard = if spec.keyboard { EventMask::KEY_PRESS | EventMask::FOCUS_CHANGE } else { EventMask::NO_EVENT };
        let mask = keyboard
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::POINTER_MOTION
            | EventMask::ENTER_WINDOW
            | EventMask::LEAVE_WINDOW
            | EventMask::EXPOSURE
            | EventMask::STRUCTURE_NOTIFY;
        let aux = CreateWindowAux::new().background_pixel(0).border_pixel(0).colormap(self.colormap).event_mask(mask);
        let ok = self.conn.create_window(32, win, self.root, x as i16, y as i16, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, self.visual, &aux);
        if ok.is_err() {
            return false;
        }
        let Ok(gc) = self.conn.generate_id() else { return false };
        let _ = self.conn.create_gc(gc, win, &CreateGCAux::new());

        let a = &self.atoms;
        let title = spec.name.as_bytes();
        let _ = self.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, title);
        let _ = self.conn.change_property8(PropMode::REPLACE, win, a._NET_WM_NAME, a.UTF8_STRING, title);
        let _ = self.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"breezedesk\0Breezedesk\0");
        self.set_atoms(win, a._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()]);
        // A borderless normal window (KWin hides "utility" windows of inactive
        // apps; "desktop" windows go under the desktop icons on GNOME)...
        self.set_atoms(win, a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[a._NET_WM_WINDOW_TYPE_NORMAL]);
        self.set_atoms(win, a._MOTIF_WM_HINTS, a._MOTIF_WM_HINTS, &[2, 0, 0, 0, 0]);
        // ...on every workspace, out of the taskbar, below (or above) the windows.
        let layer = if spec.z == ZOrder::Top { a._NET_WM_STATE_ABOVE } else { a._NET_WM_STATE_BELOW };
        let states = [layer, a._NET_WM_STATE_STICKY, a._NET_WM_STATE_SKIP_TASKBAR, a._NET_WM_STATE_SKIP_PAGER];
        self.set_atoms(win, a._NET_WM_STATE, AtomEnum::ATOM, &states);
        self.set_atoms(win, a._NET_WM_DESKTOP, AtomEnum::CARDINAL, &[u32::MAX]);
        // Never take the keyboard focus, unless there are text fields to type in
        // (and then only when clicked: user time 0 = no focus when it appears).
        if spec.keyboard {
            self.set_atoms(win, a._NET_WM_USER_TIME, AtomEnum::CARDINAL, &[0]);
        }
        let mut wm_hints = x11rb::properties::WmHints::new();
        wm_hints.input = Some(spec.keyboard);
        let _ = wm_hints.set(&self.conn, win);
        let _ = size_hints(x, y, w, h).set_normal_hints(&self.conn, win);
        if spec.click_through && self.has_shape {
            let _ = self.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, win, 0, 0, &[]);
        }
        self.by_xid.insert(win, id);
        self.wins.insert(id, Win { win, gc, spec: spec.clone(), x, y, w, h, visible: false, frame: Vec::new() });
        if spec.blur.is_some() {
            self.set_blur(id);
        }
        true
    }

    fn destroy(&mut self, id: usize) {
        if let Some(w) = self.wins.remove(&id) {
            self.by_xid.remove(&w.win);
            let _ = self.conn.free_gc(w.gc);
            let _ = self.conn.destroy_window(w.win);
        }
    }

    fn set_visible(&mut self, id: usize, visible: bool) {
        let Some(w) = self.wins.get_mut(&id) else { return };
        if w.visible == visible {
            return;
        }
        w.visible = visible;
        let win = w.win;
        if visible {
            let _ = self.conn.map_window(win);
            // Window managers may place it elsewhere on map: put it back.
            let (x, y) = (w.x, w.y);
            let _ = self.conn.configure_window(win, &ConfigureWindowAux::new().x(x).y(y));
        } else {
            let _ = self.conn.unmap_window(win);
        }
    }

    fn scale(&self, _id: usize) -> f32 {
        self.scale
    }

    fn screen_scale(&self, _id: usize) -> f32 {
        self.scale
    }

    fn present(&mut self, id: usize, frame: &Pixmap, opacity: u8) {
        let Some(w) = self.wins.get_mut(&id) else { return };
        if frame.width() != w.w || frame.height() != w.h {
            return; // a frame for the old scale
        }
        w.frame.resize((w.w * w.h * 4) as usize, 0);
        super::to_bgra(frame.data(), &mut w.frame, opacity);
        let w = &self.wins[&id];
        self.draw(w);
    }

    fn rect(&self, id: usize) -> Option<Rect> {
        let w = self.wins.get(&id)?;
        Some(Rect { x: w.x, y: w.y, w: w.w as i32, h: w.h as i32 })
    }

    fn move_to(&mut self, id: usize, x: i32, y: i32) {
        let Some(w) = self.wins.get_mut(&id) else { return };
        w.x = x;
        w.y = y;
        let _ = self.conn.configure_window(w.win, &ConfigureWindowAux::new().x(x).y(y));
    }

    fn work_area(&self, id: usize) -> Option<Rect> {
        let r = self.rect(id)?;
        let (cx, cy) = (r.x + r.w / 2, r.y + r.h / 2);
        // The monitor under the widget's centre (or the nearest one).
        let dist = |m: &Rect| {
            let dx = (m.x - cx).max(cx - (m.x + m.w)).max(0);
            let dy = (m.y - cy).max(cy - (m.y + m.h)).max(0);
            dx * dx + dy * dy
        };
        let mon = *self.monitors.iter().min_by_key(|m| dist(m))?;
        // Minus the panels (the work area spans all monitors).
        Some(match self.workarea {
            Some(wa) => {
                let x0 = mon.x.max(wa.x);
                let y0 = mon.y.max(wa.y);
                let x1 = (mon.x + mon.w).min(wa.x + wa.w);
                let y1 = (mon.y + mon.h).min(wa.y + wa.h);
                if x1 > x0 && y1 > y0 { Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } } else { mon }
            }
            None => mon,
        })
    }

    fn focus(&mut self, id: usize) {
        if let Some(w) = self.wins.get(&id) {
            let _ = self.conn.set_input_focus(InputFocus::PARENT, w.win, self.time);
        }
    }

    fn set_cursor(&mut self, id: usize, cursor: Pointer) {
        if let Some(w) = self.wins.get(&id) {
            let c = match cursor {
                Pointer::Hand => self.hand,
                Pointer::Text => self.ibeam,
                Pointer::Arrow => x11rb::NONE,
            };
            let _ = self.conn.change_window_attributes(w.win, &ChangeWindowAttributesAux::new().cursor(c));
        }
    }
}
