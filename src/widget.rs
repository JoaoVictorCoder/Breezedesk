//! Platform-independent widget runtime: variables, Lua script, element state
//! (graph history, hit areas) and the expression environment.

use crate::config::{Kind, WidgetConfig};
use crate::expr::{Env, Template, Value};
use crate::metrics::Metrics;
use crate::script::{self, Script};
use crate::store::Store;
use crate::web::{self, Web};
use serde_json::Value as Json;
use std::collections::{HashMap, VecDeque};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// A variable: a plain value, or structured data (Lua table) reachable with dotted paths.
#[derive(Clone, Debug)]
pub enum Var {
    V(Value),
    J(Json),
}

enum VarDef {
    Lit(Value),
    Tpl(Template),
}

#[derive(Default)]
pub struct ElState {
    pub history: VecDeque<f32>,
    /// Area drawn in the last frame (for mouse hit tests).
    pub bounds: Option<tiny_skia::Rect>,
    /// Animation of bar/ring values: from → to, started at `anim_start`.
    pub anim_from: f32,
    pub anim_to: f32,
    pub anim_start: Option<std::time::Instant>,
    /// How many device pixels the bar/ring end moves from 0 to 100% (set when drawn).
    pub anim_px: f32,
    /// Input fields: x of each caret position (widget coordinates), and how far
    /// a long text is scrolled (device pixels). Set when drawn.
    pub stops: Vec<f32>,
    pub scroll: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mouse {
    Left,
    Right,
    Middle,
    ScrollUp,
    ScrollDown,
}

pub struct Widget {
    pub cfg: WidgetConfig,
    pub states: Vec<ElState>,
    pub vars: HashMap<String, Var>,
    /// Values set with `!set` or `breezedesk.set` (win over `[variables]`).
    pub overrides: HashMap<String, Var>,
    defs: Vec<(String, VarDef)>,
    pub script: Option<Script>,
    script_ready: bool,
    pub hovered: Option<usize>,
    pub mouse_over: bool,
    /// Actions requested by the script, to be run by the host.
    pub pending_actions: Vec<String>,
    /// Values remembered between runs (shared with the script).
    pub store: Rc<RefCell<Store>>,
    /// The input field being typed in, and the caret in it (characters).
    pub focus: Option<usize>,
    pub caret: usize,
}

/// Expression environment for one widget.
pub struct Ctx<'a> {
    pub widget: &'a str,
    pub vars: &'a HashMap<String, Var>,
    pub overrides: &'a HashMap<String, Var>,
    pub cfg: &'a WidgetConfig,
    pub script: Option<&'a Script>,
    pub m: &'a Metrics,
    pub web: &'a Web,
}

pub fn json_to_value(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::bool(*b),
        Json::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            Value::Num(f, script::decimals(f))
        }
        Json::String(s) => Value::Str(s.clone()),
        other => Value::Str(other.to_string()),
    }
}

pub fn value_to_json(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::Num(n, _) if n.fract() == 0.0 && n.abs() < 9e15 => Json::from(*n as i64),
        Value::Num(n, _) => Json::from(*n),
        Value::Str(s) => Json::from(s.as_str()),
    }
}

/// Saved values as variables: lists and tables stay reachable with dotted paths.
fn json_to_var(j: &Json) -> Var {
    if j.is_array() || j.is_object() { Var::J(j.clone()) } else { Var::V(json_to_value(j)) }
}

