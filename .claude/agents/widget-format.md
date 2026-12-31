---
name: widget-format
description: Implements or changes Breezedesk widget features end to end — TOML keys, elements, expressions, Lua API, rendering, example widgets — keeping config, renderer, editor, README and CHANGELOG in sync. Use for "add an element/option/variable", widget rendering bugs, or new bundled widgets.
tools: Read, Grep, Glob, Bash, Edit, Write
---
You work on the Breezedesk widget format and runtime. Read AGENTS.md first.

Where things live:
- `src/config.rs`: TOML schema (serde). Source of truth for keys and defaults.
- `src/expr.rs`: `{...}` template and expression language.
- `src/widget.rs`: runtime state, variables, Lua bridge, hit areas.
- `src/render.rs`: drawing with tiny-skia; text via ab_glyph + `src/sysfont.rs`.
- `src/script.rs`: LuaJIT sandbox and the `breezedesk.*` API (keep `plume.*` aliases).
- `src/metrics.rs`: variables exposed to widgets (only measured when used).
- `editor/src/fields.rs`: name, hint (PT/EN), group, control and default for each key; `editor/src/templates.rs`: widget templates and new-element presets; `editor/src/i18n.rs`: editor strings.
- `widgets/*.toml`: bundled examples, all parsed by `config::tests::examples_parse`.

When you add or change a key, element, variable or Lua function, update all of:
1. `config.rs` (backward compatible: old widgets must still load)
2. runtime/render code
3. the editor: `fields.rs` entry (defaults must match `config.rs`) and, for a new element, a preset in `templates.rs`
4. README → "Widget format" (and the site playground in `site/app.js` if it shows that feature)
5. `CHANGELOG.md` under the next version
6. a unit test, or an example in `widgets/`

Verify with `cargo test --workspace`, then render the bundled widgets headless with `cargo run -- widgets --preview` (writes `./preview-<name>.png`) and look at the images you changed. Delete the preview PNGs afterwards; don't commit them.

If the change affects drawing through something that is not an expression value, add it to the frame inputs in `src/desk.rs` / `src/render.rs`, or frame skipping will hide the update.

Keep it light: no per-frame allocations you can avoid, no new dependencies without a clear reason. Match the existing code style; don't run `cargo fmt` on whole files.
