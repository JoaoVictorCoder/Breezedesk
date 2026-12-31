//! Typing in `input` elements: focus, caret and text editing (platform
//! independent). The text lives in the widget variable named by the element, so
//! expressions, actions and Lua read (and change) it like any other variable.

use crate::config::Kind;
use crate::expr::{Env, Value};
use crate::metrics::Metrics;
use crate::web::Web;
use crate::widget::{Var, Widget};

/// What the keyboard asks for, already translated by the platform code.
#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    /// Typed or pasted text.
    Text(String),
    /// `true`: the whole word (Ctrl).
    Backspace(bool),
    Delete(bool),
    Left(bool),
    Right(bool),
    Home,
    End,
    Enter,
    Escape,
}

/// Start of the word before `at` / end of the word after it.
fn word_left(c: &[char], mut at: usize) -> usize {
    while at > 0 && c[at - 1].is_whitespace() {
        at -= 1;
    }
    while at > 0 && !c[at - 1].is_whitespace() {
        at -= 1;
    }
    at
}

fn word_right(c: &[char], mut at: usize) -> usize {
    while at < c.len() && c[at].is_whitespace() {
        at += 1;
    }
    while at < c.len() && !c[at].is_whitespace() {
        at += 1;
    }
    at
}

impl Widget {
    #[cfg_attr(windows, allow(dead_code))]
    pub fn has_inputs(&self) -> bool {
        self.cfg.elements.iter().any(|e| matches!(e.kind, Kind::Input { .. }))
    }

    /// The input field under a point (widget coordinates), if it is on top.
    pub fn input_at(&self, x: f32, y: f32) -> Option<usize> {
        self.clickable_at(x, y).filter(|&i| matches!(self.cfg.elements[i].kind, Kind::Input { .. }))
    }

    /// Left button pressed: focuses the field there (caret at the mouse), or
    /// leaves the focused one. Returns true if the widget must be redrawn.
    pub fn focus_at(&mut self, x: f32, y: f32) -> bool {
        let Some(i) = self.input_at(x, y) else { return self.blur() };
        // Boundaries between characters, measured when it was last drawn.
        let stops = &self.states[i].stops;
        let near = |a: &f32, b: &f32| (a - x).abs().total_cmp(&(b - x).abs());
        self.caret = stops.iter().enumerate().min_by(|a, b| near(a.1, b.1)).map_or(0, |(n, _)| n);
        self.focus = Some(i);
        true
    }

    /// Leaves the focused field. Returns true if there was one.
    pub fn blur(&mut self) -> bool {
        self.focus.take().is_some()
    }

