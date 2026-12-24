mod skills;
use anyhow::{Context, Result, ensure};
use html5gum::{Token, Tokenizer};
use serde_json::Value;
use std::{env, fs, path::Path};

fn main() -> Result<()> {
    ensure!(env::args().skip(1).eq(["site"]), "Usage: cargo xtask site");
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())?;
    build()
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

fn markdown(path: impl AsRef<Path>) -> Result<String> {
    let md = fs::read_to_string(path)?;
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new(&md));
    Ok(html)
}

fn build() -> Result<()> {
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
    for (k, v) in tokens["site"].as_object().context("No site tokens")? {
        css.push_str(&format!("  --site-{}: {v}px;\n", k.replace('_', "-")));
    }
    css.push_str("}\n");
    for file in ["site", "preview", "skills"] {
        css.push_str(&fs::read_to_string(format!("site/{file}.css"))?);
    }
    shared_bytes += css.len();
    fs::write("docs/assets/site.css", css)?;
    shared_bytes += fs::copy("site/site.js", "docs/assets/site.js")? as usize;
    let site = Site {
        layout: fs::read_to_string("site/page.html")?,
        shared_bytes,
    };
    let mut index = fs::read_to_string("site/index.html")?;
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
    index = index.replace("@chips@", &chips).replace("@replays@", &runs);
    site.page("", "Burl — A native terminal in Rust", &index)?;
    skills::generate(&site)?;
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
            let body = markdown(&path)?;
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
    let log = markdown("CHANGELOG.md")?;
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
