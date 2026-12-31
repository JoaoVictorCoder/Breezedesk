//! Wayland backend: one layer-shell surface per widget (wlr-layer-shell, the
//! protocol panels and docks use). Supported by KDE Plasma, Hyprland, COSMIC,
//! Sway, niri, Wayfire... (not GNOME: it uses the X11 backend through XWayland).
//!
//! "bottom"/"normal" widgets go to the bottom layer (above the wallpaper and
//! desktop icons, below windows), "top" widgets to the top layer. Positions
//! are margins from the top-left corner of the output. Fractional scaling is
//! used when the compositor offers it, so text stays sharp at 125%, 150%...
//! KDE gets blur behind widgets that ask for it; on Hyprland use a layer rule
//! for the "breezedesk" namespace.

use super::keys::{self, Compose, Layout};
use super::{Backend, Event, Pointer, Spec};
use crate::config::ZOrder;
use crate::input::Key;
use crate::snap::Rect;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_relative_pointer,
    delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::protocols::wp::{
        cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        relative_pointer::zv1::client::zwp_relative_pointer_v1::ZwpRelativePointerV1,
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        pointer::{cursor_shape::CursorShapeManager, PointerEvent, PointerEventKind, PointerHandler},
        relative_pointer::{RelativeMotionEvent, RelativePointerHandler, RelativePointerState},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure, SurfaceKind},
        WaylandSurface,
    },
    shm::{
        slot::{Buffer, SlotPool},
        Shm, ShmHandler,
    },
};
use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, RawFd};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use wayland_client::{
    backend::ReadEventsGuard,
    globals::registry_queue_init,
    event_created_child,
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::{self, WlDataOffer},
        wl_keyboard::{self, WlKeyboard},
        wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
    },
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};
use wayland_protocols_plasma::blur::client::{org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager};

/// Namespace of our layer surfaces (for compositor rules, e.g. Hyprland blur).
const NAMESPACE: &str = "breezedesk";

const TEXT_MIME: &str = "text/plain;charset=utf-8";

struct Surf {
    spec: Spec,
    /// Margins from the output's top-left corner (logical pixels).
    pos: (i32, i32),
    layer: Option<LayerSurface>,
    configured: bool,
    /// Device pixels per logical pixel.
    scale: f32,
    frac: Option<WpFractionalScaleV1>,
    viewport: Option<WpViewport>,
    blur: Option<OrgKdeKwinBlur>,
    buffer: Option<Buffer>,
    /// Last frame (BGRA, device size), shown again after (re)mapping.
    frame: Option<(Vec<u8>, u32, u32)>,
    output: Option<wl_output::WlOutput>,
    cursor: Pointer,
    /// Moved, and the compositor has not shown the new position yet: pointer
    /// positions still relative to the old one are skipped (dragging would
    /// otherwise run away).
    moving: Option<std::time::Instant>,
}

/// Everything about typing in text fields. Nothing here is made (nor libxkbcommon
/// loaded) unless a widget has one.
#[derive(Default)]
struct Typing {
    seat: Option<wl_seat::WlSeat>,
    keyboard: Option<WlKeyboard>,
    /// Surface that has the keyboard.
    on: Option<usize>,
    layout: Option<Layout>,
    compose: Option<Compose>,
    /// Key repeat: delay, and time between repeats (None = off).
    rate: Option<(Duration, Duration)>,
    /// Key held down (its code, and when it repeats next).
    held: Option<(u32, Instant)>,
    /// Clipboard: what is offered now, and offers not used yet (the bool says
    /// the offer has text).
    manager: Option<WlDataDeviceManager>,
    device: Option<WlDataDevice>,
    selection: Option<WlDataOffer>,
    offers: Vec<(WlDataOffer, bool)>,
}

