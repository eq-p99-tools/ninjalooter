"""Check the cross-language replay fixture against the Python implementation."""

import json
from dataclasses import asdict
from datetime import datetime
from pathlib import Path

from ninjalooter import config, extra_data, logreplay, utils
from ninjalooter.tests.base import NLTestBase

FIXTURE = Path(__file__).parent / "fixtures" / "raid_replay.json"


def _auctions(auctions):
    return [
        {
            "item": auction.name(),
            "reporter": auction.item.reporter,
            "start": auction.start_time.isoformat(),
            "bids": [[player, amount] for amount, player in auction.bids.items()],
            "highest": [list(pair) for pair in auction.highest()],
            "end": auction.end_time.isoformat() if auction.end_time else None,
        }
        for auction in auctions.values()
    ]


def _snapshot():
    return {
        "ticks": [
            {"raidtick": tick.raidtick, "zone": tick.zone, "players": sorted(tick.log)}
            for tick in config.ATTENDANCE_LOGS
        ],
        "creditt": [entry.user for entry in config.CREDITT_LOG],
        "gratss": [entry.user for entry in config.GRATSS_LOG],
        "kills": [kill.name for kill in config.KILL_TIMERS],
        "pending": [item.name for item in config.PENDING_AUCTIONS],
        "ignored": [item.name for item in config.IGNORED_AUCTIONS],
        "active": _auctions(config.ACTIVE_AUCTIONS),
        "history": _auctions(config.HISTORICAL_AUCTIONS),
    }


class TestReplayParity(NLTestBase):
    def setUp(self):
        super().setUp()
        self.maxDiff = None
        self.fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
        self.lines = [line + "\n" for line in self.fixture["lines"]]

    def test_scan(self):
        # An empty starting state wouldn't detect a scan that clears a live raid.
        logreplay.replay_full(
            self.lines,
            datetime.fromisoformat(self.fixture["start"]),
            datetime.fromisoformat(self.fixture["cases"]["before_award"]["end"]),
        )
        self.assertEqual(1, len(config.ACTIVE_AUCTIONS))
        before = _snapshot()
        result = logreplay.scan_attendance(
            self.lines, datetime.fromisoformat(self.fixture["start"]), datetime.fromisoformat(self.fixture["end"])
        )
        self.assertEqual(asdict(result), self.fixture["scan"])
        self.assertEqual(_snapshot(), before)

    def test_rust_raid_rules_match_python(self):
        path = Path(config.PROJECT_DIR) / "data" / "raid_rules.json"
        self.assertEqual(
            json.loads(path.read_text(encoding="utf-8")),
            {
                "titles": extra_data.CLASS_TITLES,
                "ignored_kills": sorted(extra_data.IGNORED_KILL_MOBS),
                "islands": extra_data.TIMER_MOBS,
            },
        )

    def _check_replay(self, name):
        expected = self.fixture["cases"][name].copy()
        replay = {"attendance": logreplay.replay_attendance, "full": logreplay.replay_full}[expected.pop("mode")]
        start = datetime.fromisoformat(expected.pop("start", self.fixture["start"]))
        end = datetime.fromisoformat(expected.pop("end", self.fixture["end"]))
        replay(self.lines, start, end)
        self.assertEqual(_snapshot(), expected)

    def test_attendance(self):
        self._check_replay("attendance")

    def test_bundled_item_metadata_matches_python(self):
        source = json.loads((Path(config.PROJECT_DIR) / "item_data.json").read_text(encoding="utf-8"))
        for item in source.values():
            item.pop("min_dkp", None)
        self.assertEqual(source, dict(extra_data.EXTRA_ITEM_DATA))

    def test_before_award(self):
        self._check_replay("before_award")

    def test_after_award(self):
        self._check_replay("after_award")

    def test_migration_fixture_matches_python_writer(self):
        self._check_replay("after_award")
        state = json.loads(json.dumps(utils._capture_state(), cls=utils.JSONEncoder))
        auction = next(iter(state["HISTORICAL_AUCTIONS"].values()))
        auction["item"]["uuid"] = "synthetic-drop-id"
        auction["uuid"] = "synthetic-auction-id"
        state["HISTORICAL_AUCTIONS"] = {"synthetic-auction-id": auction}
        expected = json.loads((FIXTURE.parent / "python_state.json").read_text(encoding="utf-8"))
        for key in expected:
            if key.endswith(("_POS", "_CACHE", "SELECTION")):
                continue
            self.assertEqual(state[key], expected[key], key)

    def test_mid_auction(self):
        self._check_replay("mid_auction")
