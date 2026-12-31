//! Linux desktop app.
//!
//! The widget logic (timers, hover, clicks, dragging with snapping, actions,
//! saved positions, auto-reload) lives here and is the same for every
//! desktop. Windows are made by a backend:
//! - Wayland layer-shell surfaces (KDE Plasma, Hyprland, COSMIC, Sway...);
//! - X11 windows (GNOME through XWayland, and X11 sessions).
//!
//! The tray icon is a StatusNotifierItem (KDE, COSMIC, Waybar, GNOME with the
//! AppIndicator extension). Without one, right-click a widget to open the
//! editor, or use `breezedesk --toggle`, `--reload`, `--quit`...

mod ipc;
mod keys;
pub mod sys;
mod tray;
mod wayland;
mod x11;

use crate::actions::{self, Action};
use crate::config::{Kind, ZOrder};
use crate::input::Key;
use crate::desk::{load_state, save_state, snapshot, Canvas, SavedState};
use crate::metrics::Metrics;
use crate::render::{Fonts, Images};
use crate::snap::Rect;
use crate::update;
use crate::web::Web;
use crate::widget::{Mouse, Widget};
use std::collections::VecDeque;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};
use tiny_skia::Pixmap;

/// Distance (logical pixels) at which a dragged widget snaps to an edge.
const SNAP: f32 = 12.0;
/// Hours between automatic update checks.
const UPDATE_CHECK_HOURS: u64 = 6;

// ------------------------------------------------------------------ backend

/// What a backend needs to make a widget window.
#[derive(Clone)]
pub struct Spec {
    pub name: String,
    /// Position in screen units (X11: pixels; Wayland: logical pixels of the output).
    pub pos: (i32, i32),
    /// Size in logical pixels (widget size × widget scale).
    pub size: (u32, u32),
    pub z: ZOrder,
    pub click_through: bool,
    /// Blur behind (KDE), clipped to a rounded rectangle of this radius.
    pub blur: Option<f32>,
    /// Wayland: output (monitor) name to show it on.
    pub output: Option<String>,
    /// Has text fields: may take the keyboard when clicked.
    pub keyboard: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pointer {
    #[default]
    Arrow,
    Hand,
    /// Over a text field.
    Text,
}

pub enum Event {
    /// Pointer over a widget: position in device pixels inside the widget, and
    /// on the screen (screen units). `free` = Shift held (no snapping).
    Motion { id: usize, x: f64, y: f64, root: (i32, i32), free: bool },
    Leave { id: usize },
    /// 1 = left, 2 = middle, 3 = right.
    Button { id: usize, x: f64, y: f64, root: (i32, i32), button: u32, pressed: bool },
    Scroll { id: usize, x: f64, y: f64, up: bool },
    /// Typed in the window that has the keyboard.
    Key { id: usize, key: Key },
    /// The window lost the keyboard.
    Unfocused { id: usize },
    /// The device scale of a window changed.
    Rescale { id: usize },
    /// The compositor closed the window (output removed...): re-create it.
    Closed { id: usize },
    /// Monitors were added, removed or rearranged.
    Outputs,
}

pub trait Backend {
    fn name(&self) -> &'static str;
    fn fd(&self) -> RawFd;
    /// Before waiting: send requests. Returns true if events are already queued.
    fn prepare(&mut self) -> bool;
    /// After waiting: read and collect events.
    fn dispatch(&mut self, readable: bool, out: &mut Vec<Event>);
    fn create(&mut self, id: usize, spec: &Spec) -> bool;
    fn destroy(&mut self, id: usize);
    fn set_visible(&mut self, id: usize, visible: bool);
    /// Device pixels per logical pixel.
    fn scale(&self, id: usize) -> f32;
    /// Screen units per logical pixel (X11: the scale; Wayland: 1).
    fn screen_scale(&self, id: usize) -> f32;
    /// Shows a frame (premultiplied RGBA, device size).
    fn present(&mut self, id: usize, frame: &Pixmap, opacity: u8);
    /// Position and size in screen units.
    fn rect(&self, id: usize) -> Option<Rect>;
    fn move_to(&mut self, id: usize, x: i32, y: i32);
    /// Usable area of the screen the window is on (screen units).
    fn work_area(&self, id: usize) -> Option<Rect>;
    /// Wayland: the output the window is on.
    fn output_of(&self, _id: usize) -> Option<String> {
        None
    }
    fn set_cursor(&mut self, id: usize, cursor: Pointer);
    /// Gives the keyboard to a window (one of its text fields was clicked).
    fn focus(&mut self, id: usize);
    /// When a held key repeats next (Wayland leaves repeating to us).
    fn next_repeat(&self) -> Option<Instant> {
        None
    }
}

/// Picks the backend: `BREEZEDESK_BACKEND=wayland|x11`, else Wayland when the
/// compositor has layer-shell, else X11 (GNOME runs it through XWayland).
fn open_backend() -> Result<Box<dyn Backend>, String> {
    let forced = std::env::var("BREEZEDESK_BACKEND").unwrap_or_default().to_lowercase();
    let mut errors = Vec::new();
    if forced != "x11" && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        match wayland::Wayland::open() {
            Ok(b) => return Ok(b),
            Err(e) => errors.push(format!("Wayland: {e}")),
        }
    }
    if forced != "wayland" {
        match x11::X11::open() {
            Ok(b) => return Ok(Box::new(b)),
            Err(e) => errors.push(format!("X11: {e}")),
        }
    }
    Err(errors.join("; "))
}

