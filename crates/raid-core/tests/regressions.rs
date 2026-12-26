use raid_core::{AuctionKind, Engine, Mode, Population, Settings};

fn engine(mode: Mode) -> Engine {
    Engine::new(mode, Settings::default())
}

fn feed(e: &mut Engine, body: &str) {
    e.push_line(&format!("[Sun Aug 16 22:46:32 2020] {body}"));
}

fn who(e: &mut Engine) {
    feed(e, "Players on EverQuest:");
    feed(e, "[50 Warrior] Bill (Dark Elf) <Kingdom> LFG");
    feed(e, "<LINKDEAD>[60 Arch Mage] Jim (Gnome) <Venerate>");
    feed(e, "There are 2 players in Plane of Sky.");
}

#[test]
fn three_linked_drops_stay_separate_and_keep_their_order_through_completion() {
    let mut e = engine(Mode::Live);
    feed(
        &mut e,
        "Jim says, 'Bottled Djinni Bloodstained Hilt Crown of Elemental Mastery'",
    );
    let names = [
        "Bottled Djinni",
        "Bloodstained Hilt",
        "Crown of Elemental Mastery",
    ];
    for name in names {
        let t = e.raid.pending[0].time;
        let a = e
            .raid
            .start(0, AuctionKind::Dkp { minimum: 1 }, t, String::new())
            .unwrap();
        assert_eq!(a.item.name, name);
    }
    feed(&mut e, "Jim auctions, 'Crown of Elemental Mastery 25'");
    assert_eq!(e.raid.active.len(), 3);
    assert_eq!(e.raid.active[2].highest(), [("Jim", 25)]);
    let end = e.raid.active[0].start;
    e.raid.complete(names[1], end).unwrap();
    assert_eq!(e.raid.active[0].item.name, names[0]);
    assert_eq!(e.raid.active[1].item.name, names[2]);
    assert_eq!(e.raid.history[0].end, Some(end));
}

#[test]
fn page_number_is_part_of_the_item_and_never_a_bid() {
    let mut e = engine(Mode::Live);
    feed(
        &mut e,
        "Jim says out of character, 'Nilitim's Grimoire Pg. 400, Vermiculated Bracelet'",
    );
    assert_eq!(e.raid.pending.len(), 2);
    assert_eq!(e.raid.pending[0].name, "Nilitim's Grimoire Pg. 400");
    let time = e.raid.pending[0].time;
    e.raid
        .start(0, AuctionKind::Dkp { minimum: 10 }, time, String::new())
        .unwrap();
    for bid in ["", " 9", " 10", " 10", " 15", " 14"] {
        feed(
            &mut e,
            &format!("Jim auctions, 'Nilitim's Grimoire Pg. 400{bid}'"),
        );
    }
    assert_eq!(
        e.raid.active[0].entries,
        [("Jim".into(), 10), ("Jim".into(), 15)]
    );
}

#[test]
fn restrictions_survive_a_new_who_and_allow_proxy_bids() {
    let mut e = engine(Mode::Live);
    e.settings.restrict_bids = true;
    e.settings
        .guild_alliances
        .insert("Kingdom".into(), "K".into());
    who(&mut e);
    feed(&mut e, "Players on EverQuest:");
    feed(&mut e, "Jim says, 'Copper Disc'");
    assert!(e.raid.pending.is_empty());
    feed(&mut e, "Bill says, 'Copper Disc'");
    let time = e.raid.pending[0].time;
    e.raid
        .start(0, AuctionKind::Dkp { minimum: 1 }, time, "K".into())
        .unwrap();
    feed(&mut e, "Jim auctions, 'Copper Disc 20'");
    feed(&mut e, "Bill auctions, 'Copper Disc 15 for JIM'");
    assert_eq!(e.raid.active[0].highest(), [("Jim", 15)]);
}

#[test]
fn live_channels_and_drop_cooldown_use_log_time_across_midnight() {
    let mut e = engine(Mode::Live);
    feed(&mut e, "Bill auctions, 'Copper Disc'");
    assert!(e.raid.pending.is_empty());
    for time in [
        "Sun Aug 16 23:59:30",
        "Mon Aug 17 00:00:29",
        "Mon Aug 17 00:00:30",
    ] {
        e.push_line(&format!("[{time} 2020] Jim says, 'Copper Disc'"));
    }
    assert_eq!(e.raid.pending.len(), 2);
    assert_eq!(
        e.raid.pending[1]
            .time
            .duration_since(e.raid.pending[0].time)
            .as_secs(),
        60
    );
    e.settings.nodrop_only = true;
    feed(&mut e, "Jim says, 'Ochre Tessera'");
    assert_eq!(e.raid.ignored[0].name, "Ochre Tessera");
}

