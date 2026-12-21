use ninjalooter_runtime::{
    actions::Action,
    config::Config,
    export,
    session::Session,
    storage::{Save, NATIVE},
    tail::Tail,
};
use raid_core::{Engine, Mode, Settings};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use tempfile::tempdir;

fn append(path: &Path, data: &str) {
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .unwrap();
    file.write_all(data.as_bytes()).unwrap();
    file.sync_all().unwrap();
}

#[test]
fn live_reader_follows_offsets_and_not_line_text() {
    let root = tempdir().unwrap();
    let file = root.path().join("eqlog_bill_P1999Green.txt");
    append(&file, "old data\n");
    let mut tail = Tail::default();
    let mut read = || tail.poll(root.path(), true, true).unwrap();
    assert!(read().lines.is_empty());
    append(&file, "a partial");
    assert!(read().lines.is_empty());
    append(&file, " line\r\na partial line\r\n");
    assert_eq!(read().lines, ["a partial line", "a partial line"]);
    assert!(read().lines.is_empty());
    fs::write(&file, "rotated\n").unwrap();
    assert_eq!(read().lines, ["rotated"]);
    fs::write(&file, "replaced content\n").unwrap();
    assert_eq!(read().lines, ["replaced content"]);
    std::thread::sleep(std::time::Duration::from_millis(40));
    let next = root.path().join("eqlog_mary_P1999Green.txt");
    append(&next, "first after switch\n");
    let batch = read();
    assert!(batch.switched);
    assert_eq!(batch.lines, ["first after switch"]);
    assert!(read().lines.is_empty());
}

#[test]
fn migration_preserves_zero_and_old_player_records_and_never_writes_the_source() {
    let root = tempdir().unwrap();
    let path = root.path().join("state.json");
    let item = json!({"json_type":"ItemDrop","uuid":"drop1","name":"Copper Disc","reporter":"Jim","timestamp":"Sun Aug 16 22:46:32 2020"});
    let old = json!({
        "PLAYER_AFFILIATIONS":{"Jim":"Castle"},"HISTORICAL_AFFILIATIONS":{"Bill":"Kingdom"},
        "WHO_LOG":[{"log":{"Jim":"Castle"},"raidtick":true,"time":"2020-08-16T22:46:32","tick_name":"Sky"}],
        "HISTORICAL_AUCTIONS":{"drop1":{"json_type":"RandomAuction","number":1111,"rolls":{"Jim":0},"item":item,"start_time":"2020-08-16T22:46:33"}},
        "ACTIVE_AUCTIONS":{"drop2":{"json_type":"DKPAuction","bids":{"10.0":"Jim"},"item":{"uuid":"drop2","name":"Bottled Djinni","reporter":"Jim","timestamp":"Sun Aug 16 22:46:32 2020"},"start_time":"2020-08-16T22:46:32"}},
        "CREDITT_LOG":[{"time":"Sun Aug 16 22:46:32 2020","message":"creditt Jim","raw_message":"raw","user":"Jim","applied":true}],
        "TAB_SELECTION":4
    });
    fs::write(&path, old.to_string()).unwrap();
    let mut save = Save::load(root.path()).unwrap();
    assert_eq!(
        save.raid.ticks[0].players["Jim"].guild.as_deref(),
        Some("Castle")
    );
    assert_eq!(save.raid.active[0].highest(), [("Jim", 10)]);
    assert_eq!(save.raid.history[0].highest(), [("Jim", 0)]);
    assert_eq!(save.raid.history[0].end, Some(save.raid.history[0].start));
    assert!(save.raid.creditt[0].applied);
    save.write(root.path()).unwrap();
    save.raid.history.clear();
    save.write(root.path()).unwrap();
    assert!(Save::load(root.path()).unwrap().raid.history.is_empty());
    let backup = Save::read(&root.path().join("state-v2.previous.json")).unwrap();
    assert_eq!(backup.raid.history[0].highest(), [("Jim", 0)]);
    assert_eq!(backup.view["tab"], 4);
    assert_eq!(fs::read_to_string(path).unwrap(), old.to_string());
}

#[test]
fn corrupt_load_and_failed_import_leave_saves_untouched() {
    let root = tempdir().unwrap();
    let p = root.path().join(NATIVE);
    fs::write(&p, b"{invalid").unwrap();
    let mut s = Session::open(root.path().into()).unwrap();
    assert!(s.load_error.is_some());
    assert!(s.act(Action::ClearKills).is_err());
    s.changed();
    s.flush().unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"{invalid");
    let other = root.path().join("unknown.json");
    fs::write(&other, "{}").unwrap();
    assert!(s.load(&other).is_err());
    assert_eq!(fs::read(&p).unwrap(), b"{invalid");
}

