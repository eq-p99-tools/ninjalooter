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
fn a_moved_or_trimmed_log_repeats_nothing() {
    let dir = tempdir().unwrap();
    let archive = dir.path().join("Logs/Archive");
    fs::create_dir_all(&archive).unwrap();
    let log = dir.path().join("Logs/eqlog_bill_green.txt");
    let line = |second, text: &str| format!("[Sun Aug 16 22:46:0{second} 2020] {text}\r\n");
    let killed = |second, name| line(second, &format!("{name} has been slain by Jim!"));
    let write = |text: String| {
        std::thread::sleep(std::time::Duration::from_millis(40));
        append(&log, &text);
    };
    let new_kills = |session: &mut Session| {
        session.step(true).unwrap();
        std::mem::take(&mut session.engine.raid.kills)
            .iter()
            .map(|kill| format!("{} in {}", kill.name, kill.effective_zone()))
            .collect::<Vec<_>>()
    };

    // More history than one read takes
    write(killed(0, "Sontalak").repeat(20_000) + &line(1, "You have entered Western Wastes."));
    let mut session = Session::open(dir.path().into()).unwrap();
    session
        .configure([("logdir".into(), "Logs".into())].into())
        .unwrap();

    // GINA moves the log into a subfolder, and EQ starts a new one.
    fs::rename(&log, archive.join("eqlog_bill_green_1.txt")).unwrap();
    assert!(new_kills(&mut session).is_empty());
    write(line(2, "You have entered Kael Drakkel.") + &killed(2, "Derakor the Vindicator"));
    assert_eq!(
        new_kills(&mut session),
        ["Derakor the Vindicator in Kael Drakkel"]
    );
    fs::rename(&log, archive.join("eqlog_bill_green_2.txt")).unwrap();
    assert!(new_kills(&mut session).is_empty());
    write(killed(2, "Statue of Rallos Zek") + &killed(3, "King Tormax"));
    assert_eq!(
        new_kills(&mut session),
        [
            "Statue of Rallos Zek in Kael Drakkel",
            "King Tormax in Kael Drakkel"
        ]
    );

    // Other tools remove the old lines from the log.
    let rest = killed(3, "King Tormax") + &killed(3, "Avatar of War");
    fs::write(&log, rest).unwrap();
    assert_eq!(new_kills(&mut session), ["Avatar of War in Kael Drakkel"]);
}

#[test]
fn a_new_character_receives_its_entire_backlog_even_before_the_other_logs_timestamp() {
    let root = tempdir().unwrap();
    let bill = root.path().join("eqlog_bill_green.txt");
    let jim = root.path().join("eqlog_jim_green.txt");
    let line = "[Sun Aug 16 22:46:09 2020] new log";
    let mut tail = Tail::default();
    append(&bill, "[Sun Aug 16 22:46:10 2020] previous log\n");
    tail.poll(root.path(), true, true).unwrap();
    fs::remove_file(&bill).unwrap();
    append(
        &jim,
        &format!("{line}\n{}\n", ("x".repeat(1023) + "\n").repeat(1024)),
    );
    let batch = tail.poll(root.path(), true, true).unwrap();
    assert_eq!(batch.lines.first().map(String::as_str), Some(line));
    assert!(!tail.poll(root.path(), true, true).unwrap().lines.is_empty());
}