// ----------------------------------------------------------------- commands

/// Requests from the tray, the command line (IPC) and background threads.
pub enum Cmd {
    Toggle,
    Show,
    /// Sent by a second copy of breezedesk: show the widgets and say we already run.
    Activate,
    Hide,
    ToggleWidget(String),
    Lock,
    Reload,
    OpenFolder,
    Editor,
    Gallery,
    Examples,
    OpenLog,
    Autostart,
    CheckUpdate,
    Update,
    AutoUpdate,
    Quit,
    /// Status as JSON, for the editor's control bar.
    Status(Sender<String>),
    UpdateFound(update::Release, bool),
    UpdateNone,
    UpdateReady(PathBuf),
    UpdateFailed(String),
}

/// Sends commands to the main loop and wakes it up (through a pipe).
#[derive(Clone)]
pub struct Remote {
    tx: Sender<Cmd>,
    wake: RawFd,
}

impl Remote {
    pub fn send(&self, cmd: Cmd) {
        if self.tx.send(cmd).is_ok() {
            unsafe { libc::write(self.wake, [1u8].as_ptr().cast(), 1) };
        }
    }
}

// --------------------------------------------------------------------- app

struct LWidget {
    id: usize,
    w: Widget,
    canvas: Canvas,
    /// Device pixels per widget pixel (screen scale × widget `scale`).
    scale: f32,
    shown: bool,
    next_update: Instant,
    next_anim: Option<Instant>,
    cursor: Pointer,
    /// Typed in: redraw once the waiting events are handled.
    typed: bool,
}

struct Drag {
    id: usize,
    grab: (i32, i32),
    moved: bool,
}

struct App {
    dir: PathBuf,
    backend: Box<dyn Backend>,
    widgets: Vec<LWidget>,
    next_id: usize,
    metrics: Metrics,
    fonts: Fonts,
    images: Images,
    web: Web,
    state: SavedState,
    hidden: bool,
    locked: bool,
    drag: Option<Drag>,
    /// Left button pressed on a clickable element (the click happens on release).
    pressed: Option<usize>,
    update: Option<update::Release>,
    updating: bool,
    watch: Vec<(PathBuf, Option<SystemTime>, u64)>,
    next_watch: Instant,
    queue: VecDeque<(String, String)>,
    remote: Remote,
    tray: Option<tray::Tray>,
    quit: bool,
}

/// When the next update of a widget is due. Slow widgets (>= 0.5 s) are lined
/// up with the clock, so a clock never skips or repeats a second.
fn next_update(update_ms: u32) -> Instant {
    let ms = update_ms.max(16) as u64;
    let delay = if ms >= 500 {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        ms - now % ms + 15
    } else {
        ms
    };
    Instant::now() + Duration::from_millis(delay)
}

impl App {
    fn notify(&self, title: &str, text: &str, warning: bool) {
        sys::notify(title, text, warning);
    }

    fn index_of(&self, id: usize) -> Option<usize> {
        self.widgets.iter().position(|w| w.id == id)
    }

    fn index_by_name(&self, name: &str) -> Option<usize> {
        self.widgets.iter().position(|w| w.w.cfg.name == name)
    }

    fn spec(&self, w: &Widget) -> Spec {
        let cfg = &w.cfg;
        let [x, y] = self.state.positions.get(&cfg.name).copied().unwrap_or([cfg.x, cfg.y]);
        let s = cfg.scale.max(0.1);
        Spec {
            name: cfg.name.clone(),
            pos: (x, y),
            size: (((cfg.width as f32 * s).round() as u32).max(1), ((cfg.height as f32 * s).round() as u32).max(1)),
            z: cfg.z,
            click_through: cfg.click_through,
            blur: cfg.background.as_ref().filter(|b| b.blur != crate::config::Blur::None).map(|b| b.radius * s),
            output: self.state.outputs.get(&cfg.name).cloned(),
            keyboard: w.has_inputs(),
        }
    }

    fn device_size(w: &Widget, scale: f32) -> (u32, u32) {
        (((w.cfg.width as f32 * scale).round() as u32).max(1), ((w.cfg.height as f32 * scale).round() as u32).max(1))
    }

