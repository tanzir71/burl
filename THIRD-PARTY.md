# Fonts, icons and libraries

| What | Where | Licence |
|---|---|---|
| SUSE | `assets/fonts/SUSE.ttf`, `web/SUSE.woff2` | SIL Open Font License 1.1, `assets/fonts/SUSE-OFL.txt` |
| Lilex | `assets/fonts/Lilex.ttf`, `web/Lilex.woff2` | SIL Open Font License 1.1, `assets/fonts/Lilex-OFL.txt` |
| Phosphor Icons, regular | `assets/icons` | MIT, `assets/icons/LICENSE.txt` |

The web fonts are smaller copies with fewer characters. The site uses static SUSE instances at weights 400 and 600 for browsers that render only the default weight. They were generated from `web/SUSE.woff2` with `fonttools varLib.instancer`. Neither font reserves its name. If a later version does, rename the smaller copies.

Rust crates: make the list with `cargo about` before each release and ship it with the app.
