//! Draws a widget into an RGBA Pixmap (platform independent).

use crate::config::{Align, ColorSpec, Element, Expr, Kind, Rgba};
use crate::metrics::Metrics;
use crate::web::Web;
use crate::expr::{Env, Value};
use crate::widget::{ElState, Widget};
use std::cell::{Cell, RefCell};
use ab_glyph::{Font as _, FontVec, ScaleFont as _};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform,
};

// ------------------------------------------------------------------ fonts

/// Fonts tried, in order, for characters the chosen font does not have
/// (symbols, emoji...), like Windows itself does.
const FALLBACKS: &[&str] = &[
    "C:/Windows/Fonts/segoeui.ttf",
    "C:/Windows/Fonts/seguisym.ttf",
    "C:/Windows/Fonts/seguiemj.ttf",
    "C:/Windows/Fonts/arial.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
    "/usr/share/fonts/truetype/freefont/FreeMono.ttf",
];

/// Where a rasterized glyph goes, relative to the pen and the baseline
/// (y up, like most font tools).
pub struct GlyphMetrics {
    xmin: i32,
    ymin: i32,
    width: usize,
    height: usize,
    advance_width: f32,
}

/// Loaded font + cache of already rasterized glyphs.
pub struct FontEntry {
    font: FontVec,
    glyphs: HashMap<(char, u32), (GlyphMetrics, Vec<u8>)>,
}

#[derive(Default)]
pub struct Fonts {
    map: HashMap<String, Option<FontEntry>>,
    /// (font, char) → font that actually has the char.
    pick: HashMap<(String, char), Option<String>>,
    /// (font, bold, italic) → (font file, synthesize bold)
    styles: HashMap<(String, bool, bool), (String, bool)>,
}

/// Fallback fonts: the fixed list, plus (outside Windows) installed fonts
/// found by family name.
fn fallbacks() -> &'static [String] {
    static LIST: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        let mut v: Vec<String> = FALLBACKS.iter().map(|s| s.to_string()).collect();
        if cfg!(not(windows)) {
            v.extend(crate::sysfont::fallbacks());
        }
        v
    })
}

impl Fonts {
    /// Loads a font file ("path", or "path#index" for a font inside a collection).
    fn load(&mut self, path: &str) -> Option<&mut FontEntry> {
        self.map
            .entry(path.to_string())
            .or_insert_with(|| {
                let (file, index) = match path.rsplit_once('#') {
                    Some((f, i)) if i.parse::<u32>().is_ok() => (f, i.parse().unwrap_or(0)),
                    _ => (path, 0),
                };
                let bytes = std::fs::read(file).ok()?;
                let font = FontVec::try_from_vec_and_index(bytes, index).ok()?;
                Some(FontEntry { font, glyphs: HashMap::new() })
            })
            .as_mut()
    }

    /// The font to use as "main" font: the requested one, an installed font
    /// with that family name (or similar to that Windows font), or the first
    /// fallback that exists.
    fn main(&mut self, path: &str) -> Option<String> {
        if self.load(path).is_some() {
            return Some(path.to_string());
        }
        if let Some(found) = self.resolved(path, false, false) {
            return Some(found.0);
        }
        fallbacks().iter().find(|p| self.load(p).is_some()).cloned()
    }

    /// A font spec that is not a readable file, looked up among installed fonts.
    fn resolved(&mut self, spec: &str, bold: bool, italic: bool) -> Option<(String, bool)> {
        let key = (format!("?{spec}"), bold, italic);
        if let Some(v) = self.styles.get(&key) {
            return Some(v.clone()).filter(|v| !v.0.is_empty());
        }
        let found = crate::sysfont::resolve(spec, bold, italic).filter(|(k, _)| self.load(k).is_some());
        self.styles.insert(key, found.clone().unwrap_or_default());
        found
    }

    fn font_for(&mut self, main: &str, ch: char) -> Option<String> {
        if let Some(p) = self.pick.get(&(main.to_string(), ch)) {
            return p.clone();
        }
        let has = |fonts: &mut Fonts, p: &str| {
            if !ch.is_whitespace() && !fonts.map.contains_key(p) && cfg!(not(windows)) && crate::sysfont::covers(p, ch) == Some(false) {
                return false; // known not to have it: do not load it
            }
            fonts.load(p).is_some_and(|f| ch.is_whitespace() || f.font.glyph_id(ch).0 != 0)
        };
        let found = std::iter::once(main)
            .chain(fallbacks().iter().map(String::as_str))
            .find(|p| has(self, p))
            .map(str::to_string)
            .or_else(|| Some(main.to_string()));
        self.pick.insert((main.to_string(), ch), found.clone());
        found
    }

    fn glyph(&mut self, main: &str, ch: char, px: f32) -> Option<&(GlyphMetrics, Vec<u8>)> {
        let path = self.font_for(main, ch)?;
        let e = self.load(&path)?;
        let font = &e.font;
        Some(e.glyphs.entry((ch, px.to_bits())).or_insert_with(|| rasterize(font, ch, px)))
    }

    fn line_width(&mut self, main: &str, line: &str, px: f32) -> f32 {
        line.chars().map(|c| self.glyph(main, c, px).map_or(0.0, |g| g.0.advance_width)).sum()
    }

    /// Main font for a style: the bold/italic file next to the regular one
    /// (segoeuib.ttf, arialbd.ttf, DejaVuSans-Bold.ttf...) when it exists.
    /// The flag says the bold must be synthesized.
    pub fn styled(&mut self, path: &str, bold: bool, italic: bool) -> Option<(String, bool)> {
        if (bold || italic) && self.load(path).is_none() {
            if let Some(v) = self.resolved(path, bold, italic) {
                return Some(v);
            }
        }
        let main = self.main(path)?;
        if !bold && !italic {
            return Some((main, false));
        }
        let key = (main.clone(), bold, italic);
        if let Some(v) = self.styles.get(&key) {
            return Some(v.clone());
        }
        let p = std::path::Path::new(&main);
        let (stem, ext) = (
            p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            p.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "ttf".into()),
        );
        let suffixes: &[&str] = match (bold, italic) {
            (true, true) => &["z", "bi", "-BoldItalic", "-BoldOblique", "BoldItalic"],
            (true, false) => &["b", "bd", "-Bold", "Bold"],
            _ => &["i", "-Italic", "-Oblique", "Italic"],
        };
        let found = suffixes
            .iter()
            .map(|suf| p.with_file_name(format!("{stem}{suf}.{ext}")).to_string_lossy().into_owned())
            .find(|c| self.load(c).is_some());
        let v = match found {
            Some(f) => (f, false),
            None => (main, bold),
        };
        self.styles.insert(key, v.clone());
        Some(v)
    }

    /// (ascent, line height) of the main font.
    fn line_metrics(&mut self, main: &str, px: f32) -> (f32, f32) {
        let Some(e) = self.load(main) else { return (px, px * 1.2) };
        let f = e.font.as_scaled(em_scale(&e.font, px));
        (f.ascent(), f.ascent() - f.descent() + f.line_gap())
    }
}

/// `px` is the em size (what "font size" means everywhere).
fn em_scale(font: &FontVec, px: f32) -> ab_glyph::PxScale {
    let upem = font.units_per_em().unwrap_or(1000.0);
    ab_glyph::PxScale::from(px * font.height_unscaled() / upem)
}

