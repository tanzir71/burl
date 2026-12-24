use anyhow::{Context, Result, ensure};
use burl_core::release::{Asset, Release, WINDOWS, hex, installer_url};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, process::Command};

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd
        .status()
        .with_context(|| format!("Could not start {:?}", cmd.get_program()))?;
    ensure!(status.success(), "{cmd:?} failed with {status}");
    Ok(())
}
fn git(args: &[&str]) -> Result<String> {
    let output = Command::new("git").args(args).output()?;
    ensure!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().into())
}
fn clean() -> Result<String> {
    ensure!(
        git(&["branch", "--show-current"])? == "main",
        "Release only from main"
    );
    ensure!(
        git(&["status", "--porcelain"])?.is_empty(),
        "Commit changes before packaging"
    );
    git(&["rev-parse", "HEAD"])
}
fn notes(log: &str, v: &Version) -> Result<String> {
    let log = log.replace("\r\n", "\n");
    let section = log
        .split("\n## ")
        .nth(1)
        .context("Missing changelog heading")?;
    let (heading, body) = section.split_once('\n').context("Empty release notes")?;
    ensure!(
        heading.trim() == v.to_string() && !body.trim().is_empty(),
        "First changelog section must be ## {v} with release notes"
    );
    Ok(body.trim().to_string())
}
fn github_notes(notes: &str) -> String {
    format!("{notes}\n\n[Code signing policy](https://tanzir71.github.io/burl/docs/signing/)\n")
}
fn checksum(path: &Path) -> Result<String> {
    Ok(hex(&Sha256::digest(fs::read(path)?)))
}
fn windows_version(path: &Path, version: &Version) -> Result<()> {
    // Read the PE resources without running the application or installer.
    // Keep the path out of the PowerShell expression.
    let info = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", r#"
            $ErrorActionPreference = 'Stop'
            $v = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($env:BURL_ARTIFACT)
            $v.ProductName
            $v.ProductVersion
            $v.FileVersion
            ($v.ProductMajorPart, $v.ProductMinorPart, $v.ProductBuildPart, $v.ProductPrivatePart) -join '.'
            ($v.FileMajorPart, $v.FileMinorPart, $v.FileBuildPart, $v.FilePrivatePart) -join '.'
        "#])
        .env("BURL_ARTIFACT", path.canonicalize()?)
        .output()
        .context("Read Windows version information with PowerShell")?;
    ensure!(
        info.status.success(),
        "Reading {} failed: {}",
        path.display(),
        String::from_utf8_lossy(&info.stderr)
    );
    let text = String::from_utf8(info.stdout)?;
    let label = version.to_string();
    let numeric = format!("{label}.0");
    ensure!(
        text.lines()
            .eq(["Burl", &label, &label, &numeric, &numeric]),
        "Expected Burl {version} product and file metadata in {}, got {text:?}",
        path.display()
    );
    Ok(())
}
fn binaries(root: &Path) -> std::path::PathBuf {
    env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| root.join("target"), |p| root.join(p))
        .join("release")
}
fn package(dir: &Path, version: &Version, notes: &str, commit: &str) -> Result<()> {
    run(Command::new("cargo").args(["build", "--release", "--locked", "-p", "burl"]))?;
    let root = env::current_dir()?;
    let bin = binaries(&root);
    windows_version(&bin.join("burl.exe"), version)?;
    let out = root.join(dir).join("nsis");
    fs::create_dir_all(&out)?;
    let config = serde_json::json!({
        "productName":"Burl", "identifier":"com.tanziro.burl","publisher":"tanziro.com",
        "formats":["nsis"],"binaries":[{"path":"burl","main":true}],
        "nsis":{"installMode":"currentUser"},"version":version,"binariesDir":bin,"outDir":out
    });
    let local = Path::new("target/packaging/bin/cargo-packager.exe");
    let packager = if local.is_file() {
        local
    } else {
        Path::new("cargo-packager")
    };
    run(Command::new(packager)
        .arg("--config")
        .arg(config.to_string()))?;
    let installer = dir.join(WINDOWS);
    let name = format!("burl_{version}_x64-setup.exe");
    fs::copy(out.join(name), &installer)?;
    let asset = Asset {
        name: WINDOWS.into(),
        size: fs::metadata(&installer)?.len(),
        sha256: checksum(&installer)?,
        url: installer_url(version),
    };
    let release = Release {
        version: version.clone(),
        date: time::OffsetDateTime::now_utc().date().to_string(),
        notes: notes.into(),
        files: vec![asset],
    };
    let hash = &release.windows()?.sha256;
    fs::write(
        dir.join("latest.json"),
        serde_json::to_vec_pretty(&release)?,
    )?;
    fs::write(dir.join("SHA256SUMS"), format!("{hash}  {WINDOWS}\n"))?;
    fs::write(dir.join("notes.md"), github_notes(notes))?;
    fs::write(dir.join("commit"), commit)?;
    Ok(())
}
fn check(dir: &Path, version: &Version, notes: &str, commit: &str) -> Result<()> {
    let manifest: Release = serde_json::from_slice(&fs::read(dir.join("latest.json"))?)?;
    ensure!(
        manifest.version == *version
            && manifest.notes == notes
            && fs::read_to_string(dir.join("notes.md"))? == github_notes(notes),
        "Release notes do not match"
    );
    ensure!(
        fs::read_to_string(dir.join("commit"))? == commit,
        "Package came from a different commit"
    );
    let file = manifest.windows()?;
    let exe = dir.join(WINDOWS);
    ensure!(
        fs::metadata(&exe)?.len() == file.size && checksum(&exe)? == file.sha256,
        "Installer changed after packaging"
    );
    windows_version(&exe, version)?;
    ensure!(
        fs::read_to_string(dir.join("SHA256SUMS"))? == format!("{}  {WINDOWS}\n", file.sha256),
        "Checksum list changed"
    );
    Ok(())
}

