#!/usr/bin/env python3
"""Builds the Portuguese pages of the website in site/pt/ from the English ones.

Every text of a page in site/ has a key (data-i18n for what is inside the tag,
data-i18n-attr="attribute:key;..." for attributes). scripts/pages-pt.json has the
Portuguese for each key. Real pages, and not a switch in JavaScript, so that
search engines show the site in Portuguese too.

The folder is not committed: .github/workflows/pages.yml runs this before
publishing. To see the whole website on your computer:

  python3 scripts/gallery.py && python3 scripts/pages.py && python3 -m http.server -d site 8000

Stops with an error when a text has no translation. Needs Python 3.11 or newer.
"""
import html
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
OUT = SITE / "pt"
BASE = "https://breezedesk.joaovictorcoder.dev/"
# English page -> Portuguese page. gallery.html keeps its name: the app links to it.
PAGES = {
    "index.html": "index.html",
    "gallery.html": "gallery.html",
    "desktop-widgets-windows-11.html": "widgets-windows-11.html",
    "linux-desktop-widgets.html": "widgets-linux.html",
    "rainmeter-alternative.html": "alternativa-ao-rainmeter.html",
}
errors = []


def url(page, folder=""):
    return BASE + folder + ("" if page == "index.html" else page)


def translate(page, text, pt, used):
    def get(key):
        used.add(key)
        if key not in pt:
            errors.append(f"{page}: no Portuguese for {key}")
        return pt.get(key, "")

    def attributes(m):
        tag = m[0]
        for pair in m[1].split(";"):
            name, key = pair.split(":")
            value = html.escape(get(key))
            tag, n = re.subn(rf'(\s{name}=)"[^"]*"', lambda a: f'{a[1]}"{value}"', tag)
            if n != 1:
                errors.append(f"{page}: {key} needs one {name} attribute")
        return tag

    def inside(m):
        if f"<{m[1]}" in m[3]:
            errors.append(f"{page}: {m[2]} has a <{m[1]}> inside a <{m[1]}>")
        return m[0][: m.start(3) - m.start()] + get(m[2]) + f"</{m[1]}>"

    text = re.sub(r'<[a-z][^<>]*\sdata-i18n-attr="([^"]+)"[^<>]*>', attributes, text)
    return re.sub(r'<([a-z][a-z0-9]*)\b[^<>]*\sdata-i18n="([^"]+)"[^<>]*>(.*?)</\1>', inside, text, flags=re.S)


def links(text):
    """The pages are one folder down: fixes what they point to."""
    def one(m):
        attribute, target = m[1], m[2]
        path, mark, fragment = target.partition("#")
        if re.match(r"[a-z]+:", target) or path in ("", "./"):
            return m[0]
        new = PAGES.get(path) or "../" + path.replace("img/en/", "img/pt/")
        return f'{attribute}="{new}{mark}{fragment}"'

    return re.sub(r'\b(href|src)="([^"]*)"', one, text)


def main():
    pt = json.loads((ROOT / "scripts" / "pages-pt.json").read_text("utf-8"))
    used = set()
    shutil.rmtree(OUT, ignore_errors=True)
    OUT.mkdir()
    for page, name in PAGES.items():
        text = (SITE / page).read_text("utf-8")
        english = "./" if page == "index.html" else page
        text = re.sub(r"  <script data-en-only>.*?</script>\n", "", text, flags=re.S)
        text = links(translate(page, text, pt, used))
        text = re.sub(
            r'<div class="lang">.*?</div>',
            f'<div class="lang"><a data-lang="en" hreflang="en" lang="en" aria-label="English" href="../{english}">EN</a>'
            f'<a data-lang="pt" aria-current="true" href="{"./" if name == "index.html" else name}">PT</a></div>',
            text,
        )
        for tag in ('<link rel="canonical" href=', '<meta property="og:url" content='):
            if f'{tag}"{url(page)}"' not in text:
                errors.append(f"{page}: {tag} is not {url(page)}")
            text = text.replace(f'{tag}"{url(page)}"', f'{tag}"{url(name, "pt/")}"')
        if f'hreflang="pt-BR" href="{url(name, "pt/")}"' not in text:
            errors.append(f"{page}: the hreflang link to the Portuguese page is missing")
        text = text.replace('<html lang="en">', '<html lang="pt-BR">')
        (OUT / name).write_text(text, "utf-8")
    sitemap = (SITE / "sitemap.xml").read_text("utf-8")
    for page, name in PAGES.items():
        for address in (url(page), url(name, "pt/")):
            if f"<loc>{address}</loc>" not in sitemap:
                errors.append(f"sitemap.xml: {address} is missing")
    errors.extend(f"pages-pt.json: {key} is not used" for key in sorted(pt.keys() - used))
    if errors:
        sys.exit("pages: " + "\npages: ".join(errors))
    print(f"{len(PAGES)} pages in {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