/// A glyph's coverage bitmap (one byte per pixel) and where it goes.
fn rasterize(font: &FontVec, ch: char, px: f32) -> (GlyphMetrics, Vec<u8>) {
    let scale = em_scale(font, px);
    let id = font.glyph_id(ch);
    let advance_width = font.as_scaled(scale).h_advance(id);
    let empty = GlyphMetrics { xmin: 0, ymin: 0, width: 0, height: 0, advance_width };
    let Some(og) = font.outline_glyph(id.with_scale_and_position(scale, ab_glyph::point(0.0, 0.0))) else {
        return (empty, Vec::new());
    };
    let b = og.px_bounds();
    let (width, height) = ((b.max.x - b.min.x).max(0.0) as usize, (b.max.y - b.min.y).max(0.0) as usize);
    let mut cov = vec![0u8; width * height];
    og.draw(|x, y, c| {
        let (x, y) = (x as usize, y as usize);
        if x < width && y < height {
            cov[y * width + x] = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    });
    let ymin = -(b.min.y as i32) - height as i32;
    (GlyphMetrics { xmin: b.min.x as i32, ymin, width, height, advance_width }, cov)
}

// ----------------------------------------------------------------- images

/// Decoded images, plus copies already scaled (and rounded) to their final size.
#[derive(Default)]
pub struct Images {
    files: HashMap<PathBuf, Option<Arc<Pixmap>>>,
    scaled: HashMap<(String, u32, u32, u32), Arc<Pixmap>>,
}

impl Images {
    pub fn clear(&mut self) {
        self.files.clear();
        self.scaled.clear();
    }

    /// (cache key, image) for a path or `media:cover`.
    fn source(&mut self, path: &str, w: &Widget, m: &Metrics) -> Option<(String, Arc<Pixmap>)> {
        if path == "media:cover" {
            let info = m.media.info();
            return Some((format!("media:cover#{}", info.cover_id), info.cover?));
        }
        let full = w.cfg.resolve(path);
        let img = self
            .files
            .entry(full.clone())
            .or_insert_with(|| {
                let img = std::fs::read(&full).ok().and_then(|b| crate::media::decode_image(&b)).map(Arc::new);
                if img.is_none() {
                    crate::log::log(format!("[{}] cannot load image {}", w.cfg.name, full.display()));
                }
                img
            })
            .clone()?;
        Some((full.to_string_lossy().into_owned(), img))
    }

    fn scaled(&mut self, key: String, src: &Pixmap, w: u32, h: u32, radius: f32) -> Option<Arc<Pixmap>> {
        if self.scaled.len() > 64 {
            self.scaled.clear();
        }
        let k = (key, w, h, radius.to_bits());
        if let Some(p) = self.scaled.get(&k) {
            return Some(p.clone());
        }
        let mut out = Pixmap::new(w.max(1), h.max(1))?;
        let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
        let t = Transform::from_scale(w as f32 / src.width() as f32, h as f32 / src.height() as f32);
        out.draw_pixmap(0, 0, src.as_ref(), &paint, t, None);
        if radius > 0.0 {
            if let (Some(mut mask), Some(path)) = (Mask::new(w, h), rounded_rect(0.0, 0.0, w as f32, h as f32, radius)) {
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
                out.apply_mask(&mask);
            }
        }
        let out = Arc::new(out);
        self.scaled.insert(k, out.clone());
        Some(out)
    }
}

// ----------------------------------------------------------------- render

/// Which part of a widget to draw. Fast-changing elements (the audio
/// visualizer) are drawn on top of a cached "base" image, so a 30 fps
/// spectrum doesn't redraw the whole widget every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layer {
    All,
    /// Everything except live elements (clears the image first).
    Base,
    /// Only live elements, drawn over what is already there.
    Live,
}

pub fn is_live(el: &Element) -> bool {
    matches!(el.kind, Kind::Spectrum { .. })
}

// ------------------------------------------------------- skipping frames

/// What a frame read from its environment: each variable and host function
/// call with the value it gave. When they all give the same values again, the
/// widget would draw the same picture, so drawing it can be skipped (most
/// seconds, for most widgets: a clock showing minutes, a disk gauge...).
#[derive(Default)]
pub struct Deps {
    vars: Vec<(String, Option<Value>)>,
    calls: Vec<(String, Vec<Value>, Option<Value>)>,
}

impl Deps {
    /// True while every value read by the last frame is still the same.
    pub fn unchanged(&self, env: &dyn Env) -> bool {
        self.vars.iter().all(|(n, v)| env.var(n) == *v) && self.calls.iter().all(|(n, a, v)| env.call(n, a) == *v)
    }
}

/// An environment that remembers what was read through it.
struct Recorder<'a> {
    inner: &'a dyn Env,
    deps: RefCell<Deps>,
    /// False once something that cannot be asked twice was used (`lua()`).
    pure: Cell<bool>,
}

impl Env for Recorder<'_> {
    fn var(&self, name: &str) -> Option<Value> {
        let v = self.inner.var(name);
        let mut d = self.deps.borrow_mut();
        if !d.vars.iter().any(|(n, _)| n == name) {
            d.vars.push((name.to_string(), v.clone()));
        }
        v
    }

    fn call(&self, name: &str, args: &[Value]) -> Option<Value> {
        if name == "lua" {
            // A Lua function may keep state or have side effects: always draw.
            self.pure.set(false);
            return self.inner.call(name, args);
        }
        let v = self.inner.call(name, args);
        let mut d = self.deps.borrow_mut();
        if !d.calls.iter().any(|(n, a, _)| n == name && a == args) {
            d.calls.push((name.to_string(), args.to_vec(), v.clone()));
        }
        v
    }
}

/// Everything a draw call needs besides the element itself.
struct Painter<'a> {
    ctx: &'a dyn Env,
    wd: &'a Widget,
    m: &'a Metrics,
    /// Logical → device pixels (monitor DPI × widget scale).
    s: f32,
    base: Transform,
    now: std::time::Instant,
}

/// Draws a widget at `scale` (the pixmap is `width*scale` × `height*scale`).
/// Returns true while an animation is running (more frames are needed).
#[allow(clippy::too_many_arguments)]
pub fn render(
    w: &mut Widget,
    pm: &mut Pixmap,
    m: &Metrics,
    web: &Web,
    fonts: &mut Fonts,
    images: &mut Images,
    scale: f32,
    layer: Layer,
) -> bool {
    render_recorded(w, pm, m, web, fonts, images, scale, layer).0
}

/// Like [`render`], and also returns what the frame read (`None` when the frame
/// can't be skipped even if those values stay the same).
#[allow(clippy::too_many_arguments)]
pub fn render_recorded(
    w: &mut Widget,
    pm: &mut Pixmap,
    m: &Metrics,
    web: &Web,
    fonts: &mut Fonts,
    images: &mut Images,
    scale: f32,
    layer: Layer,
) -> (bool, Option<Deps>) {
    let s = if scale > 0.0 { scale } else { 1.0 };
    if layer != Layer::Live {
        pm.fill(tiny_skia::Color::TRANSPARENT);
    }
    let mut states = std::mem::take(&mut w.states);
    let mut animating = false;
    let deps;
    {
        let wctx = w.ctx(m, web);
        let ctx = Recorder { inner: &wctx, deps: RefCell::default(), pure: Cell::new(true) };
        let p = Painter { ctx: &ctx, wd: w, m, s, base: Transform::from_scale(s, s), now: std::time::Instant::now() };
        if layer != Layer::Live {
            if let Some(bg) = &w.cfg.background {
                let (ww, wh) = (w.cfg.width as f32, w.cfg.height as f32);
                let inset = if bg.border.is_some() { bg.border_width / 2.0 } else { 0.0 };
                if let Some(path) = rounded_rect(inset, inset, ww - 2.0 * inset, wh - 2.0 * inset, bg.radius) {
                    fill(pm, &path, bg.color.resolve(&ctx), p.base);
                    if let Some(bc) = &bg.border {
                        stroke(pm, &path, bc.resolve(&ctx), bg.border_width, LineCap::Butt, p.base);
                    }
                }
            }
        }
        for (i, el) in w.cfg.elements.iter().enumerate() {
            let live = is_live(el);
            if (layer == Layer::Base && live) || (layer == Layer::Live && !live) {
                continue;
            }
            let st = &mut states[i];
            st.bounds = None;
            if el.visible.as_ref().is_some_and(|v| !v.eval(&ctx).truthy()) {
                continue;
            }
            let hover = w.hovered == Some(i);
            let (b, anim) = p.element(el, hover, w.focus == Some(i), pm, fonts, images, st);
            st.bounds = b;
            animating |= anim;
        }
        deps = ctx.pure.get().then(|| ctx.deps.take());
    }
    w.states = states;
    (animating, deps)
}