    fn load(&mut self) {
        for w in self.widgets.drain(..) {
            self.backend.destroy(w.id);
        }
        self.drag = None;
        self.pressed = None;
        self.images.clear();
        self.metrics.reset_wants();
        crate::log::reset_seen();
        let (cfgs, mut errors) = crate::config::load_dir(&self.dir);
        let mut jobs = Vec::new();
        for cfg in cfgs {
            let (mut w, errs) = Widget::new(cfg, &self.metrics);
            errors.extend(errs);
            jobs.extend(w.web_jobs(&self.metrics, &self.web));
            let shown = !self.state.hidden.contains(&w.cfg.name);
            let id = self.next_id;
            self.next_id += 1;
            let spec = self.spec(&w);
            if !self.backend.create(id, &spec) {
                errors.push(format!("[{}] could not create its window", w.cfg.name));
                continue;
            }
            let scale = self.backend.scale(id) * w.cfg.scale.max(0.1);
            let (dw, dh) = Self::device_size(&w, scale);
            let Some(canvas) = Canvas::new(dw, dh) else { continue };
            self.backend.set_visible(id, shown && !self.hidden);
            self.widgets.push(LWidget {
                id,
                w,
                canvas,
                scale,
                shown,
                next_update: Instant::now(),
                next_anim: None,
                cursor: Pointer::Arrow,
                typed: false,
            });
        }
        self.web.set_jobs(jobs);
        for e in &errors {
            crate::log::log(e);
        }
        if let Some(first) = errors.first() {
            let more = if errors.len() > 1 { format!("\n(+{} more, see breezedesk.log)", errors.len() - 1) } else { String::new() };
            self.notify("Breezedesk: widget error", &format!("{first}{more}"), true);
        }
        self.watch = snapshot(&self.dir);
        self.metrics.refresh();
        for i in 0..self.widgets.len() {
            self.ensure_visible(i);
            self.paint(i, true);
        }
        self.refresh_tray();
    }

    /// Brings a widget back if it is (almost) entirely off-screen, e.g. after a
    /// monitor was disconnected. The saved position is kept.
    fn ensure_visible(&mut self, i: usize) {
        let id = self.widgets[i].id;
        let (Some(r), Some(work)) = (self.backend.rect(id), self.backend.work_area(id)) else { return };
        let ix = ((r.x + r.w).min(work.x + work.w) - r.x.max(work.x)).max(0);
        let iy = ((r.y + r.h).min(work.y + work.h) - r.y.max(work.y)).max(0);
        if ix * iy * 4 >= r.w * r.h || (ix >= 40 && iy >= 40) {
            return;
        }
        let x = r.x.clamp(work.x, (work.x + work.w - r.w).max(work.x));
        let y = r.y.clamp(work.y, (work.y + work.h - r.h).max(work.y));
        self.backend.move_to(id, x, y);
    }

    fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        for i in 0..self.widgets.len() {
            let (id, shown) = (self.widgets[i].id, self.widgets[i].shown);
            self.backend.set_visible(id, !hidden && shown);
            if !hidden && shown {
                self.widgets[i].canvas.invalidate();
                self.paint(i, true);
            }
        }
        self.refresh_tray();
    }

    fn toggle_widget(&mut self, name: &str) {
        let Some(i) = self.index_by_name(name) else { return };
        let shown = !self.widgets[i].shown;
        self.widgets[i].shown = shown;
        if shown {
            self.state.hidden.remove(name);
        } else {
            self.state.hidden.insert(name.to_string());
        }
        save_state(&self.dir, &self.state);
        self.backend.set_visible(self.widgets[i].id, shown && !self.hidden);
        if shown {
            self.widgets[i].canvas.invalidate();
            self.paint(i, true);
        }
        self.refresh_tray();
    }

    /// `update` = recompute data (timer); otherwise only redraw (hover, animation).
    fn paint(&mut self, i: usize, update: bool) {
        if self.hidden || !self.widgets[i].shown {
            return; // no CPU spent on invisible widgets
        }
        let lw = &mut self.widgets[i];
        if update {
            self.metrics.refresh();
            lw.w.update(&self.metrics, &self.web);
            let acts = std::mem::take(&mut lw.w.pending_actions);
            let name = lw.w.cfg.name.clone();
            self.queue.extend(acts.into_iter().map(|a| (name.clone(), a)));
        }
        let cfg = &lw.w.cfg;
        let opacity = if lw.w.mouse_over { cfg.hover_opacity.unwrap_or(cfg.opacity) } else { cfg.opacity };
        let changed = lw.canvas.draw(&mut lw.w, &self.metrics, &self.web, &mut self.fonts, &mut self.images, lw.scale, update, opacity);
        lw.next_anim = match (lw.canvas.animating, lw.next_anim) {
            (false, _) => None,
            (true, Some(t)) => Some(t),
            (true, None) => Some(Instant::now() + Duration::from_millis(16)),
        };
        if changed {
            self.backend.present(lw.id, &lw.canvas.pixmap, opacity);
        }
    }

    /// The device scale of a widget changed (moved to another monitor, or the
    /// display scaling changed).
    fn rescale(&mut self, i: usize) {
        let lw = &mut self.widgets[i];
        let scale = self.backend.scale(lw.id) * lw.w.cfg.scale.max(0.1);
        if (scale - lw.scale).abs() < 1e-3 {
            return;
        }
        lw.scale = scale;
        let (w, h) = Self::device_size(&lw.w, scale);
        if let Some(mut c) = Canvas::new(w, h) {
            c.animating = lw.canvas.animating;
            lw.canvas = c;
        }
        self.paint(i, false);
    }

    /// Mouse position (device pixels in the widget) → hover state; redraws if it changed.
    fn hover(&mut self, i: usize, pos: Option<(f64, f64)>) {
        let s = self.widgets[i].scale;
        let id = self.widgets[i].id;
        let w = &mut self.widgets[i].w;
        let local = pos.map(|(x, y)| (x as f32 / s, y as f32 / s));
        let cursor = match local.and_then(|(x, y)| w.clickable_at(x, y)).map(|el| &w.cfg.elements[el]) {
            Some(el) if matches!(el.kind, Kind::Input { .. }) => Pointer::Text,
            Some(el) if !el.on_click.is_empty() => Pointer::Hand,
            _ => Pointer::Arrow,
        };
        if cursor != self.widgets[i].cursor {
            self.widgets[i].cursor = cursor;
            self.backend.set_cursor(id, cursor);
        }
        let w = &mut self.widgets[i].w;
        if !w.has_hover_effects() {
            return;
        }
        let (over, el) = match local {
            Some((x, y)) => (true, w.element_at(x, y)),
            None => (false, None),
        };
        if over != w.mouse_over || el != w.hovered {
            w.mouse_over = over;
            w.hovered = el;
            self.paint(i, false);
        }
    }

    /// Runs the widget's action for a click; false if there is none.
    fn mouse(&mut self, i: usize, x: f64, y: f64, button: Mouse) -> bool {
        let s = self.widgets[i].scale;
        let w = &self.widgets[i].w;
        let (lx, ly) = (x as f32 / s, y as f32 / s);
        let found = match button {
            Mouse::Left | Mouse::Middle => w.clickable_at(lx, ly),
            _ => w.element_at(lx, ly),
        };
        let Some(el) = found else { return false };
        let list = w.actions(el, button, &self.metrics, &self.web);
        if list.is_empty() {
            return false;
        }
        let name = w.cfg.name.clone();
        self.queue.extend(list.into_iter().map(|a| (name.clone(), a)));
        true
    }

    /// Where a dragged widget goes: the mouse position minus where it was
    /// grabbed, snapped to the screen edges and neighbouring widgets.
    fn drag_to(&mut self, i: usize, root: (i32, i32), free: bool) {
        let Some(d) = &self.drag else { return };
        let id = self.widgets[i].id;
        let Some(me) = self.backend.rect(id) else { return };
        let (mut x, mut y) = (root.0 - d.grab.0, root.1 - d.grab.1);
        if !free {
            if let Some(work) = self.backend.work_area(id) {
                let out = self.backend.output_of(id);
                let others: Vec<Rect> = self
                    .widgets
                    .iter()
                    .filter(|o| o.id != id && o.shown && self.backend.output_of(o.id) == out)
                    .filter_map(|o| self.backend.rect(o.id))
                    .collect();
                let unit = self.backend.screen_scale(id) * self.widgets[i].w.cfg.scale.max(0.1);
                let target = Rect { x, y, w: me.w, h: me.h };
                (x, y) = crate::snap::snap(target, work, &others, (SNAP * unit) as i32, (4.0 * unit) as i32);
            }
        }
        if (x, y) != (me.x, me.y) {
            self.backend.move_to(id, x, y);
            if let Some(d) = &mut self.drag {
                d.moved = true;
            }
        }
    }

    fn end_drag(&mut self) {
        let Some(d) = self.drag.take() else { return };
        let Some(i) = self.index_of(d.id) else { return };
        if !d.moved {
            return;
        }
        let name = self.widgets[i].w.cfg.name.clone();
        if let Some(r) = self.backend.rect(d.id) {
            self.state.positions.insert(name.clone(), [r.x, r.y]);
        }
        if let Some(out) = self.backend.output_of(d.id) {
            self.state.outputs.insert(name, out);
        }
        save_state(&self.dir, &self.state);
    }

    fn on_event(&mut self, ev: Event) {
        match ev {
            Event::Motion { id, x, y, root, free } => {
                let Some(i) = self.index_of(id) else { return };
                if self.drag.as_ref().is_some_and(|d| d.id == id) {
                    self.drag_to(i, root, free);
                    return;
                }
                self.hover(i, Some((x, y)));
            }
            Event::Leave { id } => {
                if let Some(i) = self.index_of(id) {
                    if self.drag.is_none() {
                        self.hover(i, None);
                    }
                }
            }
            Event::Button { id, x, y, root, button, pressed } => {
                let Some(i) = self.index_of(id) else { return };
                let s = self.widgets[i].scale;
                match (button, pressed) {
                    (1, true) => {
                        if self.widgets[i].w.focus_at(x as f32 / s, y as f32 / s) {
                            if self.widgets[i].w.focus.is_some() {
                                self.backend.focus(id);
                            }
                            self.paint(i, false);
                        }
                        let w = &self.widgets[i].w;
                        if w.clickable_at(x as f32 / s, y as f32 / s).is_some() {
                            self.pressed = Some(id);
                        } else if w.cfg.draggable && !self.locked {
                            if let Some(r) = self.backend.rect(id) {
                                self.drag = Some(Drag { id, grab: (root.0 - r.x, root.1 - r.y), moved: false });
                            }
                        }
                    }
                    (1, false) => {
                        if self.drag.is_some() {
                            self.end_drag();
                        } else if self.pressed.take() == Some(id) {
                            self.mouse(i, x, y, Mouse::Left);
                        }
                    }
                    (2, false) => {
                        self.mouse(i, x, y, Mouse::Middle);
                    }
                    // No action on the element: the settings (editor), like the
                    // right-click menu on Windows.
                    (3, false) if !self.mouse(i, x, y, Mouse::Right) => self.on_cmd(Cmd::Editor),
                    _ => {}
                }
            }
            Event::Scroll { id, x, y, up } => {
                if let Some(i) = self.index_of(id) {
                    self.mouse(i, x, y, if up { Mouse::ScrollUp } else { Mouse::ScrollDown });
                }
            }
            Event::Key { id, key } => {
                let Some(i) = self.index_of(id) else { return };
                if let Some(list) = self.widgets[i].w.key(key, &self.metrics, &self.web) {
                    let name = self.widgets[i].w.cfg.name.clone();
                    self.queue.extend(list.into_iter().map(|a| (name.clone(), a)));
                    self.widgets[i].typed = true;
                }
            }
            Event::Unfocused { id } => {
                if let Some(i) = self.index_of(id) {
                    if self.widgets[i].w.blur() {
                        self.paint(i, false);
                    }
                }
            }
            Event::Rescale { id } => {
                if let Some(i) = self.index_of(id) {
                    self.rescale(i);
                }
            }
            Event::Closed { id } => {
                // Re-create it (on another output if its own is gone).
                let Some(i) = self.index_of(id) else { return };
                self.backend.destroy(id);
                let spec = Spec { output: None, ..self.spec(&self.widgets[i].w) };
                let new_id = self.next_id;
                self.next_id += 1;
                if self.backend.create(new_id, &spec) {
                    self.widgets[i].id = new_id;
                    self.backend.set_visible(new_id, self.widgets[i].shown && !self.hidden);
                    self.widgets[i].canvas.invalidate();
                    self.rescale(i);
                    self.paint(i, false);
                }
            }
            Event::Outputs => {
                for i in 0..self.widgets.len() {
                    self.rescale(i);
                    self.ensure_visible(i);
                }
            }
        }
    }

    // ---------------------------------------------------------- actions

    fn process_actions(&mut self) {
        for _ in 0..256 {
            let Some((widget, text)) = self.queue.pop_front() else { return };
            let action = match actions::parse(&text) {
                Ok(a) => a,
                Err(e) => {
                    crate::log::log(format!("[{widget}] {e}"));
                    continue;
                }
            };
            match action {
                Action::Open { target, args } => {
                    // Paths relative to the widgets folder work too.
                    let p = self.dir.join(&target);
                    let target = if !target.contains("://") && Path::new(&target).is_relative() && p.exists() {
                        p.to_string_lossy().into_owned()
                    } else {
                        target
                    };
                    sys::open(&target, args.as_deref());
                }
                Action::Key(k) => sys::media_key(k),
                Action::Exit => self.quit = true,
                Action::Reload => self.load(),
                Action::Hide => self.set_hidden(true),
                Action::Show => self.set_hidden(false),
                Action::Toggle => self.set_hidden(!self.hidden),
                Action::ToggleWidget(name) => self.toggle_widget(&name),
                Action::Refresh => {
                    if let Some(i) = self.index_by_name(&widget) {
                        self.paint(i, true);
                    }
                }
                Action::Set(name, src, save) => {
                    if let Some(i) = self.index_by_name(&widget) {
                        if let Err(e) = self.widgets[i].w.set_var(&name, &src, save, &self.metrics, &self.web) {
                            crate::log::log(format!("[{widget}] !set: {e}"));
                        }
                        self.paint(i, true);
                    }
                }
                Action::Lua(f) => {
                    if let Some(i) = self.index_by_name(&widget) {
                        if let Err(e) = self.widgets[i].w.call_lua(&f, &self.metrics, &self.web) {
                            crate::log::log(format!("[{widget}] !lua:{f}: {e}"));
                        }
                        let acts = std::mem::take(&mut self.widgets[i].w.pending_actions);
                        self.queue.extend(acts.into_iter().map(|a| (widget.clone(), a)));
                        self.paint(i, true);
                    }
                }
            }
        }
    }

    // --------------------------------------------------------- commands

    fn on_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Toggle => self.set_hidden(!self.hidden),
            Cmd::Show => self.set_hidden(false),
            Cmd::Activate => {
                self.set_hidden(false);
                self.notify("Breezedesk", "Breezedesk is already running. Use the tray icon or the editor to manage your widgets.", false);
            }
            Cmd::Hide => self.set_hidden(true),
            Cmd::ToggleWidget(name) => self.toggle_widget(&name),
            Cmd::Lock => {
                self.locked = !self.locked;
                let mut s = sys::settings();
                s.lock_positions = self.locked;
                sys::save_settings(&s);
                self.refresh_tray();
            }
            Cmd::Reload => self.load(),
            Cmd::OpenFolder => sys::open(&self.dir.to_string_lossy(), None),
            Cmd::Editor => open_editor(&self.dir),
            Cmd::Gallery => sys::open(crate::package::GALLERY_URL, None),
            Cmd::Examples => {
                let n = crate::install_examples(&self.dir);
                let msg = if n == 0 { "All examples are already installed.".to_string() } else { format!("{n} example files added.") };
                self.notify("Breezedesk", &msg, false);
                self.load();
            }
            Cmd::OpenLog => {
                if let Some(p) = crate::log::path() {
                    sys::open(&p.to_string_lossy(), None);
                }
            }
            Cmd::Autostart => {
                sys::set_autostart(!sys::autostart_enabled());
                self.refresh_tray();
            }
            Cmd::AutoUpdate => {
                let mut s = sys::settings();
                s.auto_update = !s.auto_update;
                sys::save_settings(&s);
                self.refresh_tray();
            }
            Cmd::CheckUpdate => check_for_update(self.remote.clone(), true),
            Cmd::Update => {
                if let Some(rel) = self.update.clone() {
                    self.start_update(rel);
                }
            }
            Cmd::Quit => self.quit = true,
            Cmd::Status(reply) => {
                let _ = reply.send(self.status_json());
            }
            Cmd::UpdateFound(rel, manual) => {
                let v = update::fmt(rel.version);
                self.update = Some(rel.clone());
                self.refresh_tray();
                if sys::is_installed() && !update::DEV_BUILD && (manual || sys::settings().auto_update) {
                    self.start_update(rel);
                } else {
                    let how = if sys::is_installed() { "use Update in the tray menu or the editor" } else { "download it from GitHub" };
                    self.notify("Breezedesk update available", &format!("Breezedesk {v} is available: {how}."), false);
                }
            }
            Cmd::UpdateNone => {
                let v = update::fmt(update::current());
                self.notify("Breezedesk", &format!("Breezedesk is up to date ({v})."), false);
            }
            Cmd::UpdateReady(script) => {
                self.notify("Breezedesk", "Installing the update. Breezedesk will restart in a moment.", false);
                let pid = std::process::id().to_string();
                let args = [script.to_string_lossy().into_owned(), "--update".into(), "--wait".into(), pid];
                if sys::spawn("sh", &args) {
                    self.quit = true; // the script replaces and restarts us
                } else {
                    self.updating = false;
                    self.notify("Breezedesk update failed", "Could not start the installer.", true);
                }
            }
            Cmd::UpdateFailed(e) => {
                self.updating = false;
                self.notify("Breezedesk update failed", &e, true);
            }
        }
    }

    /// Installed copies download and install; others open the release page.
    fn start_update(&mut self, rel: update::Release) {
        if sys::is_installed() && !update::DEV_BUILD {
            if !self.updating {
                self.updating = true;
                self.notify("Breezedesk", &format!("Downloading Breezedesk {}...", update::fmt(rel.version)), false);
                download_update(self.remote.clone(), rel);
            }
        } else {
            sys::open(&rel.page, None);
        }
    }

    fn status_json(&self) -> String {
        let widgets: Vec<serde_json::Value> =
            self.widgets.iter().map(|w| serde_json::json!({ "name": w.w.cfg.name, "shown": w.shown })).collect();
        serde_json::json!({
            "version": update::fmt(update::current()),
            "backend": self.backend.name(),
            "hidden": self.hidden,
            "locked": self.locked,
            "autostart": sys::autostart_enabled(),
            "auto_update": sys::settings().auto_update,
            "update": self.update.as_ref().map(|r| update::fmt(r.version)),
            "widgets": widgets,
        })
        .to_string()
    }

    fn refresh_tray(&self) {
        let Some(t) = &self.tray else { return };
        t.set(tray::Status {
            hidden: self.hidden,
            locked: self.locked,
            autostart: sys::autostart_enabled(),
            auto_update: sys::settings().auto_update,
            update: self.update.as_ref().map(|r| update::fmt(r.version)),
            widgets: self.widgets.iter().map(|w| (w.w.cfg.name.clone(), w.shown)).collect(),
        });
    }

    // ------------------------------------------------------------ timers

    fn run_timers(&mut self) {
        let now = Instant::now();
        for i in 0..self.widgets.len() {
            if i >= self.widgets.len() {
                break; // an action reloaded the widgets
            }
            if self.widgets[i].next_update <= now {
                self.widgets[i].next_update = next_update(self.widgets[i].w.cfg.update_ms);
                self.paint(i, true);
            } else if self.widgets[i].next_anim.is_some_and(|t| t <= now) {
                self.widgets[i].next_anim = Some(now + Duration::from_millis(16));
                self.paint(i, false);
            }
        }
        if self.next_watch <= now {
            self.next_watch = now + Duration::from_secs(1);
            self.widgets.iter().for_each(|w| w.w.store.borrow_mut().flush_due());
            if snapshot(&self.dir) != self.watch {
                self.load();
            }
        }
    }

    /// How long the loop may sleep.
    fn timeout(&self) -> Duration {
        let mut next = self.next_watch;
        for w in &self.widgets {
            if !w.shown || self.hidden {
                continue;
            }
            next = next.min(w.next_update);
            if let Some(t) = w.next_anim {
                next = next.min(t);
            }
        }
        if let Some(t) = self.backend.next_repeat() {
            next = next.min(t);
        }
        next.saturating_duration_since(Instant::now())
    }
}

