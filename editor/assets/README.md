# Fonts of the editor

Cut down to what the editor uses, so they add about 100 KB to the program.

| File | From | License |
|---|---|---|
| `Inter-Regular.ttf`, `Inter-Medium.ttf` | [Inter](https://github.com/rsms/inter) (`@fontsource/inter` 6.0.3, Latin), without hinting | SIL Open Font License 1.1, `Inter-LICENSE.txt` |
| `lucide.ttf` | [Lucide](https://lucide.dev) (`lucide-static` 1.98.0) | ISC, `lucide-LICENSE.txt` |

To add an icon, find its code in `font/codepoints.json` of the `lucide-static` package, make the font again with all the codes in `editor/src/ui.rs` and add a constant there:

```bash
pyftsubset lucide.ttf --unicodes=e13d,e2a1,... --layout-features= --drop-tables+=GSUB,GPOS,GDEF --no-hinting --name-IDs='*' --output-file=editor/assets/lucide.ttf
```