/// Where an animation is at `now`: (value, still running).
pub fn anim_value(st: &ElState, ms: u32, now: std::time::Instant) -> (f32, bool) {
    let start = st.anim_start.unwrap_or(now);
    let t = now.saturating_duration_since(start).as_secs_f32() * 1000.0 / ms.max(1) as f32;
    if t >= 1.0 {
        (st.anim_to, false)
    } else {
        let e = 1.0 - (1.0 - t).powi(3);
        (st.anim_from + (st.anim_to - st.anim_from) * e, true)
    }
}

/// Value shown by an animated bar/ring: slides from the old to the new value
/// over `ms` milliseconds (ease-out). Returns (value, still animating).
fn animated(st: &mut ElState, ms: u32, target: f32, now: std::time::Instant) -> (f32, bool) {
    if ms == 0 || st.anim_start.is_none() {
        // No animation, or first frame: show the value directly.
        st.anim_from = target;
        st.anim_to = target;
        st.anim_start = now.checked_sub(std::time::Duration::from_secs(60)).or(Some(now));
        return (target, false);
    }
    let current = |st: &ElState| anim_value(st, ms, now);
    if (target - st.anim_to).abs() > 1e-4 {
        st.anim_from = current(st).0;
        st.anim_to = target;
        st.anim_start = Some(now);
    }
    current(st)
}

