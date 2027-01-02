//! The live preview: runs a widget with Breezedesk's own engine and draws it
//! into a texture, so the editor shows exactly what the desktop will.
//!
//! Clicks are never run here, and nothing a widget saves is read or written.

use crate::geometry::Shape;
use breezedesk_engine::config::WidgetConfig;
use breezedesk_engine::metrics::Metrics;
use breezedesk_engine::render::{self, Fonts, Images, Layer};
use breezedesk_engine::web::Web;
use breezedesk_engine::widget::{ElState, Widget};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use toml_edit::DocumentMut;

/// Largest texture side, in pixels (a widget file can ask for any size).
const MAX_SIDE: f32 = 4096.0;
/// Zoomed in closer than this many pixels, the picture is just enlarged:
/// drawing it all every time would be slow.
const MAX_AREA: f32 = 5_000_000.0;

/// Reads a widget the way Breezedesk does. The error is Breezedesk's own message.
pub fn parse(text: &str, dir: &Path) -> Result<WidgetConfig, String> {
    let mut cfg: WidgetConfig = toml::from_str(text).map_err(|e| e.message().to_string())?;
    cfg.dir = dir.to_path_buf();
    cfg.data_name = None;
    Ok(cfg)
}

struct Drawn {
    w: Widget,
    tex: Option<TextureHandle>,
    updated: Instant,
}

pub struct Preview {
    m: Metrics,
    web: Web,
    fonts: Fonts,
    images: Images,
    live: Option<Drawn>,
    /// The text `live` was made from, and the part that needs a fresh start when it changes.
    text: String,
    setup: String,
    /// Why the current text can't be shown (the last good picture stays).
    pub error: Option<String>,
    redraw: bool,
    scale: f32,
    /// Downloads start a little after the last change, not at every letter of an address.
    download_at: Option<Instant>,
    thumbs: HashMap<String, Drawn>,
}

impl Preview {
    pub fn new() -> Preview {
        Preview {
            m: Metrics::new(),
            web: Web::default(),
            fonts: Fonts::default(),
            images: Images::default(),
            live: None,
            text: String::new(),
            setup: String::new(),
            error: None,
            redraw: true,
            scale: 0.0,
            download_at: None,
            thumbs: HashMap::new(),
        }
    }

    /// Shows this widget. Cheap when nothing changed.
    pub fn set(&mut self, doc: &DocumentMut, path: &Path) {
        let text = doc.to_string();
        // Variables, scripts and downloads start over; moving or painting an
        // element keeps them running (and the graphs keep their history).
        let part = |k: &str| doc.get(k).map(|i| i.to_string()).unwrap_or_default();
        let setup = format!("{}\n{}\n{}\n{}\n{}", path.display(), part("name"), part("script"), part("variables"), part("web"));
        let other_file = self.setup.lines().next() != setup.lines().next();
        if text == self.text && !other_file {
            return;
        }
        self.text = text;
        if other_file {
            self.live = None;
            self.m.reset_wants();
        }
        let cfg = match parse(&self.text, path.parent().unwrap_or(Path::new("."))) {
            Ok(c) => c,
            Err(e) => {
                self.error = Some(e);
                self.setup = setup;
                self.setup.push('!'); // rebuilt once it is right again
                return;
            }
        };
        self.error = None;
        self.redraw = true;
        match &mut self.live {
            Some(d) if setup == self.setup => {
                for el in &cfg.elements {
                    el.names(&mut |n| self.m.mark(n));
                }
                if let Some(bg) = &cfg.background {
                    bg.color.names(&mut |n| self.m.mark(n));
                }
                // An element added or removed: histories would go to the wrong one.
                if d.w.cfg.elements.len() != cfg.elements.len() {
                    d.w.states = cfg.elements.iter().map(|_| ElState::default()).collect();
                }
                d.w.cfg = cfg;
            }
            live => {
                let (mut w, errors) = Widget::new(cfg, &self.m);
                self.error = errors.into_iter().next();
                self.m.refresh();
                w.update(&self.m, &self.web);
                *live = Some(Drawn { w, tex: None, updated: Instant::now() });
                self.download_at = Some(Instant::now() + Duration::from_millis(1500));
            }
        }
        self.setup = setup;
    }