#[test]
fn a_new_server_does_not_inherit_the_other_servers_zone_or_last_line() {
    let root = tempdir().unwrap();
    let logs = root.path().join("Logs");
    fs::create_dir(&logs).unwrap();
    let green = logs.join("eqlog_bill_green.txt");
    let blue = logs.join("eqlog_bill_blue.txt");
    append(&green, "");
    let mut session = Session::open(root.path().into()).unwrap();
    session
        .configure([("logdir".into(), "Logs".into())].into())
        .unwrap();
    append(
        &green,
        "[Sun Aug 16 22:46:10 2020] You have entered The Arena.\n",
    );
    session.step(true).unwrap();
    assert_eq!(session.engine.raid.zone.as_deref(), Some("The Arena"));
    fs::remove_file(green).unwrap();
    append(
        &blue,
        "[Sun Aug 16 22:46:09 2020] You have slain a spider!\n",
    );
    session.step(true).unwrap();
    assert_eq!(session.engine.raid.kills.len(), 1);
    assert_eq!(session.engine.raid.kills[0].zone, None);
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
fn migrate_ignored_pending_rolls_and_layout_then_reject_ambiguous_or_newer_saves() {
    let dir = tempdir().unwrap();
    let legacy = dir.path().join("state.json");
    let drop = |id: &str| {
        json!({
            "uuid":id, "name":"Copper Disc","reporter":"Jim",
            "timestamp":"Sun Aug 16 22:46:32 2020","min_dkp_override":13
        })
    };
    let old = json!({
        "PENDING_AUCTIONS":[drop("pending")],
        "IGNORED_AUCTIONS":[drop("ignored")],
        "ACTIVE_AUCTIONS":{"roll":{"json_type":"RandomAuction","number":1111,
            "rolls":{"Zoe":80,"Amy":80},"item":drop("roll"),"start_time":"2020-08-16T22:46:33"}},
        "TAB_SELECTION":7,"ACTIVE_SASH_POS":140,
        "RAID_OVERVIEW_GUILDS_ENABLED_CACHE":{"Castle":false},
        "KILL_TIMER_SECTIONS_EXPANDED_CACHE":{"Plane of Sky":true}
    });
    fs::write(&legacy, old.to_string()).unwrap();
    let mut session = Session::open(dir.path().into()).unwrap();
    session
        .act(Action::Restore {
            id: "ignored".into(),
        })
        .unwrap();
    session.flush().unwrap();
    let loaded = Save::load(dir.path()).unwrap();
    assert_eq!(loaded.raid.pending[1].id, "ignored");
    assert_eq!(loaded.raid.pending[1].minimum, Some(13));
    assert_eq!(loaded.raid.active[0].highest(), [("Zoe", 80), ("Amy", 80)]);
    assert_eq!(loaded.view["tab"], 7);
    assert_eq!(loaded.view["activeHeight"], 140);
    assert_eq!(loaded.view["guilds"]["Castle"], false);
    assert_eq!(loaded.view["expanded"]["Plane of Sky"], true);
    let mut invalid = old.clone();
    invalid["PENDING_AUCTIONS"][0] = drop("ignored");
    let bad = dir.path().join("bad.json");
    for data in [invalid, json!({"schema":3,"raid":loaded.raid,"view":{}})] {
        fs::write(&bad, data.to_string()).unwrap();
        assert!(session.load(&bad).is_err());
        assert_eq!(session.engine.raid.pending.len(), 2);
        assert_eq!(Save::load(dir.path()).unwrap().raid.pending.len(), 2);
    }
    assert_eq!(fs::read_to_string(legacy).unwrap(), old.to_string());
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
fn workbook_names_use_the_first_raid_tick_and_persist_custom_patterns() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("ninjalooter.ini"),
        "[default]\nexport_time_in_eastern = false\n",
    )
    .unwrap();
    let cfg = Config::open(root).unwrap();
    let now = "2026-12-25T01:02:03".parse().unwrap();
    let mut engine = Engine::new(Mode::Full, Settings::default());
    assert_eq!(
        export::workbook_filename(&engine.raid, &cfg, "eqdkp", now),
        "2026-12-25_Raid.xlsx"
    );
    for line in fixture() {
        engine.push_line(&line);
    }
    let raid = &mut engine.raid;
    let mut first = raid.ticks[0].clone();
    raid.ticks[0].raidtick = false;
    raid.ticks[0].name = "Unmarked".into();
    first.time = "2026-12-24T23:40:00".parse().unwrap();
    first.name = "Vulak".into();
    let mut later = first.clone();
    later.name = "Second".into();
    later.time = now;
    raid.ticks.extend([later, first]);
    for kind in ["eqdkp", "excel"] {
        assert_eq!(
            export::workbook_filename(raid, &cfg, kind, now),
            "2026-12-24_Vulak.xlsx"
        );
    }
    raid.ticks[2].name.clear();
    assert_eq!(
        export::workbook_filename(raid, &cfg, "excel", now),
        "2026-12-24_Raid.xlsx"
    );
    let set = |cfg: &Config, pattern: &str| {
        cfg.change(root, [("export_filename".into(), pattern.into())].into())
            .unwrap();
        Config::open(root).unwrap()
    };
    let cfg = set(&cfg, "DKP_{tick1name}_yyyy-mm-dd.XLSX");
    raid.ticks[2].name = "Sky".into();
    assert_eq!(
        export::workbook_filename(raid, &cfg, "excel", now),
        "DKP_Sky_2026-12-24.xlsx"
    );
    let cfg = set(&cfg, "");
    for kind in ["eqdkp", "excel"] {
        assert_eq!(
            export::workbook_filename(raid, &cfg, kind, now),
            format!("NinjaLooter-{kind}-20261225-010203.xlsx")
        );
    }
}

