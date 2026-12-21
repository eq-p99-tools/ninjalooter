#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use ninjalooter_runtime::releases::windows::{defer, finish, FINISH};
    use std::{env, fs, process::Command, thread, time::Duration};
    let exe = env::current_exe()?;
    let folder = exe.parent().unwrap();
    match env::args().nth(1).as_deref() {
        Some(FINISH) => {
            let result = finish();
            fs::write(folder.join("finished"), format!("{result:?}"))?;
            return Ok(());
        }
        Some("prepare") => {
            let (_backup, pipe) = defer(&exe, b"new version")?;
            if env::args().nth(2).as_deref() == Some("tamper") {
                let staged = fs::read_dir(folder)?
                    .flatten()
                    .find(|f| {
                        f.file_name()
                            .to_string_lossy()
                            .starts_with(".ninjalooter-new-")
                    })
                    .unwrap();
                fs::write(staged.path(), b"changed bytes")?;
            }
            assert!(!folder.join("finished").exists());
            drop(pipe);
            return Ok(());
        }
        _ => {}
    }
    for mode in ["publish", "tamper"] {
        let dir = tempfile::tempdir()?;
        let app = dir.path().join("test app.exe");
        fs::copy(&exe, &app)?;
        assert!(Command::new(&app)
            .args(["prepare", mode])
            .status()?
            .success());
        let result = dir.path().join("finished");
        for _ in 0..300 {
            assert!(app.exists(), "Launch path disappeared");
            if result.exists() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let status = fs::read_to_string(result)?;
        if mode == "publish" {
            assert_eq!(status, "Ok(())");
            assert_eq!(fs::read(&app)?, b"new version");
        } else {
            assert!(status.contains("Staged update changed"), "{status}");
            assert_eq!(fs::read(&app)?, fs::read(&exe)?);
        }
    }
    Ok(())
}