    /// Nothing is selected: stop measuring.
    pub fn clear(&mut self) {
        if self.live.take().is_some() {
            self.m.reset_wants();
        }
        self.text.clear();
        self.setup.clear();
        self.error = None;
    }

    /// Size of the widget (without its zoom), or None if it can't be shown.
    pub fn size(&self) -> Option<egui::Vec2> {
        self.live.as_ref().map(|d| egui::vec2(d.w.cfg.width as f32, d.w.cfg.height as f32)).filter(|s| s.x > 0.0 && s.y > 0.0)
    }

    /// Where element `i` was drawn, in widget coordinates, and how it is turned now.
    pub fn shape(&self, i: usize) -> Option<Shape> {
        let w = &self.live.as_ref()?.w;
        let b = w.states.get(i)?.bounds?;
        let mut s = Shape::flat(egui::Rect::from_min_max(egui::pos2(b.left(), b.top()), egui::pos2(b.right(), b.bottom())));
        let el = w.cfg.elements.get(i)?;
        if let Some(r) = &el.rotate {
            let deg = r.eval(&w.ctx(&self.m, &self.web)).num() as f32;
            s.angle = if deg.is_finite() { deg } else { 0.0 };
            s.center = el.rotate_center.map_or(s.center, |[x, y]| egui::pos2(x, y));
        }
        Some(s)
    }

    /// A text as the widget shows it now (`{cpu}%` → `12%`).
    pub fn render_text(&self, text: &str) -> Option<String> {
        let d = self.live.as_ref()?;
        Some(breezedesk_engine::expr::Template::parse(text).ok()?.render(&d.w.ctx(&self.m, &self.web)))
    }

    pub fn count(&self) -> usize {
        self.live.as_ref().map_or(0, |d| d.w.states.len())
    }