// ------------------------------------------------------------------ updates

fn check_for_update(remote: Remote, manual: bool) {
    std::thread::spawn(move || match update::check() {
        Ok(Some(rel)) => remote.send(Cmd::UpdateFound(rel, manual)),
        Ok(None) => {
            if manual {
                remote.send(Cmd::UpdateNone);
            }
        }
        Err(e) => {
            crate::log::log(format!("update check: {e}"));
            if manual {
                remote.send(Cmd::UpdateFailed(e));
            }
        }
    });
}

/// Downloads and unpacks the new version; its install.sh does the rest.
fn download_update(remote: Remote, rel: update::Release) {
    std::thread::spawn(move || {
        let run = || -> Result<PathBuf, String> {
            let archive = update::download(&rel)?;
            let dir = archive.with_extension("").with_extension("d");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let ok = std::process::Command::new("tar")
                .arg("-xzf")
                .arg(&archive)
                .arg("-C")
                .arg(&dir)
                .status()
                .map_err(|e| format!("tar: {e}"))?
                .success();
            if !ok {
                return Err("could not unpack the update".into());
            }
            // The archive holds one folder (breezedesk/) with install.sh inside.
            let script = std::fs::read_dir(&dir)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path().join("install.sh"))
                .chain(std::iter::once(dir.join("install.sh")))
                .find(|p| p.exists())
                .ok_or("the update has no install.sh")?;
            Ok(script)
        };
        match run() {
            Ok(script) => remote.send(Cmd::UpdateReady(script)),
            Err(e) => {
                crate::log::log(format!("update download: {e}"));
                remote.send(Cmd::UpdateFailed(e));
            }
        }
    });
}