#[test]
fn new_who_keeps_prior_snapshots_and_normalizes_titles() {
    let mut e = engine(Mode::Attendance);
    e.push_line("[Sun Aug 16 22:46:28 2020] Bill tells the guild, 'raid tick'");
    who(&mut e);
    feed(&mut e, "Players in EverQuest:");
    feed(&mut e, "AFK [ANONYMOUS] Jim (Gnome) <Castle>");
    feed(&mut e, "There is 1 player in EverQuest.");
    let ticks = &e.raid.ticks;
    assert!(!ticks[0].raidtick);
    assert_eq!(ticks[0].players["Jim"].guild.as_deref(), Some("Venerate"));
    assert_eq!(ticks[1].players["Jim"].class, "Magician");
    assert_eq!(ticks[1].players["Jim"].guild.as_deref(), Some("Castle"));
    assert_eq!(e.raid.zone.as_deref(), Some("Plane of Sky"));
    assert!(ticks[1].zone.is_none());
}

#[test]
fn who_accepts_a_class_after_the_title_and_any_status_before_the_brackets() {
    let mut e = engine(Mode::Attendance);
    feed(&mut e, "Players on EverQuest:");
    for line in [
        "[60 Arch Mage (Magician)] Amy (Iksar) <Castle>",
        "* GM * [60 Grandmaster] Bob (Iksar) <Castle>",
        "AFK <LINKDEAD>[60 Arch Mage] Cat (Gnome) <Venerate>",
        "* GM * AFK [60 Arch Mage (Magician)] Dan (Gnome) <Castle> LFG",
        "<LINKDEAD>* GM *[ANONYMOUS] Eve",
    ] {
        feed(&mut e, line);
    }
    feed(&mut e, "There are 5 players in EverQuest.");
    let players: Vec<_> = e.raid.ticks[0]
        .players
        .iter()
        .map(|(name, p)| (name.as_str(), p.level, p.class.as_str(), p.guild.as_deref()))
        .collect();
    assert_eq!(
        players,
        [
            ("Amy", 60, "Magician", Some("Castle")),
            ("Bob", 60, "Monk", Some("Castle")),
            ("Cat", 60, "Magician", Some("Venerate")),
            ("Dan", 60, "Magician", Some("Castle")),
            ("Eve", 0, "ANONYMOUS", None),
        ]
    );
}

#[test]
fn population_uses_selected_roster_and_current_alliances_in_configured_order() {
    let mut e = engine(Mode::Live);
    who(&mut e);
    feed(&mut e, "Players on EverQuest:");
    feed(&mut e, "There are 0 players in EverQuest.");
    let order = ["West".into(), "East".into()];
    e.settings.guild_alliances = [
        ("Kingdom".into(), "East".into()),
        ("Venerate".into(), "West".into()),
    ]
    .into();
    let first = &e.raid.ticks[0];
    assert_eq!(
        first.population(&e.settings, &order).roll_text().unwrap(),
        "/shout 1-1 West // 2-2 East\n/random 1 2"
    );
    e.settings
        .guild_alliances
        .insert("Kingdom".into(), "West".into());
    assert_eq!(
        first.population(&e.settings, &order).populations_text(),
        "West: 2"
    );
    assert_eq!(
        e.raid.ticks[1].population(&e.settings, &order).roll_text(),
        None
    );
    let preview = Population(vec![
        ("BL".into(), 4),
        ("Kingdom".into(), 5),
        ("Seal Team".into(), 0),
        ("VCR".into(), 6),
    ]);
    assert_eq!(
        preview.roll_text().unwrap(),
        "/shout 1-4 BL // 5-9 Kingdom // 10-15 VCR\n/random 1 15"
    );
}

#[test]
fn zero_counts_as_a_first_roll_and_survives_the_award() {
    let mut e = engine(Mode::Full);
    feed(&mut e, "You shout, '~[Copper Disc] ROLL 100 NOW!'");
    for (name, value) in [("Jim", 0), ("Jim", 88), ("Bill", 0)] {
        feed(&mut e, &format!("**A Magic Die is rolled by {name}."));
        feed(&mut e, &format!("**It could have been any number from 0 to 100, but this time it turned up a {value}."));
    }
    assert_eq!(e.raid.active[0].highest(), [("Jim", 0), ("Bill", 0)]);
    feed(
        &mut e,
        "You shout, '~Gratss Jim on [Copper Disc] with 0 / 100!'",
    );
    assert_eq!(e.raid.history[0].highest(), [("Jim", 0)]);
    feed(
        &mut e,
        "You shout, '~Gratss ROT on [Bottled Djinni] with 0 / 123!'",
    );
    assert!(e.raid.history[1].highest().is_empty());
}

