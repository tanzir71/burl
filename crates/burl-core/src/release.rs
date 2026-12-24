//! Shared on-disk format for the public release and the opt-in updater.
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
pub fn hex(hash: &[u8]) -> String {
    use std::fmt::Write;
    let mut output = String::with_capacity(hash.len() * 2);
    for byte in hash {
        write!(output, "{byte:02x}").unwrap();
    }
    output
}
pub const REPO: &str = env!("CARGO_PKG_REPOSITORY");
pub const WINDOWS: &str = "burl-setup.exe";
pub const MAX_INSTALLER: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub version: Version,
    pub date: String,
    pub notes: String,
    pub files: Vec<Asset>,
}
pub fn installer_url(version: &Version) -> String {
    format!("{REPO}/releases/download/v{version}/{WINDOWS}")
}
impl Release {
    pub fn windows(&self) -> Result<&Asset> {
        ensure!(
            self.version.pre.is_empty() && self.version.build.is_empty(),
            "Expected a stable version"
        );
        let mut found = self.files.iter().filter(|f| f.name == WINDOWS);
        let file = found.next().context("Missing Windows installer")?;
        ensure!(
            found.next().is_none() && file.url == installer_url(&self.version),
            "Unexpected installer URL"
        );
        ensure!((1..=MAX_INSTALLER).contains(&file.size), "Invalid size");
        ensure!(
            file.sha256.len() == 64 && file.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid SHA-256"
        );
        Ok(file)
    }
}
#[test]
fn only_one_versioned_github_asset() {
    let v = Version::new(0, 2, 0);
    let file = Asset {
        name: WINDOWS.into(),
        url: installer_url(&v),
        size: 100,
        sha256: "a".repeat(64),
    };
    let mut release = Release {
        version: v,
        date: "2026-12-24".into(),
        notes: String::new(),
        files: vec![file.clone()],
    };
    assert!(release.windows().is_ok());
    release.files.push(file);
    assert!(release.windows().is_err());
    release.files.pop();
    release.files[0].url = "https://example.invalid/burl-setup.exe".into();
    assert!(release.windows().is_err());
}
