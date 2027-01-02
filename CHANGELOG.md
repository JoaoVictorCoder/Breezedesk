# Changelog

Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); this project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]
### Changed
- The website moved to https://breezedesk.joaovictorcoder.dev/. Links to the old address redirect to it.
- **New website**: an example desktop where the widgets can be dragged and turned off, pictures with sample data, the new editor, and pages for Windows 11, Linux and people coming from Rainmeter. The Portuguese version has its own pages, so search engines can show it. Fonts come from the site itself, not from Google.

## [0.13.0] - 2027-01-02
### Added
- **The editor works like a vector drawing program:**
  - **Tools** for rectangles, ellipses, lines, free shapes (pen) and texts. Double-click a shape to edit its points and curves.
  - **Select several** parts (Shift+click, or drag a box around them) to move, resize, recolor or delete them together.
  - **Eight handles** to resize from any side, and one to turn. Position, size and rotation can also be typed.
  - **Align** to the widget or to each other, and space evenly.
  - **Layers**: the parts of the widget are always listed on the left. Drag to change the order, hide, lock or rename them.
  - **Zoom** (Ctrl and the mouse wheel) and pan (wheel, middle button or Space), with an optional **grid and rulers**.
  - **Copy and paste** parts, also between widgets, and a right-click menu. *Menu > Shortcuts* lists every key.
- **`path` element**: any shape made of lines and curves, written like an SVG path, with a fill and/or a line.
- `name` and `locked` on any element, used only by the editor.