impl Painter<'_> {
    fn rotation(&self, el: &Element, b: Rect) -> Transform {
        let deg = el.rotate.as_ref().map_or(0.0, |r| r.eval(self.ctx).num() as f32);
        if deg == 0.0 {
            return self.base;
        }
        let [cx, cy] = el.rotate_center.unwrap_or([b.x() + b.width() / 2.0, b.y() + b.height() / 2.0]);
        self.base.pre_concat(Transform::from_rotate_at(deg, cx, cy))
    }

    fn frac(&self, v: &Expr, min: &Expr, max: &Expr) -> f32 {
        let (v, lo, hi) = (v.eval(self.ctx).num(), min.eval(self.ctx).num(), max.eval(self.ctx).num());
        if hi > lo { ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }

    #[allow(clippy::too_many_arguments)]
    fn element(
        &self,
        el: &Element,
        hover: bool,
        focused: bool,
        pm: &mut Pixmap,
        fonts: &mut Fonts,
        images: &mut Images,
        st: &mut ElState,
    ) -> (Option<Rect>, bool) {
        let ctx = self.ctx;
        let s = self.s;
        let color = |c: &ColorSpec| -> Rgba {
            match (&el.hover_color, hover) {
                (Some(h), true) => h.resolve(ctx),
                _ => c.resolve(ctx),
            }
        };
        let mut animating = false;
        let bounds = (|| -> Option<Rect> {
            match &el.kind {
                Kind::Rect { x, y, w, h, color: c, radius, border, border_width } => {
                    let b = Rect::from_xywh(*x, *y, *w, *h)?;
                    let t = self.rotation(el, b);
                    let path = rounded_rect(*x, *y, *w, *h, *radius)?;
                    fill(pm, &path, color(c), t);
                    if let Some(bc) = border {
                        stroke(pm, &path, bc.resolve(ctx), *border_width, LineCap::Butt, t);
                    }
                    Some(b)
                }
                Kind::Path { x, y, d, color: c, border, border_width } => {
                    let path = d.build(*x, *y)?;
                    let b = path.compute_tight_bounds()?;
                    // A straight line has no height: as thick as it is drawn, to be found by the mouse.
                    let (px, py) = (((border_width - b.width()) / 2.0).max(0.0), ((border_width - b.height()) / 2.0).max(0.0));
                    let b = Rect::from_ltrb(b.left() - px, b.top() - py, b.right() + px, b.bottom() + py)?;
                    let t = self.rotation(el, b);
                    match (c, border) {
                        (Some(c), _) => fill(pm, &path, color(c), t),
                        (None, None) => fill(pm, &path, color(&ColorSpec::Static(Rgba::WHITE)), t),
                        _ => {}
                    }
                    if let Some(bc) = border.as_ref().filter(|_| *border_width > 0.0) {
                        // A line without a filling is the element: it takes the hover color.
                        let bc = if c.is_none() { color(bc) } else { bc.resolve(ctx) };
                        let s = Stroke { width: *border_width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
                        pm.stroke_path(&path, &paint(bc), &s, t, None);
                    }
                    Some(b)
                }
                Kind::Bar { x, y, w, h, value, min, max, color: c, background, radius, vertical } => {
                    let b = Rect::from_xywh(*x, *y, *w, *h)?;
                    let t = self.rotation(el, b);
                    if let Some(path) = rounded_rect(*x, *y, *w, *h, *radius) {
                        fill(pm, &path, background.resolve(ctx), t);
                    }
                    st.anim_px = if *vertical { h } else { w } * s;
                    let (f, anim) = animated(st, el.animate, self.frac(value, min, max), self.now);
                    animating = anim;
                    let path = if *vertical {
                        rounded_rect(*x, y + h * (1.0 - f), *w, h * f, *radius)
                    } else {
                        rounded_rect(*x, *y, w * f, *h, *radius)
                    };
                    if let Some(path) = path {
                        fill(pm, &path, color(c), t);
                    }
                    Some(b)
                }
                Kind::Graph { x, y, w, h, min, max, color: c, fill: fill_color, line_width, step, .. } => {
                    let b = Rect::from_xywh(*x, *y, *w, *h)?;
                    let t = self.rotation(el, b);
                    let (lo, hi) = (min.eval(ctx).num() as f32, max.eval(ctx).num() as f32);
                    let hist = &st.history;
                    if hist.len() >= 2 && hi > lo {
                        let n = hist.len();
                        let pts: Vec<(f32, f32)> = hist
                            .iter()
                            .enumerate()
                            .map(|(i, v)| {
                                let px = x + w - (n - 1 - i) as f32 * step;
                                (px.max(*x), y + h - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * h)
                            })
                            .collect();
                        if let Some(fc) = fill_color {
                            let mut pb = PathBuilder::new();
                            pb.move_to(pts[0].0, y + h);
                            pts.iter().for_each(|&(px, py)| pb.line_to(px, py));
                            pb.line_to(pts[n - 1].0, y + h);
                            pb.close();
                            if let Some(path) = pb.finish() {
                                fill(pm, &path, fc.resolve(ctx), t);
                            }
                        }
                        let mut pb = PathBuilder::new();
                        pb.move_to(pts[0].0, pts[0].1);
                        pts[1..].iter().for_each(|&(px, py)| pb.line_to(px, py));
                        if let Some(path) = pb.finish() {
                            stroke(pm, &path, color(c), *line_width, LineCap::Round, t);
                        }
                    }
                    Some(b)
                }
                Kind::Ring { x, y, radius, thickness, value, min, max, color: c, background, start, sweep, round_caps } => {
                    let r = radius + thickness / 2.0;
                    let b = Rect::from_xywh(x - r, y - r, 2.0 * r, 2.0 * r)?;
                    let t = self.rotation(el, b);
                    let cap = if *round_caps { LineCap::Round } else { LineCap::Butt };
                    if let Some(path) = arc(*x, *y, *radius, *start, *sweep) {
                        stroke(pm, &path, background.resolve(ctx), *thickness, cap, t);
                    }
                    st.anim_px = r * sweep.abs().to_radians() * s;
                    let (f, anim) = animated(st, el.animate, self.frac(value, min, max), self.now);
                    animating = anim;
                    if f > 0.0 {
                        if let Some(path) = arc(*x, *y, *radius, *start, sweep * f) {
                            stroke(pm, &path, color(c), *thickness, cap, t);
                        }
                    }
                    Some(b)
                }
                Kind::Image { x, y, w: iw, h: ih, path, hover_path, radius, opacity } => {
                    let tpl = match (hover, hover_path) {
                        (true, Some(hp)) => hp,
                        _ => path,
                    };
                    let p = tpl.0.render(ctx);
                    if p.is_empty() {
                        return None;
                    }
                    let (key, src) = images.source(&p, self.wd, self.m)?;
                    let (sw, sh) = (src.width() as f32, src.height() as f32);
                    let (dw, dh) = match (iw, ih) {
                        (Some(a), Some(b)) => (*a, *b),
                        (Some(a), None) => (*a, a * sh / sw),
                        (None, Some(b)) => (b * sw / sh, *b),
                        (None, None) => (sw, sh),
                    };
                    let b = Rect::from_xywh(*x, *y, dw, dh)?;
                    let rotated = el.rotate.as_ref().is_some_and(|r| r.eval(ctx).num() != 0.0);
                    let t = self.rotation(el, b).pre_translate(*x, *y).pre_scale(1.0 / s, 1.0 / s);
                    let img = images.scaled(key, &src, (dw * s).round() as u32, (dh * s).round() as u32, radius * s)?;
                    let quality = if rotated { FilterQuality::Bicubic } else { FilterQuality::Nearest };
                    let paint = PixmapPaint { opacity: opacity.clamp(0.0, 1.0), quality, ..Default::default() };
                    pm.draw_pixmap(0, 0, img.as_ref().as_ref(), &paint, t, None);
                    Some(b)
                }
                Kind::Spectrum { x, y, w, h, bars, color: c, gap, radius } => {
                    let b = Rect::from_xywh(*x, *y, *w, *h)?;
                    let t = self.rotation(el, b);
                    let n = (*bars).clamp(1, 256);
                    let bands = self.m.audio.bands(n);
                    let bw = ((w - gap * (n - 1) as f32) / n as f32).max(1.0 / s);
                    let col = color(c);
                    for (i, v) in bands.iter().enumerate() {
                        let bh = (v * h).max(1.0 / s);
                        if let Some(path) = rounded_rect(x + i as f32 * (bw + gap), y + h - bh, bw, bh, radius.min(bh / 2.0)) {
                            fill(pm, &path, col, t);
                        }
                    }
                    Some(b)
                }
                Kind::Calendar { .. } => self.calendar(el, pm, fonts, color),
                Kind::Input { .. } => self.input(el, focused, pm, fonts, st, color),
                Kind::Text { x, y, text, size, color: c, align, font, bold, italic, wrap, max_lines } => {
                    let raw = text.0.render(ctx);
                    let (f, fake_bold) = fonts.styled(font.as_deref().unwrap_or(&self.wd.cfg.font), *bold, *italic)?;
                    let px = size * s;
                    let (_, line_h) = fonts.line_metrics(&f, px);
                    let lines = layout(fonts, &f, &raw, px, wrap.map(|w| w * s), *max_lines);
                    let widths: Vec<f32> = lines.iter().map(|l| fonts.line_width(&f, l, px)).collect();
                    let tw = widths.iter().copied().fold(0.0, f32::max) / s;
                    let th = line_h * lines.len().max(1) as f32 / s;
                    let left = match align {
                        Align::Left => *x,
                        Align::Center => x - tw / 2.0,
                        Align::Right => x - tw,
                    };
                    let b = Rect::from_xywh(left, *y, tw.max(1.0), th.max(1.0))?;
                    let col = color(c);
                    let bold_px = if fake_bold { (px / 28.0).max(0.6) } else { 0.0 };
                    let rotated = el.rotate.as_ref().is_some_and(|r| r.eval(ctx).num() != 0.0);
                    if !rotated {
                        draw_text(pm, fonts, &f, &lines, x * s, y * s, px, col, *align, bold_px);
                    } else {
                        // Rotated text: draw into a small image, then draw that rotated.
                        let mut tmp = Pixmap::new((tw * s).ceil() as u32 + 4, (th * s).ceil() as u32 + 4)?;
                        let ax = 2.0 + match align {
                            Align::Left => 0.0,
                            Align::Center => tw * s / 2.0,
                            Align::Right => tw * s,
                        };
                        draw_text(&mut tmp, fonts, &f, &lines, ax, 2.0, px, col, *align, bold_px);
                        let t = self.rotation(el, b).pre_translate(left, *y).pre_scale(1.0 / s, 1.0 / s).pre_translate(-2.0, -2.0);
                        let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
                        pm.draw_pixmap(0, 0, tmp.as_ref(), &paint, t, None);
                    }
                    Some(b)
                }
            }
        })();
        (bounds, animating)
    }

    /// A text field: box, then the text (or the placeholder) and the caret,
    /// drawn aside so that long text is cut at the edges and scrolls.
    fn input(&self, el: &Element, focused: bool, pm: &mut Pixmap, fonts: &mut Fonts, st: &mut ElState, color: impl Fn(&ColorSpec) -> Rgba) -> Option<Rect> {
        let Kind::Input { x, y, w, h, variable, placeholder, size, color: c, placeholder_color, background, radius, border, focus_color, border_width, .. } =
            &el.kind
        else {
            return None;
        };
        let (s, ctx) = (self.s, self.ctx);
        let b = Rect::from_xywh(*x, *y, *w, *h)?;
        let t = self.rotation(el, b);
        let accent = focus_color.resolve(ctx);
        fill(pm, &rounded_rect(*x, *y, *w, *h, *radius)?, background.resolve(ctx), t);
        let edge = if focused { Some(accent) } else { border.as_ref().map(|c| c.resolve(ctx)) };
        if let (Some(c), Some(path)) = (edge.filter(|_| *border_width > 0.0), rounded_rect(x + border_width / 2.0, y + border_width / 2.0, w - border_width, h - border_width, *radius)) {
            stroke(pm, &path, c, *border_width, LineCap::Butt, t);
        }

        let text = ctx.var(variable).unwrap_or(Value::Null).to_string();
        let f = fonts.styled(&self.wd.cfg.font, false, false)?.0;
        let px = size * s;
        let (_, line_h) = fonts.line_metrics(&f, px);
        // Pen position before each character, and after the last one.
        let mut stops = vec![0.0f32];
        for ch in text.chars() {
            stops.push(stops[stops.len() - 1] + fonts.line_width(&f, ch.encode_utf8(&mut [0; 4]), px));
        }
        let pad = (size * 0.55).min(w / 4.0);
        let caret_w = (1.5 * s).round().max(1.0);
        let (iw, ih) = ((w - 2.0 * pad) * s + caret_w, h * s);
        let caret = stops[self.wd.caret.min(stops.len() - 1)];
        let max = (stops[stops.len() - 1] - (iw - caret_w)).max(0.0);
        // Keep the caret in sight; show the start again when the field is left.
        st.scroll = if focused { st.scroll.clamp((caret - (iw - caret_w)).max(0.0), caret).min(max) } else { 0.0 };
        st.stops = stops.iter().map(|p| x + pad + (p - st.scroll) / s).collect();

        let mut tmp = Pixmap::new(iw.ceil().max(1.0) as u32, ih.ceil().max(1.0) as u32)?;
        let ty = (ih - line_h) / 2.0;
        if text.is_empty() {
            let hint = placeholder.0.render(ctx);
            draw_text(&mut tmp, fonts, &f, &[hint], 0.0, ty, px, placeholder_color.resolve(ctx), Align::Left, 0.0);
        } else {
            draw_text(&mut tmp, fonts, &f, &[text], -st.scroll, ty, px, color(c), Align::Left, 0.0);
        }
        if focused {
            if let Some(r) = Rect::from_xywh((caret - st.scroll).round(), ty.max(0.0), caret_w, line_h.min(ih)) {
                tmp.fill_rect(r, &paint(accent), Transform::identity(), None);
            }
        }
        let rotated = t != self.base;
        let paint = PixmapPaint { quality: if rotated { FilterQuality::Bicubic } else { FilterQuality::Nearest }, ..Default::default() };
        // Not rotated: on whole pixels, so the text stays sharp.
        let t = if rotated {
            t.pre_translate(x + pad, *y).pre_scale(1.0 / s, 1.0 / s)
        } else {
            Transform::from_translate(((x + pad) * s).round(), (y * s).round())
        };
        pm.draw_pixmap(0, 0, tmp.as_ref(), &paint, t, None);
        Some(b)
    }

    fn calendar(&self, el: &Element, pm: &mut Pixmap, fonts: &mut Fonts, color: impl Fn(&ColorSpec) -> Rgba) -> Option<Rect> {
        use chrono::{Datelike, Duration, NaiveDate};
        let Kind::Calendar { x, y, w, h, size, color: c, dim_color, today_color, today_text, header, monday_first, offset } =
            &el.kind
        else {
            return None;
        };
        let b = Rect::from_xywh(*x, *y, *w, *h)?;
        let (s, ctx) = (self.s, self.ctx);
        let loc = crate::locale::system();
        let today = chrono::Local::now().date_naive();
        let months = today.year() * 12 + today.month0() as i32 + offset.eval(ctx).num() as i32;
        let first = NaiveDate::from_ymd_opt(months.div_euclid(12), months.rem_euclid(12) as u32 + 1, 1)?;
        let f = fonts.styled(&self.wd.cfg.font, false, false)?.0;
        let px = size * s;
        let (_, line_h) = fonts.line_metrics(&f, px);
        let rows = 7 + *header as usize;
        let (cw, ch) = (w / 7.0, h / rows as f32);
        let (col, dim, tcol, ttext) = (color(c), dim_color.resolve(ctx), today_color.resolve(ctx), today_text.resolve(ctx));
        let mut text_at = |pm: &mut Pixmap, text: &str, cx: f32, row: usize, c: Rgba| {
            let ty = y + row as f32 * ch + (ch - line_h / s) / 2.0;
            draw_text(pm, fonts, &f, &[text.to_string()], cx * s, ty * s, px, c, Align::Center, 0.0);
        };
        let mut row = 0;
        if *header {
            let title = first.format_localized("%B %Y", loc).to_string();
            let mut title_chars = title.chars();
            let title: String = title_chars.next().map(|c| c.to_uppercase().chain(title_chars).collect()).unwrap_or_default();
            text_at(pm, &title, x + w / 2.0, 0, col);
            row = 1;
        }
        // Weekday names, from a known Sunday (2023-01-01).
        let sunday = NaiveDate::from_ymd_opt(2023, 1, 1)?;
        for i in 0..7 {
            let d = sunday + Duration::days(i + *monday_first as i64);
            let name: String = d.format_localized("%a", loc).to_string().chars().take(3).collect();
            text_at(pm, &name, x + (i as f32 + 0.5) * cw, row, dim);
        }
        let lead = if *monday_first { first.weekday().num_days_from_monday() } else { first.weekday().num_days_from_sunday() };
        let start = first - Duration::days(lead as i64);
        for k in 0..42 {
            let d = start + Duration::days(k);
            let (cx, r) = (x + ((k % 7) as f32 + 0.5) * cw, row + 1 + (k / 7) as usize);
            let in_month = d.month() == first.month();
            let mut c = if in_month { col } else { dim };
            if d == today {
                let rad = cw.min(ch) * 0.46;
                let cy = y + r as f32 * ch + ch / 2.0;
                if let Some(path) = PathBuilder::from_circle(cx, cy, rad) {
                    fill(pm, &path, tcol, self.base);
                }
                c = ttext;
            }
            text_at(pm, &d.day().to_string(), cx, r, c);
        }
        Some(b)
    }
}

/// Splits text into lines: explicit line breaks, then word wrapping at
/// `wrap` pixels, then at most `max_lines` (the last one ends with "…").
fn layout(fonts: &mut Fonts, f: &str, text: &str, px: f32, wrap: Option<f32>, max_lines: Option<usize>) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for para in text.split('\n') {
        let Some(width) = wrap.filter(|w| *w > 0.0) else {
            lines.push(para.to_string());
            continue;
        };
        let mut line = String::new();
        for word in para.split(' ') {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if fonts.line_width(f, &candidate, px) <= width || line.is_empty() && fonts.line_width(f, word, px) <= width {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // A word longer than the line: break it by characters.
            let mut piece = String::new();
            for ch in word.chars() {
                piece.push(ch);
                if fonts.line_width(f, &piece, px) > width && piece.chars().count() > 1 {
                    piece.pop();
                    lines.push(std::mem::take(&mut piece));
                    piece.push(ch);
                }
            }
            line = piece;
        }
        lines.push(line);
    }
    if let Some(max) = max_lines.filter(|m| *m > 0) {
        if lines.len() > max {
            lines.truncate(max);
            let last = lines.last_mut().unwrap();
            let limit = wrap.unwrap_or(f32::MAX);
            last.push('…');
            while last.chars().count() > 1 && fonts.line_width(f, last, px) > limit {
                last.pop();
                last.pop();
                last.push('…');
            }
        }
    }
    lines
}

/// Draws lines of text. Coordinates and size are in device pixels.
#[allow(clippy::too_many_arguments)]
fn draw_text(pm: &mut Pixmap, fonts: &mut Fonts, f: &str, lines: &[String], x: f32, y: f32, px: f32, c: Rgba, align: Align, bold: f32) {
    let (ascent, line_h) = fonts.line_metrics(f, px);
    for (i, line) in lines.iter().enumerate() {
        let lw = fonts.line_width(f, line, px);
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - lw / 2.0,
            Align::Right => x - lw,
        };
        let baseline = y + ascent + i as f32 * line_h;
        for ch in line.chars() {
            let Some((gm, cov)) = fonts.glyph(f, ch, px) else { continue };
            let gx = (pen + gm.xmin as f32).round() as i32;
            let gy = (baseline - gm.ymin as f32 - gm.height as f32).round() as i32;
            blit_coverage(pm, gx, gy, gm.width, gm.height, cov, c);
            if bold > 0.0 {
                // Synthetic bold: the same glyph again, slightly to the right.
                blit_coverage(pm, gx + bold.ceil() as i32, gy, gm.width, gm.height, cov, c);
            }
            pen += gm.advance_width + bold;
        }
    }
}

