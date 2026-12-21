//! Exercise the JSON payloads sent by useController.act without a webview or OS clipboard.
use jiff::SignedDuration;
use ninjalooter_runtime::{actions::Action, now, session::Session};
use serde_json::{json, Value};
use tempfile::tempdir;

fn feed(s: &mut Session, messages: &[&str]) {
    let lines = messages
        .iter()
        .map(|line| format!("[Sun Aug 16 22:46:32 2020] {line}"))
        .collect::<Vec<_>>();
    s.process(&lines, now()).unwrap();
}

fn send(s: &mut Session, payload: Value) -> String {
    let action: Action = serde_json::from_value(payload).unwrap();
    let read_only = matches!(
        action,
        Action::Copy { .. } | Action::CopyTick { .. } | Action::Population { .. }
    );
    let before = s.revision;
    let text = s.act(action).unwrap();
    assert_eq!(s.revision, before + u64::from(!read_only));
    text.unwrap_or_default()
}

fn reject(s: &mut Session, payload: Value) {
    let before = s.snapshot();
    let action = serde_json::from_value(payload).unwrap();
    assert!(s.act(action).is_err());
    let after = s.snapshot();
    for key in ["revision", "raid", "view", "options"] {
        assert_eq!(after[key], before[key], "Rejected action changed {key}");
    }
}

fn restart(s: &mut Session) {
    s.flush().unwrap();
    *s = Session::open(s.root.clone()).unwrap();
    assert!(s.load_error.is_none());
}

#[test]
fn pending_to_award_then_undo_with_a_competing_roll() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    s.configure(
        [
            ("numbers".into(), "1111".into()),
            ("hide_rots".into(), "true".into()),
        ]
        .into(),
    )
    .unwrap();
    feed(&mut s, &["Jim says, 'Copper Disc, Jade Reaver'"]);
    let id = s.engine.raid.pending[0].id.clone();
    let other = s.engine.raid.pending[1].id.clone();

    send(&mut s, json!({"type":"minimum","id":id,"value":12}));
    send(&mut s, json!({"type":"ignore","id":id}));
    restart(&mut s);
    assert_eq!(s.engine.raid.ignored[0].minimum, Some(12));
    reject(&mut s, json!({"type":"ignore","id":id}));
    send(&mut s, json!({"type":"restore","id":id}));
    let start = send(
        &mut s,
        json!({"type":"start","id":id,"random":false,"minimum":12}),
    );
    assert!(start.contains("MIN 12 DKP"));
    let opened = s.engine.raid.active[0].start;
    send(&mut s, json!({"type":"time","id":id,"minutes":2}));
    assert_eq!(
        s.engine.raid.active[0]
            .start
            .duration_since(opened)
            .as_secs(),
        120
    );
    send(&mut s, json!({"type":"time","id":id,"minutes":-10}));
    assert!(send(&mut s, json!({"type":"copy","id":id})).contains("a few moments"));
    // A positive extension of an expired auction starts from now.
    let duration = i64::from(s.config.number("min_bid_time")) + 1;
    let before = now();
    send(&mut s, json!({"type":"time","id":id,"minutes":1}));
    let restarted = s.engine.raid.active[0]
        .start
        .checked_add(SignedDuration::from_secs(duration - 60))
        .unwrap();
    assert!((before..=now()).contains(&restarted));
    reject(&mut s, json!({"type":"time","id":id,"minutes":31}));

    feed(
        &mut s,
        &[
            "Jim auctions, 'Copper Disc 11'",
            "Bill auctions, 'Copper Disc 12'",
        ],
    );
    reject(
        &mut s,
        json!({"type":"entries","id":id,"previous":[],"entries":[["Ted",20]]}),
    );
    send(
        &mut s,
        json!({"type":"entries","id":id,"previous":[["Bill",12]],"entries":[["Ted",20]]}),
    );
    let award = send(&mut s, json!({"type":"complete","id":id}));
    assert_eq!(award, "/AUC ~Gratss Ted on [Copper Disc] (20 DKP)!");
    restart(&mut s);
    assert_eq!(send(&mut s, json!({"type":"copy","id":id})), award);
    send(&mut s, json!({"type":"reopen","id":id}));
    assert_eq!(s.engine.raid.active[0].highest(), [("Ted", 20)]);
    send(&mut s, json!({"type":"undo_start","id":id}));
    send(&mut s, json!({"type":"minimum","id":id,"value":null}));
    assert!(s.engine.raid.pending[1].minimum.is_none());
    send(
        &mut s,
        json!({"type":"start","id":id,"random":true,"minimum":null}),
    );
    let competing = json!({"type":"start","id":other,"random":true,"minimum":1});
    reject(&mut s, competing.clone());
    reject(
        &mut s,
        json!({"type":"entries","id":id,"previous":[],"entries":[["Bill",0],["Bill",5]]}),
    );
    send(
        &mut s,
        json!({"type":"entries","id":id,"previous":[],"entries":[["Bill",0]]}),
    );
    assert!(send(&mut s, json!({"type":"complete","id":id}))
        .contains("Bill on [Copper Disc] with 0 / 1111"));
    send(&mut s, competing);
    reject(&mut s, json!({"type":"reopen","id":id}));
    restart(&mut s);
    assert!(s.config.enabled("hide_rots"));
    assert_eq!(s.engine.raid.history[0].highest(), [("Bill", 0)]);
    assert_eq!(s.engine.raid.active[0].item.id, other);
}

