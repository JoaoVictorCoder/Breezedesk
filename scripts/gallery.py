#!/usr/bin/env python3
"""Builds the website's widget gallery in site/gallery/ from gallery/gallery.json:

  site/gallery/<id>.breeze     the package people download
  site/gallery/<id>.png        its picture (unless it is already in site/img/)
  site/gallery/gallery.json    what site/gallery.js shows

The folder is not committed: .github/workflows/pages.yml runs this before
publishing. Run it to see the gallery on your computer, or to check a new widget:

  python3 scripts/gallery.py && python3 -m http.server -d site 8000

Needs Python 3.11 or newer, nothing else.
"""
import json
import re
import shutil
import sys
import tomllib
import zipfile
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "site" / "gallery"
REPO = "https://github.com/JoaoVictorCoder/Breezedesk/tree/main/"
CATEGORIES = ("productivity", "time", "info", "system", "media")
# The same rules as src/package.rs, which refuses anything else when installing.
ALLOWED = {".toml", ".lua", ".png", ".jpg", ".jpeg", ".bmp", ".ico", ".ttf", ".otf", ".txt", ".md", ".json"}
FILE_KEYS = {"script", "path", "hover_path", "font"}


def fail(message):
    sys.exit(f"gallery: {message}")


def references(value, folder):
    """Files a widget uses (its script, images, fonts), relative to its folder."""
    if isinstance(value, list):
        return {f for v in value for f in references(v, folder)}
    if not isinstance(value, dict):
        return set()
    found = {f for v in value.values() for f in references(v, folder)}
    for key in FILE_KEYS & value.keys():
        name = value[key]
        if isinstance(name, str) and "{" not in name and ":" not in name and not name.startswith("/"):
            path = PurePosixPath(name)
            if any(p.startswith(".") for p in path.parts) or path.suffix.lower() not in ALLOWED:
                fail(f"{folder}: file not allowed in a package: {name}")
            if not (folder / path).is_file():
                fail(f"{folder}: missing file {name}")
            found.add(str(path))
    return found


def build(entry, owners):
    wid = entry["id"]
    if not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", wid):
        fail(f"{wid}: ids use only a-z, 0-9 and -")
    if entry["category"] not in CATEGORIES:
        fail(f"{wid}: category must be one of {', '.join(CATEGORIES)}")
    for field in ("title", "description"):
        if not all(entry[field].get(lang) for lang in ("en", "pt")):
            fail(f"{wid}: {field} needs en and pt")
    widget = ROOT / entry.get("widget", f"gallery/{wid}/{wid}.toml")
    # A picture for each language when "preview" has {lang}, the same one otherwise.
    preview = entry.get("preview", f"gallery/{wid}/preview.png")
    previews = {lang: ROOT / preview.replace("{lang}", lang) for lang in ("en", "pt")}
    for path in (widget, *previews.values()):
        if not path.is_file():
            fail(f"{wid}: missing {path.relative_to(ROOT)}")
    config = tomllib.loads(widget.read_text("utf-8"))
    files = [widget.name, *sorted(references(config, widget.parent))]
    # Everything goes into one widgets folder: two widgets must not share a file.
    for name in files:
        if owners.setdefault(name, wid) != wid:
            fail(f"{wid}: {name} is also in {owners[name]}, choose another name")
    with zipfile.ZipFile(OUT / f"{wid}.breeze", "w", zipfile.ZIP_DEFLATED) as z:
        for name in files:
            # A fixed date, so the same files always make the same package.
            z.writestr(zipfile.ZipInfo(name, (2020, 1, 1, 0, 0, 0)), (widget.parent / name).read_bytes(), zipfile.ZIP_DEFLATED)
    images = {}
    for lang, path in previews.items():
        if path.is_relative_to(ROOT / "site"):
            images[lang] = path.relative_to(ROOT / "site").as_posix()
        else:
            images[lang] = f"gallery/{wid}.png"
            shutil.copyfile(path, ROOT / "site" / images[lang])
    bundled = widget.parent == ROOT / "widgets"
    return {
        "id": wid,
        "category": entry["category"],
        "author": entry["author"],
        "needs": entry.get("needs"),
        "title": entry["title"],
        "description": entry["description"],
        "image": images,
        "width": config["width"],
        "height": config["height"],
        # Shown on the page, worked out from the widget itself.
        "bundled": bundled,
        "web": bool(config.get("web")),
        "script": "script" in config,
        "source": REPO + str((widget if bundled else widget.parent).relative_to(ROOT).as_posix()),
    }


def main():
    entries = json.loads((ROOT / "gallery" / "gallery.json").read_text("utf-8"))
    listed = [e["id"] for e in entries]
    if len(set(listed)) != len(listed):
        fail("an id is used twice in gallery.json")
    folders = {p.parent.name for p in (ROOT / "gallery").glob("*/*.toml")}
    if missing := folders - set(listed):
        fail(f"not in gallery.json: {', '.join(sorted(missing))}")
    shutil.rmtree(OUT, ignore_errors=True)
    OUT.mkdir(parents=True)
    owners = {}
    out = [build(e, owners) for e in entries]
    (OUT / "gallery.json").write_text(json.dumps(out, ensure_ascii=False, indent=1), "utf-8")
    print(f"{len(out)} widgets in {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