/// Blends a coverage bitmap (glyph) into the pixmap, with premultiplied alpha.
fn blit_coverage(pm: &mut Pixmap, gx: i32, gy: i32, w: usize, h: usize, cov: &[u8], c: Rgba) {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    for row in 0..h {
        let py = gy + row as i32;
        if !(0..ph).contains(&py) {
            continue;
        }
        for col in 0..w {
            let px = gx + col as i32;
            if !(0..pw).contains(&px) {
                continue;
            }
            let a = cov[row * w + col] as u32 * c.a as u32 / 255;
            if a == 0 {
                continue;
            }
            let i = ((py * pw + px) * 4) as usize;
            let inv = 255 - a;
            data[i] = ((c.r as u32 * a + data[i] as u32 * inv) / 255) as u8;
            data[i + 1] = ((c.g as u32 * a + data[i + 1] as u32 * inv) / 255) as u8;
            data[i + 2] = ((c.b as u32 * a + data[i + 2] as u32 * inv) / 255) as u8;
            data[i + 3] = (a + data[i + 3] as u32 * inv / 255) as u8;
        }
    }
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c.to_skia());
    p.anti_alias = true;
    p
}

fn fill(pm: &mut Pixmap, path: &Path, c: Rgba, t: Transform) {
    pm.fill_path(path, &paint(c), FillRule::Winding, t, None);
}

