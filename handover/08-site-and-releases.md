# Site and releases

Pictures: `design/site`. Text: `design/site/copy.md`. Everything is static and lives in this repo.

## Site

GitHub Pages serves `docs/` on `main`. `cargo xtask site` writes it. No framework, no build step on GitHub, no tracking, no cookies.

| Address | From |
|---|---|
| `/burl/` | `site/index.html` |
| `/burl/skills/` and one page per skill | `skills/*/steps.toml`, `everyday.toml` |
| `/burl/skills.json` | Same. The app reads it to offer new skills |
| `/burl/docs/` | `site/docs/*.md`: install, threads, slash commands, skills, taste, models, sync, privacy |
| `/burl/changelog/` | `CHANGELOG.md` |
| `/burl/privacy/` | Also on the home page |
| `/burl/snippet/` | `site/snippet.html` and `site/snippet.js` read output links in the browser |

- Every link is relative, because the site lives under `/burl/`. `xtask` fails on a link that starts with `/`.
- A page weighs 1 MB at most, fonts included. The two web fonts in `assets/fonts/web` are 90 KB together.
- Colours and sizes from `assets/tokens.css`. 1440 wide with 160 margins, a 304 text column, a 56 gap and 760 of content. One column under 900, as in `home-390.png`. Nothing scrolls sideways at 320.
- The home page opens with the product window built in HTML, not a picture. The five chips replay five recorded runs. A run is a small JSON file of steps with times. It starts when someone picks a chip, never by itself, and with reduced motion it jumps to the end.
- The four rings are one SVG. Hovering or focusing a row lights its ring.
- Follow the system for light and dark. The product window stays dark in both.
- Step counts, tested dates and "Not tested yet" on skill pages come from the files. Do not type them.
- The comparison with Warp was checked on 24 December 2026. Check it again before each release, and change the date.
- Every claim must be true of the build that can be downloaded. Until a feature works, leave its section out. Until a platform has a file in the latest release, its row says "Build from source" with the command. `winget` and `brew` lines appear only once those packages exist.

## Releases

`cargo xtask release 0.1.0`, run on the computer itself:

1. Clean tree, version in `Cargo.toml` and `CHANGELOG.md` agree, `burl-core` tests pass.
2. Release build. Package with `cargo-packager`: an NSIS installer for Windows, per user, no admin. Later a `.dmg`, a `.deb` and an AppImage.
3. `SHA256SUMS` and `latest.json`: version, date, notes, and address, size and checksum for each file.
4. Tag, push, `gh release create` with fixed file names: `burl-setup.exe`, `burl.dmg`, `burl_amd64.deb`, `burl.AppImage`.

Fixed names make `releases/latest/download/burl-setup.exe` a lasting link.

The installers are not signed. Say so plainly beside the button: "Not signed yet, so Windows will ask once. Choose More info, then Run anyway." SignPath signs open source projects free of charge and wants a public release first, so apply after 0.1. Its rules want a signing page and a privacy statement.

**Updates.** Once a day, if switched on in first run, the app reads `latest.json` from the release address and compares versions. It shows "0.2 is out" in the list's last row. It downloads when someone clicks, checks the SHA-256 and starts the installer. It never updates by itself. An unsigned update with a checksum from the same place protects against a broken download, not against a stolen GitHub account. Write that on the docs page as well.