#[test]
fn credit_population_filters_and_clear_timers_are_independent() {
    let dir = tempdir().unwrap();
    let mut s = Session::open(dir.path().into()).unwrap();
    s.configure(
        [
            ("alliances".into(), "West:Castle;East:Kingdom;".into()),
            ("default_alliance".into(), "West".into()),
            ("raidtick_filter".into(), "true".into()),
            ("kill_timer_ttl_days".into(), "0".into()),
            ("export_time_in_eastern".into(), "false".into()),
        ]
        .into(),
    )
    .unwrap();
    feed(
        &mut s,
        &[
            "Players on EverQuest:",
            "[50 Warrior] Bill (Dark Elf) <Kingdom>",
            "[60 Druid] Zoe (Elf) <Castle>",
            "There are 2 players in Plane of Sky.",
            "Ted -> Zoe: creditt Ted",
            "Bill auctions, 'Gratss Ted'",
            "Eye of Veeshan has been slain by Bill!",
        ],
    );
    let id = s.engine.raid.ticks[0].id.clone();
    let cred = s.engine.raid.creditt[0].id.clone();
    let grat = s.engine.raid.gratss[0].id.clone();
    let credit = json!({"type":"credit","id":cred,"tick":id,"player":"Ted","replace":"Bill"});
    reject(&mut s, credit.clone());
    send(&mut s, json!({"type":"toggle","id":id}));
    send(&mut s, json!({"type":"name","id":id,"name":"Sky/1"}));
    send(&mut s, json!({"type":"add_player","id":id,"player":"Amy"}));
    send(
        &mut s,
        json!({"type":"remove_player","id":id,"player":"Amy"}),
    );
    let copy = json!({"type":"copy_tick","id":id});
    let restricted = send(&mut s, copy.clone());
    assert!(restricted.contains("Zoe") && !restricted.contains("Bill"));
    send(&mut s, credit.clone());
    s.view = json!({
        "tab":2, "pinned":id, "overview":id, "adjust":{"West":-1},
        "guilds":{"Kingdom":false}, "expanded":{"Plane of Sky":false}
    });
    s.changed();
    restart(&mut s);
    assert!(s.config.enabled("raidtick_filter"));
    assert_eq!(s.view["guilds"]["Kingdom"], false);
    assert_eq!(s.engine.raid.ticks[0].name, "Sky-1");
    assert!(send(&mut s, copy).contains("Ted <Castle>"));
    reject(&mut s, credit);
    assert_eq!(s.engine.raid.kills.len(), 1);
    send(&mut s, json!({"type":"clear_kills"}));
    send(&mut s, json!({"type":"ignore_message","id":grat}));
    assert!(s.engine.raid.gratss.is_empty() && s.engine.raid.creditt[0].applied);
    send(&mut s, json!({"type":"ignore_message","id":cred}));
    reject(&mut s, json!({"type":"ignore_message","id":cred}));
    let pinned =
        json!({"type":"population","tick":id,"adjusted":[["West",1],["East",0]],"roll":true});
    assert_eq!(send(&mut s, pinned.clone()), "/shout 1-1 West\n/random 1 1");
    assert_eq!(
        send(
            &mut s,
            json!({"type":"population","tick":null,"adjusted":[["West",1],["East",1]],"roll":false})
        ),
        "West: 1\nEast: 1"
    );
    reject(
        &mut s,
        json!({"type":"population","tick":null,"adjusted":[["West",0],["East",0]],"roll":true}),
    );
    reject(
        &mut s,
        json!({"type":"population","tick":id,"adjusted":[["East",1],["West",1]],"roll":true}),
    );
    send(&mut s, json!({"type":"delete_tick","id":id}));
    reject(&mut s, pinned);
    restart(&mut s);
    assert!(s.engine.raid.ticks.is_empty() && s.engine.raid.kills.is_empty());
    assert!(s.engine.raid.creditt.is_empty() && s.engine.raid.gratss.is_empty());
    assert_eq!(s.view["expanded"]["Plane of Sky"], false);
    assert_eq!(s.view["pinned"], "");
    assert_eq!(s.view["overview"], "");
    assert_eq!(s.view["adjust"], json!({}));
    assert_eq!(s.engine.raid.last_who.len(), 2);
}
