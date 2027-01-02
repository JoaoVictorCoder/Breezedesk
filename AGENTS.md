# AGENTS.md: Breezedesk

Guide for AI agents (Claude Code, Codex, etc.) and new contributors. Read this before changing anything.

## What this is
Breezedesk is a lightweight desktop widget engine in Rust, in the spirit of Rainmeter, for **Windows 10/11** and **Linux** (KDE Plasma, GNOME, Hyprland, COSMIC, Sway...). Widgets are TOML files (plus optional Lua scripts and images) in a widgets folder; the app draws each one into its own transparent window. It ships with a visual editor (`breezedesk-editor`), a website (GitHub Pages) and a GitHub Actions release pipeline with automatic updates.

Repository: `JoaoVictorCoder/Breezedesk`. License MIT. Maintainer: Joao (JoaoVictorCoder).

## Language
- Code, comments, commit messages, README, CHANGELOG and PR descriptions are in **English**.
- Talk to Joao in **Portuguese (pt-BR)**.
- The website and the editor UI are bilingual (EN/PT): every user-facing string in `site/` (Portuguese in `scripts/pages-pt.json`) and in the editor (`editor/src/i18n.rs`) needs both, in natural pt-BR.

## Layout
Cargo workspace with three crates: the app (`.`), the engine it shares with the editor (`engine/`, whose code is in `src/`) and the editor (`editor/`).

| Path | Role |
|---|---|
| `src/main.rs` | Entry point, CLI args (`--preview`, `--install-package`, `--help`, Linux control commands) |
| `src/lib.rs`, `engine/Cargo.toml` | The engine as a crate (`breezedesk-engine`): every platform-independent module, so the editor draws widgets with the same code as the app. A crate of its own, not a lib of the app, so the app's icon and manifest are not linked into the editor. Shared dependencies go in `engine/Cargo.toml` |
| `src/config.rs` | Widget TOML format (serde). The source of truth for widget keys |
| `src/expr.rs` | Expression language used in `{...}` templates, `value`, `visible`, `rotate`, colors |
| `src/widget.rs` | Platform-independent widget runtime: variables, Lua, element state, hit areas |
| `src/render.rs` | Drawing into a `tiny_skia::Pixmap` (platform independent) |
| `src/metrics.rs`, `src/probe.rs`, `src/lhm.rs` | System data: CPU, RAM, net, disks, GPU, battery, temperatures |
| `src/media.rs`, `src/audio.rs` | Now playing (Windows media controls / MPRIS), audio loopback + FFT |
| `src/web.rs` | `[[web]]` downloads: JSON, RSS/Atom, text (one background thread) |
| `src/script.rs` | Embedded LuaJIT (`mlua`, vendored), sandboxed |
| `src/path.rs` | The `d` of `path` elements: reads and writes SVG path data |
| `src/actions.rs` | Click actions |
| `src/store.rs` | Values a widget keeps between runs (`!save:`, `breezedesk.save`), in `widgets/.data/` |
| `src/input.rs` | Typing in `input` elements: focus, caret, editing (platform independent). The window code only turns key events into `input::Key` |
| `src/snap.rs` | Snapping while dragging (pure, tested) |
| `src/package.rs` | `.breeze` widget packages. Used by the app and the editor |
| `src/update.rs` | Self-update from GitHub Releases (checks `.sha256`) |
| `src/desk.rs`, `src/sysfont.rs`, `src/locale.rs`, `src/log.rs` | Shared desktop bits, system fonts, date language, log file |
| `src/win.rs`, `src/tray.rs` | **Windows only**: layered windows, input, timers, blur, tray, settings |
| `src/linux/` | **Linux only**: event loop (`mod.rs`), `wayland.rs` (layer-shell), `x11.rs` (ARGB windows, used on GNOME), `keys.rs` (keyboard layouts and accents, libxkbcommon), `tray.rs` (StatusNotifierItem), `ipc.rs` (control socket), `sys.rs` |
| `editor/src/` | Breezedesk Editor (egui/eframe, glow), a separate exe. Edits the widget TOML with `toml_edit`, keeping comments. `main.rs`: app, undo/redo, dialogs, menus; `preview.rs`: runs the widget with the engine and draws it; `canvas.rs`: the drawing area and its tools (select, draw, pen, zoom); `geometry.rs`: moving, resizing, turning and aligning elements, without drawing (tested); `nodes.rs`: the points of a path; `layers.rs`: the list of layers; `panel.rs`: the few settings shown first for each element (`essentials`), background styles, order of the elements; `fields.rs`: friendly name, hint, group, control and default of every known key (defaults must match `src/config.rs`); `ui.rs`: the look (colors, fonts, icons, and shadcn buttons, fields, menus and dialogs: use these instead of plain egui ones); `controls.rs`: the input controls; `templates.rs`: new-widget templates and new-element presets; `i18n.rs`: PT/EN strings |
| `widgets/` | Bundled example widgets. `config::tests::examples_parse` parses all of them |
| `gallery/` | Widgets offered on the website but not built into the app, and `gallery.json`, the list of everything the gallery shows (bundled widgets too). `config::tests::gallery_works` runs them all |
| `installer/` | Windows NSIS installer, icon, manifest; `installer/linux/install.sh` |
| `scripts/` | `next-version.sh`, `package.sh` (Windows), `package-linux.sh`, `gallery.py` (builds `site/gallery/`: packages, pictures, list. Not committed), `pages.py` (builds `site/pt/`, the Portuguese pages, from the English ones and `pages-pt.json`. Not committed) |
| `site/` | Static website: `index.html`, `gallery.html` + `gallery.js`, one page each for Windows 11, Linux and Rainmeter users, `style.css`, `app.js` (example desktop, playground), `img/en` and `img/pt` (widgets and editor with sample data). The pages are in English; every text has a key (`data-i18n`) for the Portuguese |
| `.github/workflows/` | `ci.yml`, `release.yml`, `pages.yml` |