/// Starts the visual editor (breezedesk-editor, next to breezedesk).
fn open_editor(dir: &Path) {
    let editor = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("breezedesk-editor")));
    match editor.filter(|p| p.exists()) {
        Some(p) => {
            sys::spawn(&p.to_string_lossy(), &[dir.to_string_lossy().into_owned()]);
        }
        None => sys::notify("Breezedesk", "The editor (breezedesk-editor) was not found next to breezedesk.", true),
    }
}

// --------------------------------------------------------------------- run

fn wake_pipe() -> Option<(RawFd, RawFd)> {
    let mut fds = [0; 2];
    (unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) } == 0).then_some((fds[0], fds[1]))
}

/// True if another Breezedesk answers on the control socket.
/// Tests: is this a command the running app takes?
#[cfg(test)]
pub fn understands(cmd: &str) -> bool {
    cmd == "status" || ipc::parse(cmd).is_some()
}

pub fn running() -> bool {
    ipc::send("ping").is_ok()
}

/// `breezedesk --reload` & co.: forwards a command to the running instance.
pub fn command(cmd: &str) -> Result<String, String> {
    ipc::send(cmd)
}

/// Wakes the running Breezedesk (it shows its widgets and a notification).
fn activate_running() -> bool {
    // Older versions don't know "activate"; "show" still brings the widgets back.
    ipc::send("activate").or_else(|_| ipc::send("show")).is_ok()
}