#[test]
fn ini_roundtrip_keeps_unrelated_settings_and_resolves_alliances() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("ninjalooter.ini"),"[default]\n# portable\nalliances = A:One,Two;B:Two\nextra_alliances = B:Three;\n[custom]\nkey = 42\n").unwrap();
    let cfg = Config::open(dir.path()).unwrap();
    assert_eq!(cfg.alliances[0].guilds, ["One"]);
    assert_eq!(cfg.alliances[1].guilds, ["Two", "Three"]);
    cfg.change(
        dir.path(),
        [
            ("theme.mode".into(), "iceclad".into()),
            ("auto_swap_logfile".into(), "false".into()),
        ]
        .into(),
    )
    .unwrap();
    let raw = fs::read_to_string(dir.path().join("ninjalooter.ini")).unwrap();
    assert!(raw.contains("# portable") && raw.contains("key = 42"));
    let cfg = Config::open(dir.path()).unwrap();
    assert!(!cfg.enabled("auto_swap_logfile"));
    assert_eq!(cfg.options["theme.mode"], "iceclad");
}

fn fixture() -> Vec<String> {
    let v: Value = serde_json::from_str(include_str!(
        "../../../ninjalooter/tests/fixtures/raid_replay.json"
    ))
    .unwrap();
    serde_json::from_value(v["lines"].clone()).unwrap()
}
fn xml(bytes: &[u8], entry: &str) -> String {
    let mut book = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    book.by_name(entry).unwrap().read_to_string(&mut s).unwrap();
    s
}
#[test]
fn workbooks_carry_the_authoritative_award_and_respect_tick_direction() {
    let dir = tempdir().unwrap();
    let mut cfg = Config::open(dir.path()).unwrap();
    for k in ["restrict_export", "export_time_in_eastern"] {
        cfg.options.insert(k.into(), "false".into());
    }
    let mut engine = Engine::new(Mode::Full, Settings::default());
    for line in fixture() {
        engine.push_line(&line);
    }
    let r = &mut engine.raid;
    r.ticks[0].name = "LadyVox".into();
    let mut second = r.ticks[0].clone();
    second.name = "ladyvox".into();
    second.time = "2020-08-16T23:00:00".parse().unwrap();
    r.ticks.push(second);
    for (before, index) in [(true, 2), (false, 3)] {
        cfg.options
            .insert("tick_before_loot".into(), before.to_string());
        let bytes = export::eqdkp(r, &cfg).unwrap();
        let manifest = xml(&bytes, "xl/workbook.xml");
        assert!(manifest.contains("LadyVox") && manifest.contains("ladyvox 2"));
        let strings = xml(&bytes, "xl/sharedStrings.xml");
        let parts: Vec<_> = strings.split("<si>").skip(1).collect();
        let award = parts
            .iter()
            .position(|p| p.contains("LOOT:  Blade of Carnage Bill 15"))
            .unwrap();
        let sheet = |i| xml(&bytes, &format!("xl/worksheets/sheet{i}.xml"));
        assert!(sheet(index).contains(&format!("<v>{award}</v>")));
        assert!(!sheet(5 - index).contains(&format!("<v>{award}</v>")));
        assert!(!strings.contains("Jim 25"));
    }
    let legacy = export::excel(r, &cfg).unwrap();
    assert!(xml(&legacy, "xl/workbook.xml").contains("Completed Auctions"));
    r.ticks.clear();
    assert!(xml(&export::eqdkp(r, &cfg).unwrap(), "xl/workbook.xml").contains("Loot"));
}

#[test]
fn stale_bid_editor_rejected_and_zero_winner_roundtrips() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    let t = ninjalooter_runtime::now();
    s.process(
        &["[Sun Aug 16 22:46:32 2020] Jim says, 'Copper Disc'".into()],
        t,
    )
    .unwrap();
    let id = s.engine.raid.pending[0].id.clone();
    let start = s
        .act(Action::Start {
            id: id.clone(),
            random: true,
            minimum: None,
        })
        .unwrap()
        .unwrap();
    assert!(start.contains("ROLL 1111 NOW!"));
    s.process(&["[Sun Aug 16 22:46:33 2020] **A Magic Die is rolled by Jim.".into(),
        "[Sun Aug 16 22:46:33 2020] **It could have been any number from 0 to 1111, but this time it turned up a 0.".into()],t).unwrap();
    assert!(s
        .act(Action::Entries {
            id: id.clone(),
            previous: vec![],
            entries: vec![]
        })
        .is_err());
    assert_eq!(
        s.act(Action::Complete { id: id.clone() }).unwrap().unwrap(),
        "/AUC ~Gratss Jim on [Copper Disc] with 0 / 1111!"
    );
    s.flush().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    assert_eq!(s.engine.raid.history[0].highest(), [("Jim", 0)]);
    let book = export::eqdkp(&s.engine.raid, &s.config).unwrap();
    assert!(xml(&book, "xl/sharedStrings.xml").contains("LOOT:  Copper Disc Jim 0"));
    s.act(Action::Reopen { id: id.clone() }).unwrap();
    s.act(Action::UndoStart { id }).unwrap();
    assert_eq!(s.engine.raid.pending.len(), 1);
}

