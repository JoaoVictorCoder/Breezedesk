# AGENTS.md: Breezedesk

Guide for AI agents (Claude Code, Codex, etc.) and new contributors. Read this before changing anything.

## What this is
Breezedesk is a lightweight desktop widget engine in Rust, in the spirit of Rainmeter, for **Windows 10/11** and **Linux** (KDE Plasma, GNOME, Hyprland, COSMIC, Sway...). Widgets are TOML files (plus optional Lua scripts and images) in a widgets folder; the app draws each one into its own transparent window. It ships with a visual editor (`breezedesk-editor`), a website (GitHub Pages) and a GitHub Actions release pipeline with automatic updates.

Repository: `JoaoVictorCoder/Breezedesk`. License MIT. Maintainer: Joao (JoaoVictorCoder).

## Language
- Code, comments, commit messages, README, CHANGELOG and PR descriptions are in **English**.
- Talk to Joao in **Portuguese (pt-BR)**.
- The website is bilingual (EN/PT): every user-facing string in `site/` needs both.

## Layout
Cargo workspace with two crates: the app (`.`) and the editor (`editor/`).

| Path | Role |
|---|---|
| `src/main.rs` | Entry point, CLI args (`--preview`, `--install-package`, `--help`, Linux control commands) |
| `src/config.rs` | Widget TOML format (serde). The source of truth for widget keys |
| `src/expr.rs` | Expression language used in `{...}` templates, `value`, `visible`, `rotate`, colors |
| `src/widget.rs` | Platform-independent widget runtime: variables, Lua, element state, hit areas |
| `src/render.rs` | Drawing into a `tiny_skia::Pixmap` (platform independent) |
| `src/metrics.rs`, `src/probe.rs`, `src/lhm.rs` | System data: CPU, RAM, net, disks, GPU, battery, temperatures |
| `src/media.rs`, `src/audio.rs` | Now playing (Windows media controls / MPRIS), audio loopback + FFT |
| `src/web.rs` | `[[web]]` downloads: JSON, RSS/Atom, text (one background thread) |
| `src/script.rs` | Embedded LuaJIT (`mlua`, vendored), sandboxed |
| `src/actions.rs` | Click actions |
| `src/snap.rs` | Snapping while dragging (pure, tested) |
| `src/package.rs` | `.breeze` widget packages. **Shared with the editor** via `#[path]` |
| `src/update.rs` | Self-update from GitHub Releases (checks `.sha256`) |
| `src/desk.rs`, `src/sysfont.rs`, `src/locale.rs`, `src/log.rs` | Shared desktop bits, system fonts, date language, log file |
| `src/win.rs`, `src/tray.rs` | **Windows only**: layered windows, input, timers, blur, tray, settings |
| `src/linux/` | **Linux only**: event loop (`mod.rs`), `wayland.rs` (layer-shell), `x11.rs` (ARGB windows, used on GNOME), `tray.rs` (StatusNotifierItem), `ipc.rs` (control socket), `sys.rs` |
| `editor/src/main.rs` | Breezedesk Editor (egui/eframe, glow). Edits the TOML with `toml_edit`, keeping comments |
| `widgets/` | Bundled example widgets. `config::tests::examples_parse` parses all of them |
| `installer/` | Windows NSIS installer, icon, manifest; `installer/linux/install.sh` |
| `scripts/` | `next-version.sh`, `package.sh` (Windows), `package-linux.sh` |
| `site/` | Static website: `index.html`, `style.css`, `app.js` (EN/PT translations, demo widgets, playground) |
| `.github/workflows/` | `ci.yml`, `release.yml`, `pages.yml` |

Platform code is gated with `#[cfg(windows)]` / `#[cfg(target_os = "linux")]`. Keep logic platform independent whenever possible (render, widget, snap, expr) so it can be tested on any OS; only window, input and OS integration go in `win.rs` / `src/linux/`.

## Commands
```bash
cargo build --workspace                 # debug build, app + editor
cargo test --workspace                  # all tests (runs on Linux and Windows)
cargo build --release --workspace       # release build
cargo run -- widgets --preview          # render each widget to ./preview-<name>.png and exit (works headless)
cargo run -- widgets                    # run with the repo's example widgets
cargo run -p breezedesk-editor          # run the editor
scripts/package-linux.sh                # dist/Breezedesk-linux-<arch>.tar.gz (after a release build)
```
Useful env vars: `BREEZEDESK_DEV=1` at build time (dev build, never self-updates), `BREEZEDESK_PREVIEW_SECS`, `BREEZEDESK_SCALE`, `BREEZEDESK_UPDATE_URL`.

Windows cross-build from Linux (MinGW + NSIS) is described in README → Development → Building. Official releases are built with MSVC on Windows runners.

Before you say a change is done: `cargo test --workspace` passes, and `cargo build --workspace` has no new warnings. If you touched platform code you cannot compile here (e.g. `win.rs` from Linux), say so explicitly; CI builds both.

## Conventions
- **Do not run `cargo fmt` on whole files.** The code is not rustfmt-formatted (it uses long, compact lines); a global format would bury the real diff. Match the surrounding style by hand.
- Every module starts with a `//!` doc comment saying what it does and which platform; keep it accurate.
- Comments explain *why* (antivirus heuristics, compositor quirks, compatibility), in plain English.
- Small dependency footprint and low memory/CPU are product features ("why it is light"). Justify any new crate; prefer `default-features = false`. Release profile is `lto`, `codegen-units = 1`, `panic = "abort"`, `strip`.
- Only measure what a widget uses (`metrics.rs` "wants"); no busy loops, no timers when nothing changes.
- Widget format changes must stay backward compatible (old widgets, `.plume` packages and `plume.*` Lua still work). When adding or changing a widget key, update together:
  1. `src/config.rs` (+ a test or an example in `widgets/`)
  2. `src/render.rs` / `src/widget.rs`
  3. the editor's key lists and defaults in `editor/src/main.rs`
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
- A release happens **only when a version tag `vX.Y.Z` is pushed** (`git tag v0.8.0 && git push origin v0.8.0`), or through "Run workflow" on `release.yml` (which picks the version with `scripts/next-version.sh`).
- `release.yml` builds on Windows (MSVC) and Linux (Ubuntu 22.04 x86_64 + aarch64, for glibc 2.35+), runs the tests, packages with `scripts/package.sh` and `scripts/package-linux.sh`, and publishes a GitHub release.
- **Installed copies update themselves from the latest release.** A bad release reaches every user. Treat tags as irreversible.
- Asset names are a contract with `src/update.rs` and older installed versions: `Breezedesk-Setup.exe(.sha256)`, `Plume-Setup.exe(.sha256)` (for Plume <= 0.6), `Breezedesk-X.Y.Z-portable.zip`, `Breezedesk-linux-<arch>.tar.gz(.sha256)`. Don't rename them.
- Bump `version` in **both** `Cargo.toml` and `editor/Cargo.toml` for a feature/breaking release, and date the CHANGELOG section.
- `pages.yml` deploys `site/` to GitHub Pages on pushes to `main` that touch `site/`.

## Gotchas
- `editor/src/main.rs` includes `src/package.rs` by path: changes there must compile in both crates.
- `build.rs` embeds the icon, manifest and version info into the Windows exe (antivirus heuristics distrust exes without them). On Linux it does nothing.
- GNOME has no layer-shell: widgets there use the X11 backend through XWayland.
- `--preview` is the way to check rendering in a headless environment (like a cloud agent).