#[test]
fn unusual_tick_names_produce_writable_workbooks_inside_the_selected_folder() {
    let dir = tempdir().unwrap();
    let mut cfg = Config::open(dir.path()).unwrap();
    cfg.options
        .insert("export_filename".into(), "{tick1name}".into());
    cfg.options.insert("restrict_export".into(), "false".into());
    let mut engine = Engine::new(Mode::Full, Settings::default());
    for line in fixture() {
        engine.push_line(&line);
    }
    let raid = &mut engine.raid;
    let now = "2026-12-25T01:02:03".parse().unwrap();
    for (name, expected) in [
        ("../path\\Vulak:<>\"|?*\0", "-path-Vulak--------.xlsx"),
        ("cOn", "_cOn.xlsx"),
        ("NUL.txt", "_NUL.txt.xlsx"),
        ("LPT²", "_LPT².xlsx"),
        ("Sky. . ", "Sky.xlsx"),
        ("...", ""),
        (&"龍🐉".repeat(300), ""),
    ] {
        raid.ticks[0].name = name.into();
        for kind in ["eqdkp", "excel"] {
            let file = export::workbook_filename(raid, &cfg, kind, now);
            if !expected.is_empty() {
                assert_eq!(file, expected);
            } else if name == "..." {
                assert_eq!(file, format!("NinjaLooter-{kind}-20261225-010203.xlsx"));
            } else {
                assert!(file.starts_with("龍🐉"));
            }
            assert!(file.ends_with(".xlsx") && file.len() <= 166);
            let path = dir.path().join(&file);
            assert_eq!(path.parent(), Some(dir.path()));
            let bytes = if kind == "eqdkp" {
                export::eqdkp(raid, &cfg)
            } else {
                export::excel(raid, &cfg)
            }
            .unwrap();
            ninjalooter_runtime::storage::atomic(&path, &bytes).unwrap();
            let manifest = xml(&fs::read(path).unwrap(), "xl/workbook.xml");
            assert!(manifest.contains("<sheet ") && !manifest.contains('\0'));
            assert_eq!(raid.ticks[0].name, name);
        }
    }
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
fn tick_edits_copy_and_export_match_qt_order_and_names() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    s.configure(
        [
            ("restrict_export".into(), "false".into()),
            ("export_time_in_eastern".into(), "false".into()),
        ]
        .into(),
    )
    .unwrap();
    let stamp = "[Sun Aug 16 22:46:32 2020]";
    let lines = [
        "Players on EverQuest:",
        "[51 Warrior] Zoe (Elf) <Kingdom>",
        "[50 Wizard] Jim (Elf)",
        "[60 Magician] Amy (Elf) <Venerate>",
        "There are 3 players in Plane of Sky.",
    ]
    .map(|line| format!("{stamp} {line}"));
    s.process(&lines, ninjalooter_runtime::now()).unwrap();
    let id = s.engine.raid.ticks[0].id.clone();
    s.act(Action::Name {
        id: id.clone(),
        name: format!("Sky[1]*:?/\\{}", "x".repeat(30)),
    })
    .unwrap();
    assert_eq!(
        s.engine.raid.ticks[0].name,
        format!("Sky-1-----{}", "x".repeat(21))
    );
    s.act(Action::Name {
        id: id.clone(),
        name: "Sky 1".into(),
    })
    .unwrap();
    s.act(Action::Toggle { id: id.clone() }).unwrap();
    s.act(Action::AddPlayer {
        id: id.clone(),
        player: "bill".into(),
    })
    .unwrap();
    s.act(Action::RemovePlayer {
        id: id.clone(),
        player: "Jim".into(),
    })
    .unwrap();
    s.flush().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    // Sorted on capture, then appended in edit order, even across save/load.
    let text = s.act(Action::CopyTick { id }).unwrap().unwrap();
    assert_eq!(
        text,
        format!(
            "{stamp} [ANONYMOUS] Amy <Venerate> {{60 Magician}}\n\
         {stamp} [ANONYMOUS] Zoe <Kingdom> {{51 Warrior}}\n\
         {stamp} [ANONYMOUS] Bill <Good Guys>\n"
        )
    );
    let raid = &mut s.engine.raid;
    let mut second = raid.ticks[0].clone();
    second.name = "sky 1".into();
    raid.ticks.push(second);
    let book = export::eqdkp(raid, &s.config).unwrap();
    let sheets = xml(&book, "xl/workbook.xml");
    assert!(sheets.contains("Sky 1") && sheets.contains("sky 2"));
    let excel = export::excel(raid, &s.config).unwrap();
    assert!(xml(&excel, "xl/workbook.xml").contains("2020.08.16 10.46.32 PM (1)"));
}