#[test]
fn imports_a_real_python_writer_snapshot() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ninjalooter/tests/fixtures/python_state.json");
    let s = Save::read(&source).unwrap();
    let r = s.raid;
    assert_eq!(r.history[0].highest(), [("Bill", 15)]);
    assert_eq!(r.ticks[0].players["Bill"].guild.as_deref(), Some("Kingdom"));
    assert_eq!(r.creditt[0].user, "Bill");
    assert_eq!(r.kills[0].name, "Eye of Veeshan");
    assert_eq!(s.view["tab"], 0);
}
#[test]
fn preview_is_read_only_and_import_respects_cancellation_and_live_changes() {
    use ninjalooter_runtime::replay::{run, Request};
    use std::sync::atomic::{AtomicBool, Ordering};
    let root = tempdir().unwrap();
    let mut s = Session::open(root.path().into()).unwrap();
    let path = root.path().join("eqlog_Fred_P1999Green.txt");
    append(&path, &fixture().join("\r\n"));
    let cancelled = AtomicBool::new(false);
    let req = |mode: &str| Request {
        path: path.clone(),
        start: None,
        end: None,
        mode: mode.into(),
    };
    let (preview, raid) = run(
        root.path(),
        req("scan"),
        s.config.settings.clone(),
        &cancelled,
        |_| {},
    )
    .unwrap();
    assert_eq!(preview.scan.raidtick_whos, 1);
    assert_eq!(preview.scan.gratss_count, 1);
    assert!(raid.is_none());
    let result = run(
        root.path(),
        req("full"),
        s.config.settings.clone(),
        &cancelled,
        |_| cancelled.store(true, Ordering::Relaxed),
    );
    assert!(result.is_err());
    cancelled.store(false, Ordering::Relaxed);
    let epoch = s.import_epoch;
    let (_, raid) = run(
        root.path(),
        req("full"),
        s.config.settings.clone(),
        &cancelled,
        |_| {},
    )
    .unwrap();
    let raid = raid.unwrap();
    assert!(s.engine.raid.ticks.is_empty());
    s.process(
        &["[Sun Aug 16 22:58:00 2020] Jim says, 'Copper Disc'".into()],
        ninjalooter_runtime::now(),
    )
    .unwrap();
    s.merge(raid.clone(), epoch).unwrap();
    assert_eq!(s.engine.raid.pending[0].name, "Copper Disc");
    assert_eq!(s.engine.raid.history[0].highest(), [("Bill", 15)]);
    s.clear().unwrap();
    assert!(s.merge(raid, epoch).is_err());
    assert!(s.engine.raid.ticks.is_empty());
}
#[test]
fn credit_is_applied_once_and_deleting_a_pin_resets_adjustments() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    let lines = fixture();
    s.process(&lines[..6], ninjalooter_runtime::now()).unwrap();
    let tick = s.engine.raid.ticks[0].id.clone();
    let id = s.engine.raid.creditt[0].id.clone();
    let credit = || Action::Credit {
        id: id.clone(),
        tick: tick.clone(),
        player: "Jim".into(),
        replace: "Bill".into(),
    };
    s.act(credit()).unwrap();
    assert!(s.act(credit()).is_err());
    s.view = json!({"pinned":tick,"adjust":{"Kingdom":5},"overview":tick});
    s.flush().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    assert!(s.engine.raid.creditt[0].applied);
    let roster = &s.engine.raid.ticks[0].players;
    assert!(roster.contains_key("Jim") && !roster.contains_key("Bill"));
    s.act(Action::DeleteTick { id: tick }).unwrap();
    assert_eq!(s.view["adjust"], json!({}));
    assert_eq!(s.view["pinned"], "");
}

#[test]
fn failed_import_write_is_transactional() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    let lines = fixture();
    s.process(&lines[..6], ninjalooter_runtime::now()).unwrap();
    let mut imported = raid_core::Raid::default();
    imported.ticks.push(s.engine.raid.ticks[0].clone());
    imported.ticks[0].id = "later".into();
    fs::create_dir(dir.path().join(NATIVE)).unwrap();
    assert!(s.merge(imported, s.import_epoch).is_err());
    assert_eq!(s.engine.raid.ticks.len(), 1);
    assert_eq!(s.import_epoch, 0);
}