    /// Handles a key; returns the actions to run (Enter). None: no field has
    /// the focus, so nothing changed.
    pub fn key(&mut self, key: Key, m: &Metrics, web: &Web) -> Option<Vec<String>> {
        let i = self.focus?;
        if self.states[i].bounds.is_none() {
            self.blur(); // hidden meanwhile (`visible`)
            return None;
        }
        let Kind::Input { variable, max_length, save, on_submit, .. } = &self.cfg.elements[i].kind else { return None };
        let old = self.ctx(m, web).var(variable).unwrap_or(Value::Null).to_string();
        let mut text: Vec<char> = old.chars().collect();
        let at = self.caret.min(text.len());
        let mut caret = at;
        let mut changed = true;
        match key {
            Key::Text(s) => {
                let room = max_length.saturating_sub(text.len());
                // One line: a pasted line break becomes a space.
                let s = s.trim_end_matches(['\r', '\n']).replace("\r\n", " ").replace(['\n', '\r', '\t'], " ");
                let new: Vec<char> = s.chars().filter(|c| !c.is_control()).take(room).collect();
                caret = at + new.len();
                text.splice(at..at, new);
            }
            Key::Backspace(word) => {
                caret = if word { word_left(&text, at) } else { at.saturating_sub(1) };
                text.drain(caret..at);
            }
            Key::Delete(word) => {
                let end = if word { word_right(&text, at) } else { (at + 1).min(text.len()) };
                text.drain(at..end);
            }
            other => {
                changed = false;
                match other {
                    Key::Left(word) => caret = if word { word_left(&text, at) } else { at.saturating_sub(1) },
                    Key::Right(word) => caret = if word { word_right(&text, at) } else { (at + 1).min(text.len()) },
                    Key::Home => caret = 0,
                    Key::End => caret = text.len(),
                    Key::Enter => {
                        let ctx = self.ctx(m, web);
                        return Some(on_submit.0.iter().map(|t| t.render(&ctx)).collect());
                    }
                    _ => {
                        self.blur();
                        return Some(Vec::new());
                    }
                }
            }
        }
        let (variable, save) = (variable.clone(), *save);
        self.caret = caret;
        if changed {
            let v = Value::Str(text.into_iter().collect());
            if save {
                if let Err(e) = self.store.borrow_mut().set(&variable, crate::widget::value_to_json(&v)) {
                    crate::log::log(format!("[{}] {e}", self.cfg.name));
                }
            }
            self.overrides.insert(variable, Var::V(v));
        }
        Some(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing() {
        let cfg = toml::from_str(
            r##"
            name = "t"
            width = 200
            height = 40
            [[element]]
            type = "input"
            variable = "task"
            x = 0
            y = 0
            w = 200
            h = 30
            max_length = 12
            on_submit = "!lua:add"
            "##,
        )
        .unwrap();
        let (m, web) = (Metrics::new(), Web::default());
        let (mut w, errors) = Widget::new(cfg, &m);
        assert!(errors.is_empty(), "{errors:?}");
        w.states[0].bounds = tiny_skia::Rect::from_xywh(0.0, 0.0, 200.0, 30.0);
        let text = |w: &Widget| w.ctx(&m, &web).var("task").unwrap_or(Value::Null).to_string();
        assert_eq!(w.key(Key::Text("x".into()), &m, &web), None); // not focused
        assert!(w.focus_at(10.0, 10.0));
        w.key(Key::Text("comprar pão\n".into()), &m, &web);
        assert_eq!(text(&w), "comprar pão");
        w.key(Key::Text("!!!".into()), &m, &web);
        assert_eq!(text(&w), "comprar pão!"); // max_length
        w.key(Key::Backspace(true), &m, &web);
        assert_eq!(text(&w), "comprar ");
        w.key(Key::Home, &m, &web);
        w.key(Key::Delete(false), &m, &web);
        w.key(Key::Text("C".into()), &m, &web);
        assert_eq!((text(&w).as_str(), w.caret), ("Comprar ", 1));
        assert_eq!(w.key(Key::Enter, &m, &web), Some(vec!["!lua:add".to_string()]));
        // The script cleared the variable: the caret must not point past the end.
        w.overrides.insert("task".into(), Var::V(Value::Str(String::new())));
        w.key(Key::Backspace(false), &m, &web);
        w.key(Key::Text("é".into()), &m, &web);
        assert_eq!(text(&w), "é");
        w.key(Key::Escape, &m, &web);
        assert_eq!(w.focus, None);
        // Pressing outside of the field leaves it too.
        w.focus_at(10.0, 10.0);
        assert!(w.focus_at(10.0, 35.0));
        assert_eq!(w.focus, None);
    }

    #[test]
    fn words() {
        let c: Vec<char> = "um  dois três".chars().collect();
        assert_eq!([word_left(&c, 13), word_left(&c, 9), word_left(&c, 8), word_left(&c, 4), word_left(&c, 0)], [9, 4, 4, 0, 0]);
        assert_eq!([word_right(&c, 0), word_right(&c, 2), word_right(&c, 9), word_right(&c, 13)], [2, 8, 13, 13]);
    }

    #[test]
    fn caret_mouse_and_pasting() {
        let cfg = toml::from_str("name = 't'\nwidth = 100\nheight = 30\n[[element]]\ntype = 'input'\nvariable = 'v'\nx = 0\ny = 0\nw = 100\nh = 30").unwrap();
        let (m, web) = (Metrics::new(), Web::default());
        let (mut w, _) = Widget::new(cfg, &m);
        assert!(w.has_inputs());
        w.states[0].bounds = tiny_skia::Rect::from_xywh(0.0, 0.0, 100.0, 30.0);
        w.focus_at(5.0, 5.0);
        let text = |w: &Widget| w.ctx(&m, &web).var("v").unwrap_or(Value::Null).to_string();
        // Pasted text becomes one line, without control characters.
        w.key(Key::Text("a\r\nb\tc\u{7}\n\n".into()), &m, &web);
        assert_eq!(text(&w), "a b c");
        // The caret stops at both ends.
        w.key(Key::Right(false), &m, &web);
        assert_eq!(w.caret, 5);
        w.key(Key::Left(true), &m, &web);
        assert_eq!(w.caret, 4);
        w.key(Key::Delete(true), &m, &web);
        assert_eq!(text(&w), "a b ");
        w.key(Key::Home, &m, &web);
        w.key(Key::Left(false), &m, &web);
        w.key(Key::Backspace(false), &m, &web);
        assert_eq!((w.caret, text(&w).as_str()), (0, "a b "));
        w.key(Key::End, &m, &web);
        assert_eq!(w.caret, 4);
        // A click puts the caret at the nearest boundary between characters.
        w.states[0].stops = vec![5.0, 15.0, 20.0, 30.0, 35.0];
        w.focus_at(17.0, 5.0);
        assert_eq!(w.caret, 1);
        w.focus_at(90.0, 5.0);
        assert_eq!(w.caret, 4);
        // A field that disappears while typing loses the focus.
        w.states[0].bounds = None;
        assert_eq!(w.key(Key::Text("x".into()), &m, &web), None);
        assert_eq!((w.focus, text(&w).as_str()), (None, "a b "));
    }
}