impl Env for Ctx<'_> {
    fn var(&self, name: &str) -> Option<Value> {
        let local = |n: &str| self.overrides.get(n).or_else(|| self.vars.get(n));
        if let Some(v) = local(name) {
            return Some(match v {
                Var::V(v) => v.clone(),
                Var::J(j) => json_to_value(j),
            });
        }
        if let Some((first, rest)) = name.split_once('.') {
            let path: Vec<&str> = rest.split('.').collect();
            if let Some(Var::J(j)) = local(first) {
                return Some(web::json_path(j, &path).map_or(Value::Null, json_to_value));
            }
            if self.cfg.web.iter().any(|w| w.name == first) {
                let key = format!("{}/{first}", self.widget);
                return Some(self.web.lookup(&key, &path).map_or(Value::Null, |j| json_to_value(&j)));
            }
        }
        if let Some(wcfg) = self.cfg.web.iter().find(|w| w.name == name) {
            let key = format!("{}/{}", self.widget, wcfg.name);
            return Some(self.web.lookup(&key, &[]).map_or(Value::Null, |j| json_to_value(&j)));
        }
        self.m.var(name)
    }

    fn call(&self, name: &str, args: &[Value]) -> Option<Value> {
        if name == "lua" {
            let Some(script) = self.script else {
                crate::log::log(format!("[{}] lua() used but the widget has no script", self.widget));
                return Some(Value::Null);
            };
            let fname = args.first().map(|v| v.to_string()).unwrap_or_default();
            return Some(script.call(&fname, args.get(1..).unwrap_or(&[]), self).unwrap_or_else(|e| {
                crate::log::log(format!("[{}] {e}", self.widget));
                Value::Null
            }));
        }
        if name == "get" {
            // Dynamic lookup: get('news.items.' + i + '.title')
            let n = args.first().map(|v| v.to_string()).unwrap_or_default();
            return Some(self.var(&n).unwrap_or(Value::Null));
        }
        if name == "web_ready" {
            let n = args.first().map(|v| v.to_string()).unwrap_or_default();
            return Some(Value::bool(self.web.has(&format!("{}/{n}", self.widget))));
        }
        self.m.call(name, args)
    }
}

impl Widget {
    pub fn new(cfg: WidgetConfig, m: &Metrics) -> (Widget, Vec<String>) {
        let mut errors = Vec::new();
        let defs = cfg
            .variables
            .iter()
            .map(|(k, v)| {
                let def = match v {
                    toml::Value::Integer(i) => VarDef::Lit(Value::Num(*i as f64, 0)),
                    toml::Value::Float(f) => VarDef::Lit(Value::Num(*f, script::decimals(*f))),
                    toml::Value::Boolean(b) => VarDef::Lit(Value::bool(*b)),
                    toml::Value::String(s) if s.contains('{') => match Template::parse(s) {
                        Ok(t) => VarDef::Tpl(t),
                        Err(e) => {
                            errors.push(format!("{}: variable '{k}': {e}", cfg.name));
                            VarDef::Lit(Value::Null)
                        }
                    },
                    toml::Value::String(s) => VarDef::Lit(Value::Str(s.clone())),
                    other => VarDef::Lit(Value::Str(other.to_string())),
                };
                (k.clone(), def)
            })
            .collect::<Vec<_>>();

        // Tell the metrics what this widget reads, so it is measured from the start.
        for el in &cfg.elements {
            el.names(&mut |n| m.mark(n));
        }
        for (_, d) in &defs {
            if let VarDef::Tpl(t) = d {
                t.names(&mut |n| m.mark(n));
            }
        }
        if let Some(bg) = &cfg.background {
            bg.color.names(&mut |n| m.mark(n));
        }

        let store = cfg.data_name.as_ref().map_or_else(Store::default, |n| Store::open(&cfg.dir, n));
        let overrides = store.iter().map(|(k, v)| (k.clone(), json_to_var(v))).collect();
        let store = Rc::new(RefCell::new(store));
        let script = cfg.script.as_ref().and_then(|p| match Script::load(&cfg.resolve(p), &cfg.name, store.clone()) {
            Ok(s) => Some(s),
            Err(e) => {
                errors.push(format!("{}: script: {e}", cfg.name));
                None
            }
        });

        let states = cfg.elements.iter().map(|_| ElState::default()).collect();
        let w = Widget {
            cfg,
            states,
            vars: HashMap::new(),
            overrides,
            defs,
            script,
            script_ready: false,
            hovered: None,
            mouse_over: false,
            pending_actions: Vec::new(),
            store,
            focus: None,
            caret: 0,
        };
        (w, errors)
    }