pub fn release(input: &str, publish: bool) -> Result<()> {
    ensure!(
        cfg!(all(windows, target_arch = "x86_64")),
        "Package on Windows x64"
    );
    let version = Version::parse(input)?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty() && input == env!("CARGO_PKG_VERSION"),
        "Use the workspace release version"
    );
    let notes = notes(&fs::read_to_string("CHANGELOG.md")?, &version)?;
    let commit = clean()?;
    run(Command::new("cargo").args(["test", "--locked", "-p", "burl-core"]))?;
    let dir = Path::new("dist").join(input);
    // Reuse exactly the per-user installer tested after 'xtask package'.
    if !publish || !dir.join("commit").exists() {
        package(&dir, &version, &notes, &commit)?;
    }
    check(&dir, &version, &notes, &commit)?;
    ensure!(clean()? == commit, "Workspace changed during packaging");
    println!("Verified {}", dir.join(WINDOWS).display());
    if !publish {
        return Ok(());
    }
    let tag = format!("v{version}");
    let repo = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
    let remote = git(&["remote", "get-url", "--push", "origin"])?;
    ensure!(
        matches!(remote.trim_end_matches(".git"),url if url==format!("https://github.com/{repo}") || url==format!("git@github.com:{repo}")),
        "Check origin before releasing"
    );
    run(Command::new("gh")
        .args(["auth", "status", "--hostname", "github.com"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null()))?;
    if git(&["tag", "--list", &tag])?.is_empty() {
        run(Command::new("git").args(["tag", &tag, &commit]))?;
    }
    ensure!(
        git(&["rev-list", "-1", &tag])? == commit,
        "Tag already points elsewhere"
    );
    run(Command::new("git").args(["push", "origin", &format!("refs/tags/{tag}")]))?;
    run(Command::new("gh")
        .args([
            "release",
            "create",
            &tag,
            "--repo",
            repo,
            "--verify-tag",
            "--title",
            &format!("Burl {version}"),
            "--notes-file",
        ])
        .arg(dir.join("notes.md"))
        .args([WINDOWS, "SHA256SUMS", "latest.json"].map(|name| dir.join(name))))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_and_download_pages_link_to_the_signing_policy() {
        let notes = github_notes("Windows release");
        assert!(notes.starts_with("Windows release\n\n"));
        assert!(
            notes.contains("[Code signing policy](https://tanzir71.github.io/burl/docs/signing/)")
        );
        let page = crate::downloads(include_str!("../../site/page.html"), true).unwrap();
        assert!(page.contains(r#"href="@base@docs/signing/">Code signing policy</a>"#));
        assert!(include_str!("../../site/docs/signing.md").starts_with("# Code signing policy"));
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires cargo build --release -p burl"]
    fn windows_product_metadata() {
        let v = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        let cwd = env::current_dir().unwrap();
        let binary = binaries(crate::workspace_root(&cwd).unwrap()).join("burl.exe");
        windows_version(&binary, &v).unwrap();
        assert!(windows_version(&binary, &Version::new(v.major, v.minor, v.patch + 1)).is_err());
        assert!(windows_version(&env::current_exe().unwrap(), &v).is_err());
    }
    #[test]
    fn release_notes_must_match_exactly() {
        let v = Version::new(0, 1, 0);
        assert_eq!(
            notes("# Log\r\n## 0.1.0\r\n- hello\r\n## 0.0.1\n- old", &v).unwrap(),
            "- hello"
        );
        assert!(notes("# Log\n## 0.1.01\n- other", &v).is_err());
        assert!(notes("# Log\n## Unreleased\n- work\n## 0.1.0\n- old", &v).is_err());
    }
}