#[test]
fn bid_actions_keep_qt_clipboard_text_and_edit_history_after_restart() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    let now = ninjalooter_runtime::now();
    s.process(
        &["[Sun Aug 16 22:46:32 2020] Jim says, 'Copper Disc'".into()],
        now,
    )
    .unwrap();
    let id = s.engine.raid.pending[0].id.clone();
    s.act(Action::Ignore { id: id.clone() }).unwrap();
    assert!(s.engine.raid.pending.is_empty());
    s.act(Action::Restore { id: id.clone() }).unwrap();
    let start = s
        .act(Action::Start {
            id: id.clone(),
            random: false,
            minimum: Some(10),
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        start,
        "/AUC ~[Copper Disc] (DRU, SHD) - BID IN /AUC, MIN 10 DKP. \
         You MUST include the item name in your bid! Closing in 2m31s. "
    );
    let lines = [
        ("Zoe", 9),
        ("Bill", 10),
        ("Amy", 10),
        ("Bill", 15),
        ("Zoe", 24),
    ]
    .map(|(player, amount)| {
        format!("[Sun Aug 16 22:46:33 2020] {player} auctions, 'Copper Disc {amount}'")
    });
    s.process(&lines, now).unwrap();
    let entries = vec![("Bill".into(), 10), ("Bill".into(), 15), ("Zoe".into(), 24)];
    assert_eq!(s.engine.raid.active[0].entries, entries);
    s.act(Action::Time {
        id: id.clone(),
        minutes: -3,
    })
    .unwrap();
    let copy = || Action::Copy { id: id.clone() };
    assert_eq!(s.act(copy()).unwrap().unwrap(),
        "/AUC ~[Copper Disc] (DRU, SHD) - BID IN /AUC. You MUST include the item name in your bid! \
         Currently: `Zoe` with 24 DKP - Closing in a few moments! "
    );
    assert_eq!(
        s.act(Action::Complete { id: id.clone() }).unwrap().unwrap(),
        "/AUC ~Gratss Zoe on [Copper Disc] (24 DKP)!"
    );
    let corrected = entries[..2].to_vec();
    s.act(Action::Entries {
        id: id.clone(),
        previous: entries,
        entries: corrected.clone(),
    })
    .unwrap();
    s.flush().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    assert_eq!(
        s.act(copy()).unwrap().unwrap(),
        "/AUC ~Gratss Bill on [Copper Disc] (15 DKP)!"
    );
    s.act(Action::Reopen { id: id.clone() }).unwrap();
    assert_eq!(s.engine.raid.active[0].entries, corrected);
    s.act(Action::UndoStart { id: id.clone() }).unwrap();
    assert_eq!(
        s.act(Action::Start {
            id: id.clone(),
            random: true,
            minimum: None
        })
        .unwrap()
        .unwrap(),
        "/AUC ~[Copper Disc] (DRU, SHD) ROLL 1111 NOW!"
    );
    s.act(Action::Entries {
        id: id.clone(),
        previous: vec![],
        entries: vec![("Bill".into(), 10), ("Amy".into(), 10), ("Bob".into(), 10)],
    })
    .unwrap();
    assert_eq!(
        s.act(Action::Complete { id: id.clone() }).unwrap().unwrap(),
        "/AUC ~Gratss Bill, Amy, Bob on [Copper Disc] with 10 / 1111!"
    );
    s.act(Action::Entries {
        id: id.clone(),
        previous: s.engine.raid.history[0].entries.clone(),
        entries: vec![],
    })
    .unwrap();
    assert_eq!(
        s.act(copy()).unwrap().unwrap(),
        "/AUC ~Gratss ROT on [Copper Disc] with 0 / 1111!"
    );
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
        source: None,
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
    let req = |mode: &str| Request {
        source: Some(preview.source.clone()),
        ..req(mode)
    };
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
    // Legacy bid caps must not generate alerts when the auction reaches 25 DKP.
    fs::write(
        dir.path().join("ninjalooter.ini"),
        "[alerts]\nalt_reminder_dkp = 10\nsecond_main_reminder_dkp = 20\n",
    )
    .unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    assert!(!s.config.options.contains_key("alerts.alt_reminder_dkp"));
    assert!(!s
        .config
        .options
        .contains_key("alerts.second_main_reminder_dkp"));
    s.configure(
        [
            ("alerts.max_raidtick_reminders".into(), "2".into()),
            ("default_alliance".into(), "Kingdom".into()),
        ]
        .into(),
    )
    .unwrap();
    let time = ninjalooter_runtime::now();
    let lines = fixture();
    s.process(&lines[..9], time).unwrap();
    assert_eq!(s.alerts[0].title, "New Drops Detected");
    assert_eq!(s.alerts[0].message, "\u{a0}• Blade of Carnage");
    assert_eq!(s.alerts[1].title, "RaidTick Recorded");
    assert_eq!(
        s.alerts[1].message,
        "Recorded a new RaidTick with 1 player(s), 1 of which are in your alliance."
    );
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
    assert!(s.alerts.is_empty());
    s.check_alerts(at(121));
    s.check_alerts(at(122));
    assert_eq!(s.alerts.len(), 1);
    assert_eq!(s.alerts[0].kind, "auction_expiring");
    assert_eq!(
        s.alerts[0].message,
        "The auction for 'Blade of Carnage' is ending soon!"
    );
    s.act(Action::Time { id, minutes: 1 }).unwrap();
    s.check_alerts(at(123));
    s.check_alerts(at(181));
    assert_eq!(s.alerts.len(), 2);
    assert_eq!(s.alerts[1].kind, "auction_expiring");
    s.alerts.clear();
    for n in [3600, 3601, 4200, 4800] {
        s.check_alerts(at(n));
    }
    assert_eq!(s.alerts[0].title, "RaidTick Reminder #1");
    assert!(s.alerts[0].message.contains("1 reminder left"));
    assert_eq!(s.alerts[1].title, "RaidTick Reminder #2");
    assert!(!s.alerts[1].message.contains("Next reminder"));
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

#[test]
fn title_follows_the_monitored_log_and_recovers_after_directory_loss() {
    let dir = tempdir().unwrap();
    let logs = dir.path().join("Logs");
    fs::create_dir(&logs).unwrap();
    fs::write(
        dir.path().join("ninjalooter.ini"),
        "[default]\nlogdir = Logs\n",
    )
    .unwrap();
    let mut session = Session::open(dir.path().into()).unwrap();
    session.step(true).unwrap();
    assert_eq!(session.monitor_label(), "None");
    session.step(true).unwrap();
    assert_eq!(session.alerts.len(), 1);
    assert_eq!(session.alerts[0].title, "Not monitoring any logs");
    append(&logs.join("eqlog_bill_P1999Green.txt"), "line\n");
    session.step(true).unwrap();
    assert_eq!(session.monitor_label(), "Bill");
    session.step(true).unwrap();
    assert_eq!(session.alerts.len(), 2);
    assert_eq!(session.alerts[1].title, "Now monitoring logs for Bill");
    assert!(session.alerts[1]
        .message
        .ends_with("eqlog_bill_P1999Green.txt"));
    assert!(session.alerts[1].kind.is_empty());
    fs::rename(&logs, dir.path().join("previous")).unwrap();
    session.step(true).unwrap();
    assert_eq!(session.monitor_label(), "RESTARTING...");
    fs::create_dir(&logs).unwrap();
    append(&logs.join("eqlog_mary_P1999Blue.txt"), "line\n");
    session.step(true).unwrap();
    assert_eq!(session.monitor_label(), "Mary");
    assert_eq!(
        session.alerts.last().unwrap().title,
        "Now monitoring logs for Mary"
    );
}

#[test]
fn obsolete_picker_preference_is_ignored_and_preserved_for_legacy_clients() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("ninjalooter.ini");
    fs::write(&path, "[theme]\nnative_file_dialogs = false\n").unwrap();
    let cfg = Config::open(dir.path()).unwrap();
    assert!(!cfg.options.contains_key("theme.native_file_dialogs"));
    assert!(cfg
        .change(
            dir.path(),
            [("theme.native_file_dialogs".into(), "true".into())].into()
        )
        .is_err());
    cfg.change(dir.path(), [("theme.mode".into(), "dark".into())].into())
        .unwrap();
    assert!(fs::read_to_string(path)
        .unwrap()
        .contains("native_file_dialogs = false"));
}

