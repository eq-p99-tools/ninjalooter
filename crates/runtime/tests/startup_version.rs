use ninjalooter_runtime::{session::Session, storage::Save};
use serde_json::json;
use std::fs;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[test]
fn first_run_and_invalid_marker_keep_the_selected_tab() {
    for raw in ["", "[default]\nlast_run_version = not-a-version\n"] {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("ninjalooter.ini");
        if !raw.is_empty() {
            fs::write(&ini, raw).unwrap();
        }
        let mut session = Session::open(dir.path().to_owned()).unwrap();
        session.view = json!({"tab":2});
        session.apply_startup_version().unwrap();
        assert_eq!(session.view["tab"], 2);
        assert_eq!(session.config.options["last_run_version"], VERSION);
        assert!(fs::read_to_string(ini)
            .unwrap()
            .contains(&format!("last_run_version = {VERSION}")));
        session.flush().unwrap();
        assert!(!dir.path().join("state-v2.json").exists());
    }
}

#[test]
fn upgrade_opens_changelog_once_and_preserves_raid_and_settings_backup() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let ini = root.join("ninjalooter.ini");
    let backup = root.join("ninjalooter.ini.bak");
    fs::write(&ini,"[default]\nlast_run_version = 1.18.5-rc5+console\nconfirm_exit = false\n# keep\n[custom]\nsetting = unchanged\n").unwrap();
    fs::write(&backup, "previous settings").unwrap();
    Save {
        view: json!({"tab":3}),
        ..Save::default()
    }
    .write(root)
    .unwrap();
    let mut session = Session::open(root.to_owned()).unwrap();
    session.apply_startup_version().unwrap();
    assert_eq!(session.snapshot()["view"]["tab"], 6);
    assert!(!session.config.enabled("confirm_exit"));
    session.flush().unwrap();
    assert_eq!(Save::load(root).unwrap().view["tab"], 3);
    assert_eq!(fs::read_to_string(&backup).unwrap(), "previous settings");
    let contents = fs::read_to_string(&ini).unwrap();
    assert!(contents.contains("# keep") && contents.contains("setting = unchanged"));
    let mut reopened = Session::open(root.to_owned()).unwrap();
    reopened.apply_startup_version().unwrap();
    assert_eq!(reopened.view["tab"], 3);
    assert_eq!(fs::read_to_string(ini).unwrap(), contents);
}

#[test]
fn equal_or_newer_last_run_never_writes_or_switches_tabs() {
    for value in [format!("{VERSION}+local"), "9999.0.0".into()] {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("ninjalooter.ini");
        let raw = format!("[default]\nlast_run_version = {value}\n");
        fs::write(&ini, &raw).unwrap();
        let mut session = Session::open(dir.path().to_owned()).unwrap();
        session.apply_startup_version().unwrap();
        assert_eq!(session.view, json!({}));
        assert_eq!(fs::read_to_string(ini).unwrap(), raw);
        assert!(!dir.path().join("ninjalooter.ini.bak").exists());
    }
}

#[test]
fn failed_startup_version_write_does_not_change_active_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let ini = root.join("ninjalooter.ini");
    fs::write(&ini, "[default]\nlast_run_version = 1.0.0\n").unwrap();
    let mut session = Session::open(root.to_owned()).unwrap();
    fs::write(&ini, "# external edit").unwrap();
    assert!(session.apply_startup_version().is_err());
    assert_eq!(session.config.options["last_run_version"], "1.0.0");
    assert_eq!(session.view, json!({}));
    assert_eq!(fs::read_to_string(&ini).unwrap(), "# external edit");
    fs::write(root.join("state-v2.json"), "bad state").unwrap();
    let mut paused = Session::open(root.to_owned()).unwrap();
    assert!(paused.load_error.is_some());
    paused.apply_startup_version().unwrap();
    assert_eq!(fs::read_to_string(ini).unwrap(), "# external edit");
}
