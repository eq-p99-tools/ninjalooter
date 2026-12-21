use anyhow::{ensure, Context, Result};
use reqwest::blocking::Client;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::{
    io::{Cursor, Read},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
}
#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Serialize, Debug, Clone)]
pub struct Notes {
    pub tag: String,
    pub body: String,
}
#[derive(Serialize, Debug, Clone)]
pub struct Update {
    pub tag: String,
    pub filename: String,
    pub digest: String,
}
#[derive(Serialize, Debug, Clone)]
pub struct History {
    pub notes: Vec<Notes>,
    pub update: Option<Update>,
}

fn http() -> Result<Client> {
    Ok(Client::builder()
        .user_agent("NinjaLooter")
        .https_only(true)
        .timeout(Duration::from_secs(60))
        .build()?)
}
fn parse(tag: &str) -> Option<Version> {
    let mut v = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
    if let Some(n) = v
        .pre
        .as_str()
        .strip_prefix("rc")
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
    {
        v.pre = semver::Prerelease::new(&format!("rc.{n}")).ok()?;
    }
    Some(v)
}
fn select(releases: Vec<Release>, current: &Version, suffix: &str) -> History {
    let mut news = History {
        notes: vec![],
        update: None,
    };
    let mut best = current.clone();
    for release in releases {
        if release.draft {
            continue;
        }
        let tag = release.tag_name;
        let Some(version) = parse(&tag) else { continue };
        news.notes.push(Notes {
            tag: tag.clone(),
            body: release.body.unwrap_or_default(),
        });
        if (current.pre.is_empty() && (release.prerelease || !version.pre.is_empty()))
            || version.cmp_precedence(&best) != Ordering::Greater
        {
            continue;
        }
        let filename = format!("ninjalooter-{version}{suffix}");
        let Some(asset) = release.assets.iter().find(|a| a.name == filename) else {
            continue;
        };
        if tag != format!("v{version}") || !release.assets.iter().any(|a| a.name == "SHA256SUMS") {
            continue;
        }
        let Some(digest) = asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
        else {
            continue;
        };
        best = version;
        news.update = Some(Update {
            tag,
            filename,
            digest: digest.into(),
        });
    }
    news
}
pub fn fetch() -> Result<History> {
    let remote = http()?
        .get("https://api.github.com/repos/eq-p99-tools/ninjalooter/releases?per_page=30")
        .send()?
        .error_for_status()?
        .json()?;
    let suffix = if cfg!(target_os = "windows") {
        ".zip"
    } else if cfg!(target_os = "macos") {
        "-universal.dmg"
    } else {
        "-x86_64.AppImage"
    };
    Ok(select(
        remote,
        &Version::parse(env!("CARGO_PKG_VERSION"))?,
        suffix,
    ))
}
fn checked_payload(info: &Update, bytes: Vec<u8>, sums: &str) -> Result<Vec<u8>> {
    let digest = format!("{:x}", Sha256::digest(&bytes));
    ensure!(
        digest == info.digest
            && sums
                .lines()
                .any(|line| line == format!("{digest}  {}", info.filename)),
        "Update checksum mismatch"
    );
    if info.filename.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
        ensure!(zip.len() == 1, "Unexpected update archive contents");
        let mut exe = zip.by_index(0)?;
        ensure!(
            exe.name() == info.filename.replace(".zip", ".exe")
                && exe.is_file()
                && !exe.is_symlink()
                && exe.size() < 512 * 1024 * 1024,
            "Invalid Windows package"
        );
        let mut data = Vec::new();
        exe.read_to_end(&mut data)?;
        ensure!(data.starts_with(b"MZ"), "Invalid executable");
        return Ok(data);
    }
    if info.filename.ends_with(".AppImage") {
        ensure!(
            bytes.starts_with(b"\x7fELF") && bytes.get(8..11) == Some(b"AI\x02"),
            "Invalid AppImage"
        );
    } else {
        ensure!(
            info.filename.ends_with(".dmg")
                && bytes.len() > 512
                && &bytes[bytes.len() - 512..][..4] == b"koly",
            "Invalid DMG"
        );
    }
    Ok(bytes)
}
pub fn download(info: &Update) -> Result<Vec<u8>> {
    let base = format!(
        "https://github.com/eq-p99-tools/ninjalooter/releases/download/{}",
        info.tag
    );
    let client = http()?;
    let sums = client
        .get(format!("{base}/SHA256SUMS"))
        .send()?
        .error_for_status()?
        .text()?;
    let mut bytes = vec![];
    client
        .get(format!("{base}/{}", info.filename))
        .send()?
        .error_for_status()?
        .take(512 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    checked_payload(info, bytes, &sums)
}

/// Keep the last executable alongside the new one. Staging and rename stay on the same volume.
pub fn replace(current: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let dir = current.parent().context("No executable directory")?;
    let backup = dir.join(format!("ninjalooter-{}.backup", uuid::Uuid::new_v4()));
    let stage = dir.join(format!(".ninjalooter-{}.new", uuid::Uuid::new_v4()));
    crate::storage::atomic(&stage, bytes)?;
    std::fs::set_permissions(&stage, current.metadata()?.permissions())?;
    let mut tries = 0;
    loop {
        match std::fs::rename(current, &backup) {
            Ok(()) => break,
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) && tries < 20 => {
                std::thread::sleep(Duration::from_millis(125));
                tries += 1;
            }
            Err(e) => {
                let _ = std::fs::remove_file(&stage);
                return Err(e.into());
            }
        }
    }
    if let Err(e) = std::fs::rename(&stage, current) {
        std::fs::rename(&backup, current).context("Cannot restore executable backup")?;
        return Err(e.into());
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn replacement_keeps_the_previous_binary() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("ninjalooter.exe");
        std::fs::write(&current, b"old build").unwrap();
        let backup = replace(&current, b"new build").unwrap();
        assert_eq!(std::fs::read(&current).unwrap(), b"new build");
        assert_eq!(std::fs::read(backup).unwrap(), b"old build");
    }
    #[test]
    fn release_filters_are_numeric_and_stable_users_skip_preview() {
        let releases = || {
            [
                "bad",
                "v2.0.0-rc.2",
                "v2.0.0-rc.10",
                "v2.0.0-rc.3",
                "v1.9.0",
            ]
            .into_iter()
            .map(|tag| Release {
                tag_name: tag.into(),
                draft: false,
                prerelease: tag.contains('-'),
                body: None,
                assets: vec![
                    Asset {
                        name: format!("ninjalooter-{}.zip", &tag[1..]),
                        digest: Some("sha256:digest".into()),
                    },
                    Asset {
                        name: "SHA256SUMS".into(),
                        digest: None,
                    },
                ],
            })
            .collect()
        };
        assert_eq!(
            select(releases(), &parse("2.0.0-rc1").unwrap(), ".zip")
                .update
                .unwrap()
                .tag,
            "v2.0.0-rc.10"
        );
        assert_eq!(
            select(releases(), &parse("1.8.0").unwrap(), ".zip")
                .update
                .unwrap()
                .tag,
            "v1.9.0"
        );
        assert!(select(releases(), &parse("1.9.0+console").unwrap(), ".zip")
            .update
            .is_none());
    }
    #[test]
    fn exact_verified_payload_only() {
        for name in [
            "ninjalooter-2.0.0.exe",
            "../ninjalooter-2.0.0.exe",
            "other.exe",
        ] {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"MZexample").unwrap();
            let bytes = writer.finish().unwrap().into_inner();
            let info = Update {
                tag: "v2.0.0".into(),
                filename: "ninjalooter-2.0.0.zip".into(),
                digest: format!("{:x}", Sha256::digest(&bytes)),
            };
            assert!(checked_payload(&info, bytes.clone(), "").is_err());
            assert_eq!(
                checked_payload(&info, bytes, &format!("{}  {}", info.digest, info.filename))
                    .is_ok(),
                name == "ninjalooter-2.0.0.exe"
            );
        }
    }
}