#[test]
fn changing_log_directory_attaches_before_the_next_poll() {
    let dir = tempdir().unwrap();
    for name in ["one", "two", "empty"] {
        fs::create_dir(dir.path().join(name)).unwrap();
    }
    let old = dir.path().join("one/eqlog_bill_P1999Green.txt");
    let new = dir.path().join("two/eqlog_mary_P1999Blue.txt");
    let kill = "[Sun Aug 16 22:48:01 2020] Eye of Veeshan has been slain by Bill!\n";
    append(&old, "old\n");
    append(&new, kill);
    let mut session = Session::open(dir.path().into()).unwrap();
    let change = |s: &mut Session, name: &str| {
        s.configure([("logdir".into(), name.into())].into())
            .unwrap()
    };
    change(&mut session, "one");
    assert_eq!(session.monitor_label(), "Bill");
    change(&mut session, "empty");
    assert!(session.engine.settings.operator.is_empty());
    assert!(session.snapshot()["monitor_error"]
        .as_str()
        .unwrap()
        .contains("No EQ logs"));
    change(&mut session, "two");
    assert_eq!(session.monitor_label(), "Mary");
    assert_eq!(session.snapshot()["monitor_error"], "");
    assert!(session.engine.raid.kills.is_empty());
    append(&old, kill);
    append(&new, &kill.replace("Eye of Veeshan", "Lord Nagafen"));
    session.step(false).unwrap();
    assert_eq!(session.engine.raid.kills.len(), 1);
    assert_eq!(session.engine.raid.kills[0].name, "Lord Nagafen");
}

fn who_at(time: &str, guild: &str) -> raid_core::Raid {
    let mut e = Engine::new(Mode::Attendance, Settings::default());
    for line in [
        "Players on EverQuest:",
        &format!("[50 Warrior] Bill (Dark Elf) <{guild}>"),
        "There are 1 player in Plane of Sky.",
    ] {
        e.push_line(&format!("[Sun Aug 16 {time} 2020] {line}"));
    }
    e.raid
}