#[test]
fn timers_are_one_shot_until_extended_and_tick_reminders_are_bounded() {
    use jiff::SignedDuration;
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    s.configure(
        [
            ("alerts.max_raidtick_reminders".into(), "2".into()),
            ("alerts.alt_reminder_dkp".into(), "20".into()),
        ]
        .into(),
    )
    .unwrap();
    let time = ninjalooter_runtime::now();
    let lines = fixture();
    s.process(&lines[..9], time).unwrap();
    let id = s.engine.raid.pending[0].id.clone();
    s.act(Action::Start {
        id: id.clone(),
        random: false,
        minimum: Some(10),
    })
    .unwrap();
    s.process(&lines[10..12], time).unwrap();
    let start = s.engine.raid.active[0].start;
    let at = |n| start.checked_add(SignedDuration::from_secs(n)).unwrap();
    s.alerts.clear();
    s.check_alerts(at(120));
    assert_eq!(s.alerts.len(), 1);
    assert_eq!(s.alerts[0].title, "Alt cap exceeded");
    s.check_alerts(at(121));
    s.check_alerts(at(122));
    assert_eq!(s.alerts.len(), 2);
    assert_eq!(s.alerts[1].kind, "auction_expiring");
    s.act(Action::Time { id, minutes: 1 }).unwrap();
    s.check_alerts(at(123));
    s.check_alerts(at(181));
    assert_eq!(s.alerts.len(), 3);
    for n in [3600, 3601, 4200, 4800] {
        s.check_alerts(at(n));
    }
    assert_eq!(
        s.alerts
            .iter()
            .filter(|a| a.kind == "raidtick_reminder")
            .count(),
        2
    );
}
#[test]
fn local_item_rules_custom_announcements_and_wiki_links() {
    let dir = tempdir().unwrap();
    fs::write(
        dir.path().join("item_data.json"),
        r#"{"Copper Disc":{"classes":["WAR","CLR"],"min_dkp":13}}"#,
    )
    .unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    s.configure(
        [
            ("primary_bid_channel".into(), "gu".into()),
            (
                "bid_message_new".into(),
                "{item}{classes} costs {min} DKP".into(),
            ),
            (
                "grats_message_bid".into(),
                "{item} to {player} for {number}".into(),
            ),
        ]
        .into(),
    )
    .unwrap();
    let time = ninjalooter_runtime::now();
    s.process(
        &["[Sun Aug 16 22:46:32 2020] Jim says, 'Copper Disc'".into()],
        time,
    )
    .unwrap();
    let id = s.engine.raid.pending[0].id.clone();
    assert_eq!(
        s.act(Action::Start {
            id: id.clone(),
            random: false,
            minimum: None
        })
        .unwrap()
        .unwrap(),
        "/GU ~Copper Disc (WAR, CLR) costs 13 DKP"
    );
    s.process(
        &["[Sun Aug 16 22:46:33 2020] Jim auctions, 'Copper Disc 12'".into()],
        time,
    )
    .unwrap();
    assert!(s.engine.raid.active[0].entries.is_empty());
    s.process(
        &["[Sun Aug 16 22:46:34 2020] Jim auctions, 'Copper Disc 14'".into()],
        time,
    )
    .unwrap();
    assert_eq!(
        s.act(Action::Complete { id }).unwrap().unwrap(),
        "/GU ~Copper Disc to Jim for 14"
    );
    assert_eq!(raid_core::wiki_path("Copper Disc"), Some("/Copper_Disc"));
    assert_eq!(
        raid_core::wiki_path("Spell: Aanya's Animation"),
        Some("/Aanya%27s_Animation")
    );
}

#[test]
fn bundled_rules_leave_the_default_price_configurable() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    s.configure([("min_dkp.default".into(), "17".into())].into())
        .unwrap();
    s.process(
        &["[Sun Aug 16 22:46:32 2020] Peter says, 'Ochre Tessera'".into()],
        ninjalooter_runtime::now(),
    )
    .unwrap();
    let id = s.engine.raid.pending[0].id.clone();
    let message = s
        .act(Action::Start {
            id,
            random: false,
            minimum: None,
        })
        .unwrap()
        .unwrap();
    assert!(message.contains("[Ochre Tessera] (BRD, CLR) - BID IN /AUC, MIN 17 DKP"));
}

#[test]
fn population_adjustment_follows_only_the_selected_roster() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    let lines = fixture();
    let time = ninjalooter_runtime::now();
    s.view = json!({"adjust":{"Kingdom":1}});
    s.process(&lines[..5], time).unwrap();
    assert_eq!(s.view["adjust"], json!({}));
    s.view = json!({"pinned":s.engine.raid.ticks[0].id,"adjust":{"Kingdom":4}});
    s.process(&lines[..5], time).unwrap();
    assert_eq!(s.view["adjust"], json!({"Kingdom":4}));
}
