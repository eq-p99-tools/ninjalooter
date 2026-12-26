use ninjalooter_runtime::{
    actions::{apply, Action},
    config::Config,
    replay::{self, Request},
    session::Session,
    storage::{check_destination, read_limited, Save, NATIVE},
};
use raid_core::{Engine, Mode, Settings};
use std::{fs, io::Write, path::Path};
use tempfile::tempdir;

const STAMP: &str = "[Sun Aug 16 22:46:32 2020]";

fn append(path: &Path, bytes: &[u8]) {
    fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

#[test]
fn live_reader_recovers_at_the_next_newline_without_joining_unrelated_events() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("ninjalooter.ini"), "[default]\nlogdir = .\n").unwrap();
    let log = root.join("eqlog_bill_green.txt");
    fs::write(&log, "").unwrap();
    let mut s = Session::open(root.to_owned()).unwrap();
    s.step(true).unwrap();
    append(&log, format!(
        "{STAMP} Bill -> Mary: creditt Bill\n{STAMP} Players on EverQuest:\n{STAMP} [50 Warrior] Bill (Elf)\n"
    ).as_bytes());
    // An incomplete line spans polls. Its tail looks like a real log entry.
    append(&log, &vec![b'x'; 1024 * 1024]);
    s.step(false).unwrap();
    append(&log, format!(
        "{STAMP} Bob -> Mary: creditt Bob\n{STAMP} There are 1 player in Plane of Sky.\n{STAMP} Tom -> Mary: creditt Tom\0\n{STAMP} Jim -> Mary: creditt Jim\r\n"
    ).as_bytes());
    s.step(false).unwrap();
    s.step(false).unwrap();
    let r = &s.engine.raid;
    assert!(r.ticks.is_empty());
    assert_eq!(
        r.creditt
            .iter()
            .map(|m| m.user.as_str())
            .collect::<Vec<_>>(),
        ["Bill", "Jim"]
    );
    s.flush().unwrap();
    assert_eq!(Save::load(root).unwrap().raid.creditt.len(), 2);
}

#[test]
fn replay_rejects_binary_or_unbounded_records_before_an_import() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("eqlog_bill_green.txt");
    for data in [b"partial\0binary\n".to_vec(), vec![b'x'; 1024 * 1024]] {
        fs::write(&path, data).unwrap();
        let request = Request {
            path: path.clone(),
            start: None,
            end: None,
            mode: "scan".into(),
            source: None,
        };
        let err = replay::run(
            dir.path(),
            request,
            Settings::default(),
            &false.into(),
            |_| {},
        )
        .err()
        .unwrap();
        assert!(err.to_string().contains("Oversized or binary"));
    }
}

#[test]
fn malformed_prices_do_not_reset_bidding_or_close_an_auction() {
    let mut e = Engine::new(Mode::Full, Settings::default());
    let opening = format!("{STAMP} You auction, '~[Blade of Carnage] - BID IN /AUC, MIN 10 DKP. You MUST include the item name in your bid! Closing in 5 minutes.'");
    e.push_line(&opening);
    e.push_line(&format!("{STAMP} Jim auctions, 'Blade of Carnage 25'"));
    e.push_line(&opening.replace("MIN 10", "MIN 4294967296"));
    e.push_line("[Sun Aug 16 23:46:32 2020] You auction, '~[Copper Disc] ROLL 0 NOW!'");
    assert_eq!(e.raid.active.len(), 1);
    assert_eq!(e.raid.active[0].highest(), [("Jim", 25)]);
    assert!(e.raid.history.is_empty());
}