#[test]
fn replay_uses_the_award_kind_even_after_an_unlogged_undo() {
    let dkp = concat!(
        "- BID IN /AUC, MIN 10 DKP. You MUST include the item name in your bid! ",
        "Closing in 5 minutes."
    );
    for (open, second, award, cost, target) in [
        (dkp, "ROLL 1111 NOW!", "with 936 / 1111!", 0, Some(1111)),
        (
            "ROLL 1111 NOW!",
            "ROLL 2222 NOW!",
            "with 0 / 2222!",
            0,
            Some(2222),
        ),
        ("ROLL 1111 NOW!", "", "(15 DKP)!", 15, None),
        (dkp, "", "with 88 / 555!", 0, Some(555)),
    ] {
        let mut e = Engine::new(Mode::Full, Settings::default());
        for line in [open, second].into_iter().filter(|s| !s.is_empty()) {
            e.push_line(&format!(
                "[Sun Aug 16 22:46:32 2020] You auction, '~[Blade of Carnage] {line}'"
            ));
        }
        if !second.is_empty() {
            assert_eq!(
                e.raid.active[0].kind,
                raid_core::AuctionKind::Random {
                    target: target.unwrap()
                }
            );
        }
        e.push_line(&format!(
            "[Sun Aug 16 22:48:32 2020] You auction, '~Gratss Mary on [Blade of Carnage] {award}'"
        ));
        assert_eq!(e.raid.history.len(), 1);
        assert!(e.raid.active.is_empty());
        let tmp = tempdir().unwrap();
        let bytes = export::eqdkp(&e.raid, &Config::open(tmp.path()).unwrap()).unwrap();
        let text = xml(&bytes, "xl/sharedStrings.xml");
        assert!(
            text.contains(&format!("LOOT:  Blade of Carnage Mary {cost}'")),
            "{text}"
        );
    }
}

#[test]
fn replay_merges_player_observations_by_time_and_publishes_the_saved_view() {
    for reverse in [false, true] {
        let tmp = tempdir().unwrap();
        let mut s = Session::open(tmp.path().into()).unwrap();
        s.configure(
            [
                ("restrict_bids".into(), "true".into()),
                ("default_alliance".into(), "Kingdom".into()),
            ]
            .into(),
        )
        .unwrap();
        let mut raids = [who_at("22:41:00", "Castle"), who_at("22:49:00", "Kingdom")];
        if reverse {
            raids.reverse();
        }
        for r in raids {
            s.merge(r, s.import_epoch).unwrap();
        }
        assert_eq!(
            s.engine.raid.players["Bill"].guild.as_deref(),
            Some("Kingdom")
        );
        s.engine
            .push_line("[Sun Aug 16 22:51:00 2020] Peter says, 'Blade of Carnage'");
        s.engine
            .raid
            .start(
                0,
                raid_core::AuctionKind::Dkp { minimum: 1 },
                ninjalooter_runtime::now(),
                "Kingdom".into(),
            )
            .unwrap();
        s.engine
            .push_line("[Sun Aug 16 22:52:00 2020] Bill auctions, 'Blade of Carnage 15'");
        assert_eq!(s.engine.raid.active[0].highest(), [("Bill", 15)]);
        s.view = json!({"adjust":{"Kingdom":4}});
        s.merge(who_at("22:56:00", "Kingdom"), s.import_epoch)
            .unwrap();
        assert_eq!(s.view["adjust"], json!({}));
        s.changed();
        s.flush().unwrap();
        assert_eq!(Save::load(tmp.path()).unwrap().view, s.view);
        s.view = json!({"pinned":s.engine.raid.ticks[0].id,"adjust":{"Kingdom":1}});
        s.merge(who_at("22:57:00", "Castle"), s.import_epoch)
            .unwrap();
        assert_eq!(s.view["adjust"]["Kingdom"], 1);
    }
}

#[test]
fn clear_preserves_cached_players_and_unexpired_timers_across_restart() {
    let tmp = tempdir().unwrap();
    let mut s = Session::open(tmp.path().into()).unwrap();
    s.configure([("default_alliance".into(), "Kingdom".into())].into())
        .unwrap();
    s.engine.raid = who_at("22:41:00", "Kingdom");
    s.engine.raid.kills.push(raid_core::Kill::new(
        ninjalooter_runtime::now(),
        "Eye of Veeshan".into(),
        None,
    ));
    s.clear().unwrap();
    let mut s = Session::open(tmp.path().into()).unwrap();
    assert_eq!(s.engine.raid.kills.len(), 1);
    assert!(s.engine.raid.ticks.is_empty() && s.engine.raid.last_who.is_empty());
    for line in [
        "Players on EverQuest:",
        "[ANONYMOUS] Bill",
        "There are 1 player in Plane of Sky.",
    ] {
        s.engine
            .push_line(&format!("[Sun Aug 16 22:55:00 2020] {line}"));
    }
    assert_eq!(
        export::tick_lines(&s.engine.raid.ticks[0], &s.config).len(),
        1
    );
}