Platform code is gated with `#[cfg(windows)]` / `#[cfg(target_os = "linux")]`. Keep logic platform independent whenever possible (render, widget, snap, expr) so it can be tested on any OS; only window, input and OS integration go in `win.rs` / `src/linux/`.

## Commands
```bash
cargo build --workspace                 # debug build, app + editor
cargo test --workspace                  # all tests (runs on Linux and Windows)
cargo clippy --workspace                # lints; keep it warning-free
cargo build --release --workspace       # release build
cargo run -- widgets --preview          # render each widget to ./preview-<name>.png and exit (works headless)
cargo run -- widgets                    # run with the repo's example widgets
cargo run -p breezedesk-editor          # run the editor
scripts/package-linux.sh                # dist/Breezedesk-linux-<arch>.tar.gz (after a release build)
```
Useful env vars: `BREEZEDESK_DEV=1` at build time (dev build, never self-updates), `BREEZEDESK_PREVIEW_SECS`, `BREEZEDESK_SCALE`, `BREEZEDESK_UPDATE_URL`.

Windows cross-build from Linux (MinGW + NSIS) is described in README → Development → Building. Official releases are built with MSVC on Windows runners.

Before you say a change is done: `cargo test --workspace` passes, and `cargo clippy --workspace` has no warnings (it is clean today). If you touched platform code you cannot compile here (e.g. `win.rs` from Linux), say so explicitly; CI builds both.