    /// The picture at `scale` pixels per widget pixel, with fresh data.
    pub fn texture(&mut self, ctx: &egui::Context, scale: f32) -> Option<egui::TextureId> {
        let size = self.size()?;
        let d = self.live.as_mut()?;
        let scale = scale.min(MAX_SIDE / size.x.max(size.y)).min((MAX_AREA / (size.x * size.y)).sqrt());
        if self.download_at.is_some_and(|t| Instant::now() >= t) {
            self.download_at = None;
            self.web.set_jobs(d.w.web_jobs(&self.m, &self.web));
        }
        let sound = d.w.cfg.elements.iter().any(render::is_live);
        if d.updated.elapsed() >= Duration::from_millis(d.w.cfg.update_ms.clamp(200, 1000) as u64) {
            d.updated = Instant::now();
            self.m.refresh();
            d.w.update(&self.m, &self.web);
            self.redraw = true;
        }
        if self.redraw || sound || scale != self.scale || d.tex.is_none() {
            self.scale = scale;
            self.redraw = paint(d, "preview", ctx, scale, &self.m, &self.web, &mut self.fonts, &mut self.images);
        }
        // In the background, once in a while is enough: animations cost CPU.
        if (self.redraw || sound) && ctx.input(|i| i.focused) {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        d.tex.as_ref().map(|t| t.id())
    }

    /// A small picture of a widget that is not a file (templates, new elements).
    pub fn thumb(&mut self, ctx: &egui::Context, id: &str, toml: impl FnOnce() -> String) -> Option<(egui::TextureId, egui::Vec2)> {
        if !self.thumbs.contains_key(id) {
            let (mut w, _) = Widget::new(parse(&toml(), Path::new(".")).ok()?, &self.m);
            // A graph with a past, or its picture would be empty.
            for (st, el) in w.states.iter_mut().zip(&w.cfg.elements) {
                if matches!(el.kind, breezedesk_engine::config::Kind::Graph { .. }) {
                    st.history = (0..200).map(|i| 45.0 + 25.0 * (i as f32 * 0.35).sin() + 12.0 * (i as f32 * 0.9).cos()).collect();
                }
            }
            let long_ago = Instant::now().checked_sub(Duration::from_secs(9)).unwrap_or_else(Instant::now);
            self.thumbs.insert(id.to_string(), Drawn { w, tex: None, updated: long_ago });
        }
        let d = self.thumbs.get_mut(id)?;
        if d.tex.is_none() || d.updated.elapsed() >= Duration::from_secs(1) {
            d.updated = Instant::now();
            self.m.refresh();
            d.w.update(&self.m, &self.web);
            paint(d, id, ctx, 1.0, &self.m, &self.web, &mut self.fonts, &mut self.images);
        }
        d.tex.as_ref().map(|t| (t.id(), egui::vec2(d.w.cfg.width as f32, d.w.cfg.height as f32)))
    }

    /// Frees the small pictures and stops measuring what only they showed.
    pub fn drop_thumbs(&mut self) {
        if !self.thumbs.is_empty() {
            self.thumbs.clear();
            self.m.reset_wants();
            self.setup.push('!');
            self.text.clear();
        }
    }
}

/// Draws a widget into its texture. True while an animation is running.
#[allow(clippy::too_many_arguments)]
fn paint(d: &mut Drawn, name: &str, ctx: &egui::Context, scale: f32, m: &Metrics, web: &Web, fonts: &mut Fonts, images: &mut Images) -> bool {
    let side = |n: u32| ((n as f32 * scale).round() as u32).clamp(1, MAX_SIDE as u32);
    let Some(mut pm) = tiny_skia::Pixmap::new(side(d.w.cfg.width), side(d.w.cfg.height)) else { return false };
    let moving = render::render(&mut d.w, &mut pm, m, web, fonts, images, scale, Layer::All);
    let img = ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
    match &mut d.tex {
        Some(t) => t.set(img, TextureOptions::LINEAR),
        None => d.tex = Some(ctx.load_texture(name, img, TextureOptions::LINEAR)),
    }
    moving
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{i18n, templates};

    /// Every picture shown when choosing, and every shipped widget, can be drawn.
    #[test]
    fn everything_offered_can_be_drawn() {
        let _lang = i18n::test_lock();
        for lang in ["en", "pt"] {
            i18n::set(lang);
            for tp in templates::widget_templates() {
                parse(&templates::widget_toml(tp.id, "w"), Path::new(".")).unwrap_or_else(|e| panic!("{}: {e}", tp.id));
            }
            for c in templates::element_cards() {
                let cfg = parse(&templates::element_sample(c.ty), Path::new(".")).unwrap_or_else(|e| panic!("{}: {e}", c.ty));
                assert!(!cfg.elements.is_empty(), "{}", c.ty);
            }
        }
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
        // The gallery has a folder for each widget.
        let mut dirs = vec![root.join("widgets")];
        dirs.extend(std::fs::read_dir(root.join("gallery")).unwrap().flatten().map(|d| d.path()).filter(|p| p.is_dir()));
        let mut n = 0;
        for f in dirs.iter().flat_map(|d| std::fs::read_dir(d).unwrap().flatten()).map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")) {
            let mut p = Preview::new();
            p.set(&std::fs::read_to_string(&f).unwrap().parse().unwrap(), &f);
            assert!(p.error.is_none() && p.size().is_some(), "{f:?}: {:?}", p.error);
            n += 1;
        }
        assert!(n >= 16, "only {n} widgets found");
    }

    #[test]
    fn keeps_the_last_good_picture() {
        let mut p = Preview::new();
        let doc = |s: &str| s.parse::<DocumentMut>().unwrap();
        p.set(&doc("name = 'a'\nwidth = 90\nheight = 40\n"), Path::new("a.toml"));
        let size = p.size();
        assert!(size.is_some() && p.error.is_none());
        p.set(&doc("name = 'a'\nwidth = 'x'\nheight = 40\n"), Path::new("a.toml"));
        assert!(p.error.is_some() && p.size() == size);
        // Another widget never shows the picture of the previous one.
        p.set(&doc("name = 'b'\nwidth = 'x'\n"), Path::new("b.toml"));
        assert!(p.error.is_some() && p.size().is_none());
    }
}