#[test]
fn recovery_never_rotates_rejected_input_into_previous() {
    let tmp = tempdir().unwrap();
    let prev = tmp.path().join("state-v2.previous.json");
    let mut save = Save {
        raid: who_at("22:41:00", "Kingdom"),
        ..Save::default()
    };
    fs::write(&prev, serde_json::to_vec(&save).unwrap()).unwrap();
    save.raid.ticks.push(save.raid.ticks[0].clone());
    fs::write(tmp.path().join(NATIVE), serde_json::to_vec(&save).unwrap()).unwrap();
    let mut s = Session::open(tmp.path().into()).unwrap();
    assert!(s.load_error.is_some());
    s.load(&prev).unwrap();
    assert!(Save::read(&prev).is_ok());
    s.view = json!({"tab":2});
    s.changed();
    s.flush().unwrap();
    assert!(Save::read(&prev).is_ok() && Save::load(tmp.path()).is_ok());
}

#[test]
fn damaged_layout_does_not_hide_a_valid_raid() {
    let tmp = tempdir().unwrap();
    for v in [
        json!("bad"),
        json!([1, 2]),
        json!([1, -1, 3]),
        json!([0, 0, 0]),
        json!({}),
    ] {
        let save = Save {
            raid: who_at("22:41:00", "Kingdom"),
            view: json!({"biddingSplit":v,"attendanceSplit":[4,2,1],"guilds":"oops","adjust":{"Castle":"bad"},"tab":2}),
            ..Save::default()
        };
        save.write(tmp.path()).unwrap();
        let read = Save::load(tmp.path()).unwrap();
        assert!(read.view.get("biddingSplit").is_none());
        assert_eq!(read.view["attendanceSplit"], json!([4, 2, 1]));
        assert!(read.view.get("guilds").is_none() && read.view.get("adjust").is_none());
        assert_eq!(read.raid.ticks.len(), 1);
    }
}

#[test]
fn import_accepts_append_only_growth_and_rejects_changed_prefixes() {
    use ninjalooter_runtime::replay::{run, Request};
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("eqlog_bill_P1999Green.txt");
    let line = "[Sun Aug 16 22:48:00 2020] Bill -> Mary: creditt Bill\n";
    append(&path, line);
    let request = |mode: &str, source| {
        run(
            tmp.path(),
            Request {
                path: path.clone(),
                mode: mode.into(),
                start: None,
                end: None,
                source,
            },
            Settings::default(),
            &false.into(),
            |_| {},
        )
    };
    let source = request("scan", None).unwrap().0.source;
    assert!(request("full", None).is_err());
    append(&path, line);
    let (_, raid) = request("attendance", Some(source.clone())).unwrap();
    assert_eq!(raid.unwrap().creditt.len(), 1);
    fs::write(&path, line.replace("Bill", "Fred")).unwrap();
    assert!(request("full", Some(source.clone())).is_err());
    fs::write(&path, "short").unwrap();
    assert!(request("attendance", Some(source)).is_err());
}

#[test]
fn switching_drains_backlog_and_restores_each_partial_line() {
    let tmp = tempdir().unwrap();
    let a = tmp.path().join("eqlog_bill_green.txt");
    let b = tmp.path().join("eqlog_mary_green.txt");
    append(&b, "historical\n");
    std::thread::sleep(std::time::Duration::from_millis(40));
    append(&a, "old\n");
    let mut t = Tail::default();
    assert!(t.poll(tmp.path(), true, true).unwrap().lines.is_empty());
    append(&a, &("x".repeat(1023) + "\n").repeat(1024));
    append(&a, "last bid\nsplit");
    std::thread::sleep(std::time::Duration::from_millis(40));
    append(&b, "new character\n");
    assert_eq!(t.poll(tmp.path(), true, true).unwrap().lines.len(), 1024);
    assert_eq!(t.poll(tmp.path(), true, false).unwrap().lines, ["last bid"]);
    assert_eq!(t.current.as_ref().unwrap().character, "Bill");
    assert_eq!(
        t.poll(tmp.path(), true, false).unwrap().lines,
        ["new character"]
    );
    assert_eq!(t.current.as_ref().unwrap().character, "Mary");
    std::thread::sleep(std::time::Duration::from_millis(40));
    append(&a, " line\n");
    assert_eq!(
        t.poll(tmp.path(), true, true).unwrap().lines,
        ["split line"]
    );
    assert!(t.poll(tmp.path(), true, true).unwrap().lines.is_empty());
}

