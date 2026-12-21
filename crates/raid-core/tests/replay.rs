use raid_core::{scan, Auction, DateTime, Engine, Mode, Settings};
use serde_json::{json, Value};

// Compare the same data as ninjalooter/tests/test_replay_parity.py. Keep the
// projection here so the public API doesn't depend on the fixture format.
fn project(auctions: &[Auction]) -> Vec<Value> {
    auctions
        .iter()
        .map(|a| {
            json!({
                "item": a.item.name, "reporter": a.item.reporter,
                "start": a.start, "bids": a.entries, "highest": a.highest(), "end": a.end,
            })
        })
        .collect()
}

#[test]
fn python_reference() {
    let data: Value = serde_json::from_str(include_str!(
        "../../../ninjalooter/tests/fixtures/raid_replay.json"
    ))
    .unwrap();
    let lines = || {
        data["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
    };
    let window = |case: &Value| {
        let time = |key: &str| {
            case.get(key)
                .unwrap_or(&data[key])
                .as_str()
                .unwrap()
                .parse::<DateTime>()
                .unwrap()
        };
        time("start")..=time("end")
    };
    assert_eq!(json!(scan(lines(), window(&data))), data["scan"]);
    for (name, case) in data["cases"].as_object().unwrap() {
        let mode = match case["mode"].as_str().unwrap() {
            "full" => Mode::Full,
            "attendance" => Mode::Attendance,
            other => panic!("unknown replay mode {other}"),
        };
        let state = Engine::replay(mode, Settings::default(), lines(), window(case));
        let mut expected = case.clone();
        for key in ["mode", "start", "end"] {
            expected.as_object_mut().unwrap().remove(key);
        }
        let actual = json!({
            "ticks": state.ticks.iter().map(|t| json!({
                "zone": t.zone, "raidtick": t.raidtick, "players": t.players.keys().collect::<Vec<_>>()
            })).collect::<Vec<_>>(),
            "creditt": state.creditt.iter().map(|m| &m.user).collect::<Vec<_>>(),
            "gratss": state.gratss.iter().map(|m| &m.user).collect::<Vec<_>>(),
            "kills": state.kills.iter().map(|k| &k.name).collect::<Vec<_>>(),
            "pending": state.pending.iter().map(|d| &d.name).collect::<Vec<_>>(),
            "ignored": state.ignored.iter().map(|d| &d.name).collect::<Vec<_>>(),
            "active": project(&state.active),
            "history": project(&state.history),
        });
        assert_eq!(actual, expected, "Python case {name}");
    }
}