#[test]
fn conflicting_auction_saves_never_replace_a_good_raid() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut s = Session::open(root.to_owned()).unwrap();
    s.process(
        &[format!("{STAMP} Bill -> Mary: creditt Bill")],
        ninjalooter_runtime::now(),
    )
    .unwrap();
    s.flush().unwrap();
    let original = fs::read(root.join(NATIVE)).unwrap();
    let mut e = Engine::new(Mode::Full, Settings::default());
    e.push_line(&format!(
        "{STAMP} You auction, '~[Copper Disc] ROLL 100 NOW!'"
    ));
    let mut incoming = Save {
        raid: e.raid,
        ..Default::default()
    };
    let mut second = incoming.raid.active[0].clone();
    second.item.id = "second".into();
    second.item.name = "Another drop".into();
    incoming.raid.active.push(second);
    let path = root.join("bad.json");
    fs::write(&path, serde_json::to_vec(&incoming).unwrap()).unwrap();
    assert!(s.load(&path).is_err());
    assert!(incoming.write(root).is_err());
    incoming.raid.active.pop();
    for entries in [
        vec![("Jim".into(), 101)],
        vec![("Jim".into(), 0), ("JIM".into(), 5)],
    ] {
        incoming.raid.active[0].entries = entries;
        assert!(incoming.write(root).is_err());
    }
    incoming.raid.active[0].entries = vec![("Jim".into(), 0)];
    assert!(incoming.encode().is_ok());
    assert_eq!(s.engine.raid.creditt.len(), 1);
    assert_eq!(fs::read(root.join(NATIVE)).unwrap(), original);
}

#[test]
fn native_picker_cannot_replace_managed_data_or_mix_formats() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for name in [
        NATIVE,
        "STATE-V2.previous.json",
        "state.json",
        "item_data.json",
    ] {
        let path = root.join(name);
        fs::write(&path, "original").unwrap();
        for ext in ["json", "xlsx"] {
            assert!(check_destination(root, &path, ext).is_err());
        }
        assert_eq!(fs::read_to_string(path).unwrap(), "original");
    }
    assert!(check_destination(root, &root.join("copy.JSON"), "json").is_ok());
    assert!(check_destination(root, &root.join("raid.xlsx"), "xlsx").is_ok());
    assert!(check_destination(root, &root.join("raid.xlsx"), "json").is_err());
    assert!(check_destination(root, &root.join("ninjalooter.ini"), "xlsx").is_err());
}

#[test]
fn oversized_or_non_file_inputs_do_not_displace_the_current_raid() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = root.join("large.json");
    assert!(read_limited(root, 1024).is_err());
    fs::write(&path, "1234").unwrap();
    assert_eq!(read_limited(&path, 4).unwrap(), b"1234");
    assert!(read_limited(&path, 3).is_err());
    let mut s = Session::open(root.to_owned()).unwrap();
    s.clear().unwrap();
    let original = fs::read(root.join(NATIVE)).unwrap();
    fs::File::create(&path)
        .unwrap()
        .set_len(128 * 1024 * 1024 + 1)
        .unwrap();
    assert!(s.load(&path).unwrap_err().to_string().contains("128 MiB"));
    assert_eq!(fs::read(root.join(NATIVE)).unwrap(), original);
}

#[test]
fn malformed_startup_files_report_the_filename_and_preserve_local_data() {
    for (name, bytes) in [
        ("ninjalooter.ini", b"[default]\nnumbers=0\n".as_slice()),
        ("ninjalooter.ini", b"\xff\xfe\x00"),
        ("item_data.json", b"{broken"),
    ] {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let path = root.join(name);
        fs::write(&path, bytes).unwrap();
        fs::write(root.join(NATIVE), b"original").unwrap();
        let err = Session::open(root.to_owned()).err().unwrap();
        assert!(format!("{err:#}").contains(name));
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(fs::read(root.join(NATIVE)).unwrap(), b"original");
    }
}

#[test]
fn settings_in_the_windows_encoding_load_and_keep_an_exact_backup() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = root.join("ninjalooter.ini");
    let old = b"[default]\r\nlogdir = C:\\Jos\xe9\\EverQuest\r\nroll_message = {item} \x96 ROLL {target}\r\n";
    fs::write(&path, old).unwrap();
    let cfg = Config::open(root).unwrap();
    assert_eq!(cfg.options["logdir"], r"C:\José\EverQuest");
    assert_eq!(cfg.options["roll_message"], "{item} – ROLL {target}");
    cfg.change(root, [("min_bid_time".into(), "90".into())].into())
        .unwrap();
    assert_eq!(fs::read(root.join("ninjalooter.ini.bak")).unwrap(), old);
    let saved = Config::open(root).unwrap();
    assert_eq!(saved.number("min_bid_time"), 90);
    for key in ["logdir", "roll_message"] {
        assert_eq!(saved.options[key], cfg.options[key]);
    }
}