#[test]
fn stale_background_reads_and_writes_cannot_revert_current_state() {
    let tmp = tempdir().unwrap();
    for (folder, name) in [("a", "bill"), ("b", "mary")] {
        let dir = tmp.path().join(folder);
        fs::create_dir(&dir).unwrap();
        append(&dir.join(format!("eqlog_{name}_green.txt")), "old\n");
    }
    let mut s = Session::open(tmp.path().into()).unwrap();
    s.configure([("logdir".into(), "a".into())].into()).unwrap();
    let read = s.begin_read(true).unwrap();
    append(
        &tmp.path().join("a/eqlog_bill_green.txt"),
        "[Sun Aug 16 22:48:00 2020] Bill -> Mary: creditt Bill\n",
    );
    let delayed = s
        .configuration()
        .prepare([("logdir".into(), "other".into())].into())
        .unwrap();
    s.configure([("logdir".into(), "b".into())].into()).unwrap();
    assert!(s.commit(delayed).is_err());
    s.apply_read(read.run(true)).unwrap();
    assert_eq!(s.monitor_label(), "Mary");
    assert!(s.engine.raid.creditt.is_empty());
    s.changed();
    let old = s.revision;
    s.view = json!({"tab":2});
    s.changed();
    s.saved_revision(old);
    s.flush().unwrap();
    assert_eq!(Save::load(tmp.path()).unwrap().view["tab"], 2);
}

#[test]
fn legacy_sheet_settings_are_ignored_and_local_item_rules_still_apply() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let ini = root.join("ninjalooter.ini");
    fs::write(
        &ini,
        "[min_dkp]\ndefault = 21\nsheet_url = invalid id\nsheet_name_column = Name\n",
    )
    .unwrap();
    let path = root.join("item_data.json");
    fs::write(&path, r#"{"Copper Disc":{"min_dkp":13}}"#).unwrap();
    let mut s = Session::open(root.into()).unwrap();
    assert!(!s
        .config
        .options
        .keys()
        .any(|key| key.starts_with("min_dkp.sheet_")));
    s.configure([("min_dkp.default".into(), "33".into())].into())
        .unwrap();
    assert_eq!(s.engine.settings.minimum_dkp, 33);
    assert_eq!(s.engine.settings.items["copper disc"].min_dkp, Some(13));
    assert!(fs::read_to_string(ini)
        .unwrap()
        .contains("sheet_url = invalid id"));
    assert_eq!(Config::open(root).unwrap().settings.minimum_dkp, 33);
}

#[test]
fn replay_cannot_replace_newer_live_details_with_older_or_anonymous_data() {
    let tmp = tempdir().unwrap();
    let mut s = Session::open(tmp.path().into()).unwrap();
    let old = who_at("22:40:00", "Castle");
    let epoch = s.import_epoch;
    let lines = [
        "Players on EverQuest:",
        "[55 Warrior] Bill (Dark Elf) <Kingdom>",
        "There are 1 player in Plane of Sky.",
    ]
    .map(|l| format!("[Sun Aug 16 22:50:00 2020] {l}"));
    s.process(&lines, ninjalooter_runtime::now()).unwrap();
    s.merge(old, epoch).unwrap();
    let mut anon = Engine::new(Mode::Attendance, Settings::default());
    for msg in [
        "Players on EverQuest:",
        "[ANONYMOUS] Bill",
        "There are 1 player in Plane of Sky.",
    ] {
        anon.push_line(&format!("[Sun Aug 16 22:51:00 2020] {msg}"));
    }
    s.merge(anon.raid, s.import_epoch).unwrap();
    let reopened = Session::open(tmp.path().into()).unwrap();
    let p = &reopened.engine.raid.players["Bill"];
    assert_eq!(p.guild.as_deref(), Some("Kingdom"));
    assert_eq!(p.level, 55);
}

#[test]
fn switching_characters_attributes_the_final_drop_to_the_outgoing_character() {
    let tmp = tempdir().unwrap();
    let logs = tmp.path().join("logs");
    fs::create_dir(&logs).unwrap();
    let a = logs.join("eqlog_bill_green.txt");
    let b = logs.join("eqlog_mary_green.txt");
    append(&a, "old\n");
    let mut s = Session::open(tmp.path().into()).unwrap();
    s.configure([("logdir".into(), "logs".into())].into())
        .unwrap();
    append(
        &a,
        "[Sun Aug 16 22:51:00 2020] You say, 'Blade of Carnage'\n",
    );
    std::thread::sleep(std::time::Duration::from_millis(60));
    append(&b, "[Sun Aug 16 22:51:01 2020] You say, 'Copper Disc'\n");
    s.step(true).unwrap();
    s.step(false).unwrap();
    let drops = &s.engine.raid.pending;
    assert_eq!(drops.len(), 2);
    assert_eq!(drops[0].reporter, "Bill");
    assert_eq!(drops[1].reporter, "Mary");
}
