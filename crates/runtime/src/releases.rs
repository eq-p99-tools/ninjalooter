use anyhow::{ensure, Context, Result};
use reqwest::blocking::Client;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::{
    io::{Cursor, Read, Write},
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
    let mut notes = vec![];
    let mut update = None;
    let mut best = current.clone();
    for release in releases {
        if release.draft {
            continue;
        }
        let tag = release.tag_name;
        let Some(version) = parse(&tag) else { continue };
        notes.push((
            version.clone(),
            Notes {
                tag: tag.clone(),
                body: release.body.unwrap_or_default(),
            },
        ));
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
        update = Some(Update {
            tag,
            filename,
            digest: digest.into(),
        });
    }
    // As in Qt, a backported release must not displace newer versions in Changelog.
    notes.sort_by(|a, b| b.0.cmp_precedence(&a.0));
    History {
        notes: notes.into_iter().map(|(_, note)| note).collect(),
        update,
    }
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

/// Both files are staged alongside the app. No step renames the working
/// executable away, so an interruption always leaves a launchable version.
pub struct StagedUpdate {
    pub backup: PathBuf,
    stage: tempfile::TempPath,
}

fn sibling(current: &Path, label: &str) -> Result<tempfile::NamedTempFile> {
    let mut tmp = tempfile::Builder::new()
        .prefix(label)
        .suffix(if cfg!(windows) { ".exe" } else { ".AppImage" })
        .tempfile_in(current.parent().context("No executable directory")?)?;
    tmp.as_file_mut()
        .set_permissions(current.metadata()?.permissions())?;
    Ok(tmp)
}

pub fn stage(current: &Path, bytes: &[u8]) -> Result<StagedUpdate> {
    let mut stage = sibling(current, ".ninjalooter-new-")?;
    stage.write_all(bytes)?;
    stage.as_file().sync_all()?;
    let mut backup = sibling(current, "ninjalooter-previous-")?;
    std::io::copy(&mut std::fs::File::open(current)?, &mut backup)?;
    backup.as_file().sync_all()?;
    let (_, backup) = backup.keep()?;
    Ok(StagedUpdate {
        backup,
        stage: stage.into_temp_path(),
    })
}

impl StagedUpdate {
    pub fn publish(self, current: &Path) -> Result<PathBuf> {
        self.stage.persist(current).with_context(|| {
            format!(
                "Could not replace {}. The current version is still installed.",
                current.display()
            )
        })?;
        Ok(self.backup)
    }
}

// Windows holds a running image open. The verified backup runs this same
// binary in helper mode, waiting for the parent's pipe to close before publish.
#[cfg(windows)]
pub mod windows {
    use super::*;
    use std::process::{ChildStdin, Command, Stdio};
    pub const FINISH: &str = "--finish-ninjalooter-update";
    pub fn defer(current: &Path, bytes: &[u8]) -> Result<(PathBuf, ChildStdin)> {
        let staged = stage(current, bytes)?;
        let stage = staged.stage.keep()?;
        let mut child = Command::new(&staged.backup)
            .arg(FINISH)
            .arg(current)
            .arg(&stage)
            .arg(format!("{:x}", Sha256::digest(bytes)))
            .stdin(Stdio::piped())
            .spawn()
            .context("Cannot start update helper. Current version unchanged.")?;
        Ok((staged.backup, child.stdin.take().context("No update pipe")?))
    }

    pub fn finish() -> Result<()> {
        let mut args = std::env::args_os().skip(2);
        let current = PathBuf::from(args.next().context("Missing destination")?);
        let stage = PathBuf::from(args.next().context("Missing staged update")?);
        let digest = args.next().context("Missing digest")?;
        let helper = std::env::current_exe()?;
        ensure!(
            current.parent() == helper.parent()
                && stage.parent() == helper.parent()
                && helper
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("ninjalooter-previous-"))
                && stage
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(".ninjalooter-new-"))
                && current
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe")),
            "Invalid update paths"
        );
        std::io::copy(&mut std::io::stdin(), &mut std::io::sink())?;
        ensure!(
            std::fs::read(&current)? == std::fs::read(&helper)?,
            "Installed version changed while waiting"
        );
        let bytes = std::fs::read(&stage)?;
        ensure!(
            digest == format!("{:x}", Sha256::digest(&bytes)).as_str(),
            "Staged update changed"
        );
        // Publish exactly the bytes just verified. The parent may still be
        // releasing its executable after closing the last pipe handle.
        let mut new = sibling(&current, ".ninjalooter-install-")?;
        new.write_all(&bytes)?;
        new.as_file().sync_all()?;
        let mut pending = new.into_temp_path();
        for attempt in 0..=80 {
            match pending.persist(&current) {
                Ok(()) => {
                    let _ = std::fs::remove_file(stage);
                    return Ok(());
                }
                Err(e) if attempt < 80 && matches!(e.error.raw_os_error(), Some(5 | 32 | 33)) => {
                    pending = e.path;
                    std::thread::sleep(Duration::from_millis(125));
                }
                Err(e) => return Err(e.error.into()),
            }
        }
        unreachable!()
    }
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
        let update = stage(&current, b"new build").unwrap();
        assert_eq!(std::fs::read(&current).unwrap(), b"old build");
        let backup = update.publish(&current).unwrap();
        assert_eq!(std::fs::read(&current).unwrap(), b"new build");
        assert_eq!(std::fs::read(backup).unwrap(), b"old build");
    }
    #[test]
    fn interrupted_or_failed_publish_keeps_the_launch_path() {
        let dir = tempfile::tempdir().unwrap();
        let current = dir.path().join("ninjalooter.exe");
        std::fs::write(&current, b"working").unwrap();
        drop(stage(&current, b"next").unwrap());
        assert_eq!(std::fs::read(&current).unwrap(), b"working");
        let prepared = stage(&current, b"next").unwrap();
        std::fs::remove_file(&prepared.stage).unwrap();
        assert!(prepared.publish(&current).is_err());
        assert_eq!(std::fs::read(&current).unwrap(), b"working");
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
    fn changelog_and_update_use_separate_eligibility_rules() {
        let releases = || {
            serde_json::from_value(serde_json::json!([
                {"tag_name":"v1.18.5-rc5","draft":false,"prerelease":true,"assets":[]},
                {"tag_name":"bad","draft":false,"prerelease":false,"assets":[]},
                {"tag_name":"v3.0.0","draft":true,"prerelease":false,"assets":[]},
                {"tag_name":"v2.0.0","draft":false,"prerelease":false,"body":"Full notes","assets":[
                    {"name":"ninjalooter-2.0.0.zip","digest":"sha256:windows"},
                    {"name":"ninjalooter-2.0.0-universal.dmg","digest":"sha256:mac"},
                    {"name":"ninjalooter-2.0.0-x86_64.AppImage","digest":"sha256:linux"},
                    {"name":"SHA256SUMS"}]},
                {"tag_name":"v2.0.1","draft":false,"prerelease":false,"assets":[
                    {"name":"ninjalooter-2.0.1.zip","digest":"sha256:no-sums"}]},
                {"tag_name":"v2.0.2","draft":false,"prerelease":false,"assets":[
                    {"name":"ninjalooter-2.0.2.zip","digest":null},{"name":"SHA256SUMS"}]},
                {"tag_name":"v2.0.3","draft":false,"prerelease":false,"assets":[
                    {"name":"other.zip","digest":"sha256:other"},{"name":"SHA256SUMS"}]},
                {"tag_name":"v2.0.0-rc.10","draft":false,"prerelease":true,"assets":[]}
            ]))
            .unwrap()
        };
        for (suffix, digest) in [
            (".zip", "windows"),
            ("-universal.dmg", "mac"),
            ("-x86_64.AppImage", "linux"),
        ] {
            let news = select(releases(), &parse("v2.0.0-rc.10+console").unwrap(), suffix);
            let update = news.update.unwrap();
            assert_eq!(update.tag, "v2.0.0");
            assert_eq!(update.digest, digest);
            assert_eq!(
                news.notes
                    .iter()
                    .map(|n| n.tag.as_str())
                    .collect::<Vec<_>>(),
                [
                    "v2.0.3",
                    "v2.0.2",
                    "v2.0.1",
                    "v2.0.0",
                    "v2.0.0-rc.10",
                    "v1.18.5-rc5"
                ]
            );
            assert_eq!(news.notes[3].body, "Full notes");
        }
    }

    #[test]
    fn appimage_and_dmg_require_both_digests_and_the_expected_format() {
        let mut dmg = vec![0; 1024];
        dmg[512..516].copy_from_slice(b"koly");
        for (suffix, mut payload, marker) in [
            ("-universal.dmg", dmg, 512),
            ("-x86_64.AppImage", b"\x7fELF\0\0\0\0AI\x02".to_vec(), 8),
        ] {
            let mut info = Update {
                tag: "v2.0.0-rc.4".into(),
                filename: format!("ninjalooter-2.0.0-rc.4{suffix}"),
                digest: format!("{:x}", Sha256::digest(&payload)),
            };
            let sums = format!("{}  {}\r\n", info.digest, info.filename);
            assert_eq!(
                checked_payload(&info, payload.clone(), &sums).unwrap(),
                payload
            );
            assert!(checked_payload(
                &info,
                payload.clone(),
                &sums.replace(&info.filename, "wrong")
            )
            .is_err());
            payload[marker] = 0;
            let changed = format!("{:x}", Sha256::digest(&payload));
            let sums = format!("{changed}  {}", info.filename);
            let err = checked_payload(&info, payload.clone(), &sums).unwrap_err();
            assert!(err.to_string().contains("checksum mismatch"));
            info.digest = changed;
            let err = checked_payload(&info, payload, &sums).unwrap_err();
            assert!(err.to_string().contains("Invalid"));
        }
    }

    #[test]
    fn exact_verified_payload_only() {
        let exe = "ninjalooter-2.0.0.exe";
        for (name, data, extra, accepted) in [
            (exe, "MZexample", false, true),
            ("../ninjalooter-2.0.0.exe", "MZexample", false, false),
            ("other.exe", "MZexample", false, false),
            (exe, "plain text", false, false),
            (exe, "MZexample", true, false),
        ] {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data.as_bytes()).unwrap();
            if extra {
                writer
                    .start_file("notes.txt", zip::write::SimpleFileOptions::default())
                    .unwrap();
            }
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
                accepted
            );
        }
    }
}