fn stroke(pm: &mut Pixmap, path: &Path, c: Rgba, width: f32, cap: LineCap, t: Transform) {
    let s = Stroke { width, line_cap: cap, ..Stroke::default() };
    pm.stroke_path(path, &paint(c), &s, t, None);
}

/// Circular arc (degrees, 0 = right, clockwise), built from Bezier segments.
fn arc(cx: f32, cy: f32, r: f32, start: f32, sweep: f32) -> Option<Path> {
    if sweep.abs() < 0.01 || r <= 0.0 {
        return None;
    }
    let segs = (sweep.abs() / 90.0).ceil().max(1.0) as usize;
    let step = sweep.to_radians() / segs as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let mut a = start.to_radians();
    let mut pb = PathBuilder::new();
    pb.move_to(cx + r * a.cos(), cy + r * a.sin());
    for _ in 0..segs {
        let (s0, c0) = a.sin_cos();
        let (s1, c1) = (a + step).sin_cos();
        pb.cubic_to(
            cx + r * (c0 - k * s0),
            cy + r * (s0 + k * c0),
            cx + r * (c1 + k * s1),
            cy + r * (s1 - k * c1),
            cx + r * c1,
            cy + r * s1,
        );
        a += step;
    }
    pb.finish()
}

pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r == 0.0 {
        return Some(PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?));
    }
    let k = 0.552_284_8 * r; // Bezier approximation of an arc
    let (r2, b) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(r2 - r, y);
    pb.cubic_to(r2 - r + k, y, r2, y + r - k, r2, y + r);
    pb.line_to(r2, b - r);
    pb.cubic_to(r2, b - r + k, r2 - r + k, b, r2 - r, b);
    pb.line_to(x + r, b);
    pb.cubic_to(x + r - k, b, x, b - r + k, x, b - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scene {
        w: Widget,
        m: Metrics,
        web: Web,
        fonts: Fonts,
        images: Images,
        pm: Pixmap,
        scale: f32,
    }

    /// The fixed test font, as a file.
    fn font() -> String {
        static FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let p = FILE.get_or_init(|| {
            let p = std::env::temp_dir().join(format!("breezedesk-test-font-{}.ttf", std::process::id()));
            std::fs::write(&p, epaint_default_fonts::UBUNTU_LIGHT).unwrap();
            p
        });
        p.to_string_lossy().replace('\\', "/")
    }

    impl Scene {
        /// A 100x100 widget with the given TOML.
        fn new(src: &str, scale: f32) -> Scene {
            let cfg = toml::from_str(&format!("name = 't'\nwidth = 100\nheight = 100\nfont = '{}'\n{src}", font())).unwrap();
            let m = Metrics::new();
            let (w, errors) = Widget::new(cfg, &m);
            assert!(errors.is_empty(), "{errors:?}");
            let side = (100.0 * scale) as u32;
            let mut s = Scene { w, m, web: Web::default(), fonts: Fonts::default(), images: Images::default(), pm: Pixmap::new(side, side).unwrap(), scale };
            s.w.update(&s.m, &s.web);
            s.draw(Layer::All);
            s
        }

        fn draw(&mut self, layer: Layer) -> Option<Deps> {
            render_recorded(&mut self.w, &mut self.pm, &self.m, &self.web, &mut self.fonts, &mut self.images, self.scale, layer).1
        }

        fn set(&mut self, name: &str, v: f64) {
            self.w.set_var(name, &v.to_string(), false, &self.m, &self.web).unwrap();
            self.w.update(&self.m, &self.web);
            self.draw(Layer::All);
        }

        /// Color at a point (device pixels).
        fn at(&self, x: u32, y: u32) -> [u8; 4] {
            let p = self.pm.pixel(x, y).unwrap().demultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        }

        /// Smallest rectangle (x0, y0, x1, y1) with everything painted.
        fn painted(&self) -> Option<(u32, u32, u32, u32)> {
            let w = self.pm.width();
            let on = self.pm.pixels().iter().enumerate().filter(|(_, p)| p.alpha() > 0).map(|(i, _)| (i as u32 % w, i as u32 / w));
            on.fold(None, |b, (x, y)| {
                let (x0, y0, x1, y1) = b.unwrap_or((x, y, x, y));
                Some((x0.min(x), y0.min(y), x1.max(x), y1.max(y)))
            })
        }

        fn bounds(&self, i: usize) -> Rect {
            self.w.states[i].bounds.unwrap()
        }
    }

    const NONE: [u8; 4] = [0; 4];
    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn background_corners_and_border() {
        let s = Scene::new("[background]\ncolor = '#FF0000'\nradius = 20\nborder = '#0000FF'\nborder_width = 4", 1.0);
        assert_eq!((s.at(50, 50), s.at(50, 1), s.at(1, 50)), (RED, BLUE, BLUE));
        assert_eq!((s.at(0, 0), s.at(99, 99)), (NONE, NONE)); // rounded
    }

    #[test]
    fn bars_show_their_value() {
        let bar = "[[element]]\ntype = 'bar'\nx = 0\ny = 0\nw = 100\nh = 100\ncolor = '#FF0000'\nbackground = '#00FF00'\nvalue = 'v'\n";
        let mut s = Scene::new(&format!("[variables]\nv = 25\n{bar}"), 1.0);
        assert_eq!((s.at(10, 50), s.at(23, 50), s.at(27, 50)), (RED, RED, GREEN));
        s.set("v", 500.0); // above the maximum: full, not beyond
        assert_eq!(s.at(99, 50), RED);
        s.set("v", -5.0);
        assert_eq!(s.at(0, 50), GREEN);
        // Vertical bars grow upwards; `min` moves the start.
        let s = Scene::new(&format!("[variables]\nv = 75\n{bar}vertical = true\nmin = 50"), 1.0);
        assert_eq!((s.at(50, 40), s.at(50, 60)), (GREEN, RED));
        let s = Scene::new(&format!("[variables]\nv = 75\n{bar}min = 100"), 1.0); // min = max
        assert_eq!(s.at(50, 50), GREEN);
    }

    #[test]
    fn rings_start_at_the_top() {
        let s = Scene::new("[[element]]\ntype = 'ring'\nx = 50\ny = 50\nradius = 40\nthickness = 10\nvalue = 25\ncolor = '#FF0000'\nbackground = '#00FF00'\nround_caps = false", 1.0);
        // A quarter: from the top, clockwise, to the right.
        assert_eq!((s.at(78, 22), s.at(78, 78), s.at(22, 22)), (RED, GREEN, GREEN));
        assert_eq!((s.at(50, 50), s.at(2, 2)), (NONE, NONE));
        assert_eq!(s.bounds(0), Rect::from_xywh(5.0, 5.0, 90.0, 90.0).unwrap());
        assert!(arc(0.0, 0.0, 0.0, 0.0, 90.0).is_none() && arc(0.0, 0.0, 10.0, 0.0, 0.0).is_none());
        assert!(rounded_rect(0.0, 0.0, 0.0, 5.0, 1.0).is_none() && rounded_rect(0.0, 0.0, 5.0, -1.0, 1.0).is_none());
    }

    #[test]
    fn graphs_draw_their_history() {
        let mut s = Scene::new("[variables]\nv = 0\n[[element]]\ntype = 'graph'\nx = 0\ny = 0\nw = 100\nh = 100\nstep = 50\nline_width = 4\nvalue = 'v'\ncolor = '#FF0000'\nfill = '#0000FF'", 1.0);
        assert!(s.painted().is_none()); // one sample is not a line yet
        s.set("v", 100.0);
        s.set("v", 100.0);
        // 0, 100, 100: a slope in the left half, then a flat line at the top.
        assert_eq!((s.at(75, 1), s.at(75, 50), s.at(25, 80), s.at(10, 20)), (RED, BLUE, BLUE, NONE));
    }

    #[test]
    fn hidden_and_hovered_elements() {
        let rect = "[[element]]\ntype = 'rect'\nx = 0\ny = 0\nw = 50\nh = 50\ncolor = '#FF0000'\n";
        let mut s = Scene::new(&format!("[variables]\non = 0\n{rect}visible = 'on'\nhover_color = '#0000FF'"), 1.0);
        assert!(s.painted().is_none() && s.w.states[0].bounds.is_none());
        s.set("on", 1.0);
        assert_eq!((s.at(25, 25), s.w.element_at(25.0, 25.0)), (RED, Some(0)));
        s.w.hovered = Some(0);
        s.draw(Layer::All);
        assert_eq!(s.at(25, 25), BLUE);
        s.set("on", 0.0); // hidden again: it can't be clicked where it was
        assert_eq!(s.w.element_at(25.0, 25.0), None);
    }

    #[test]
    fn rotation_and_scale() {
        let rect = "[[element]]\ntype = 'rect'\nx = 20\ny = 45\nw = 60\nh = 10\ncolor = '#FF0000'\n";
        assert_eq!(Scene::new(rect, 1.0).painted(), Some((20, 45, 79, 54)));
        assert_eq!(Scene::new(rect, 2.0).painted(), Some((40, 90, 159, 109)));
        let s = Scene::new(&format!("{rect}rotate = 90"), 1.0); // around its center
        assert_eq!((s.at(50, 25), s.at(25, 50)), (RED, NONE));
        let s = Scene::new(&format!("{rect}rotate = 90\nrotate_center = [20, 45]"), 1.0);
        assert_eq!((s.at(15, 70), s.at(50, 50)), (RED, NONE));
    }

    #[test]
    fn paths_fill_and_stroke() {
        let p = |s: &str| Scene::new(&format!("[[element]]\ntype = 'path'\nx = 20\ny = 20\n{s}"), 1.0);
        let s = p("d = 'M0 0H40V40H0Z'\ncolor = '#FF0000'\nborder = '#0000FF'\nborder_width = 4");
        assert_eq!((s.at(40, 40), s.at(20, 40), s.at(70, 40)), (RED, BLUE, NONE));
        assert_eq!(s.bounds(0), Rect::from_xywh(20.0, 20.0, 40.0, 40.0).unwrap());
        // Only a line: nothing inside. Without colors: white.
        assert_eq!(p("d = 'M0 0H40V40H0Z'\nborder = '#0000FF'").at(40, 40), NONE);
        assert_eq!(p("d = 'M0 0H40V40H0Z'").at(40, 40), [255; 4]);
        // The curve counts, not its control points; a flat line can still be clicked.
        assert!((p("d = 'M0 0C0 40 40 40 40 0'").bounds(0).height() - 30.0).abs() < 0.1);
        let line = p("d = 'M0 0H40'\nborder = '#FF0000'\nborder_width = 6");
        assert_eq!((line.bounds(0), line.at(40, 18)), (Rect::from_xywh(20.0, 17.0, 40.0, 6.0).unwrap(), RED));
        // Nothing to draw, far away or thin: no harm.
        for d in ["M1 1", "M0 0Z", "M0 0L0 0", "M-100000 -100000L100000 100000L-100000 99999Z", "M0 0L0.00001 0Z"] {
            for more in ["", "border = '#FF0000'", "border = '#FF0000'\nborder_width = 1e9\nrotate = 30", "border = '#FF0000'\nborder_width = -4"] {
                p(&format!("d = '{d}'\n{more}"));
            }
        }
    }

    #[test]
    fn text_alignment() {
        let text = |extra: &str, scale: f32| Scene::new(&format!("[[element]]\ntype = 'text'\nx = 50\ny = 10\ntext = 'Hello'\nsize = 16\n{extra}"), scale);
        let (l, c, r) = (text("", 1.0), text("align = 'center'", 1.0), text("align = 'right'", 1.0));
        let w = l.bounds(0).width();
        assert!((25.0..60.0).contains(&w), "{w}");
        assert_eq!(l.bounds(0).left(), 50.0);
        assert!((c.bounds(0).left() - (50.0 - w / 2.0)).abs() < 0.01);
        assert!((r.bounds(0).right() - 50.0).abs() < 0.01);
        // The ink is inside the reported area (what the mouse tests use).
        for s in [&l, &c, &r] {
            let (b, p) = (s.bounds(0), s.painted().unwrap());
            assert!(p.0 as f32 >= b.left() - 1.0 && p.2 as f32 <= b.right() + 1.0 && p.1 as f32 >= b.top() && p.3 as f32 <= b.bottom(), "{b:?} {p:?}");
        }
        // Same place and size on a monitor at 200%.
        let b = text("", 2.0).bounds(0);
        assert!((b.width() - w).abs() < 1.0 && b.left() == 50.0);
        // Turned: the ink goes down instead of right.
        let p = text("rotate = 90\nrotate_center = [50, 10]", 1.0).painted().unwrap();
        assert!(p.3 - p.1 > p.2 - p.0, "{p:?}");
    }

    #[test]
    fn text_wrapping() {
        let (mut f, font) = (Fonts::default(), font());
        let mut lines = |text: &str, wrap: Option<f32>, max: Option<usize>| layout(&mut f, &font, text, 16.0, wrap, max);
        assert_eq!(lines("one two\nthree", None, None), ["one two", "three"]);
        assert_eq!(lines("one two three", Some(60.0), None), ["one two", "three"]);
        assert_eq!(lines("a\n\nb", Some(60.0), None), ["a", "", "b"]); // empty lines stay
        assert_eq!(lines("one two", Some(0.0), None), ["one two"]);
        // A word that does not fit is broken, and nothing is lost.
        let broken = lines("abcdefghijklmnopqrstuvwxyz", Some(50.0), None);
        assert!(broken.len() > 2 && broken.concat() == "abcdefghijklmnopqrstuvwxyz", "{broken:?}");
        assert_eq!(lines("ab", Some(1.0), None), ["a", "b"]); // narrower than a letter
        let cut = lines("one two three four", Some(60.0), Some(1));
        assert!(cut.len() == 1 && cut[0].starts_with("one") && cut[0].ends_with('…'), "{cut:?}");
        assert_eq!(lines("a\nb\nc", None, Some(2)), ["a", "b…"]);
        assert_eq!(lines("a\nb", None, Some(2)), ["a", "b"]);
        for l in [broken, cut].concat() {
            assert!(f.line_width(&font, &l, 16.0) <= 50.0 + 10.0, "{l}");
        }
    }

    #[test]
    fn fonts_and_styles() {
        let mut f = Fonts::default();
        // No bold file next to it: the bold is drawn.
        assert_eq!(f.styled(&font(), true, false), Some((font(), true)));
        assert_eq!(f.styled(&font(), false, true), Some((font(), false)));
        // With one, it is used.
        let dir = std::env::temp_dir().join(format!("breezedesk-styles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["x.ttf", "x-Bold.ttf"] {
            std::fs::write(dir.join(n), epaint_default_fonts::UBUNTU_LIGHT).unwrap();
        }
        let path = |n: &str| dir.join(n).to_string_lossy().into_owned();
        assert_eq!(f.styled(&path("x.ttf"), true, false), Some((path("x-Bold.ttf"), false)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn images_keep_their_shape() {
        let dir = std::env::temp_dir().join(format!("breezedesk-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut img = Pixmap::new(40, 20).unwrap();
        img.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        img.save_png(dir.join("a.png")).unwrap();
        let path = dir.join("a.png").to_string_lossy().replace('\\', "/");
        let image = |extra: &str| Scene::new(&format!("[[element]]\ntype = 'image'\nx = 10\ny = 10\npath = '{path}'\n{extra}"), 1.0);
        let size = |s: &Scene| (s.bounds(0).width(), s.bounds(0).height());
        let s = image("");
        assert_eq!((size(&s), s.at(30, 20), s.painted()), ((40.0, 20.0), RED, Some((10, 10, 49, 29))));
        assert_eq!(size(&image("w = 80")), (80.0, 40.0));
        assert_eq!(size(&image("h = 10")), (20.0, 10.0));
        assert_eq!(size(&image("w = 30\nh = 30")), (30.0, 30.0));
        assert!((126..=129).contains(&image("opacity = 0.5").at(30, 20)[3]));
        assert_eq!(image("w = 80\nradius = 20").at(10, 10), NONE); // rounded corners
        let missing = Scene::new("[[element]]\ntype = 'image'\nx = 0\ny = 0\npath = 'missing.png'", 1.0);
        assert!(missing.w.states[0].bounds.is_none() && missing.painted().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn text_fields() {
        let mut s = Scene::new("[variables]\nv = 'abc'\n[[element]]\ntype = 'input'\nx = 10\ny = 10\nw = 80\nh = 30\nvariable = 'v'\nbackground = '#00000000'\nborder = '#FF0000'\nborder_width = 2\nfocus_color = '#0000FF'\nplaceholder = 'hint'", 1.0);
        let stops = s.w.states[0].stops.clone();
        assert_eq!(stops.len(), 4); // before each letter, and at the end
        assert!(stops.windows(2).all(|p| p[0] < p[1]) && stops[0] > 10.0);
        assert_eq!(s.at(50, 10), RED);
        s.w.focus = Some(0);
        s.w.caret = 3;
        s.draw(Layer::All);
        assert_eq!(s.at(50, 10), BLUE);
        let caret = stops[3].round() as u32;
    assert!((caret - 1..=caret + 1).any(|x| s.at(x, 25) == BLUE));
        // Long text scrolls so the caret stays inside, and starts over when left.
        s.w.set_var("v", "'a long text that does not fit in the field'", false, &s.m, &s.web).unwrap();
        s.w.caret = 42;
        s.draw(Layer::All);
        let st = &s.w.states[0];
        assert!(st.scroll > 0.0 && (10.0..90.0).contains(&st.stops[42]), "{} {}", st.scroll, st.stops[42]);
        s.w.caret = 0;
        s.draw(Layer::All);
        assert_eq!(s.w.states[0].scroll, 0.0);
        s.w.caret = 99; // past the end (a script shortened the text)
        s.draw(Layer::All);
        s.w.blur();
        s.draw(Layer::All);
        assert_eq!(s.w.states[0].scroll, 0.0);
        // Empty: the hint is shown.
        s.w.set_var("v", "''", false, &s.m, &s.web).unwrap();
        s.draw(Layer::All);
        let inside = |s: &Scene| (14..86).any(|x| (14..36).any(|y| s.at(x, y)[3] > 0));
        assert!(inside(&s));
    }

    #[test]
    fn calendars_mark_today() {
        let cal = |offset: i32| Scene::new(&format!("[[element]]\ntype = 'calendar'\nx = 0\ny = 0\nw = 100\nh = 100\nsize = 6\ncolor = '#00FF00'\ntoday_color = '#FF0000'\ntoday_text = '#FF0000'\noffset = {offset}"), 1.0);
        let red = |s: &Scene| s.pm.pixels().iter().filter(|p| p.red() > 200 && p.green() == 0).count();
        assert!(red(&cal(0)) > 40);
        for months in [12, -30] {
            let s = cal(months);
            assert!(red(&s) == 0 && s.painted().is_some(), "{months}");
        }
    }

    #[test]
    fn layers_split_the_visualizer() {
        let src = "[[element]]\ntype = 'rect'\nx = 0\ny = 0\nw = 100\nh = 50\ncolor = '#FF0000'\n[[element]]\ntype = 'spectrum'\nx = 0\ny = 50\nw = 100\nh = 50\nbars = 4\ncolor = '#0000FF'";
        let mut s = Scene::new(src, 1.0);
        let all = s.pm.clone();
        assert_eq!((s.at(10, 10), s.at(10, 99), s.at(10, 80)), (RED, BLUE, NONE)); // silence: a thin line
        s.draw(Layer::Base);
        assert_eq!((s.at(10, 10), s.at(10, 99)), (RED, NONE));
        s.draw(Layer::Live); // over the base: the same picture
        assert_eq!(s.pm.data(), all.data());
    }

    #[test]
    fn animations_slide_and_end() {
        let (now, ms) = (std::time::Instant::now(), |n| std::time::Duration::from_millis(n));
        let mut st = ElState::default();
        assert_eq!(animated(&mut st, 100, 50.0, now), (50.0, false)); // first frame: no slide from 0
        assert_eq!(animated(&mut st, 100, 100.0, now), (50.0, true));
        let (half, running) = animated(&mut st, 100, 100.0, now + ms(50));
        assert!(running && half > 75.0 && half < 100.0, "{half}"); // fast start, slow end
        // A new value on the way continues from where it is.
        assert_eq!(animated(&mut st, 100, 0.0, now + ms(50)), (half, true));
        assert_eq!(animated(&mut st, 100, 0.0, now + ms(200)), (0.0, false));
        assert_eq!(animated(&mut st, 0, 30.0, now), (30.0, false));
    }

    #[test]
    fn frames_know_what_they_read() {
        let mut s = Scene::new("[variables]\na = 1\nb = 1\n[[element]]\ntype = 'text'\nx = 0\ny = 0\ntext = '{a}'", 1.0);
        let deps = s.draw(Layer::All).unwrap();
        assert!(deps.unchanged(&s.w.ctx(&s.m, &s.web)));
        s.set("b", 2.0); // not shown
        assert!(deps.unchanged(&s.w.ctx(&s.m, &s.web)));
        s.set("a", 2.0);
        assert!(!deps.unchanged(&s.w.ctx(&s.m, &s.web)));
        // A Lua function may return something else each time.
        let mut s = Scene::new("[[element]]\ntype = 'text'\nx = 0\ny = 0\ntext = \"{lua('f')}\"", 1.0);
        assert!(s.draw(Layer::All).is_none());
    }

    /// Every widget we ship draws something, at the usual monitor scales.
    #[test]
    fn shipped_widgets_draw() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
        let mut dirs = vec![root.join("widgets")];
        dirs.extend(std::fs::read_dir(root.join("gallery")).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()));
        let (m, web, mut fonts, mut images) = (Metrics::new(), Web::default(), Fonts::default(), Images::default());
        let mut n = 0;
        for mut cfg in dirs.iter().flat_map(|d| crate::config::load_dir(d).0) {
            cfg.data_name = None;
            cfg.font = font();
            let (mut w, errors) = Widget::new(cfg, &m);
            assert!(errors.is_empty(), "{errors:?}");
            w.update(&m, &web);
            for scale in [1.0, 1.25, 2.0] {
                let mut pm = Pixmap::new((w.cfg.width as f32 * scale) as u32, (w.cfg.height as f32 * scale) as u32).unwrap();
                render(&mut w, &mut pm, &m, &web, &mut fonts, &mut images, scale, Layer::All);
                assert!(pm.pixels().iter().any(|p| p.alpha() > 0), "{} is empty", w.cfg.name);
            }
            n += 1;
        }
        assert!(n >= 16, "{n}");
    }
}
