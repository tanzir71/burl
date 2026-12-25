use super::*;
use burl_core::catalog::PROJECT;
use regex::Regex;
use std::collections::BTreeSet;

fn read(path: &Path) -> String {
    if path.is_symlink()
        || !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 2_000_000)
    {
        return String::new();
    }
    fs::read_to_string(path).unwrap_or_default()
}
fn names(path: &Path) -> BTreeSet<String> {
    read(path)
        .lines()
        .filter_map(|s| {
            let name = s
                .trim_start()
                .trim_start_matches("export ")
                .split_once('=')?
                .0
                .trim();
            (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                .then(|| name.into())
        })
        .collect()
}
fn usable(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
}
pub(super) fn github_repo(remote: &str) -> Result<&str> {
    let path = remote
        .strip_prefix("https://github.com/")
        .or_else(|| remote.strip_prefix("git@github.com:"))
        .context("GitHub Pages needs a GitHub remote")?
        .trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, repo) = path.split_once('/').context("Missing repository")?;
    for part in [owner, repo] {
        ensure!(
            usable(part) && !matches!(part, "." | ".."),
            "Invalid repository name"
        );
    }
    Ok(path)
}
fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    ensure!(
        src.is_dir() && !src.is_symlink() && !dst.is_symlink(),
        "Unsafe site directory"
    );
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let lower = name.to_string_lossy().to_lowercase();
        ensure!(
            !matches!(lower.as_str(), ".git" | ".env") && !lower.starts_with(".env."),
            "Refused to publish {lower}"
        );
        let file = entry.path();
        let out = dst.join(name);
        ensure!(
            !file.is_symlink() && !out.is_symlink(),
            "Site contains a link"
        );
        if file.is_dir() {
            copy_tree(&file, &out)?;
        } else if file.is_file() {
            fs::copy(file, out)?;
        }
    }
    Ok(())
}
fn links(folder: &Path, base: &str) -> Result<()> {
    ensure!(folder.join("index.html").is_file(), "No index.html");
    let link = Regex::new(r#"(?i)(?:href|src)\s*=\s*["'](/[^"']*)"#)?;
    let mut pending = vec![folder.to_owned()];
    while let Some(path) = pending.pop() {
        for f in fs::read_dir(path)? {
            let file = f?.path();
            ensure!(!file.is_symlink(), "The build contains a link");
            if file.is_dir() {
                pending.push(file);
            } else if file.extension().is_some_and(|e| e == "html") {
                for m in link.captures_iter(&fs::read_to_string(&file)?) {
                    ensure!(
                        m[1].starts_with(base) || m[1].starts_with("//"),
                        "Link outside {base} · {}",
                        &m[1]
                    );
                }
            }
        }
    }
    Ok(())
}
impl Worker {
    pub(super) fn tool_line(&self, key: &str) -> Result<String> {
        self.b.fill(string(&PROJECT["tools"], key), self.mode())
    }
    pub(super) fn check_destination(&mut self) -> Result<()> {
        let targets = self.shell(&self.tool_line("push_origin")?, &json!({}))?;
        ensure!(
            targets.lines().count() == 1,
            "Pages needs one push destination"
        );
        ensure!(
            github_repo(&targets)?.eq_ignore_ascii_case(string(&self.b.vars, "repo")),
            "The push destination differs from the Pages repository"
        );
        Ok(())
    }
    pub(super) fn prepare_project(&mut self) -> Result<()> {
        let publishing = self.recipe["slots"]["repo"]["type"] == "repo";
        if !publishing
            && self.recipe["slots"]["install_cmd"].is_null()
            && self.recipe["do"] != "use_runtime"
        {
            return Ok(());
        }
        let folder = self.cwd.clone();
        if publishing {
            let remote = self.shell(&self.tool_line("origin")?, &json!({}))?;
            self.b.vars["repo"] = github_repo(&remote)?.into();
            self.check_destination()?;
            if !folder.join("dist").is_dir() && folder.join("docs/index.html").is_file() {
                self.b.vars["folder"] = json!("docs");
            }
        }
        let Some(route) = catalog::project(|name| folder.join(name).is_file()) else {
            ensure!(publishing, "Could not identify a supported project");
            return Ok(());
        };
        let mut manager = string(route, "manager");
        let mut install = string(route, "install");
        if route["classic"].is_string()
            && read(&folder.join("yarn.lock")).contains("yarn lockfile v1")
        {
            install = string(route, "classic");
        }
        let chosen = self
            .directory
            .as_ref()
            .filter(|d| d.locked.is_empty())
            .and_then(|d| d.apply(&Gate::new(cfg!(windows), "", ""), install, &self.sheet.line));
        if let Some((cmd, why, swap)) = &chosen {
            install = cmd;
            manager = cmd.split_whitespace().next().context("Missing manager")?;
            self.sheet.checks.push_str(why);
            self.substituted = Some((cmd.clone(), swap.clone()));
        }
        self.b.vars["manager"] = manager.into();
        self.b.vars["install_cmd"] = install.into();
        self.b.vars["after_install"] = route[if cfg!(windows) {
            "after_pwsh"
        } else {
            "after_sh"
        }]
        .clone();
        if !route["start"].is_null() {
            self.b.vars["start_cmd"] = route["start"].clone();
        }
        let pkg: V = serde_json::from_str(&read(&folder.join("package.json"))).unwrap_or_default();
        let mode = self.mode();
        let run = |script: &str| {
            Bindings::new(json!({"manager":manager,"script":script}))
                .fill(string(&PROJECT["node"], "run"), mode)
        };
        if pkg["scripts"]["build"].is_string() {
            self.b.vars["build_cmd"] = run("build")?.into();
        }
        for script in PROJECT["node"]["scripts"].as_array().unwrap() {
            let name = script.as_str().unwrap();
            if let Some(script) = pkg["scripts"][name].as_str() {
                self.b.vars["start_cmd"] = run(name)?.into();
                if let Some(port) = Regex::new(r"--port[= ]+([0-9]+)")?.captures(script) {
                    self.b.vars["port"] = port[1].parse::<u16>()?.into();
                } else if let Some((_, port)) = PROJECT["node"]["ports"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .find(|(k, _)| script.split_whitespace().any(|w| w == *k))
                {
                    self.b.vars["port"] = port.clone();
                }
                break;
            }
        }
        if matches!(manager, "uv" | "poetry") {
            let info = read(&folder.join("pyproject.toml"))
                .parse::<toml::Value>()
                .ok();
            if let Some(script) = info
                .as_ref()
                .and_then(|v| v.get("project")?.get("scripts")?.as_table()?.keys().next())
                .filter(|s| usable(s))
            {
                self.b.vars["start_cmd"] = run(script)?.into();
            }
        }
        let env = folder.join(".env");
        let sample = folder.join(".env.example");
        let missing = names(&sample)
            .difference(&names(&env))
            .cloned()
            .collect::<Vec<_>>();
        let yes = |v: bool| if v { "yes" } else { "no" };
        let mut info = json!({"env":yes(env.is_file()),"env_example":yes(sample.is_file()),"env_missing":missing,"runtime_ok":"yes"});
        let mut files = vec![string(route, "file")];
        if sample.is_file() {
            files.push(".env.example");
        }
        info["files"] = json!(files);
        let mut target = [
            (".nvmrc", "node"),
            (".node-version", "node"),
            (".python-version", "python"),
        ]
        .into_iter()
        .find_map(|(f, kind)| {
            let value = read(&folder.join(f));
            (!value.trim().is_empty()).then(|| (kind, value.trim().to_string()))
        });
        if target.is_none()
            && let Some(version) = pkg["engines"]["node"].as_str()
        {
            target = Some(("node", version.to_string()));
        }
        if target.is_none()
            && let Ok(info) = read(&folder.join("rust-toolchain.toml")).parse::<toml::Value>()
            && let Some(version) = info
                .get("toolchain")
                .and_then(|v| v.get("channel"))
                .and_then(|v| v.as_str())
        {
            target = Some(("rustc", version.to_string()));
        }
        if let Some((runtime, range)) = target {
            let wanted = range.trim_start_matches(['v', '^', '~', '>', '=', ' ']);
            if usable(wanted) {
                self.b.vars["runtime"] = runtime.into();
                self.b.vars["wanted"] = wanted.into();
                let found = self
                    .shell(&self.tool_line("version")?, &json!({}))
                    .unwrap_or_default();
                let have = found
                    .split_whitespace()
                    .find(|s| s.starts_with(|c: char| c.is_ascii_digit() || c == 'v'))
                    .unwrap_or("unknown")
                    .trim_start_matches('v');
                info["have"] = have.into();
                info["runtime_ok"] =
                    yes(have == wanted || have.starts_with(&format!("{wanted}."))).into();
            }
        }
        self.b.vars["project"] = info;
        Ok(())
    }
    pub(super) fn use_runtime(&mut self) -> Result<()> {
        let wanted = self.b.vars["wanted"].clone();
        let version = wanted.as_str().unwrap_or_default();
        let runtime = string(&self.b.vars, "runtime");
        ensure!(
            usable(version) && usable(runtime),
            "No usable runtime version in this project"
        );
        let matches = |part: &str| {
            part.trim_start_matches('v')
                .strip_prefix(version)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        let paths = self
            .env
            .get(std::ffi::OsStr::new("PATH"))
            .cloned()
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        let mut dirs = vec![];
        for key in [
            "FNM_DIR",
            "NVM_HOME",
            "NVM_DIR",
            "VOLTA_HOME",
            "MISE_DATA_DIR",
            "UV_PYTHON_INSTALL_DIR",
        ] {
            if let Some(dir) = std::env::var_os(key) {
                dirs.push(PathBuf::from(dir));
            }
        }
        for folder in [
            ".nvm",
            ".fnm",
            ".volta",
            ".local/share/mise",
            ".local/share/uv/python",
            ".rustup/toolchains",
            "AppData/Roaming/fnm",
            "AppData/Roaming/uv/python",
        ] {
            dirs.push(self.home.join(folder));
        }
        let mut pending = dirs.into_iter().map(|d| (d, 0)).collect::<Vec<_>>();
        while let Some((d, depth)) = pending.pop() {
            if depth > 6 || d.is_symlink() {
                continue;
            }
            let path = d.to_string_lossy();
            if path.split(['\\', '/', '-']).any(matches)
                && d.join(format!("{runtime}{}", std::env::consts::EXE_SUFFIX))
                    .is_file()
            {
                let full =
                    std::env::join_paths(std::iter::once(d).chain(std::env::split_paths(&paths)))?;
                self.env.insert("PATH".into(), full.clone());
                let line = self.tool_line("version")?;
                let actual = self.shell(&line, &json!({}))?;
                ensure!(
                    actual.split_whitespace().any(matches),
                    "Selected runtime does not match {version}"
                );
                self.events
                    .try_send(Event::Runtime(full.to_string_lossy().into_owned()))?;
                return Ok(());
            }
            if let Ok(entries) = fs::read_dir(&d) {
                for f in entries
                    .flatten()
                    .filter(|f| f.file_type().is_ok_and(|t| t.is_dir()))
                {
                    pending.push((f.path(), depth + 1));
                }
            }
        }
        bail!("Could not find {runtime} {version} locally")
    }
    pub(super) fn find_program(&self) -> Result<V> {
        let name = ["a", "b", "c", "d"]
            .iter()
            .find_map(|k| self.b.vars[*k].as_str())
            .context("No program name")?;
        let mut names = vec![];
        for folder in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            if let Ok(files) = fs::read_dir(folder) {
                for fp in files.flatten() {
                    if let Some(stem) = fp.path().file_stem().and_then(|s| s.to_str())
                        && stem.starts_with(&name[..1])
                        && stem.len().abs_diff(name.len()) <= 1
                    {
                        names.push(stem.to_owned());
                    }
                }
            }
        }
        names.sort();
        names.dedup();
        names.truncate(5);
        Ok(format!("{name} was not found. Nearby names · {}", names.join(", ")).into())
    }
    pub(super) fn pages(&mut self, s: &V, line: Option<&str>) -> Result<()> {
        let folder = self.cwd.join(string(&self.b.vars, "folder"));
        match string(s, "do") {
            "check_links" => links(&folder, &self.b.raw(string(s, "base"))?),
            "copy_tree" => {
                let dst = PathBuf::from(self.b.raw(string(s, "target"))?);
                ensure!(
                    dst == Path::new(string(&self.b.vars, "temp")) && dst.join(".git").is_file(),
                    "Not the run's worktree"
                );
                copy_tree(&folder, &dst)?;
                for name in s["also"].as_array().into_iter().flatten() {
                    fs::OpenOptions::new()
                        .append(true)
                        .create(true)
                        .open(dst.join(text(name)))?;
                }
                Ok(())
            }
            action => {
                let line = line.context("Missing Pages command")?;
                if action == "github_pages" {
                    let activate = s["branch"].is_string();
                    if activate {
                        ensure!(
                            self.b.vars["pages_missing"] == true,
                            "Pages settings have not been checked"
                        );
                    }
                    let body = match self.shell(line, s) {
                        Err(e) if !activate && e.to_string().contains("HTTP 404") => {
                            self.b.vars["pages_missing"] = true.into();
                            return Ok(());
                        }
                        res => res?,
                    };
                    let info: V = serde_json::from_str(&body)?;
                    let configured = steps(&self.recipe)
                        .iter()
                        .find(|s| s["do"] == "github_pages" && s["branch"].is_string())
                        .context("Missing Pages source")?;
                    let source = &info["source"];
                    let compatible = info["build_type"] != "workflow"
                        && source["branch"] == configured["branch"]
                        && source["path"] == configured["folder"];
                    let label = if info["build_type"] == "workflow" {
                        "a deployment workflow".to_owned()
                    } else if let (Some(branch), Some(path)) =
                        (source["branch"].as_str(), source["path"].as_str())
                    {
                        format!("{branch} {path}")
                    } else {
                        "an unknown source".to_owned()
                    };
                    self.b.vars["pages"] = json!({
                        "url":info["html_url"].as_str().context("Missing Pages URL")?,
                        "compatible": if compatible { "yes" } else { "no" },
                        "source": label
                    });
                    return Ok(());
                }
                let start = Instant::now();
                loop {
                    self.ready()?;
                    let body = self.shell(line, s)?;
                    let state: V = serde_json::from_str(&body)?;
                    if state["commit"] == self.b.vars["new_sha"] {
                        if state["status"] == "built" {
                            return Ok(());
                        }
                        ensure!(state["status"] != "errored", "The Pages build failed");
                    }
                    ensure!(
                        start.elapsed() < seconds(s, "max_s", 180),
                        "Pages build timed out"
                    );
                    thread::sleep(Duration::from_secs(2));
                }
            }
        }
    }
}

#[test]
#[ignore = "read-only check against Burl's existing public GitHub Pages deployment"]
fn published_site() -> Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let head = std::process::Command::new("git")
        .args(["rev-parse", "origin/main"])
        .current_dir(&dir)
        .output()?;
    ensure!(head.status.success(), "Missing origin/main");
    let sha = String::from_utf8(head.stdout)?.trim().to_owned();
    let (_send, commands) = async_channel::unbounded();
    let (events, _recv) = async_channel::unbounded();
    let mut worker = prepare(
        Request::new("publish this site to pages", dir),
        commands,
        events,
    )?;
    worker.prepare_project()?;
    ensure!(
        worker.b.vars["repo"] == "tanzir71/burl",
        "Expected Burl's public GitHub remote"
    );
    worker.b.vars["new_sha"] = sha.clone().into();
    let recipe = worker.recipe.clone();
    for step in steps(&recipe) {
        match string(step, "do") {
            "stop" => {
                assert!(worker.b.condition(string(step, "if"))?);
                assert_eq!(worker.b.vars["pages"]["source"], "main /docs");
                continue;
            }
            "github_pages" if step["branch"].is_string() => {
                assert!(
                    !worker.b.condition(string(step, "if"))?,
                    "Should skip activation"
                );
                continue;
            }
            "github_pages" | "github_pages_wait" => {}
            _ => continue,
        }
        let cmd = worker.command(step)?.unwrap();
        assert!(matches!(
            cmd.as_str(),
            "gh api repos/tanzir71/burl/pages" | "gh api repos/tanzir71/burl/pages/builds/latest"
        ));
        let risk = worker.risk(&cmd);
        assert!(risk.network && risk.level == Level::R);
        let mut bounded = step.clone();
        bounded["max_s"] = 10.into();
        worker.pages(&bounded, Some(&cmd))?;
    }
    let url = &worker.b.vars["pages"]["url"];
    assert_eq!(url, "https://tanzir71.github.io/burl/");
    println!("Checking {url} at {sha}");
    let mut check = recipe["done"][0].clone();
    check["max_s"] = 10.into();
    worker.verify(&check)
}
