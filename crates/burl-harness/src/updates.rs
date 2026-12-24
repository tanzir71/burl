//! The UI calls these blocking functions on its background executor only.
use anyhow::{Context, Result, bail, ensure};
use burl_core::release::{REPO, Release, WINDOWS};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_MANIFEST: u64 = 128 * 1024;

fn allowed(url: &str) -> bool {
    url.starts_with(&format!("{REPO}/releases/"))
        || url.starts_with("https://release-assets.githubusercontent.com/")
        || url.starts_with("https://objects.githubusercontent.com/")
}
fn fetch(url: &str, timeout: u64) -> Result<ureq::Body> {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(timeout)))
        .build();
    let agent: ureq::Agent = config.into();
    let mut url = url.to_string();
    for _ in 0..5 {
        ensure!(allowed(&url), "Unexpected release host");
        let response = agent.get(&url).call()?;
        if response.status() == ureq::http::StatusCode::OK {
            return Ok(response.into_body());
        }
        ensure!(response.status().is_redirection(), "Unexpected response");
        let next = response
            .headers()
            .get("location")
            .context("Missing redirect address")?
            .to_str()?;
        url = if next.starts_with('/') {
            format!("https://github.com{next}")
        } else {
            next.to_string()
        };
    }
    bail!("Too many release redirects")
}

fn recent(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < DAY)
}
fn newest(bytes: &[u8]) -> Result<Option<Release>> {
    ensure!(bytes.len() as u64 <= MAX_MANIFEST, "Release notes too long");
    let data: Release = serde_json::from_slice(bytes)?;
    data.windows()?;
    Ok((data.version > Version::parse(env!("CARGO_PKG_VERSION"))?).then_some(data))
}
fn check_with(dir: &Path, get: impl FnOnce() -> Result<Vec<u8>>) -> Result<Option<Release>> {
    fs::create_dir_all(dir)?;
    let stamp = dir.join("checked");
    let cache = dir.join("latest.json");
    if recent(&stamp) {
        return match fs::read(cache) {
            Ok(bytes) => newest(&bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        };
    }
    // An offline launch must not cause repeated requests on every restart.
    fs::write(stamp, [])?;
    let bytes = get()?;
    let update = newest(&bytes)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&bytes)?;
    file.persist(cache)?;
    Ok(update)
}
pub fn check(dir: &Path) -> Result<Option<Release>> {
    check_with(dir, || {
        let mut bytes = Vec::new();
        fetch(&format!("{REPO}/releases/latest/download/latest.json"), 15)?
            .into_reader()
            .take(MAX_MANIFEST + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    })
}

fn verify(dir: &Path, manifest: &Release, input: impl Read) -> Result<PathBuf> {
    let expected = manifest.windows()?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let mut reader = input.take(expected.size + 1);
    let mut digest = Sha256::new();
    let mut buffer = [0; 65536];
    let mut total = 0;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        digest.update(&buffer[..n]);
        file.write_all(&buffer[..n])?;
    }
    ensure!(total == expected.size, "Installer size mismatch");
    ensure!(
        burl_core::release::hex(&digest.finalize()).eq_ignore_ascii_case(&expected.sha256),
        "Installer checksum mismatch"
    );
    let target = dir.join(WINDOWS);
    file.persist(&target)?;
    Ok(target)
}
/// Called only after a user chooses the version in the sidebar. Reload the
/// manifest before running anything so a local cache is never executable trust.
pub fn install(dir: &Path, offered: &Release) -> Result<()> {
    let mut bytes = Vec::new();
    fetch(
        &format!("{REPO}/releases/download/v{}/latest.json", offered.version),
        15,
    )?
    .into_reader()
    .take(MAX_MANIFEST + 1)
    .read_to_end(&mut bytes)?;
    let manifest = newest(&bytes)?.context("This release is already installed")?;
    let file = manifest.windows()?;
    ensure!(
        manifest.version == offered.version && file.sha256 == offered.windows()?.sha256,
        "The release changed. Check again later."
    );
    let path = verify(dir, &manifest, fetch(&file.url, 180)?.into_reader())?;
    std::process::Command::new(path).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use burl_core::release::{Asset, installer_url};
    fn fixture() -> Release {
        let v = Version::new(100, 0, 0);
        let asset = Asset {
            name: WINDOWS.into(),
            url: installer_url(&v),
            size: 4,
            sha256: burl_core::release::hex(&Sha256::digest(b"test")),
        };
        Release {
            version: v,
            date: String::new(),
            notes: String::new(),
            files: vec![asset],
        }
    }
    #[test]
    fn daily_cache_and_version_check() {
        let dir = tempfile::tempdir().unwrap();
        let mut f = fixture();
        assert!(
            check_with(dir.path(), || Ok(serde_json::to_vec(&f)?))
                .unwrap()
                .is_some()
        );
        assert!(
            check_with(dir.path(), || panic!("second network call"))
                .unwrap()
                .is_some()
        );
        f.version = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        f.files[0].url = installer_url(&f.version);
        assert!(newest(&serde_json::to_vec(&f).unwrap()).unwrap().is_none());
        assert!(!allowed("https://github.com/another/burl/releases/"));
        assert!(!allowed(
            "https://release-assets.githubusercontent.com.example.invalid/"
        ));
    }
    #[test]
    fn only_verified_installers_reach_the_destination() {
        let dir = tempfile::tempdir().unwrap();
        let f = fixture();
        for bad in ["oops", "tes", "tests"] {
            assert!(verify(dir.path(), &f, bad.as_bytes()).is_err());
            assert!(!dir.path().join(WINDOWS).exists());
        }
        let path = verify(dir.path(), &f, &b"test"[..]).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"test");
    }
}