struct State {
    registry: RegistryState,
    seat: SeatState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    qh: QueueHandle<State>,
    conn: Connection,
    fractional: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    cursor_shape: Option<CursorShapeManager>,
    blur: Option<OrgKdeKwinBlurManager>,
    pointer: Option<wl_pointer::WlPointer>,
    shape_device: Option<WpCursorShapeDeviceV1>,
    relative: RelativePointerState,
    relative_pointer: Option<ZwpRelativePointerV1>,
    /// Left button held on a surface: the pointer position on the output,
    /// followed with relative motion (surface-local positions are not reliable
    /// while the surface moves: some compositors keep them relative to where
    /// it was when the button was pressed).
    held: Option<(usize, (f64, f64))>,
    enter_serial: u32,
    /// Surface under the pointer.
    pointer_on: Option<usize>,
    keyboard: Typing,
    surfs: HashMap<usize, Surf>,
    events: Vec<Event>,
}

pub struct Wayland {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    guard: Option<ReadEventsGuard>,
}

impl Wayland {
    pub fn open() -> Result<Box<dyn Backend>, String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| "the compositor has no layer-shell".to_string())?;
        let compositor = CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?;
        let shm = Shm::bind(&globals, &qh).map_err(|e| e.to_string())?;
        let pool = SlotPool::new(512 * 512 * 4, &shm).map_err(|e| e.to_string())?;
        let viewporter: Option<WpViewporter> = globals.bind(&qh, 1..=1, ()).ok();
        let fractional: Option<WpFractionalScaleManagerV1> =
            if viewporter.is_some() { globals.bind(&qh, 1..=1, ()).ok() } else { None };
        let mut state = State {
            registry: RegistryState::new(&globals),
            seat: SeatState::new(&globals, &qh),
            outputs: OutputState::new(&globals, &qh),
            compositor,
            layer_shell,
            shm,
            pool,
            qh: qh.clone(),
            conn: conn.clone(),
            fractional,
            viewporter,
            cursor_shape: CursorShapeManager::bind(&globals, &qh).ok(),
            blur: globals.bind(&qh, 1..=1, ()).ok(),
            pointer: None,
            shape_device: None,
            relative: RelativePointerState::bind(&globals, &qh),
            relative_pointer: None,
            held: None,
            enter_serial: 0,
            pointer_on: None,
            keyboard: Typing { manager: globals.bind(&qh, 1..=3, ()).ok(), ..Default::default() },
            surfs: HashMap::new(),
            events: Vec::new(),
        };
        // Learn the outputs and the seat before making surfaces.
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        state.events.clear();
        Ok(Box::new(Wayland { conn, queue, state, guard: None }))
    }
}

impl State {
    fn id_of(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.surfs.iter().find(|(_, s)| s.layer.as_ref().is_some_and(|l| l.wl_surface() == surface)).map(|(id, _)| *id)
    }

    fn output_named(&self, name: &str) -> Option<wl_output::WlOutput> {
        self.outputs.outputs().find(|o| self.outputs.info(o).and_then(|i| i.name).as_deref() == Some(name))
    }

    fn map(&mut self, id: usize) {
        let qh = self.qh.clone();
        let output = self.surfs.get(&id).and_then(|s| s.spec.output.clone()).and_then(|n| self.output_named(&n));
        let Some(s) = self.surfs.get_mut(&id) else { return };
        if s.layer.is_some() {
            return;
        }
        let surface = self.compositor.create_surface(&qh);
        let layer_kind = if s.spec.z == ZOrder::Top { Layer::Top } else { Layer::Bottom };
        let layer = self.layer_shell.create_layer_surface(&qh, surface, layer_kind, Some(NAMESPACE), output.as_ref());
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(s.spec.size.0, s.spec.size.1);
        layer.set_margin(s.pos.1, 0, 0, s.pos.0);
        // Positions are from the output's corner, whatever panels there are.
        layer.set_exclusive_zone(-1);
        // Widgets with text fields get the keyboard when clicked. Before version
        // 4 of the protocol there is only "exclusive", which below the windows
        // means the same but on the top layer would keep the keyboard for good.
        let on_demand = match layer.kind() {
            SurfaceKind::Wlr(l) => l.version() >= 4,
            _ => false,
        };
        layer.set_keyboard_interactivity(match s.spec.keyboard {
            true if on_demand => KeyboardInteractivity::OnDemand,
            true if s.spec.z != ZOrder::Top => KeyboardInteractivity::Exclusive,
            _ => KeyboardInteractivity::None,
        });
        let wl = layer.wl_surface();
        if s.spec.click_through {
            if let Ok(empty) = Region::new(&self.compositor) {
                wl.set_input_region(Some(empty.wl_region()));
            }
        }
        if let (Some(f), Some(v)) = (&self.fractional, &self.viewporter) {
            s.frac = Some(f.get_fractional_scale(wl, &qh, id));
            s.viewport = Some(v.get_viewport(wl, &qh, ()));
        }
        if let (Some(mgr), Some(radius)) = (&self.blur, s.spec.blur) {
            if let Ok(region) = Region::new(&self.compositor) {
                for (x, y, w, h) in super::rounded_rects(s.spec.size.0 as i32, s.spec.size.1 as i32, radius) {
                    region.add(x, y, w, h);
                }
                let blur = mgr.create(wl, &qh, ());
                blur.set_region(Some(region.wl_region()));
                blur.commit();
                s.blur = Some(blur);
            }
        }
        layer.commit();
        s.layer = Some(layer);
        s.configured = false;
    }