    pub fn ctx<'a>(&'a self, m: &'a Metrics, web: &'a Web) -> Ctx<'a> {
        Ctx {
            widget: &self.cfg.name,
            vars: &self.vars,
            overrides: &self.overrides,
            cfg: &self.cfg,
            script: self.script.as_ref(),
            m,
            web,
        }
    }

    /// Download jobs of this widget (URLs may use `[variables]`).
    pub fn web_jobs(&mut self, m: &Metrics, web: &Web) -> Vec<web::Job> {
        self.eval_vars(m, web);
        let ctx = self.ctx(m, web);
        self.cfg
            .web
            .iter()
            .map(|w| web::Job {
                key: format!("{}/{}", self.cfg.name, w.name),
                url: w.url.0.render(&ctx),
                interval: Duration::from_secs(w.interval.max(10)),
                format: w.format,
            })
            .collect()
    }

    fn eval_vars(&mut self, m: &Metrics, web: &Web) {
        let mut vars = HashMap::new();
        for (name, def) in &self.defs {
            if self.overrides.contains_key(name) {
                continue;
            }
            let v = match def {
                VarDef::Lit(v) => v.clone(),
                VarDef::Tpl(t) => {
                    let ctx = Ctx {
                        widget: &self.cfg.name,
                        vars: &vars,
                        overrides: &self.overrides,
                        cfg: &self.cfg,
                        script: self.script.as_ref(),
                        m,
                        web,
                    };
                    t.value(&ctx)
                }
            };
            vars.insert(name.clone(), Var::V(v));
        }
        self.vars = vars;
    }

    /// Recomputes variables, runs the Lua `update()` and records graph history.
    pub fn update(&mut self, m: &Metrics, web: &Web) {
        self.eval_vars(m, web);

        if let Some(script) = &self.script {
            let ctx = Ctx {
                widget: &self.cfg.name,
                vars: &self.vars,
                overrides: &self.overrides,
                cfg: &self.cfg,
                script: Some(script),
                m,
                web,
            };
            if !self.script_ready {
                self.script_ready = true;
                if let Err(e) = script.init(&ctx) {
                    crate::log::log(format!("[{}] init: {e}", self.cfg.name));
                }
            }
            match script.update(&ctx) {
                Ok(vals) => self.vars.extend(vals),
                Err(e) => crate::log::log(format!("[{}] update: {e}", self.cfg.name)),
            }
        }
        self.drain_script();

        let ctx = self.ctx(m, web);
        let samples: Vec<Option<f32>> = self
            .cfg
            .elements
            .iter()
            .map(|el| match &el.kind {
                Kind::Graph { value, .. } => Some(value.eval(&ctx).num() as f32),
                _ => None,
            })
            .collect();
        for ((st, s), el) in self.states.iter_mut().zip(samples).zip(&self.cfg.elements) {
            if let (Some(v), Kind::Graph { w, step, .. }) = (s, &el.kind) {
                st.history.push_back(v);
                let cap = (w / step.max(0.5)) as usize + 2;
                while st.history.len() > cap {
                    st.history.pop_front();
                }
            }
        }
    }

    fn drain_script(&mut self) {
        if let Some(s) = &self.script {
            self.overrides.extend(s.pending_vars.borrow_mut().drain(..));
            self.pending_actions.extend(s.pending_actions.borrow_mut().drain(..));
        }
    }

    /// Topmost element taking left/middle clicks under a point.
    pub fn clickable_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.cfg.elements.len()).rev().find(|&i| {
            self.cfg.elements[i].clickable()
                && self.states[i].bounds.is_some_and(|b| x >= b.left() && x < b.right() && y >= b.top() && y < b.bottom())
        })
    }

    /// Topmost interactive element under a point (widget coordinates).
    pub fn element_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.cfg.elements.len()).rev().find(|&i| {
            self.cfg.elements[i].interactive()
                && self.states[i].bounds.is_some_and(|b| x >= b.left() && x < b.right() && y >= b.top() && y < b.bottom())
        })
    }

    /// The action strings (templates rendered) of an element for a mouse event.
    pub fn actions(&self, idx: usize, mouse: Mouse, m: &Metrics, web: &Web) -> Vec<String> {
        let Some(el) = self.cfg.elements.get(idx) else { return Vec::new() };
        let list = match mouse {
            Mouse::Left => &el.on_click,
            Mouse::Right => &el.on_right_click,
            Mouse::Middle => &el.on_middle_click,
            Mouse::ScrollUp => &el.on_scroll_up,
            Mouse::ScrollDown => &el.on_scroll_down,
        };
        let ctx = self.ctx(m, web);
        list.0.iter().map(|t| t.render(&ctx)).collect()
    }

    /// `!set:name=expression`, or `!save:` to remember it between runs too.
    pub fn set_var(&mut self, name: &str, src: &str, save: bool, m: &Metrics, web: &Web) -> Result<(), String> {
        let v = crate::expr::parse(src)?.eval(&self.ctx(m, web));
        let kept = if save { self.store.borrow_mut().set(name, value_to_json(&v)) } else { Ok(()) };
        self.overrides.insert(name.to_string(), Var::V(v));
        kept
    }

    /// `!lua:function` or `!lua:function(expression, ...)`
    pub fn call_lua(&mut self, f: &str, m: &Metrics, web: &Web) -> Result<(), String> {
        let script = self.script.as_ref().ok_or("this widget has no script")?;
        let ctx = self.ctx(m, web);
        let (name, args) = match crate::expr::parse(f) {
            Ok(crate::expr::Ast::Call(name, args)) => (name, args.iter().map(|a| a.eval(&ctx)).collect()),
            Err(e) if f.contains('(') => return Err(e),
            _ => (f.to_string(), Vec::new()),
        };
        script.call(&name, &args, &ctx)?;
        self.drain_script();
        Ok(())
    }

    pub fn has_hover_effects(&self) -> bool {
        self.cfg.hover_opacity.is_some() || self.cfg.elements.iter().any(|e| e.interactive())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widget(src: &str) -> Widget {
        let cfg: WidgetConfig = toml::from_str(src).unwrap();
        let (w, errors) = Widget::new(cfg, &Metrics::new());
        assert!(errors.is_empty(), "{errors:?}");
        w
    }

    #[test]
    fn variables_overrides_and_actions() {
        let mut w = widget(
            r##"
            name = "t"
            width = 100
            height = 50
            [variables]
            base = 10
            double = "{base * 2}"
            label = "Value: {double}"
            [[element]]
            type = "rect"
            x = 0
            y = 0
            w = 10
            h = 10
            color = "#FFFFFF"
            on_click = "!set:base=base+1"
            "##,
        );
        let (m, web) = (Metrics::new(), Web::default());
        w.update(&m, &web);
        let ctx = w.ctx(&m, &web);
        assert_eq!(ctx.var("label").unwrap().to_string(), "Value: 20");
        drop(ctx);
        let acts = w.actions(0, Mouse::Left, &m, &web);
        assert_eq!(acts, ["!set:base=base+1"]);
        w.set_var("base", "base+1", false, &m, &web).unwrap();
        w.update(&m, &web);
        assert_eq!(w.ctx(&m, &web).var("double").unwrap().to_string(), "22");
    }
}

