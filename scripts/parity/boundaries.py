"""Exercise writes split across real tail polls, including known Qt data loss."""

import raid


def _states(pair):
    _, qt, native = pair.steps[-1]
    return qt["snapshot"], native["snapshot"]["raid"]


def _alerts(pair, expected_qt, expected_rust):
    label, qt, native = pair.steps[-1]
    for reply, expected in [(qt, expected_qt), (native, expected_rust)]:
        kinds = [alert["kind"] for alert in reply["alerts"]]
        assert kinds == expected, (label, kinds, expected)


def _attendance(pair, expected):
    qt, rust = _states(pair)
    old, new = qt["ATTENDANCE_LOGS"], rust["ticks"]
    # Qt initializes LAST_RAIDTICK to wall time and accepts even a negative
    # elapsed time. Rust requires a real marker before the first /who.
    assert [tick["raidtick"] for tick in old] == [True, True, False][: len(expected)]
    assert [tick["raidtick"] for tick in new] == [False, True, False][: len(expected)]
    for left, right, names in zip(old, new, expected, strict=True):
        assert left["time"] == right["time"]
        assert left["zone"] == right["zone"] == "Plane of Sky"
        assert set(left["log"]) == set(right["players"]) == names


def _pending(pair, expected_qt, expected_rust):
    qt, rust = _states(pair)
    assert [item["name"] for item in qt["PENDING_AUCTIONS"]] == expected_qt
    assert [item["name"] for item in rust["pending"]] == expected_rust


def _rolls(pair, expected_qt, expected_rust, *, closed=False):
    qt, rust = _states(pair)
    if closed:
        assert not qt["ACTIVE_AUCTIONS"] and not rust["active"]
    (left,) = qt["HISTORICAL_AUCTIONS" if closed else "ACTIVE_AUCTIONS"].values()
    (right,) = rust["history" if closed else "active"]
    assert left["rolls"] == expected_qt
    assert right["entries"] == [[name, value] for name, value in expected_rust.items()]


def run_boundaries(pair):
    pair.open()
    rosters = [{"Bill", "Jim"}]
    pair.step("unmarked historical /who", raid.roster(2, raid.BILL, raid.JIM))
    _attendance(pair, rosters)
    _alerts(pair, ["new_raidtick"], [])
    rosters.append({"Bill", "Jim", "Zoe", "Peter"})
    pair.step("marked /who", raid.TICK)
    _attendance(pair, rosters)
    _alerts(pair, ["new_raidtick"], ["new_raidtick"])
    pair.act("copy_tick", 1)
    _, qt, native = pair.steps[-1]
    assert qt["clipboard"] == native["clipboard"]
    assert len(qt["clipboard"].splitlines()) == 4

    # Python's universal newlines consume CR immediately. Rust commits on LF.
    copper = "Copper Disc"
    line = raid.batch(60, f"Jim says, '{copper}'")
    assert line.endswith(b"\r\n")
    pair.step("through CR", line[:-1])
    _pending(pair, [copper], [])
    _alerts(pair, ["new_drop"], [])
    pair.step("trailing LF", line[-1:])
    _pending(pair, [copper], [copper])
    _alerts(pair, [], ["new_drop"])
    pair.step("idle poll")
    _pending(pair, [copper], [copper])
    _alerts(pair, [], [])

    # Qt forgets the roller between reads. Rust keeps the original zero
    # and rejects a second roll even after another player has rolled.
    pair.act("start", copper, random=True, minimum=1)
    first, second = raid.roll("Zoe", 0)
    pair.step("roller only", raid.batch(80, first))
    _rolls(pair, {}, {})
    pair.step("result only", raid.batch(80, second))
    _rolls(pair, {}, {"Zoe": 0})
    pair.step("complete roll", raid.batch(81, *raid.roll("Jim", 101)))
    rust_rolls = {"Zoe": 0, "Jim": 101}
    _rolls(pair, {"Jim": 101}, rust_rolls)
    pair.step("same player retries", raid.batch(82, *raid.roll("Zoe", 999)))
    qt_rolls = {"Jim": 101, "Zoe": 999}
    _rolls(pair, qt_rolls, rust_rolls)

    # With both lines in the same read, original master still rejected zero.
    pair.step("intact zero", raid.batch(83, *raid.roll("Peter", 0)))
    rust_rolls["Peter"] = 0
    _rolls(pair, qt_rolls, rust_rolls)
    pair.step("retry after zero", raid.batch(84, *raid.roll("Peter", 18)))
    qt_rolls["Peter"] = 18
    _rolls(pair, qt_rolls, rust_rolls)

    # A read ending inside an item name loses the entire drop in Qt.
    line = raid.batch(90, "Jim says, 'Jade Reaver'")
    cut = line.index(b"Reaver")
    pair.step("drop prefix", line[:cut])
    _pending(pair, [], [])
    _alerts(pair, [], [])
    pair.step("drop suffix", line[cut:])
    _pending(pair, [], ["Jade Reaver"])
    _alerts(pair, [], ["new_drop"])
    pair.step("next complete drop", raid.batch(93, "Jim says, 'Blade of Carnage'"))
    _pending(pair, ["Blade of Carnage"], ["Jade Reaver", "Blade of Carnage"])
    _alerts(pair, ["new_drop"], ["new_drop"])

    rosters.append({"Bill", "Peter"})
    pair.step("expired marker", raid.roster(600, raid.PETER, raid.BILL))
    _alerts(pair, [], [])
    _attendance(pair, rosters)
    pair.step("close", op="quit")
    pair.open()
    _attendance(pair, rosters)
    _rolls(pair, qt_rolls, rust_rolls)
    _pending(pair, ["Blade of Carnage"], ["Jade Reaver", "Blade of Carnage"])

    pair.step("new winner after restart", raid.batch(610, *raid.roll("Bill", 1050)))
    pair.act("complete", copper)
    _, qt, native = pair.steps[-1]
    assert qt["clipboard"] == native["clipboard"] == "/AUC ~Gratss Bill on [Copper Disc] with 1050 / 1111!"
    _rolls(pair, dict(qt_rolls, Bill=1050), dict(rust_rolls, Bill=1050), closed=True)
    pair.step("quit", op="quit")
