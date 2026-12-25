mod release;
mod skills;
use anyhow::{Context, Result, ensure};
use html5gum::{Token, Tokenizer};
use serde_json::Value;
use std::{env, fs, path::Path};

// Two checkouts can share a Cargo target directory. A cached executable's
// compile-time manifest path may point at the other checkout.
fn workspace_root(from: &Path) -> Result<&Path> {
    from.ancestors()
        .find(|p| {
            p.join("xtask/Cargo.toml").is_file() && p.join("crates/burl/Cargo.toml").is_file()
        })
        .context("Run xtask from the Burl workspace")
}

fn main() -> Result<()> {
    env::set_current_dir(workspace_root(&env::current_dir()?)?)?;
    match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [cmd] if cmd == "site" => build(),
        [cmd, version] if matches!(cmd.as_str(), "release" | "package") => {
            release::release(version, cmd == "release")
        }
        _ => anyhow::bail!("Usage: cargo xtask site | package VERSION | release VERSION"),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn validate(html: &str) -> Result<()> {
    for token in Tokenizer::new(html).flatten() {
        if let Token::StartTag(tag) = token {
            for (attr, value) in tag.attributes {
                if matches!(&attr[..], b"href" | b"src") {
                    let url = std::str::from_utf8(&value)?.trim();
                    let external = &tag.name[..] == b"a" && url.starts_with("https://");
                    ensure!(
                        external || (!url.starts_with('/') && !url.contains(['\\', ':'])),
                        "Use a relative link or local asset: {url}"
                    );
                }
            }
        }
    }
    Ok(())
}

struct Site {
    layout: String,
    shared_bytes: usize,
}
impl Site {
    fn page(&self, route: &str, title: &str, body: &str) -> Result<()> {
        let root = if route.is_empty() {
            "./".into()
        } else {
            "../".repeat(route.split('/').count())
        };
        let mut page = self
            .layout
            .replace("@title@", &escape(title))
            .replace("@body@", body)
            .replace("@base@", &root)
            .replace("@repo@", env!("CARGO_PKG_REPOSITORY"));
        while let Some((_, tail)) = page.split_once("@icon:") {
            let (icon, _) = tail.split_once('@').context("Invalid icon tag")?;
            ensure!(slug(icon), "Invalid icon name");
            let path = if icon == "mark" {
                "assets/mark/mark.svg".to_owned()
            } else {
                format!("assets/icons/{icon}.svg")
            };
            let svg = fs::read_to_string(path)?.replace("<svg ", r#"<svg aria-hidden="true" "#);
            page = page.replace(&format!("@icon:{icon}@"), svg.trim());
        }
        validate(&page).with_context(|| format!("Checking /{route}"))?;
        ensure!(
            page.len() + self.shared_bytes < 1_000_000,
            "Page too large: {route}"
        );
        let dir = Path::new("docs").join(route);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("index.html"), page)?;
        Ok(())
    }
}

fn slug(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn downloads(html: &str, windows: bool) -> Result<String> {
    let mut output = String::new();
    let mut rest = html;
    while let Some((before, tail)) = rest.split_once("@windows@") {
        output.push_str(before);
        let (published, tail) = tail
            .split_once("@else@")
            .context("Missing download fallback")?;
        let (fallback, after) = tail
            .split_once("@end@")
            .context("Missing end of download fallback")?;
        output.push_str(if windows { published } else { fallback });
        rest = after;
    }
    output.push_str(rest);
    Ok(output.replace(
        "@installer@",
        &format!(
            "{}/releases/latest/download/{}",
            burl_core::release::REPO,
            burl_core::release::WINDOWS
        ),
    ))
}

fn markdown(path: impl AsRef<Path>, windows: bool) -> Result<String> {
    let md = downloads(&fs::read_to_string(path)?, windows)?;
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new(&md));
    Ok(html)
}

// All rings share a single baseline. The four labelled outlines have
// individual groups so the matching row can highlight the whole layer.
fn rings() -> String {
    let mut svg = String::from(r#"<svg class="rings" viewBox="0 0 300 300" aria-hidden="true">"#);
    for (name, radius, x, y, inner) in [
        ("remote", 148, 239.33, 32, 104),
        ("model", 100, 189.19, 106, 64),
        ("skill", 62, 176.61, 180, 32),
        ("shell", 28, 172.98, 254, 28),
    ] {
        svg.push_str(&format!(r#"<g class="{name}">"#));
        for r in (inner..radius).step_by(4) {
            svg.push_str(&format!(
                r#"<circle class="grain" cx="150" cy="{}" r="{r}"/>"#,
                298 - r
            ));
        }
        svg.push_str(&format!(r#"<circle class="edge" cx="150" cy="{}" r="{radius}"/><path d="M{x} {y}H328"/><circle class="pin" cx="{x}" cy="{y}" r="2.5"/></g>"#, 298-radius));
    }
    svg.push_str("</svg>");
    svg
}

fn build() -> Result<()> {
    let published = Path::new("site/windows.json");
    let windows = published.try_exists()?;
    let version = if windows {
        let manifest: burl_core::release::Release = serde_json::from_slice(&fs::read(published)?)?;
        manifest.windows()?;
        manifest.version.to_string()
    } else {
        String::new()
    };
    fs::create_dir_all("docs/assets")?;
    fs::write("docs/.nojekyll", "")?;
    let mut shared_bytes = 0;
    for file in [
        "fonts/web/SUSE-400.woff2",
        "fonts/web/SUSE-600.woff2",
        "fonts/web/Lilex.woff2",
        "fonts/Lilex-OFL.txt",
        "fonts/SUSE-OFL.txt",
        "icons/LICENSE.txt",
        "mark/app-icon.svg",
        "mark/ring-skill-dark.svg",
        "mark/ring-local-dark.svg",
        "tokens.css",
    ] {
        let target = Path::new("docs/assets").join(file.rsplit('/').next().unwrap());
        shared_bytes += fs::copy(format!("assets/{file}"), target)? as usize;
    }
    let tokens: Value = serde_json::from_str(&fs::read_to_string("assets/tokens.json")?)?;
    let mut css = String::from(":root {\n");
    // The full workspace may enable serde_json's preserve_order feature.
    let sizes: std::collections::BTreeMap<_, _> = tokens["site"]
        .as_object()
        .context("No site tokens")?
        .iter()
        .collect();
    for (k, v) in sizes {
        css.push_str(&format!("  --site-{}: {v}px;\n", k.replace('_', "-")));
    }
    css.push_str("}\n");
    for file in ["site", "preview", "home", "skills"] {
        css.push_str(&fs::read_to_string(format!("site/{file}.css"))?);
    }
    shared_bytes += css.len();
    fs::write("docs/assets/site.css", css)?;
    shared_bytes += fs::copy("site/site.js", "docs/assets/site.js")? as usize;
    shared_bytes += fs::copy("site/snippet.js", "docs/assets/snippet.js")? as usize;
    let site = Site {
        layout: downloads(&fs::read_to_string("site/page.html")?, windows)?,
        shared_bytes,
    };
    let mut index = downloads(&fs::read_to_string("site/index.html")?, windows)?;
    let mut chips = String::new();
    let mut runs = String::new();
    for (i, run) in ["project", "port", "undo", "space", "test"]
        .iter()
        .enumerate()
    {
        let data = fs::read_to_string(format!("site/replays/{run}.json"))?;
        let replay: Value = serde_json::from_str(&data)?;
        let prompt = escape(replay["prompt"].as_str().context("Missing replay prompt")?);
        chips.push_str(&format!(
            r#"<button type="button" aria-pressed="{}" data-run="{i}">{prompt}</button>"#,
            i == 0
        ));
        runs.push_str(&format!(
            r#"<script type="application/json" class="replay">{}</script>"#,
            data.replace('<', "\\u003c")
        ));
    }
    index = index
        .replace("@version@", &version)
        .replace("@chips@", &chips)
        .replace("@replays@", &runs)
        .replace("@featured@", &skills::generate(&site)?)
        .replace("@rings@", &rings());
    site.page("", "Burl — A native terminal in Rust", &index)?;
    site.page(
        "snippet",
        "Terminal output · Burl",
        &fs::read_to_string("site/snippet.html")?,
    )?;
    for entry in fs::read_dir("site/docs")? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "md") {
            let name = path.file_stem().unwrap().to_str().unwrap();
            ensure!(slug(name), "Invalid doc name");
            let route = match name {
                "index" => "docs".to_string(),
                "privacy" => name.to_string(),
                _ => format!("docs/{name}"),
            };
            let body = markdown(&path, windows)?;
            let title = body
                .split_once("<h1>")
                .and_then(|(_, s)| s.split_once("</h1>"))
                .context("Missing title")?
                .0;
            site.page(
                &route,
                &format!("{title} · Burl"),
                &format!(r#"<article class="prose">{body}</article>"#),
            )?;
        }
    }
    let log = markdown("CHANGELOG.md", windows)?;
    site.page(
        "changelog",
        "Changelog · Burl",
        &format!(r#"<article class="prose">{log}</article>"#),
    )?;
    println!("Built docs/ with {shared_bytes} bytes of shared assets.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn homepage_only_offers_a_published_windows_file() {
        let page = include_str!("../../site/index.html");
        let source = downloads(page, false).unwrap();
        let release = downloads(page, true).unwrap();
        assert!(!source.contains("burl-setup.exe"));
        assert!(source.contains("Build from source"));
        assert_eq!(
            release
                .matches("/releases/latest/download/burl-setup.exe")
                .count(),
            2
        );
        assert!(release.contains("Not signed yet"));
        assert!(!release.contains("@installer@"));
    }
    #[test]
    fn homepage_sections_and_replays() {
        let page = include_str!("../../site/index.html");
        assert!(!page.contains("source only"));
        assert!(page.contains("qwen3.5:4b"));
        let mut remaining = page;
        for section in [
            "@chips@",
            "@replays@",
            "class=\"facts",
            "@rings@",
            "class=\"thread-demo",
            "@featured@",
            "Your machine first",
            "class=\"comparison",
            "id=\"get\"",
        ] {
            remaining = remaining
                .split_once(section)
                .unwrap_or_else(|| panic!("Missing or misplaced {section}"))
                .1;
        }
        let diagram = rings();
        assert_eq!(diagram.matches("<g ").count(), 4);
        for layer in ["remote", "model", "skill", "shell"] {
            assert!(page.contains(&format!("<a class=\"{layer}\"")));
            assert!(diagram.contains(&format!("<g class=\"{layer}\"")));
        }
        for run in ["project", "port", "undo", "space", "test"] {
            let path = workspace_root(&env::current_dir().unwrap())
                .unwrap()
                .join(format!("site/replays/{run}.json"));
            let data: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            let steps = data["steps"].as_array().unwrap();
            assert!(!steps.is_empty(), "No preview steps for {run}");
            if run == "test" {
                assert!(steps.iter().any(|step| step[1] == "ask"
                    && step[2].as_str().is_some_and(|s| s.contains("patch"))));
                assert_eq!(steps.last().unwrap()[4], "cargo test");
            }
            assert!(
                steps
                    .windows(2)
                    .all(|w| w[0][0].as_u64().unwrap() < w[1][0].as_u64().unwrap())
            );
        }
    }

    #[test]
    fn project_paths() {
        for link in [
            "<a HREF = '/foo'>",
            "<img src=//host>",
            "<script src='https://example.org'>",
            "<a href='&#47;bad'>",
        ] {
            assert!(validate(link).is_err(), "{link}");
        }
        assert!(validate("<a href='../skills/'>Skills</a><img src=./mark.svg>").is_ok());
    }
}
