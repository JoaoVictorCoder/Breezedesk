# Widget gallery
The widgets shown in the [gallery on the website](https://breezedesk.joaovictorcoder.dev/gallery.html). To use one, download it there and double-click the file.

## Add your widget
1. Make a folder here with a short name, like `gallery/my-widget/`, with:
   - `my-widget.toml`: the widget (same name as the folder). See the [widget format](../README.md#widget-format-widgetstoml).
   - its script, images and fonts, if it has any. Everything ends up in one widgets folder, so give them names of their own (`my-widget.lua`, not `script.lua`).
   - `preview.png`: a picture of the widget only, with a transparent background. `BREEZEDESK_SCALE=2 breezedesk --preview gallery/my-widget` makes one.
2. Add it to [`gallery.json`](gallery.json): `id` (the folder's name), `category` (`productivity`, `time`, `info`, `system` or `media`), your name as `author`, and `title` and `description` in English and Portuguese (ask for help in the pull request if you don't speak one of them). `needs` is the oldest Breezedesk version it works with, if you know it.
3. Check it: `python3 scripts/gallery.py` (Python 3.11 or newer), then `python3 -m http.server -d site 8000` and open http://localhost:8000/gallery.html.
4. Open a pull request into the `dev` branch.

Please:
- Only send what you made or may share: the repository is under the MIT license. No fonts or images you don't have the rights to.
- No keys or accounts of yours in the web addresses. Prefer services that need none.
- Nothing that opens programs or sites the person does not expect from the text they click.

Widgets that come with Breezedesk live in [`widgets/`](../widgets) and are listed in `gallery.json` with `widget` and `preview` (`{lang}` in `preview` means a picture for each language).