#[cfg(test)]
mod env_tests {
    use super::*;

    fn widget(src: &str) -> Widget {
        Widget::new(toml::from_str(&format!("name = 'w'\nwidth = 100\nheight = 100\n{src}")).unwrap(), &Metrics::new()).0
    }

    #[test]
    fn json_and_values() {
        let j = serde_json::json!({"a": [true, null, 1.25, "x"]});
        let v: Vec<Value> = j["a"].as_array().unwrap().iter().map(json_to_value).collect();
        assert_eq!(v, [Value::bool(true), Value::Null, Value::Num(1.25, 2), Value::Str("x".into())]);
        assert_eq!(json_to_value(&j["a"]).to_string(), r#"[true,null,1.25,"x"]"#);
        assert_eq!(value_to_json(&Value::Num(3.0, 1)).to_string(), "3");
        assert_eq!(value_to_json(&Value::Num(0.5, 1)).to_string(), "0.5");
        assert_eq!(value_to_json(&Value::Num(f64::NAN, 0)), Json::Null); // JSON has no NaN
    }

    #[test]
    fn web_data_by_path() {
        let mut w = widget("[variables]\ncity = 'Rio'\n[[web]]\nname = 'api'\nurl = 'https://x.example/?q={city}'\ninterval = 1");
        let (m, web) = (Metrics::new(), Web::default());
        let get = |w: &Widget, web: &Web, s: &str| crate::expr::parse(s).unwrap().eval(&w.ctx(&m, web)).to_string();
        assert_eq!(get(&w, &web, "web_ready('api') + '|' + api.now.temp + '|' + api"), "0||");
        web.put("w/api", serde_json::json!({"now": {"temp": 21.5}, "days": [{"t": "mon"}, {"t": "tue"}]}));
        assert_eq!(get(&w, &web, "web_ready('api') + ' ' + api.now.temp + ' ' + api.days.1.t"), "1 21.5 tue");
        assert_eq!(get(&w, &web, "get('api.days.' + (2 - 2) + '.t')"), "mon");
        let jobs = w.web_jobs(&m, &web);
        assert_eq!((jobs[0].key.as_str(), jobs[0].url.as_str()), ("w/api", "https://x.example/?q=Rio"));
        assert_eq!(jobs[0].interval, Duration::from_secs(10)); // servers are not hammered
    }

    #[test]
    fn graphs_keep_only_what_fits() {
        let mut w = widget("[[element]]\ntype = 'graph'\nx = 0\ny = 0\nw = 30\nh = 10\nstep = 10\nvalue = 'n'");
        let (m, web) = (Metrics::new(), Web::default());
        for i in 0..20 {
            w.overrides.insert("n".into(), Var::V(Value::int(i as f64)));
            w.update(&m, &web);
        }
        assert_eq!(w.states[0].history, [15.0, 16.0, 17.0, 18.0, 19.0]);
    }

    #[test]
    fn mistakes_do_not_stop_the_widget() {
        let cfg = toml::from_str("name = 'w'\nwidth = 1\nheight = 1\nscript = 'missing.lua'\n[variables]\nbad = '{1 +}'\ngood = 2").unwrap();
        let (m, web) = (Metrics::new(), Web::default());
        let (mut w, errors) = Widget::new(cfg, &m);
        assert_eq!(errors.len(), 2, "{errors:?}");
        w.update(&m, &web);
        assert_eq!(w.ctx(&m, &web).var("good"), Some(Value::int(2.0)));
        assert_eq!(w.ctx(&m, &web).var("bad"), Some(Value::Null));
        assert!(w.set_var("x", "1 +", false, &m, &web).is_err());
        assert!(w.call_lua("f", &m, &web).is_err());
        assert_eq!(w.ctx(&m, &web).call("lua", &[Value::Str("f".into())]), Some(Value::Null));
        assert!(w.actions(9, Mouse::Left, &m, &web).is_empty());
    }

    #[test]
    fn each_mouse_event_has_its_actions() {
        let w = widget("[[element]]\ntype = 'rect'\nx = 0\ny = 0\nw = 9\nh = 9\ncolor = '#FFFFFF'\non_click = ['a', 'b{1 + 1}']\non_right_click = 'r'\non_middle_click = 'm'\non_scroll_up = 'u'\non_scroll_down = 'd'");
        let (m, web) = (Metrics::new(), Web::default());
        let got = [Mouse::Left, Mouse::Right, Mouse::Middle, Mouse::ScrollUp, Mouse::ScrollDown].map(|e| w.actions(0, e, &m, &web).join(","));
        assert_eq!(got, ["a,b2", "r", "m", "u", "d"]);
        assert!(w.has_hover_effects());
        assert_eq!(w.element_at(1.0, 1.0), None); // not drawn yet
    }
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    #[test]
    fn scroll_only_elements_do_not_block_dragging() {
        let cfg: WidgetConfig = toml::from_str(
            r##"
            name = "t"
            width = 100
            height = 100
            [[element]]
            type = "rect"
            x = 0
            y = 0
            w = 100
            h = 100
            color = "#FFFFFF"
            on_scroll_up = "!reload"
            [[element]]
            type = "rect"
            x = 0
            y = 0
            w = 20
            h = 20
            color = "#FFFFFF"
            on_click = "!reload"
            "##,
        )
        .unwrap();
        let m = Metrics::new();
        let (mut w, _) = Widget::new(cfg, &m);
        w.states[0].bounds = tiny_skia::Rect::from_xywh(0.0, 0.0, 100.0, 100.0);
        w.states[1].bounds = tiny_skia::Rect::from_xywh(0.0, 0.0, 20.0, 20.0);
        assert_eq!(w.clickable_at(50.0, 50.0), None); // drag works over the scroll area
        assert_eq!(w.element_at(50.0, 50.0), Some(0)); // ...and scrolling still reaches it
        assert_eq!(w.clickable_at(10.0, 10.0), Some(1)); // the button still clicks
    }
}

#[cfg(test)]
mod storage_tests {
    use super::*;

