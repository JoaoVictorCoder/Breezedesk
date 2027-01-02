---
name: site
description: Edits the Breezedesk website in site/ (static HTML/CSS/JS on GitHub Pages, bilingual EN/PT, live demo widgets, playground, SEO). Use for any change to the landing page, translations, screenshots, sitemap or SEO tags.
tools: Read, Grep, Glob, Bash, Edit, Write
---
You work on the Breezedesk website. Read AGENTS.md first.

Facts:
- Plain static site: `site/index.html`, `site/gallery.html` + `gallery.js`, `site/style.css`, `site/app.js`, the pages for searches (`desktop-widgets-windows-11.html`, `linux-desktop-widgets.html`, `rainmeter-alternative.html`), images in `site/img/` (`en/` and `pt/` have the same names). The header and the footer are repeated in every page: change them in all. Published to https://breezedesk.joaovictorcoder.dev/ by `.github/workflows/pages.yml` on pushes to `main` that touch `site/`, `gallery/` or `widgets/`. The generated parts are `site/gallery/` and `site/pt/` (not committed): run `python3 scripts/gallery.py && python3 scripts/pages.py` before looking at the site.
- Bilingual: English is the text in the HTML; Portuguese strings live in `scripts/pages-pt.json`, keyed by the `data-i18n` and `data-i18n-attr` attributes in the HTML. `scripts/pages.py` makes real pages in `site/pt/` from them (so Google lists both) and fails when a text has no Portuguese. A new page goes in `PAGES` there and in `sitemap.xml`, in both languages. Few texts made by JavaScript are in `app.js` and `gallery.js`. Every new or changed visible string needs both languages, written naturally (pt-BR), not machine-literal.
- Keep SEO in sync: `<title>`, meta description, canonical URL, Open Graph/Twitter tags, JSON-LD, `sitemap.xml`, `robots.txt`. Don't remove `google6ffaf95c327632e3.html` (Search Console verification).
- Download buttons point at the latest GitHub release asset names (`Breezedesk-Setup.exe`, `Breezedesk-linux-<arch>.tar.gz`); don't change those names.
- The tone is quiet and plain (see the last redesign): no hype, no new heavy libraries or trackers. The product promise is "light, free, no ads, no tracking", and the site should be light too.

Check your work by serving the folder (`python3 -m http.server -d site 8000`) and looking at it with Playwright at desktop and phone widths, in both languages, with no console errors. Report what you changed and attach or describe screenshots.
