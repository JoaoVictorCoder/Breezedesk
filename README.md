# Breezedesk

[![Latest release](https://img.shields.io/github/v/release/JoaoVictorCoder/Breezedesk)](https://github.com/JoaoVictorCoder/Breezedesk/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](https://github.com/JoaoVictorCoder/Breezedesk/blob/main/LICENSE)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6.svg)](https://github.com/JoaoVictorCoder/Breezedesk/releases/latest)
[![Linux](https://img.shields.io/badge/Linux-KDE%20%7C%20GNOME%20%7C%20Hyprland%20%7C%20COSMIC-FCC624.svg)](https://github.com/JoaoVictorCoder/Breezedesk/releases/latest)
[![Made with Rust](https://img.shields.io/badge/Made%20with-Rust-orange.svg)](https://www.rust-lang.org/)

Lightweight desktop widgets for **Windows and Linux** (KDE Plasma, GNOME, Hyprland, COSMIC and others), in the spirit of Rainmeter, written in Rust and built to use as little CPU and RAM as possible.

**~3.5 MB · draws a widget in under 0.5 ms · no ads, no account, no tracking · free and open source.**

**Website:** https://joaovictorcoder.github.io/Breezedesk/ — **Download:** [Windows and Linux](https://github.com/JoaoVictorCoder/Breezedesk/releases/latest)

> Breezedesk was called **Plume** until version 0.6. Installed copies update and move their widgets and settings automatically; `.plume` packages and `plume.*` in Lua scripts keep working.

![preview](preview.png)

## Features
- Transparent widgets drawn on the desktop, always on top or in a normal window layer. You can drag them, make them click-through and set their opacity.
- Text (with wrapping, bold and italic), rectangles, free shapes (SVG paths), bars, line graphs, circular gauges, images, a month calendar, text fields and an audio visualizer.
- **Breezedesk Editor**: edit widgets visually, without touching TOML.
- **Widget packages** (`.breeze`): share widgets as one file; double-click to install.
- Sharp on high-DPI screens (125%, 150%, 4K) and across monitors with different scaling.
- Variables, math and conditions in any text, color or value: `{cpu > 80 ? 'HOT' : 'ok'}`.
- CPU (total and per core), RAM, GPU, VRAM, disks, temperatures, network, ping, battery, top processes, uptime and date/time (in your language).
- Reads LibreHardwareMonitor sensors when it is running (CPU/GPU temperatures on any PC, fans, voltages...).
- Now playing (Spotify, browsers, players...) with cover art and media controls.
- Internet data: any JSON API, plus RSS/Atom feeds.
- **Type on the desktop:** text fields, and a to-do list that remembers your tasks.
- **LuaJIT** scripts for anything the TOML can't express.
- Click, right-click, middle-click and scroll actions: open apps, URLs and folders, control media and volume, set variables, call Lua.
- Hover effects, smooth animations, rotation, blur and acrylic backgrounds.
- Snap to screen edges and to other widgets while dragging; lock positions; widgets left on a disconnected monitor come back.
- Widgets reload automatically when you save their files.
- A system tray icon, an option to start with Windows (or on login on Linux), and a log file.

## Why it is light
- Talks to the system directly: the Win32 API on Windows, Wayland or X11 on Linux. No UI framework, no webview.
- Each widget is a *layered* window (`UpdateLayeredWindow`) on Windows, and a layer-shell surface (Wayland) or an ARGB window (X11) on Linux, with per-pixel transparency.
- Drawing is done in software (`tiny-skia`), and text with `ab_glyph` plus a glyph cache (fonts are read on demand, not loaded whole).
- **Only what is used gets measured.** If no widget shows the GPU, the GPU is never queried. The audio, media and internet background threads only start when a widget needs them, and audio capture stops when nothing reads it.
- System metrics are sampled at most once per second and shared by every widget.
- Hidden widgets are not redrawn at all.
- Downloads use WinHTTP (built into Windows) or `curl` on Linux, so no TLS library is bundled.

## Install
Download **`Breezedesk-Setup.exe`** from the [latest release](https://github.com/JoaoVictorCoder/Breezedesk/releases/latest) and run it.
- It installs for your user only, so it needs no administrator rights. The program goes to `%LOCALAPPDATA%\Programs\Breezedesk`.
- It adds a Start menu shortcut and an entry in *Apps & features* to uninstall it.
- **Your widgets** live in `%APPDATA%\Breezedesk\widgets`. Installs and updates never touch them, and the uninstaller asks before deleting them.
- Windows may show a SmartScreen warning because the program is not signed: click *More info* → *Run anyway*.
- Code signing policy: see [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md).
- Some antivirus programs (e.g. Windows Defender's `Wacatac!ml`) can flag new, unsigned programs by mistake. The `!ml` means a machine-learning guess, not a known virus. The full source code is in this repository, and false positives can be reported to Microsoft at https://www.microsoft.com/en-us/wdsi/filesubmission.

**Portable:** download `Breezedesk-X.Y.Z-portable.zip` instead, extract it anywhere and run `breezedesk.exe`. A `widgets` folder next to the `.exe` makes Breezedesk portable: it keeps everything in that folder.

## Linux
Download **`Breezedesk-linux-x86_64.tar.gz`** (or `-aarch64` for ARM) from the [latest release](https://github.com/JoaoVictorCoder/Breezedesk/releases/latest), then:
```bash
tar xzf Breezedesk-linux-x86_64.tar.gz
sh breezedesk/install.sh
```
- It installs for your user only (no root): the program goes to `~/.local/share/breezedesk`, with `breezedesk` and `breezedesk-editor` in `~/.local/bin` and entries in the app menu. `.breeze` packages open with Breezedesk.
- **Your widgets** live in `~/.config/breezedesk/widgets`. To uninstall: `sh ~/.local/share/breezedesk/install.sh --uninstall` (widgets are kept).
- Needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later). Nothing else is required; `curl`, libxkbcommon (for typing in text fields; every desktop has it), PipeWire/PulseAudio and `zenity` or `kdialog` are used when present.
- Updates work like on Windows: the installed copy downloads the new archive, checks its SHA-256 and re-runs `install.sh`.

| Desktop | How it works |
|---|---|
| **KDE Plasma** (Wayland or X11) | Widgets sit on the desktop layer; `blur`/`acrylic` use KWin's blur. Tray icon in the system tray. |
| **Hyprland**, Sway, river, Niri... | Layer-shell surfaces (namespace `breezedesk`). For blur on Hyprland, add a layer rule for the `breezedesk` namespace (e.g. `layerrule = blur, breezedesk` plus `ignorezero`; the syntax depends on your Hyprland version). Tray icon in Waybar's `tray` module. Start it with `exec-once = breezedesk`. |
| **COSMIC** | Layer-shell surfaces; tray icon in the panel's notification tray. |
| **GNOME** | GNOME has no layer-shell, so widgets are X11 windows (through XWayland on Wayland sessions), kept below other windows on every workspace. GNOME has no tray: install the *AppIndicator and KStatusNotifierItem Support* extension, or use the editor's control bar and the commands below. |

Breezedesk picks Wayland when the compositor supports layer-shell and X11 otherwise; `BREEZEDESK_BACKEND=x11` or `wayland` forces one. `BREEZEDESK_SCALE=1.5` overrides the scale on X11.

**Commands** (talk to the running copy, handy for keyboard shortcuts):
```bash
breezedesk --toggle                # show/hide all widgets
breezedesk --toggle-widget clock   # one widget
breezedesk --reload --lock --editor --gallery --folder --check-update --status --quit
```
Right-clicking a widget with no right-click action opens the editor, which also has the tray menu's switches (show/hide, lock, start on login, updates, quit).

On Linux, data comes from the usual places: `/proc` and `/sys` (CPU, RAM, battery, AMD GPU), `hwmon` sensors for temperatures (`sensor('/cpu-k10temp/0/temperature/1')`-style ids), NVML for NVIDIA GPUs, MPRIS for now playing, and PipeWire/PulseAudio for the visualizer. Fonts are found with fontconfig paths; Windows fonts named in widgets (Segoe UI, Consolas...) are replaced with similar free fonts.

## Updates
Installed copies check GitHub for a new release 20 seconds after starting and then every 6 hours. A new version is downloaded, checked against its published SHA-256, installed silently, and Breezedesk restarts. You get a notification when this happens.
- To turn this off, uncheck *Automatic updates* in the tray menu. Breezedesk then only tells you that an update exists.
- *Check for updates* in the tray menu checks right away.
- Portable copies are never changed: they only tell you that an update exists.

## Usage
- **Tray icon:** left click shows/hides all widgets; right click opens the menu.
- **Menu** (tray icon or right click on a widget): *Show/Hide widgets*, *Widgets* (show/hide each one), *Lock positions*, *Edit widgets...*, *Get more widgets...* (the gallery), *Reload widgets*, *Open widgets folder*, *Install example widgets*, *Open log*, *Start with Windows*, *Check for updates*, *Automatic updates* and *Exit*.
- **Drag:** drag any part of a widget that is not clickable. It snaps to screen edges and other widgets (hold **Shift** to place it freely). Positions and hidden widgets are saved in `widgets\breezedesk.state`.
- **Edit visually:** *Edit widgets...* opens Breezedesk Editor (also in the Start menu). *New widget* starts from a template. The widget is shown live in the middle: click a part to change its text, color or size, drag it to move it, pull a corner to resize it or the round handle to turn it, draw shapes with the tools at the top (pen included), and use *Add* for more texts, bars, gauges, images... *Menu > Shortcuts* lists the keys. Everything is saved as you go and appears on the desktop, and Ctrl+Z undoes it. Every other setting is under *More options*, and the editor is in Portuguese and English.
- **Packages:** double-click a `.breeze` file (or a `.plume` file from before the rename) to install its widgets (you are asked first). In the editor, *Share* creates one from a widget, with its script and images.
- **Errors** in widget files show up as a notification and are written to `widgets\breezedesk.log`.
- **Other folder:** `breezedesk.exe C:\my\widgets` uses that folder instead.
- **PNG preview** (works on any OS): `breezedesk --preview widgets`

## Examples
| File | Shows |
|---|---|
| `clock.toml` | Digital clock with a blurred background |
| `system.toml` | CPU graph with a conditional color, RAM, GPU, disk, temperatures, network, battery |
| `analog-clock.toml` | Rotation driven by expressions, hover opacity |
| `gauges.toml` | Circular gauges, colors from `[variables]`, acrylic background |
| `media.toml` | Now playing, cover art, media buttons, volume on scroll, audio visualizer |
| `weather.toml` + `weather.lua` | JSON API (open-meteo, no key) + LuaJIT script |
| `news.toml` | RSS reader with clickable headlines and paging (`!set`) |
| `launcher.toml` | Image, app buttons with hover effects |
| `calendar.toml` | Month calendar in your language, browse months with clicks/scroll |
| `processes.toml` | Top processes, per-core CPU bars (animated), ping |
| `todo.toml` + `todo.lua` | To-do list: a text field, and tasks remembered between runs |

Set `enabled = false` in a file to turn a widget off.

**More widgets:** the [gallery](https://joaovictorcoder.github.io/Breezedesk/gallery.html) has a pomodoro, notes, a countdown, a world clock, currencies and crypto. Download one and double-click it. To add yours, see [`gallery/`](gallery/README.md).

## Widget format (`widgets/*.toml`)
```toml
name = "my-widget"      # unique
enabled = true
x = 100
y = 100
width = 250
height = 100
update_ms = 1000        # how often data is refreshed (16 = 60 fps)
z = "bottom"            # bottom (on the desktop) | normal | top (always on top)
opacity = 255           # 0-255
hover_opacity = 255     # opacity while the mouse is over the widget (optional)
scale = 1.0             # size multiplier, on top of the monitor's scaling
draggable = true
click_through = false
font = "C:/Windows/Fonts/segoeui.ttf"
script = "my-widget.lua"   # optional, LuaJIT

[variables]             # your own values; strings can contain {expressions}
accent = "#5AC8FA"
limit = 80
label = "CPU {cpu}%"

[background]
color = "#101018C0"     # #RRGGBB or #RRGGBBAA, or an expression
radius = 12
border = "#FFFFFF30"
border_width = 1
blur = "none"           # none | blur | acrylic

[[web]]                 # data from the internet (optional, any number)
name = "weather"
url = "https://api.example.com/data?city={city}"
interval = 600          # seconds
format = "json"         # json | rss | text

[[element]]
type = "text"
x = 10
y = 10
text = "{label}"
```

### Elements
| `type` | Fields |
|---|---|
| `text` | x, y, text, size, color, align (`left`/`center`/`right`), font, bold, italic, wrap (width in pixels), max_lines |
| `rect` | x, y, w, h, color, radius, border, border_width |
| `path` | x, y, d, color (fill), border (line), border_width. Any shape: `d` is written like the `d` of an SVG path (`M L H V C S Q T A Z`), starting from x, y. |
| `bar` | x, y, w, h, value, min (0), max (100), color, background, radius, vertical |
| `graph` | x, y, w, h, value, min, max, color, fill, line_width, step |
| `ring` | x, y (center), radius, thickness, value, min, max, color, background, start (-90), sweep (360), round_caps |
| `image` | x, y, w, h, path, hover_path, radius, opacity (0-1). PNG, JPG, BMP or ICO. |
| `spectrum` | x, y, w, h, bars, color, gap, radius. Shows what the speakers are playing. |
| `calendar` | x, y, w, h, size, color, dim_color, today_color, today_text, header, monday_first, offset (months, an expression) |
| `input` | x, y, w, h, variable, placeholder, size, color, placeholder_color, background, radius, border, border_width, focus_color, max_length (200), save (false), on_submit. A one-line text field. |

**Text fields:** click an `input` to type in it. The text goes into the variable named by `variable`, so `{note}` shows it elsewhere and `!set:note = ''` clears it. `on_submit` runs its actions on Enter, and `save = true` remembers the text between runs. Esc or a click elsewhere leaves the field. Ctrl+V pastes; there is no text selection.

Fields every element has:

| Field | |
|---|---|
| `visible` | Expression; the element is only drawn while it is true. |
| `on_click`, `on_right_click`, `on_middle_click`, `on_scroll_up`, `on_scroll_down` | One action or a list of actions. |
| `hover_color` | Color used while the mouse is over the element. |
| `rotate` | Degrees; can be an expression (`"second * 6"`). |
| `rotate_center` | `[x, y]` pivot, in widget coordinates. Defaults to the element's center. |
| `animate` | Bars and rings slide to new values over this many milliseconds (e.g. `300`). |
| `name`, `locked` | For the editor only: the name in its list of layers, and `true` to keep the mouse from grabbing the element there. |

Colors can be fixed (`"#FF8800"`) or expressions (`"cpu > 80 ? '#FF3B30' : accent"`).

### Expressions
Everything inside `{...}` in text, and the `value`, `visible`, `rotate` and color fields, is an expression:

```
cpu * 2                     + - * / %
cpu > 80 ? "HOT" : "ok"     comparisons, && || ! (also and/or/not), ternary
if(battery < 20, "low", "") functions
weather.current.temp        dotted paths into web data and Lua tables
"CPU " + cpu + "%"          joins text
```
Numbers keep a sensible number of decimals: `cpu` shows none, `ram_used` shows one. Use `round(x, n)` to choose.

**Functions:** `round(x, n)`, `floor`, `ceil`, `abs`, `min`, `max`, `clamp(x, lo, hi)`, `if(c, a, b)`, `default(x, fallback)`, `is_null(x)`, `num`, `str`, `upper`, `lower`, `len`, `trunc(text, n)`, `pad(x, width)`, `fmt_bytes(n)`, `fmt_time(seconds)`, `time(format, locale)`, `cpu_core(n)`, `top_name(i)`, `top_cpu(i)`, `top_mem(i)`, `topmem_name(i)`, `topmem_cpu(i)`, `topmem_mem(i)`, `ping(host)`, `sensor(name)`, `disk(drive)`, `disk_used(drive)`, `disk_free(drive)`, `disk_total(drive)`, `get('dynamic.path')`, `web_ready(name)`, `lua(function, args...)`.

**Variables:**

| | |
|---|---|
| CPU / memory | `cpu`, `cpu_cores`, `cpu_core(n)` (n from 0), `ram`, `ram_used`, `ram_total`, `ram_free` (GB) |
| Processes | `top_name(i)`, `top_cpu(i)` (%), `top_mem(i)` (MB): i-th program using the most CPU (from 0). `topmem_*` sorts by memory. |
| Network latency | `ping('1.1.1.1')` in ms (`null` without an answer), measured every 5 s |
| GPU | `gpu` (%), `gpu_mem` (%), `gpu_mem_used`, `gpu_mem_total` (GB) |
| Temperatures | `cpu_temp`, `gpu_temp` (°C); `sensor('CPU Package')` reads any LibreHardwareMonitor sensor by name or identifier |
| Disk | `disk`, `disk_used`, `disk_free`, `disk_total` (drive C:, or use the functions) |
| Network | `net_down`, `net_up` (text, e.g. "1.2 MB/s"), `net_down_bytes`, `net_up_bytes` |
| Battery | `has_battery`, `battery`, `battery_charging`, `battery_plugged`, `battery_time` |
| Media | `media_title`, `media_artist`, `media_album`, `media_playing`, `media_active`, `media_status`, `media_position`, `media_duration` (s), `media_progress` (%), `media_cover` (use as an image `path`) |
| Audio | `audio_level` (0-100) |
| Time | `hour`, `hour12`, `minute`, `second`, `day`, `month`, `year`, `weekday`, `uptime`, `uptime_s`, `time('%H:%M')` ([chrono format](https://docs.rs/chrono/latest/chrono/format/strftime/)). Day and month names follow the Windows language; `time('%A', 'en_US')` picks another. |

A sensor that is not available gives `null`, which shows as empty text. Use `default(gpu_temp, '-')` to show something else.

### Actions
```
https://example.com            open a URL, file, folder or program
"C:\Path\app.exe" --arg        program with arguments (quote the path)
assets/readme.txt              paths are relative to the widgets folder
!reload  !exit                 reload widgets / quit Breezedesk
!hide  !show  !toggle          all widgets
!toggle:clock                  show/hide one widget by name
!refresh                       update this widget now
!set:name=expression           set a variable (e.g. !set:page = page + 1)
!save:name=expression          set a variable and remember it between runs
!lua:function                  call a function of the widget's script
!lua:function(1, name)         ...with arguments (expressions)
!media:playpause | next | prev | stop
!volume:up | down | mute
```
Actions are templates too: `on_click = "{news.items.0.link}"`.

### Lua scripts (LuaJIT)
```lua
-- update() runs on every widget update; the table it returns becomes variables.
function update()
  local cpu = breezedesk.get("cpu")
  return { status = cpu > 80 and "Busy" or "Idle", info = { cores = 8 } }  -- {status}, {info.cores}
end

-- Any function can be used in expressions ({lua('double', cpu)}) or actions (!lua:clicked).
function double(x) return x * 2 end
function clicked() breezedesk.set("count", (breezedesk.get("count") or 0) + 1) end
```
- **Host API:** `breezedesk.get(name)`, `breezedesk.eval("expression")`, `breezedesk.set(name, value)` (persistent variable), `breezedesk.run("action")`, `breezedesk.log(...)`, `breezedesk.widget`.
- **Remembering values:** `breezedesk.save(name, value)` keeps a number, text or table between runs (`nil` forgets it) and also sets it as a variable; `breezedesk.load(name, default)` reads it back. See [Saved values](#saved-values).
- **Optional `init()`:** called once after the script loads.
- **Sandbox:** scripts get `string`, `table`, `math`, `bit`, `jit` and `os.time/date/clock`. File access (`io`), `require` and running programs are not available, so a downloaded widget cannot touch your files.

### Saved values
`!save:`, `breezedesk.save` and `save = true` on an `input` keep values when Breezedesk closes. When the widget loads they come back as variables (`{count}`, `{tasks.0.text}`), winning over `[variables]`.

They are stored in `widgets/.data/<file name of the widget>.json`, up to 1 MB per widget, as plain text: do not keep passwords there. Renaming the `.toml` file starts empty; delete the `.json` to reset a widget. Exported packages do not include them.

## Notes and limits
- **Temperatures:** with [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) running, CPU and GPU temperatures (any brand) come from it. Without it, the CPU temperature uses Windows' ACPI sensor, which many PCs do not expose, and the GPU temperature works with NVIDIA drivers. A missing sensor shows as `null`.
- **Blur/acrylic** uses the same Windows API as Rainmeter's blur plugins. On some Windows 10 builds acrylic makes dragging feel slow; use `blur` there.
- **Media** works with any app that shows up in the Windows media overlay.
- Symbols missing from the chosen font (♪ ☀ ⏯ ...) are taken automatically from Segoe UI Symbol or Segoe UI Emoji.

## Project layout
| File | Role |
|---|---|
| `src/config.rs` | TOML format |
| `src/expr.rs` | Expression language and templates |
| `src/widget.rs` | Widget runtime: variables, script and state |
| `src/render.rs` | Drawing (cross-platform) |
| `src/metrics.rs`, `src/probe.rs` | System data, battery, GPU, temperatures |
| `src/media.rs`, `src/audio.rs` | Now playing, audio loopback + FFT |
| `src/web.rs` | Downloads, JSON and RSS |
| `src/script.rs` | LuaJIT |
| `src/store.rs`, `src/input.rs` | Values saved between runs, typing in text fields |
| `src/actions.rs` | Click actions |
| `src/update.rs` | Automatic updates from GitHub Releases |
| `src/package.rs` | `.breeze` widget packages |
| `src/lib.rs`, `engine/` | The parts above as a crate, shared by the app and the editor |
| `src/locale.rs`, `src/lhm.rs`, `src/ping.rs` | Date language, LibreHardwareMonitor sensors, ping |
| `editor/` | Breezedesk Editor (egui with shadcn components), a separate program: `breezedesk-editor.exe` |
| `src/win.rs`, `src/tray.rs` | Windows, mouse, timers, auto-reload, blur, tray, settings |
| `src/desk.rs`, `src/sysfont.rs` | Shared by both platforms: saved positions, frame cache, system fonts |
| `src/linux/` | Linux: event loop, Wayland and X11 backends, tray (StatusNotifierItem), commands, settings |
| `installer/breezedesk.nsi` | Windows installer (NSIS) |
| `installer/linux/` | Linux `install.sh` and icon |
| `scripts/` | Version picking and packaging (used by the workflows) |
| `.github/workflows/` | CI on `dev` and on pull requests, releases on version tags, website on `main` |

## Development
### Branches and releases
| Branch | What happens on push |
|---|---|
| `dev` | **CI** builds and tests on Windows and Linux. The installer, the portable zip and the Linux archive are attached to the workflow run as an artifact (*Actions* → the run → *Artifacts*). Users are not affected, and these dev builds never update themselves. |
| `main` | Released code. Changes to `site/` publish the website. Pushing to `main` does **not** make a release. |
| tag `vX.Y.Z` | **Release**: builds, tests and publishes a GitHub release. Installed copies update to it automatically. |

Day-to-day flow:
1. Work and push on `dev`, then test the build from the CI artifact.
2. When it is good, open a pull request `dev` → `main`. CI runs on the PR.
3. To release, tag the merged `main`: `git tag vX.Y.Z && git push origin vX.Y.Z` (or run the Release workflow by hand, which picks the version).

To protect `main` from direct pushes, go to *Settings* → *Branches* → add a rule for `main` with *Require a pull request before merging*.

### Version numbers
A pushed tag `vX.Y.Z` releases that version. When the workflow is run by hand, it uses the version in `Cargo.toml` if no release has it yet. Otherwise it releases the latest version with the last number + 1. Bugfix releases need no change. For new features or breaking changes, bump `version` in `Cargo.toml` (e.g. `0.5.3` → `0.6.0`) in the pull request.

### Building
On Windows: `cargo build --release` (needs the *Desktop development with C++* tools).

Releases are built on Windows with the Microsoft toolchain (MSVC), then packaged on Linux. To build and package everything on Linux instead (cross-compiling):
```bash
sudo apt-get install gcc-mingw-w64-x86-64 nsis zip
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
scripts/package.sh 0.5.0        # → dist/ (installer, checksum, portable zip)
```

On Linux: `cargo build --release`, then `scripts/package-linux.sh` makes `dist/Breezedesk-linux-<arch>.tar.gz`. Release builds for Linux are made on Ubuntu 22.04 so they run on older distributions too.

## License
[MIT](LICENSE)