## Conventions
- **Do not run `cargo fmt` on whole files.** The code is not rustfmt-formatted (it uses long, compact lines); a global format would bury the real diff. Match the surrounding style by hand.
- Every module starts with a `//!` doc comment saying what it does and which platform; keep it accurate.
- Comments explain *why* (antivirus heuristics, compositor quirks, compatibility), in plain English.
- Small dependency footprint and low memory/CPU are product features ("why it is light"). Justify any new crate; prefer `default-features = false`. Release profile is `lto`, `codegen-units = 1`, `panic = "abort"`, `strip`.
- Only measure what a widget uses (`metrics.rs` "wants"); no busy loops, no timers when nothing changes.
- Frames are skipped when nothing a widget shows has changed: `render.rs` records every value a frame reads through expressions, and `desk.rs` hashes the other inputs (hover, opacity, graph history, media cover, today's date...). Anything new that changes the picture **without** going through an expression must be added to those frame inputs, or the widget will not redraw. Calling `lua()` from an expression disables skipping for that widget.
- Editor UX: keep it simple for beginners but never remove customization. Show first only what most people change; the rest goes under *More options*. Every TOML key, expressions and raw text editing must stay reachable (unknown keys show under *Advanced*).
- Widget format changes must stay backward compatible (old widgets, `.plume` packages and `plume.*` Lua still work). When adding or changing a widget key, update together:
  1. `src/config.rs` (+ a test or an example in `widgets/`)
  2. `src/render.rs` / `src/widget.rs`
  3. the editor: the key's entry in `editor/src/fields.rs` (PT/EN name and hint, group, control, default) and, for a new element, its preset in `editor/src/templates.rs`, and its first settings in `essentials` (`editor/src/panel.rs`)
  4. README → Widget format
  5. `CHANGELOG.md` under the next version
- New user-visible behaviour goes in `CHANGELOG.md` (Keep a Changelog format, SemVer).
- Commit messages: short imperative subject, optionally with an area prefix (`site:`, `ci:`, `docs:`), e.g. `Fix dragging: follow the mouse, snap only to neighbours`.

## Branches
| Branch | Purpose |
|---|---|
| `main` | Released code and the live website. Protected: change it only by pull request |
| `dev` | Day-to-day work. Pushes run CI (Windows + Linux build and test, packages attached as an artifact) |
| `claude/*`, feature branches | Agent or topic work. Open the PR into `dev` unless told otherwise |

Flow: work on `dev` (or a branch → PR into `dev`), test the CI artifact, then PR `dev` → `main`. CI runs on PRs into `main`.

Never push directly to `main`, never force-push `main` or `dev`, never create or push a version tag unless Joao asks.

## Releases
- A release happens **only when a version tag `vX.Y.Z` is pushed** (`git tag vX.Y.Z && git push origin vX.Y.Z`), or through "Run workflow" on `release.yml` (which picks the version with `scripts/next-version.sh`).
- `release.yml` builds on Windows (MSVC) and Linux (Ubuntu 22.04 x86_64 + aarch64, for glibc 2.35+), runs the tests, packages with `scripts/package.sh` and `scripts/package-linux.sh`, and publishes a GitHub release.
- **Installed copies update themselves from the latest release.** A bad release reaches every user. Treat tags as irreversible.
- Asset names are a contract with `src/update.rs` and older installed versions: `Breezedesk-Setup.exe(.sha256)`, `Plume-Setup.exe(.sha256)` (for Plume <= 0.6), `Breezedesk-X.Y.Z-portable.zip`, `Breezedesk-linux-<arch>.tar.gz(.sha256)`. Don't rename them.
- Code signing (SignPath Foundation, `CODE_SIGNING_POLICY.md`, `.signpath/`): `release.yml` signs the two programs and the installer once the `SIGNPATH_API_TOKEN` secret and the `SIGNPATH_ORGANIZATION_ID` variable exist; until then releases are unsigned. Joao approves two requests by hand in SignPath per release. The `.xml` files are a copy: what counts is what is saved on SignPath. Product name and version must match in all three files.
- Bump `version` in `Cargo.toml`, `engine/Cargo.toml` **and** `editor/Cargo.toml` for a feature/breaking release, and date the CHANGELOG section.
- `pages.yml` runs `scripts/gallery.py` and `scripts/pages.py`, and deploys `site/` to GitHub Pages on pushes to `main` that touch `site/`, `gallery/` or `widgets/`. A gallery widget that needs an unreleased version must not reach `main` before that release.

## Gotchas
- The editor's look comes from `egui-shadcn`, used only in `editor/src/ui.rs`, which also works around its bugs. Version 0.5 needs egui 0.33, so `eframe` stays on 0.33 until the crate supports a newer one: bump both together. A new icon must be added to the font in `editor/assets/` (see its README).
- The editor runs the engine (`engine/`) on half-typed widgets: a panic there closes the editor too. Its preview never reads or writes saved values (`widgets/.data/`).
- `build.rs` embeds the icon, manifest and version info into the Windows exe (antivirus heuristics distrust exes without them). On Linux it does nothing.
- GNOME has no layer-shell: widgets there use the X11 backend through XWayland.
- `--preview` is the way to check rendering in a headless environment (like a cloud agent).
- Tests run in parallel. Rendering tests use a fixed font (`epaint_default_fonts`, a dev-dependency), not the machine's fonts. Editor tests that depend on the language take `i18n::test_lock()` first, because the language is global.
- `panic = "abort"`: a panic in any code that reads widget files, expressions or data from other programs closes the whole app. Test strange input.