/// Makes sure only one Breezedesk runs per graphical session. `None`: another
/// one runs (it was woken up), so this copy must exit. Otherwise holds the
/// lock until we exit (an empty `Some(None)` if locking is not possible).
fn single_instance() -> Option<Option<std::fs::File>> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match ipc::lock() {
            // A copy older than the lock may still be running without it.
            Ok(Some(lock)) => return (!activate_running()).then_some(Some(lock)),
            Ok(None) => {
                if activate_running() {
                    return None;
                }
                // Locked but not answering: the owner is still starting, or
                // quitting (the updater starts us as the old process exits).
                if Instant::now() >= until {
                    sys::notify("Breezedesk", "Another Breezedesk is running but does not answer. End it (e.g. `pkill breezedesk`) and start it again.", true);
                    return None;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                eprintln!("single-instance lock: {e}");
                return Some(None); // better to run than to refuse to start
            }
        }
    }
}

pub fn run(dir: PathBuf) {
    let Some(_lock) = single_instance() else {
        eprintln!("Breezedesk is already running.");
        return;
    };
    // After the check: starting the log empties the running copy's file.
    crate::log::init(dir.join("breezedesk.log"));
    let backend = match open_backend() {
        Ok(b) => b,
        Err(e) => {
            let msg = format!("Breezedesk needs a graphical session (Wayland with layer-shell, or X11): {e}");
            crate::log::log(&msg);
            eprintln!("{msg}");
            std::process::exit(1);
        }
    };
    crate::log::log(format!("Breezedesk {} on {}", update::fmt(update::current()), backend.name()));
    let Some((wake_r, wake_w)) = wake_pipe() else {
        eprintln!("could not create a pipe");
        return;
    };
    let (tx, rx): (Sender<Cmd>, Receiver<Cmd>) = channel();
    let remote = Remote { tx, wake: wake_w };
    let _listener = ipc::listen(remote.clone());
    let tray = tray::Tray::spawn(remote.clone());

    let settings = sys::settings();
    let mut app = App {
        dir: dir.clone(),
        backend,
        widgets: Vec::new(),
        next_id: 1,
        metrics: Metrics::new(),
        fonts: Fonts::default(),
        images: Images::default(),
        web: Web::default(),
        state: load_state(&dir),
        hidden: false,
        locked: settings.lock_positions,
        drag: None,
        pressed: None,
        update: None,
        updating: false,
        watch: Vec::new(),
        next_watch: Instant::now() + Duration::from_secs(1),
        queue: VecDeque::new(),
        remote: remote.clone(),
        tray,
        quit: false,
    };
    app.load();

    // Automatic update checks: shortly after start, then every few hours.
    if !update::DEV_BUILD {
        let r = remote.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(20));
            check_for_update(r.clone(), false);
            std::thread::sleep(Duration::from_secs(UPDATE_CHECK_HOURS * 3600));
        });
    }

    // Stop cleanly on Ctrl+C / logout.
    let r = remote.clone();
    std::thread::spawn(move || {
        let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
        unsafe {
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, libc::SIGTERM);
            libc::sigaddset(&mut set, libc::SIGINT);
            libc::sigaddset(&mut set, libc::SIGHUP);
            let mut sig = 0;
            libc::sigwait(&set, &mut sig);
        }
        r.send(Cmd::Quit);
    });

    let mut events = Vec::new();
    while !app.quit {
        let queued = app.backend.prepare();
        let timeout = if queued || !app.queue.is_empty() { Duration::ZERO } else { app.timeout() };
        let mut fds = [
            libc::pollfd { fd: app.backend.fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: wake_r, events: libc::POLLIN, revents: 0 },
        ];
        let ms = timeout.as_millis().min(60_000) as i32 + i32::from(timeout.subsec_micros() % 1000 != 0);
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) };
        let readable = n > 0 && fds[0].revents & libc::POLLIN != 0;
        if n > 0 && fds[0].revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            crate::log::log("the display connection was closed");
            break;
        }
        app.backend.dispatch(readable, &mut events);
        for ev in events.drain(..) {
            app.on_event(ev);
            // Before the next event: Enter must act on the text as it is now,
            // not after keys typed later.
            app.process_actions();
        }
        for i in 0..app.widgets.len() {
            if std::mem::take(&mut app.widgets[i].typed) {
                app.paint(i, false);
            }
        }
        if fds[1].revents & libc::POLLIN != 0 {
            let mut buf = [0u8; 64];
            while unsafe { libc::read(wake_r, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
        }
        while let Ok(cmd) = rx.try_recv() {
            app.on_cmd(cmd);
        }
        app.process_actions();
        app.run_timers();
        app.process_actions();
    }
    for w in app.widgets.drain(..) {
        app.backend.destroy(w.id);
    }
    app.backend.prepare();
    ipc::cleanup();
}