#[test]
fn valid_utf8_with_nul_is_not_an_ini_file() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("ninjalooter.ini"),
        b"[\0d\0e\0f\0a\0u\0l\0t\0]\0",
    )
    .unwrap();
    assert!(Config::open(dir.path()).is_err());
}

#[test]
fn an_external_change_of_encoding_still_blocks_an_ini_write() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("ninjalooter.ini");
    fs::write(&path, b"[default]\nlogdir=Jos\xe9\n").unwrap();
    let cfg = Config::open(dir.path()).unwrap();
    let edited = "[default]\nlogdir=José\n";
    fs::write(&path, edited).unwrap();
    assert!(cfg
        .change(dir.path(), [("min_bid_time".into(), "90".into())].into())
        .is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), edited);
}

#[test]
fn ambiguous_settings_are_rejected_before_replacing_files() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let path = root.join("ninjalooter.ini");
    let raw = "[default]\nexport_filename = first\nEXPORT_FILENAME = second\n";
    fs::write(&path, raw).unwrap();
    let cfg = Config::open(root).unwrap();
    for value in ["third", "test\nconfirm_exit = false", "bad\0value"] {
        assert!(cfg
            .change(root, [("export_filename".into(), value.into())].into())
            .is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        assert!(!root.join("ninjalooter.ini.bak").exists());
    }
}

#[test]
fn bad_historical_rolls_cannot_be_reopened_and_block_autosave() {
    let dir = tempdir().unwrap();
    let cfg = Config::open(dir.path()).unwrap();
    let mut e = Engine::new(Mode::Full, Settings::default());
    e.push_line(&format!(
        "{STAMP} You auction, '~[Copper Disc] ROLL 100 NOW!'"
    ));
    let now = ninjalooter_runtime::now();
    let old = e.raid.complete("Copper Disc", now).unwrap();
    old.entries.push(("Bill".into(), 101));
    let id = old.item.id.clone();
    assert!(apply(&mut e.raid, &cfg, now, Action::Reopen { id }).is_err());
    assert!(e.raid.active.is_empty());
    assert_eq!(e.raid.history.len(), 1);
    Save {
        raid: e.raid,
        ..Default::default()
    }
    .write(dir.path())
    .unwrap();
}

#[test]
fn announcement_data_is_literal_and_failed_commands_leave_auctions_intact() {
    let dir = tempdir().unwrap();
    let mut cfg = Config::open(dir.path()).unwrap();
    let mut e = Engine::new(Mode::Full, Settings::default());
    e.push_line(&format!(
        "{STAMP} Jim says out of character, 'Blade of Carnage'"
    ));
    let now = ninjalooter_runtime::now();
    let raid = &mut e.raid;
    let id = raid.pending[0].id.clone();
    let start = || Action::Start {
        id: id.clone(),
        random: true,
        minimum: None,
    };
    raid.pending[0].name = "{target} Stone".into();
    cfg.options
        .insert("roll_message".into(), "{item}".repeat(2000));
    assert!(apply(raid, &cfg, now, start()).is_err());
    assert!(raid.active.is_empty());
    assert_eq!(raid.pending[0].id, id);
    assert_eq!(raid.next_roll, 0);
    cfg.options
        .insert("roll_message".into(), "{item} {target}".into());
    let msg = apply(raid, &cfg, now, start()).unwrap().unwrap();
    assert!(msg.ends_with(&format!("{{target}} Stone {}", cfg.targets[0])));
    raid.active[0].entries.push(("Jim\nBob".into(), 0));
    cfg.options
        .insert("grats_message_roll".into(), "{player}".into());
    assert!(apply(raid, &cfg, now, Action::Complete { id }).is_err());
    assert_eq!(raid.active.len(), 1);
    assert!(raid.history.is_empty());
}