### Changed
- **New look for the editor**, with the components of [shadcn for egui](https://github.com/FerrisMind/shadcn-rs): buttons, switches, lists, sliders, text fields, menus and dialogs. Every setting is where it was; the background styles are now a grid and the language is chosen directly in *Menu*.

## [0.12.0] - 2027-01-01
### Changed
- **Breezedesk Editor was redesigned for people who never edited a widget**:
  - The widget is in the middle of the window, live, drawn by the same code as on the desktop. Click a part to select it, drag it to move it, pull a corner to resize it. It snaps to the edges and centers of the others (hold Alt to place it freely).
  - The side shows only what matters for the selected part, with color swatches, sliders and names instead of code ("Time (14:30)"). Everything else is still there, under *More options*.
  - *New widget* and *Add* show a picture of each choice.
  - One-click background styles: dark, light, glass or none. Texts change color with them to stay readable.
  - Arrow keys move the selected part (Shift: 10 pixels), Delete removes it, Ctrl+D duplicates it.
  - Auto-save waits while something is incomplete, so the widget does not break on the desktop.

## [0.11.0] - 2026-12-31
### Added
- **Widget gallery** on the website: https://joaovictorcoder.github.io/Breezedesk/gallery.html. Download a widget and double-click it to install; anyone can send theirs (`gallery/README.md`).
- Five new widgets in it: pomodoro, notes, countdown, world clock, currencies and crypto. They work with Breezedesk 0.10.0.
- **Get more widgets...** in the tray menu and in the editor opens the gallery. On Linux, also `breezedesk --gallery`.

### Fixed
- Breezedesk no longer closes when a widget uses `clamp()` with a limit that is not a number (such as `0 / 0`) or `pad()` with a huge width.
- Linux: it no longer closes when a player gives a cover path with a `%` before an accented letter.
- Linux: widgets made on Windows use the closest installed font for Segoe UI, Arial and Calibri, instead of always the general one.
- Editor: adding a placeholder to a text field no longer breaks the widget (it wrote a number instead of text).

## [0.10.0] - 2026-12-30
### Added
- **To-do list** (`todo.toml`, also in the editor's *New widget*): type a task and press Enter, click it when it is done. The list is remembered.
- **Text fields**: the `input` element lets you type on the desktop (accents, paste with Ctrl+V). The text goes into a variable; `on_submit` runs actions on Enter and `save = true` remembers it.
- **Saved values**: `!save:name=expression`, and `breezedesk.save(name, value)` / `breezedesk.load(name, default)` in Lua, keep values between runs (in `widgets/.data`, up to 1 MB per widget). Scripts still have no file access.
- `!lua:function(...)` accepts arguments, e.g. `!lua:toggle(2)`.

### Security
- Widget packages cannot install files into hidden folders, such as the one with the saved values.

## [0.9.1] - 2026-12-30
### Fixed
- **Breezedesk never runs twice.** Opening it again (Start menu, shortcut, `.breeze` package, start on login) no longer starts a second copy with duplicate widgets: the running one shows its widgets and a notification instead. Windows uses a named mutex and Linux a lock file (`flock`) next to the control socket; both are released by the system when Breezedesk exits or crashes, so a crash never blocks the next start. The editor can still be opened more than once.
- Starting Breezedesk a second time no longer empties the running copy's `breezedesk.log`.

## [0.9.0] - 2026-12-09
### Added
- **Linux version**, for KDE Plasma, GNOME, Hyprland, COSMIC and other desktops (`Breezedesk-linux-x86_64.tar.gz` / `-aarch64`, installed with `install.sh`, no root needed).
  - Wayland compositors with layer-shell (KDE, Hyprland, Sway, COSMIC...) get layer surfaces on the desktop layer; GNOME and X11 sessions get ARGB X11 windows. Fractional scaling, KWin blur, click-through, dragging with snap, hover cursor.
  - Tray icon (StatusNotifierItem), single instance and commands: `breezedesk --toggle`, `--toggle-widget NAME`, `--reload`, `--quit`...
  - Data: CPU, RAM, disks, network, battery, AMD/NVIDIA GPUs, `hwmon` temperatures, now playing (MPRIS) with media controls, audio visualizer (PipeWire/PulseAudio).
  - Start on login, notifications, automatic updates.
  - Breezedesk Editor runs on Linux too, with a control bar (show/hide, lock, start on login, updates).
- `os` variable (`'windows'` or `'linux'`).
- `--help`, `--version`.

### Changed
- **Breezedesk Editor is much easier to use**, without losing anything for advanced users:
  - Settings have clear names and hints (hover a name), in **Portuguese or English** (from the system language, changeable under *More options*), grouped into *Content*, *Position and size*, *Appearance*, *Clicks and hover* and *Advanced*.
  - Every setting of an element is shown with Breezedesk's default value, so there is no "Add setting" list to search; *×* puts a setting back to its default.
  - The right control for each value: opacity in %, update interval in seconds, lists of data ("CPU usage", "RAM usage"...), common click actions ("Open a website", "Music: next"...), *Browse...* for images, fonts and scripts, and *Insert data* for texts (time, date, CPU, music...).
  - **Undo / Redo** (Ctrl+Z / Ctrl+Y, also buttons), including creating and deleting widgets. Deleted widgets are kept in a `.deleted` folder.
  - **New widget** opens a gallery of templates (clock, PC usage, CPU gauge, music, calendar, note, blank).
  - **Add element** shows cards with a description of each element; new elements look good right away, go below the others, and the widget grows to fit them.
  - A short introduction on first start, a friendly page when there are no widgets yet, *Duplicate* for widgets and elements.
  - Advanced users: settings the editor does not know are still shown under *Advanced*, expressions still work in every field, *Show technical names* shows the `.toml` names, and *Open in a text editor* stays.
- Much lower CPU use at rest: a widget is only drawn again when something it shows changed (each frame remembers the values it read; when they are all the same, the frame is skipped). Animation frames that would move a bar or ring by less than half a pixel are skipped too, and a frame is compared with the last one using a faster hash. With the example widgets, idle CPU went from about 4.5% to about 1% of one core.
- Text is drawn with `ab_glyph`: fonts are read on demand, so memory use is much lower with several fonts.
- Fonts named in widgets are looked up among the installed system fonts (bold/italic faces too); Windows fonts fall back to similar free ones on Linux.
- Top processes no longer count threads as processes.

## [0.8.0] - 2026-12-07
### Changed
- Releases are no longer made on every push to `main`: a release is published only when a version tag (`vX.Y.Z`) is pushed, or when the Release workflow is run by hand. Fewer, longer-lived builds can build up reputation with Windows SmartScreen and antivirus programs.

## [0.7.0] - 2026-11-18
### Changed
- **Plume is now called Breezedesk** (another project already used the name Plume).
  - Program: `breezedesk.exe` and `breezedesk-editor.exe`, installed in `%LOCALAPPDATA%\Programs\Breezedesk`.
  - Widgets: `%APPDATA%\Breezedesk\widgets`. Lua: `breezedesk.get(...)` etc.
  - Widget packages use the `.breeze` extension.
- Automatic migration from Plume: installed copies update themselves to Breezedesk and the installer moves the widgets, settings, "Start with Windows" and saved positions, then removes the old program, shortcuts and uninstall entry. Portable copies move `%APPDATA%\Plume` on first start.
- Still compatible: `.plume` packages install, Lua scripts using `plume.*` work, `plume.state` is read.

## [0.6.2] - 2026-11-18
### Fixed
- Clicking the desktop no longer brings the widgets above open windows. "Show desktop" (Win+D) is now detected by checking that the desktop really is in front of every window, not just that it is the active window.
- Widgets no longer disappear behind the desktop (e.g. after clicking the taskbar): "bottom" widgets are kept right above the desktop window instead of at the very bottom of the window stack.

## [0.6.1] - 2026-11-18
### Fixed
- Dragging widgets: they always follow the mouse now. Snapping only considers the screen edges and neighbouring widgets, so a widget no longer gets stuck or moves along one axis only.
- Widgets can be dragged from elements that only react to scrolling, right-click or hover (the calendar, news list, music cover...); only elements with a left/middle click action block dragging.

## [0.6.0] - 2026-11-18
### Added
- **Plume Editor** (`plume-editor.exe`): edit widgets visually (fields, colors, elements, variables, data sources), turn widgets on/off, create and delete widgets, with auto-save. Comments in the files are kept. *Edit widgets...* in the tray menu opens it.
- **Widget packages** (`.plume`): double-click to install (with a confirmation that lists the widgets); export from the editor. Only widget file types are accepted and paths cannot leave the widgets folder.
- **High-DPI support**: widgets follow each monitor's scaling (125%, 150%, 4K...) and stay sharp; `scale` per widget.
- **Text**: word wrapping (`wrap`), `max_lines` with "…", `bold` and `italic`.
- **Dates in your language** (day and month names), or any language with `time(fmt, 'pt_BR')`.
- **Calendar** element and example.
- **Animations**: `animate = 300` makes bars and rings slide to new values.
- **More data**: per-core CPU (`cpu_core(n)`, `cpu_cores`), top processes (`top_name(i)`, `top_cpu(i)`, `top_mem(i)`, `topmem_*`), `ping(host)`, LibreHardwareMonitor sensors (`sensor(name)`, and better `cpu_temp`/`gpu_temp`).
- Tray menu: show/hide each widget (remembered), *Lock positions*.
- Dragged widgets snap to screen edges and to other widgets (Shift = free).
- Widgets left on a disconnected monitor are moved back on screen.
- New example: `processes.toml`.

### Changed
- Positions and hidden widgets are saved in `plume.state` (read from `positions.state` the first time).
- Fewer false antivirus alerts:
  - `plume.exe` now carries its icon, version information and an application manifest (runs as the normal user, DPI aware).
  - Releases are built with the Microsoft toolchain (MSVC) on Windows.
  - The installer and uninstaller ask Plume to close instead of killing the process.
- Identical frames are not sent to Windows again; widgets with a visualizer redraw the rest of the widget only 4 times per second.

## [0.5.0] - 2026-11-17
### Added
- **Installer** (`Plume-Setup.exe`): installs for the current user only (no admin rights), with a Start menu shortcut, an uninstaller and an option to start with Windows.
- **Automatic updates** from GitHub Releases: download, SHA-256 check, silent install and restart. *Check for updates* and *Automatic updates* are in the tray menu.
- The tray menu shows the running version.
- **Releases are automated**: every push to `main` publishes a release. The `dev` branch gets CI builds for testing.

### Changed
- Installed copies keep widgets in `%APPDATA%\Plume\widgets`. A `widgets` folder next to the `.exe` still works (portable mode).

## [0.4.1] - 2026-11-17
### Fixed
- Widgets no longer disappear when "Show desktop" (Win+D) is used: while the desktop is in front, desktop-level widgets are raised above it, then put back.
- Smoother updates: sensors (CPU, disks, temperatures, GPU...) are now read in a background thread, so slow readings no longer freeze drawing every second.
- Widgets that update every second (or slower) are lined up with the clock, so clocks never skip or repeat a second.
- The media example updates at ~32 fps for a smoother visualizer.

## [0.4.0] - 2026-11-16
### Added
- **Expressions** everywhere: `{cpu * 2}`, conditions, ternaries, functions (`round`, `default`, `trunc`, `fmt_time`...), dynamic colors, `visible` conditions.
- **`[variables]`** per widget, `!set:name=expression` to change them.
- **LuaJIT scripts** (`script = "file.lua"`), sandboxed, with `update()`, `init()` and the `plume.*` host API.
- **Click actions**: left, right, middle click and scroll. Actions open URLs, files and programs, control media and volume, set variables, call Lua, and reload, hide or toggle widgets.
- **Hover effects**: `hover_color`, `hover_path` for images, `hover_opacity` for the whole widget. The cursor becomes a hand over clickable elements.
- New elements: **image** (PNG/JPG/BMP/ICO, rounded corners), **ring** (circular gauge), **spectrum** (audio visualizer).
- **Rotation** for any element (`rotate`, `rotate_center`), including text and images.
- New data: **disk**, **battery**, **GPU** usage and VRAM, **CPU/GPU temperatures**, time parts (`hour`, `minute`...).
- **Now playing**: title, artist, album, position, cover art.
- **Internet data** (`[[web]]`): JSON APIs and RSS/Atom feeds, read with dotted paths.
- **Blur and acrylic** backgrounds.
- **Auto-reload** when a widget file changes.
- Errors are shown as tray notifications and written to `plume.log`. *Open log* and *Install example widgets* were added to the menu.
- `enabled = false` turns a widget off.
- Characters missing from a font fall back to Segoe UI Symbol / Emoji.
- New examples: analog clock, gauges, media, weather (with Lua), news, launcher.

### Changed
- `source = "cpu"` is now `value = "cpu"` (any expression). `source` still works.
- Only the data some widget uses is measured. Background threads start on demand.

## [0.3.0] - 2026-11-16
### Changed
- The whole project is now in English: code, comments, UI text, examples and docs.
- Renamed to **Plume** (formerly Pluma).
- Example widgets renamed to `clock.toml` and `system.toml`; the date now uses ISO format (`YYYY-MM-DD`).

## [0.2.0] - 2026-11-16
### Added
- System tray icon: left click shows/hides the widgets, right click opens the menu.
- *Show/Hide widgets* and *Start with Windows* menu entries.
- The tray icon comes back automatically if Explorer restarts.

### Changed
- Renamed to Pluma (formerly RustMeter).
- Hidden widgets are not redrawn (saves CPU).

## [0.1.0] - 2026-11-16
### Added
- Widgets in transparent windows (UpdateLayeredWindow), configured with TOML files.
- `text`, `rect`, `bar` and `graph` elements; variables for CPU, RAM, network, uptime and time.
- Drag widgets with the mouse; positions are saved.
- Right-click menu: Reload, Open folder and Exit.
- `--preview` mode that renders the widgets to PNG.