// ------------------------------------------------------------- shared bits

/// A pipe (read end, write end), closed when dropped.
fn pipe() -> Option<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return None;
    }
    unsafe { Some((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))) }
}

/// tiny-skia's premultiplied RGBA → premultiplied BGRA (X11 / wl_shm ARGB8888),
/// with the widget opacity applied.
pub fn to_bgra(src: &[u8], dst: &mut [u8], opacity: u8) {
    if opacity == 255 {
        for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
    } else {
        let o = opacity as u32;
        let m = |v: u8| ((v as u32 * o + 127) / 255) as u8;
        for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            d[0] = m(s[2]);
            d[1] = m(s[1]);
            d[2] = m(s[0]);
            d[3] = m(s[3]);
        }
    }
}

/// The app icon (a tiny bar chart, same design as on Windows) at `s` pixels.
pub fn icon_pixmap(s: u32) -> Option<Pixmap> {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Transform};
    let mut pm = Pixmap::new(s, s)?;
    let f = s as f32 / 16.0; // scale from a 16x16 design
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(Color::from_rgba8(30, 34, 48, 255));
    let path = PathBuilder::from_rect(tiny_skia::Rect::from_xywh(0.5 * f, 0.5 * f, 15.0 * f, 15.0 * f)?);
    let rr = crate::render::rounded_rect(0.5 * f, 0.5 * f, 15.0 * f, 15.0 * f, 3.5 * f).unwrap_or(path);
    pm.fill_path(&rr, &paint, FillRule::Winding, Transform::identity(), None);
    for (x, top, (r, g, b)) in [(3.0, 9.0, (90, 200, 250)), (6.75, 5.0, (90, 200, 250)), (10.5, 7.0, (255, 159, 10))] {
        paint.set_color(Color::from_rgba8(r, g, b, 255));
        if let Some(rect) = tiny_skia::Rect::from_xywh(x * f, top * f, 2.5 * f, (13.0 - top) * f) {
            pm.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }
    Some(pm)
}

/// A rounded rectangle as a list of rectangles (for blur regions).
pub fn rounded_rects(w: i32, h: i32, r: f32) -> Vec<(i32, i32, i32, i32)> {
    let r = (r.max(0.0) as i32).min(w / 2).min(h / 2);
    if r <= 1 {
        return vec![(0, 0, w, h)];
    }
    let mut out = Vec::new();
    for row in 0..r {
        // Inset of this row from the circle.
        let dy = r as f32 - row as f32 - 0.5;
        let inset = r - ((r * r) as f32 - dy * dy).max(0.0).sqrt().round() as i32;
        out.push((inset, row, w - 2 * inset, 1));
        out.push((inset, h - 1 - row, w - 2 * inset, 1));
    }
    out.push((0, r, w, h - 2 * r));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_and_regions() {
        let mut d = [0u8; 4];
        to_bgra(&[10, 20, 30, 40], &mut d, 255);
        assert_eq!(d, [30, 20, 10, 40]);
        to_bgra(&[100, 100, 100, 200], &mut d, 128);
        assert_eq!(d, [50, 50, 50, 100]);
        let rects = rounded_rects(100, 50, 10.0);
        assert!(rects.iter().all(|&(x, y, w, h)| x >= 0 && y >= 0 && x + w <= 100 && y + h <= 50));
        let area: i32 = rects.iter().map(|r| r.2 * r.3).sum();
        assert!(area < 100 * 50 && area > 100 * 50 - 100);
    }
}