    fn unmap(&mut self, id: usize) {
        let Some(s) = self.surfs.get_mut(&id) else { return };
        if let Some(f) = s.frac.take() {
            f.destroy();
        }
        if let Some(v) = s.viewport.take() {
            v.destroy();
        }
        if let Some(b) = s.blur.take() {
            b.release();
        }
        s.layer = None; // destroys the layer surface and its wl_surface
        s.buffer = None;
        s.configured = false;
        s.output = None;
        if self.pointer_on == Some(id) {
            self.pointer_on = None;
        }
        if self.keyboard.on == Some(id) {
            self.keyboard.on = None;
            self.keyboard.held = None;
        }
    }

    /// Shows the last frame.
    fn draw(&mut self, id: usize) {
        let Some(s) = self.surfs.get_mut(&id) else { return };
        let (Some(layer), true, Some((data, w, h))) = (&s.layer, s.configured, &s.frame) else { return };
        let (w, h) = (*w, *h);
        let stride = w as i32 * 4;
        // Reuse the buffer unless the compositor still holds it.
        let reuse = s.buffer.as_ref().is_some_and(|b| b.height() == h as i32 && b.stride() == stride);
        let canvas = match (reuse, s.buffer.as_ref()) {
            (true, Some(b)) => b.canvas(&mut self.pool),
            _ => None,
        };
        if canvas.is_none() {
            match self.pool.create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888) {
                Ok((buffer, _)) => s.buffer = Some(buffer),
                Err(e) => {
                    crate::log::log(format!("wayland: buffer: {e}"));
                    return;
                }
            }
        }
        let Some(buffer) = &s.buffer else { return };
        let Some(canvas) = buffer.canvas(&mut self.pool) else { return };
        canvas[..data.len()].copy_from_slice(data);
        let wl = layer.wl_surface();
        if buffer.attach_to(wl).is_err() {
            return;
        }
        wl.damage_buffer(0, 0, w as i32, h as i32);
        match &s.viewport {
            Some(v) => {
                wl.set_buffer_scale(1);
                v.set_destination(s.spec.size.0 as i32, s.spec.size.1 as i32);
            }
            None => wl.set_buffer_scale((s.scale.round() as i32).max(1)),
        }
        wl.commit();
    }

    fn set_scale(&mut self, id: usize, scale: f32) {
        if let Some(s) = self.surfs.get_mut(&id) {
            if (s.scale - scale).abs() > 1e-3 {
                s.scale = scale;
                self.events.push(Event::Rescale { id });
            }
        }
    }

    fn apply_cursor(&self) {
        let (Some(dev), Some(id)) = (&self.shape_device, self.pointer_on) else { return };
        let shape = match self.surfs.get(&id).map(|s| s.cursor) {
            Some(Pointer::Hand) => Shape::Pointer,
            Some(Pointer::Text) => Shape::Text,
            _ => Shape::Default,
        };
        dev.set_shape(self.enter_serial, shape);
    }

    /// Asks for the keyboard and the clipboard, once a widget has a text field.
    fn use_keyboard(&mut self) {
        let k = &mut self.keyboard;
        let Some(seat) = &k.seat else { return };
        if k.keyboard.is_some() || !self.surfs.values().any(|s| s.spec.keyboard) {
            return;
        }
        k.keyboard = Some(seat.get_keyboard(&self.qh, ()));
        if k.device.is_none() {
            k.device = k.manager.as_ref().map(|m| m.get_data_device(seat, &self.qh, ()));
        }
    }

    fn type_key(&mut self, code: u32) {
        let k = &mut self.keyboard;
        let (Some(id), Some((sym, ctrl, alt))) = (k.on, k.layout.as_ref().and_then(|l| l.key(code))) else { return };
        let key = match keys::translate(k.compose.get_or_insert_with(Compose::new), sym, ctrl, alt) {
            keys::Typed::Key(key) => key,
            keys::Typed::Paste => match self.paste() {
                Some(text) => Key::Text(text),
                None => return,
            },
            keys::Typed::Nothing => return,
        };
        self.events.push(Event::Key { id, key });
    }

    /// The clipboard's text. The app that has it writes it into a pipe: wait
    /// for it a moment, but never hang on an app that does not answer.
    fn paste(&self) -> Option<String> {
        let offer = self.keyboard.selection.as_ref()?;
        let (rx, tx) = super::pipe()?;
        offer.receive(TEXT_MIME.into(), tx.as_fd());
        self.conn.flush().ok()?;
        drop(tx); // or the end of the text would never come
        let (mut out, until) = (Vec::new(), Instant::now() + Duration::from_millis(500));
        while out.len() < keys::MAX_PASTE {
            let left = until.saturating_duration_since(Instant::now()).as_millis() as i32;
            let mut fd = libc::pollfd { fd: rx.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            if left == 0 || unsafe { libc::poll(&mut fd, 1, left) } <= 0 {
                break;
            }
            let mut buf = [0u8; 4096];
            let n = unsafe { libc::read(rx.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
        }
        Some(String::from_utf8_lossy(&out).into_owned())
    }
}

impl Backend for Wayland {
    fn name(&self) -> &'static str {
        "Wayland"
    }

    fn fd(&self) -> RawFd {
        self.conn.backend().poll_fd().as_raw_fd()
    }

    fn prepare(&mut self) -> bool {
        let _ = self.queue.dispatch_pending(&mut self.state);
        let _ = self.conn.flush();
        if !self.state.events.is_empty() {
            return true;
        }
        self.guard = self.queue.prepare_read();
        if self.guard.is_none() {
            let _ = self.queue.dispatch_pending(&mut self.state);
            return true;
        }
        false
    }

    fn dispatch(&mut self, readable: bool, out: &mut Vec<Event>) {
        if let Some(g) = self.guard.take() {
            if readable {
                if let Err(e) = g.read() {
                    crate::log::log(format!("wayland: {e}"));
                }
            }
        }
        if let Err(e) = self.queue.dispatch_pending(&mut self.state) {
            crate::log::log(format!("wayland: {e}"));
        }
        if let (Some((code, at)), Some((_, every))) = (self.state.keyboard.held, self.state.keyboard.rate) {
            let now = Instant::now();
            if at <= now {
                self.state.keyboard.held = Some((code, now + every));
                self.state.type_key(code);
            }
        }
        out.append(&mut self.state.events);
    }

    fn create(&mut self, id: usize, spec: &Spec) -> bool {
        let surf = Surf {
            spec: spec.clone(),
            pos: spec.pos,
            layer: None,
            configured: false,
            scale: 1.0,
            frac: None,
            viewport: None,
            blur: None,
            buffer: None,
            frame: None,
            output: None,
            cursor: Pointer::Arrow,
            moving: None,
        };
        self.state.surfs.insert(id, surf);
        self.state.use_keyboard();
        // Before the first frame: learn the scale of the output.
        let scale = spec.output.as_deref().and_then(|n| self.state.output_named(n)).or_else(|| self.state.outputs.outputs().next());
        if let Some(info) = scale.and_then(|o| self.state.outputs.info(&o)) {
            if let Some(s) = self.state.surfs.get_mut(&id) {
                s.scale = info.scale_factor.max(1) as f32;
            }
        }
        true
    }

    fn destroy(&mut self, id: usize) {
        self.state.unmap(id);
        self.state.surfs.remove(&id);
    }

    fn set_visible(&mut self, id: usize, visible: bool) {
        if visible {
            self.state.map(id);
        } else {
            self.state.unmap(id);
        }
    }

    fn scale(&self, id: usize) -> f32 {
        self.state.surfs.get(&id).map_or(1.0, |s| s.scale)
    }

    fn screen_scale(&self, _id: usize) -> f32 {
        1.0
    }

    fn present(&mut self, id: usize, frame: &Pixmap, opacity: u8) {
        let Some(s) = self.state.surfs.get_mut(&id) else { return };
        let (w, h) = (frame.width(), frame.height());
        let mut data = match s.frame.take() {
            Some((d, _, _)) => d,
            None => Vec::new(),
        };
        data.resize((w * h * 4) as usize, 0);
        super::to_bgra(frame.data(), &mut data, opacity);
        s.frame = Some((data, w, h));
        self.state.draw(id);
    }

    fn rect(&self, id: usize) -> Option<Rect> {
        let s = self.state.surfs.get(&id)?;
        Some(Rect { x: s.pos.0, y: s.pos.1, w: s.spec.size.0 as i32, h: s.spec.size.1 as i32 })
    }

    fn move_to(&mut self, id: usize, x: i32, y: i32) {
        let Some(s) = self.state.surfs.get_mut(&id) else { return };
        s.pos = (x, y);
        if let Some(l) = &s.layer {
            l.set_margin(y, 0, 0, x);
            let wl = l.wl_surface();
            wl.frame(&self.state.qh, wl.clone());
            l.commit();
            s.moving = Some(std::time::Instant::now());
        }
    }

    fn work_area(&self, id: usize) -> Option<Rect> {
        let s = self.state.surfs.get(&id)?;
        let out = s.output.clone().or_else(|| self.state.outputs.outputs().next())?;
        let (w, h) = self.state.outputs.info(&out)?.logical_size?;
        Some(Rect { x: 0, y: 0, w, h })
    }

    fn output_of(&self, id: usize) -> Option<String> {
        let o = self.state.surfs.get(&id)?.output.clone()?;
        self.state.outputs.info(&o)?.name
    }

    fn focus(&mut self, _id: usize) {} // the compositor does it (see `map`)

    fn next_repeat(&self) -> Option<Instant> {
        self.state.keyboard.held.map(|(_, at)| at)
    }

    fn set_cursor(&mut self, id: usize, cursor: Pointer) {
        if let Some(s) = self.state.surfs.get_mut(&id) {
            s.cursor = cursor;
        }
        if self.state.pointer_on == Some(id) {
            self.state.apply_cursor();
        }
    }
}

// ------------------------------------------------------------- handlers

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, factor: i32) {
        // Integer scale: only when fractional scaling is not available.
        if self.fractional.is_some() {
            return;
        }
        if let Some(id) = self.id_of(surface) {
            self.set_scale(id, factor.max(1) as f32);
        }
    }

    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        if let Some(id) = self.id_of(surface) {
            if let Some(s) = self.surfs.get_mut(&id) {
                s.moving = None;
            }
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, output: &wl_output::WlOutput) {
        if let Some(id) = self.id_of(surface) {
            if let Some(s) = self.surfs.get_mut(&id) {
                s.output = Some(output.clone());
            }
        }
    }

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.events.push(Event::Outputs);
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.events.push(Event::Outputs);
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.events.push(Event::Outputs);
    }
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(id) = self.id_of(layer.wl_surface()) {
            self.events.push(Event::Closed { id });
        }
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, _: LayerSurfaceConfigure, _: u32) {
        if let Some(id) = self.id_of(layer.wl_surface()) {
            let first = self.surfs.get(&id).is_some_and(|s| !s.configured);
            if let Some(s) = self.surfs.get_mut(&id) {
                s.configured = true;
            }
            if first {
                self.draw(id);
            }
        }
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer && self.pointer.is_none() {
            if let Ok(p) = self.seat.get_pointer(qh, &seat) {
                self.shape_device = self.cursor_shape.as_ref().map(|m| m.get_shape_device(&p, qh));
                self.relative_pointer = self.relative.get_relative_pointer(&p, qh).ok();
                self.pointer = Some(p);
            }
        }
        if cap == Capability::Keyboard && self.keyboard.seat.is_none() {
            self.keyboard.seat = Some(seat);
            self.use_keyboard();
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard {
            let k = &mut self.keyboard;
            if let Some(kb) = k.keyboard.take().filter(|kb| kb.version() >= 3) {
                kb.release();
            }
            (k.seat, k.held) = (None, None);
            if let Some(id) = k.on.take() {
                self.events.push(Event::Unfocused { id });
            }
        }
        if cap == Capability::Pointer {
            if let Some(d) = self.shape_device.take() {
                d.destroy();
            }
            if let Some(r) = self.relative_pointer.take() {
                r.destroy();
            }
            if let Some(p) = self.pointer.take() {
                p.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for State {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for e in events {
            let Some(id) = self.id_of(&e.surface) else { continue };
            let Some(s) = self.surfs.get_mut(&id) else { continue };
            if s.moving.is_some_and(|t| t.elapsed().as_millis() > 150) {
                s.moving = None; // no frame came: carry on
            }
            let is_motion = matches!(e.kind, PointerEventKind::Motion { .. });
            if is_motion && (s.moving.is_some() || self.held.is_some_and(|(h, _)| h == id)) {
                continue; // see `moving` and `held`
            }
            let (lx, ly) = e.position;
            let (x, y) = (lx * s.scale as f64, ly * s.scale as f64);
            let root = (s.pos.0 + lx.round() as i32, s.pos.1 + ly.round() as i32);
            let button = |b: u32| match b {
                0x110 => Some(1), // BTN_LEFT
                0x112 => Some(2), // BTN_MIDDLE
                0x111 => Some(3), // BTN_RIGHT
                _ => None,
            };
            match e.kind {
                PointerEventKind::Enter { serial } => {
                    self.enter_serial = serial;
                    self.pointer_on = Some(id);
                    self.apply_cursor();
                    self.events.push(Event::Motion { id, x, y, root, free: false });
                }
                PointerEventKind::Leave { .. } => {
                    if self.pointer_on == Some(id) {
                        self.pointer_on = None;
                    }
                    self.events.push(Event::Leave { id });
                }
                PointerEventKind::Motion { .. } => self.events.push(Event::Motion { id, x, y, root, free: false }),
                PointerEventKind::Press { button: b, .. } | PointerEventKind::Release { button: b, .. } => {
                    let pressed = matches!(e.kind, PointerEventKind::Press { .. });
                    if b == 0x110 {
                        self.held = if pressed && self.relative_pointer.is_some() { Some((id, (root.0 as f64, root.1 as f64))) } else { None };
                    }
                    if let Some(button) = button(b) {
                        self.events.push(Event::Button { id, x, y, root, button, pressed });
                    }
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let v = if vertical.discrete != 0 { vertical.discrete as f64 } else { vertical.absolute };
                    if v != 0.0 {
                        self.events.push(Event::Scroll { id, x, y, up: v < 0.0 });
                    }
                }
            }
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(state: &mut Self, _: &WlKeyboard, event: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use wl_keyboard::{Event as E, KeyState, KeymapFormat};
        match event {
            E::Keymap { format: WEnum::Value(KeymapFormat::XkbV1), fd, size } => {
                state.keyboard.layout = Layout::from_fd(fd, size as usize);
                if state.keyboard.layout.is_none() {
                    crate::log::log("no keyboard layout (is libxkbcommon installed?): text fields will not work");
                }
            }
            E::Enter { surface, .. } => {
                let on = state.id_of(&surface);
                state.keyboard.on = on;
                // Leave + enter at once (a keyboard was plugged in...): still here.
                state.events.retain(|e| !matches!(e, Event::Unfocused { id } if Some(*id) == on));
            }
            E::Leave { .. } => {
                state.keyboard.held = None;
                state.keyboard.compose = None;
                if let Some(id) = state.keyboard.on.take() {
                    state.events.push(Event::Unfocused { id });
                }
            }
            E::Key { key, state: WEnum::Value(KeyState::Pressed), .. } => {
                let k = &mut state.keyboard;
                k.held = match (&k.layout, k.rate) {
                    (Some(l), Some((delay, _))) if l.repeats(key) => Some((key, Instant::now() + delay)),
                    _ => k.held, // a modifier: whatever is held goes on
                };
                state.type_key(key);
            }
            E::Key { key, state: WEnum::Value(KeyState::Released), .. } if state.keyboard.held.is_some_and(|(k, _)| k == key) => {
                state.keyboard.held = None;
            }
            E::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                if let Some(l) = &mut state.keyboard.layout {
                    l.modifiers(mods_depressed, mods_latched, mods_locked, group);
                }
            }
            E::RepeatInfo { rate, delay } => {
                state.keyboard.rate = (rate > 0).then(|| (Duration::from_millis(delay.max(0) as u64), Duration::from_millis((1000 / rate as u64).max(10))));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(state: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let k = &mut state.keyboard;
        match event {
            wl_data_device::Event::DataOffer { id } => k.offers.push((id, false)),
            wl_data_device::Event::Selection { id } => {
                if let Some(old) = k.selection.take() {
                    old.destroy();
                }
                for (offer, text) in k.offers.drain(..) {
                    if text && Some(&offer) == id.as_ref() {
                        k.selection = Some(offer);
                    } else {
                        offer.destroy();
                    }
                }
            }
            // Something dragged over a widget: not used.
            wl_data_device::Event::Leave => k.offers.drain(..).for_each(|(o, _)| o.destroy()),
            _ => {}
        }
    }
    event_created_child!(State, WlDataDevice, [wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ())]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(state: &mut Self, offer: &WlDataOffer, event: wl_data_offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            if let Some(o) = state.keyboard.offers.iter_mut().find(|(o, _)| o == offer) {
                o.1 |= mime_type == TEXT_MIME;
            }
        }
    }
}

impl RelativePointerHandler for State {
    fn relative_pointer_motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ZwpRelativePointerV1, _: &wl_pointer::WlPointer, e: RelativeMotionEvent) {
        let Some((id, (rx, ry))) = self.held else { return };
        let Some(s) = self.surfs.get(&id) else { return };
        let (rx, ry) = (rx + e.delta.0, ry + e.delta.1);
        self.held = Some((id, (rx, ry)));
        let (x, y) = ((rx - s.pos.0 as f64) * s.scale as f64, (ry - s.pos.1 as f64) * s.scale as f64);
        self.events.push(Event::Motion { id, x, y, root: (rx.round() as i32, ry.round() as i32), free: false });
    }
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl Dispatch<WpFractionalScaleV1, usize> for State {
    fn event(state: &mut Self, _: &WpFractionalScaleV1, event: wp_fractional_scale_v1::Event, id: &usize, _: &Connection, _: &QueueHandle<Self>) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.set_scale(*id, (scale as f32 / 120.0).max(0.25));
        }
    }
}

wayland_client::delegate_noop!(State: WpFractionalScaleManagerV1);
wayland_client::delegate_noop!(State: WlDataDeviceManager);
wayland_client::delegate_noop!(State: WpViewporter);
wayland_client::delegate_noop!(State: WpViewport);
wayland_client::delegate_noop!(State: OrgKdeKwinBlurManager);
wayland_client::delegate_noop!(State: OrgKdeKwinBlur);

delegate_compositor!(State);
delegate_output!(State);
delegate_shm!(State);
delegate_seat!(State);
delegate_pointer!(State);
delegate_relative_pointer!(State);
delegate_layer!(State);
delegate_registry!(State);