#[test]
fn rolls_require_matching_pairs_and_keep_ties_in_arrival_order() {
    let mut e = engine(Mode::Full);
    feed(
        &mut e,
        "You shout, '~[Copper Disc] (DRU, SHD) ROLL 1234 NOW!'",
    );
    for (name, low, high, value) in [
        ("Bill", 1, 1234, 101),
        ("Bill", 0, 9999, 80),
        ("Jim", 0, 1234, 70),
        ("Jim", 0, 1234, 95),
        ("Bill", 0, 1234, 70),
    ] {
        feed(&mut e, &format!("**A Magic Die is rolled by {name}."));
        feed(&mut e, &format!("**It could have been any number from {low} to {high}, but this time it turned up a {value}."));
    }
    assert_eq!(
        e.raid.active[0].entries,
        [("Jim".into(), 70), ("Bill".into(), 70)]
    );
    assert_eq!(e.raid.active[0].highest(), [("Jim", 70), ("Bill", 70)]);
    feed(
        &mut e,
        "You shout, '~Gratss Bill on [Copper Disc] with 70 / 1234!'",
    );
    assert_eq!(e.raid.history[0].highest(), [("Bill", 70)]);
    assert!(e.raid.gratss.is_empty());
}

#[test]
fn kill_timers_exclude_players_and_pets_and_track_zone_and_island() {
    let mut e = engine(Mode::Live);
    who(&mut e);
    for mob in ["Bill", "Eye of Jim", "a soul tamer", "Noble Dojorn"] {
        feed(&mut e, &format!("{mob} has been slain by Jim!"));
    }
    feed(&mut e, "You have entered East Commonlands.");
    feed(&mut e, "a spider has been slain by Jim!");
    assert_eq!(e.raid.kills.len(), 2);
    assert_eq!(e.raid.kills[0].island, Some(1.5));
    assert_eq!(e.raid.kills[1].zone.as_deref(), Some("East Commonlands"));
}

#[test]
fn kill_timers_include_your_own_kills() {
    let mut e = engine(Mode::Live);
    who(&mut e);
    for line in [
        "You have slain a spider!",
        "You have slain Bill!",
        "You have slain Eye of Jim!",
        "You have been slain by a spider!",
    ] {
        feed(&mut e, line);
    }
    assert_eq!(e.raid.kills.len(), 1);
    assert_eq!(e.raid.kills[0].name, "a spider");
}

#[test]
fn an_area_within_a_zone_is_not_a_new_zone() {
    let mut e = engine(Mode::Live);
    feed(&mut e, "You have entered The Arena.");
    for area in [
        "an Arena (PvP) area",
        "an area where levitation effects do not function",
    ] {
        feed(&mut e, &format!("You have entered {area}."));
        feed(&mut e, "a spider has been slain by Jim!");
        let kill = e.raid.kills.last().unwrap();
        assert_eq!(kill.zone.as_deref(), Some("The Arena"), "{area}");
    }
}

#[test]
fn award_only_replay_reconstructs_rot_without_fabricating_a_bid() {
    let mut e = engine(Mode::Full);
    feed(&mut e, "You say, '~Gratss ROT on [Copper Disc] (0 DKP)!'");
    assert!(e.raid.history[0].entries.is_empty());
    assert_eq!(e.raid.history[0].end, Some(e.raid.history[0].start));
    assert!(e.raid.pending.is_empty());
}

#[test]
fn an_award_posted_in_two_channels_counts_once() {
    let mut e = engine(Mode::Full);
    let mut awards = |time: &str, channel: &str, text: &str| {
        e.push_line(&format!(
            "[Sun Aug 16 {time} 2020] You {channel}, '~{text}'"
        ));
        e.raid.history.len()
    };
    let opening = "[Copper Disc] ROLL 100 NOW!";
    let jim = "Gratss Jim on [Copper Disc] with 70 / 100!";
    awards("22:46:00", "auction", opening);
    assert_eq!(awards("22:46:01", "auction", jim), 1);
    assert_eq!(awards("22:46:09", "shout", jim), 1);
    // A disc for somebody else, or at another price, is another award.
    let bill = "Gratss Bill on [Copper Disc] with 70 / 100!";
    assert_eq!(awards("22:46:09", "shout", bill), 2);
    let bought = "Gratss Jim on [Copper Disc] (10 DKP)!";
    assert_eq!(awards("22:46:09", "shout", bought), 3);
    // So is a second one that was put up for rolls, or one that follows later.
    awards("22:46:20", "auction", opening);
    assert_eq!(awards("22:46:21", "auction", jim), 4);
    assert_eq!(awards("22:47:21", "auction", jim), 5);
}