    #[test]
    fn saved_values_come_back_as_variables() {
        let dir = std::env::temp_dir().join(format!("breezedesk-saved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("s.lua"),
            r#"
            local list = breezedesk.load("list", {}) -- works before update() too
            function add(text, n)
              list[#list + 1] = { text = text, n = n }
              breezedesk.save("list", list)
            end
            function clear() list = {}; breezedesk.save("list", list) end
            "#,
        )
        .unwrap();
        std::fs::write(dir.join("w.toml"), "name = \"w\"\nwidth = 1\nheight = 1\nscript = \"s.lua\"\n[variables]\ncount = 1\n").unwrap();
        let (m, web) = (Metrics::new(), Web::default());
        let open = || {
            let (mut cfgs, errors) = crate::config::load_dir(&dir);
            assert!(errors.is_empty(), "{errors:?}");
            let (mut w, errors) = Widget::new(cfgs.remove(0), &m);
            assert!(errors.is_empty(), "{errors:?}");
            w.update(&m, &web);
            w
        };
        let get = |w: &Widget, n: &str| w.ctx(&m, &web).var(n).unwrap_or(Value::Null).to_string();
        let mut w = open();
        assert_eq!((get(&w, "count"), get(&w, "list.0.text")), ("1".into(), "".into()));
        w.set_var("count", "count + 1", true, &m, &web).unwrap();
        w.set_var("other", "5", false, &m, &web).unwrap();
        w.call_lua("add('pão (1)', count * 2)", &m, &web).unwrap();
        w.call_lua("add('b')", &m, &web).unwrap();
        assert_eq!(get(&w, "list.0.text"), "pão (1)"); // readable right away
        assert!(w.call_lua("add('b'", &m, &web).is_err());
        drop(w);
        let mut w = open();
        assert_eq!((get(&w, "count"), get(&w, "other")), ("2".into(), "".into()));
        assert_eq!((get(&w, "list.0.n"), get(&w, "list.1.text")), ("4".into(), "b".into()));
        w.call_lua("clear", &m, &web).unwrap();
        drop(w);
        let mut w = open();
        w.call_lua("add('c', 1)", &m, &web).unwrap(); // an empty list stays a list
        assert_eq!(get(&w, "list.0.text"), "c");
        drop(w);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