#[test]
fn replay_keeps_distinct_awards_for_the_same_item_and_number() {
    let mut e = engine(Mode::Full);
    for message in [
        "You auction, '~Gratss Jim on [Copper Disc] with 70 / 100!'",
        "You shout, '~Gratss Jim on [Copper Disc] with 70 / 200!'",
        "You auction, '~Gratss Jim on [Copper Disc] (70 DKP)!'",
        "You shout, '~Gratss Jim on [Copper Disc] (70 DKP)!'",
    ] {
        feed(&mut e, message);
    }
    assert_eq!(e.raid.history.len(), 3);
    assert!(matches!(e.raid.history[2].kind, AuctionKind::Dkp { .. }));
    assert_eq!(e.raid.history[2].highest(), [("Jim", 70)]);
}

#[test]
fn replay_does_not_merge_two_posts_in_one_channel_or_by_different_speakers() {
    let mut e = engine(Mode::Full);
    for source in ["You auction", "You auction", "Bill shouts"] {
        feed(
            &mut e,
            &format!("{source}, '~Gratss Jim on [Copper Disc] (10 DKP)!'"),
        );
    }
    assert_eq!(e.raid.history.len(), 3);
}

#[test]
fn a_roll_cannot_claim_a_missing_or_stale_player() {
    let mut e = engine(Mode::Full);
    feed(&mut e, "You shout, '~[Copper Disc] ROLL 1234 NOW!'");
    let result = "**It could have been any number from 0 to 1234, but this time it turned up a 32.";
    feed(&mut e, result);
    feed(&mut e, "**A Magic Die is rolled by Jim.");
    e.push_line("corrupted or truncated log line");
    feed(&mut e, result);
    assert!(e.raid.active[0].entries.is_empty());
    feed(&mut e, "**A Magic Die is rolled by Bill.");
    feed(&mut e, result);
    assert_eq!(e.raid.active[0].entries, [("Bill".into(), 32)]);
}

#[test]
fn tick_window_includes_three_seconds_but_rejects_future_and_stale_markers() {
    for (second, expected) in [(28, false), (29, true), (32, true), (33, false)] {
        let mut e = engine(Mode::Attendance);
        e.push_line(&format!(
            "[Sun Aug 16 22:46:{second} 2020] Jim tells the guild, 'RAIDTICK'"
        ));
        who(&mut e);
        assert_eq!(
            e.raid.ticks[0].raidtick, expected,
            "marker at second {second}"
        );
    }
}

#[test]
fn scan_discards_unfinished_rosters_and_respects_both_bounds() {
    let lines = [
        "[Sun Aug 16 22:46:28 2020] Jim -> Bill: creditt Jim 10",
        "[Sun Aug 16 22:46:29 2020] Jim tells the guild, 'RAIDTICK'",
        "[Sun Aug 16 22:46:30 2020] There are 0 players in EverQuest.",
        "[Sun Aug 16 22:46:31 2020] Players on EverQuest:",
        "[Sun Aug 16 22:46:32 2020] There are 0 players in EverQuest.",
        "[Sun Aug 16 22:46:33 2020] Players on EverQuest:",
        "[Sun Aug 16 22:46:34 2020] Bill -> Jim: creditt Bill 5",
        "[Sun Aug 16 22:46:35 2020] There are 0 players in EverQuest.",
    ];
    let window = "2020-08-16T22:46:29".parse().unwrap()..="2020-08-16T22:46:34".parse().unwrap();
    let preview = raid_core::scan(lines, window.clone());
    let state = Engine::replay(Mode::Attendance, Settings::default(), lines, window);
    assert_eq!(
        preview,
        raid_core::Scan {
            total_whos: 1,
            raidtick_whos: 1,
            creditt_count: 1,
            gratss_count: 0
        }
    );
    assert_eq!(state.ticks.len(), 1);
    assert!(state.ticks[0].raidtick);
    assert_eq!(state.creditt.len(), 1);
    assert_eq!(state.creditt[0].user, "Bill");
    assert_eq!(state.creditt[0].text, "creditt Bill 5");
}
#[test]
fn tied_zero_roll_award_survives_replay_and_live_echo() {
    let mut e = engine(Mode::Full);
    let text = "You auction, '~Gratss Bill, Ted on [Copper Disc] with 0 / 100!'";
    feed(&mut e, text);
    assert_eq!(e.raid.history[0].highest(), [("Bill", 0), ("Ted", 0)]);
    let mut live = engine(Mode::Live);
    live.raid = e.raid;
    feed(&mut live, text);
    assert!(live.raid.gratss.is_empty());
    feed(
        &mut live,
        "You auction, '~Gratss Bill, Ted on [Copper Disc] with 0 / 101!'",
    );
    assert_eq!(live.raid.gratss.len(), 1);
}
#[test]
fn single_digit_days_are_accepted_in_eq_timestamps() {
    for day in [" 6", "06"] {
        let line = format!("[Thu Aug {day} 22:46:32 2020] Players on EverQuest:");
        assert_eq!(raid_core::timestamp(&line).unwrap().day(), 6);
    }
}
