"""Pair Qt screenshots with real Rust snapshots at each matching checkpoint."""

import json
from collections import Counter
from datetime import datetime
from html import escape

from compare import countdown, eq_time, equal
from PySide6.QtGui import QImage
from raid import RELEASE

TABS = {
    "Bidding": "0",
    "Attendance Logs": "1",
    "Population Rolls": "2",
    "Time of Death Tracking": "3",
    "Raid Overview": "5",
    "Changelog": "6",
    "Logs": "7",
}


def capture(label, ui, snapshot, action, logs):
    key = label.lower().replace(" ", "-")
    if not action:
        assert [t["title"] for t in ui["tabs"]] == list(TABS)
        for tab in ui["tabs"]:
            screen = TABS[tab["title"]]
            select = [[i, row] for i, table in enumerate(tab["tables"]) for row in table["selected"]]
            yield dict(
                select=select,
                key=f"{key}-{screen}",
                screen=screen,
                size=tab["size"],
                snapshot=snapshot,
                qt=tab,
                logs=logs if screen == "7" else None,
                release=RELEASE if screen == "6" else None,
            )
        return

    kind = action.get("kind")
    if kind:
        if kind == "bid":
            title = "Bid Detail - " + label.split("detail ")[1]
        elif kind == "attendance":
            title = "Attendance Record:"
        else:
            title = "Ignored Auctions"
        (detail,) = [d for d in ui["details"] if d["title"].startswith(title)]
        yield dict(key=key, screen=kind, size=detail["size"], snapshot=snapshot, id=action["id"], qt=detail)

    screen = "0"
    if action["type"] == "restore":
        screen = "ignored"
    elif action["type"] == "population":
        screen = "2"
    elif action["type"] in ("copy_tick", "toggle") or kind == "attendance":
        screen = "1"
    yield dict(key="click-" + key, screen=screen, size=[855, 800], snapshot=snapshot, action=action)


def check_commands(case, actual):
    action = case["action"]
    if action["type"] == "detail":
        kind = action["kind"]
        expected = [{"cmd": "open_detail", "p": {"kind": kind, "id": "" if kind == "ignored" else action["id"]}}]
    else:
        expected = [{"cmd": "act", "p": {"action": action}}]
        if action["type"] == "start" and action["minimum"] == 10:
            # Blurring the edited spinner persists its value before Start.
            change = dict(type="minimum", id=action["id"], value=10)
            expected.insert(0, {"cmd": "act", "p": {"action": change}})
    equal(case["key"], expected, actual)


def check_table(case, index, qt, rust):
    screen, label = case["screen"], case["key"] + f" table {index}"
    headers = list(qt["headers"])
    rows = [row.copy() for row in qt["rows"]]
    selected = qt["selected"]
    if screen == "0" and index == 1:
        for a, b in zip(rows, rust["rows"], strict=True):
            countdown(label, a[-1], b[-1])
            a[-1] = b[-1]
    elif screen == "0" and index == 2:
        headers.append("Completed")
        for row, auction in zip(rows, case["snapshot"]["raid"]["history"], strict=True):
            row.append(auction["end"][:19].replace("T", " "))
    elif screen == "1":
        for row in rows:
            time = eq_time(row[0]) if index else datetime.fromisoformat(row[0])
            row[0] = time.strftime("%m-%d %H:%M:%S")
            if not index and row[2] == "✔️":
                row[2] = "✓"
        if not selected and rows:
            selected = [len(rows) - 1]  # Rust defaults to the latest tick and messages.
    elif screen == "2" and index == 1:
        headers.append("Range")
        counts = dict(rows)
        rows = []
        total = 0
        for alliance in case["snapshot"]["alliances"]:
            name = alliance["name"]
            count = int(counts.pop(name, 0))
            span = f"{total + 1}–{total + count}" if count else "—"
            rows.append([name, str(count), span])
            total += count
        assert not counts
    elif screen == "3":
        for row in rows:
            if row[1]:
                row[0] = str(eq_time(row[0]))
    elif screen == "5":
        assert headers[1] == ""
        headers[1] = "Lvl"
    for field, expected in (("headers", headers), ("rows", rows), ("selected", selected)):
        equal(label + " " + field, expected, rust[field])
    assert rust["visibleRows"] >= qt["visible_rows"], (label, qt["visible_rows"], rust["visibleRows"])

    # Tighter limits for child windows. Overview grids reflow below the fold.
    limits = {"0": (4, 36, 14, 14), "1": (4, 20, 24, 36), "2": (25, 44, 32, 38), "3": (6, 8, 8, 24)}
    x, y, w, h = rust["geometry"]
    assert x >= 0 and w > 0 and x + w <= case["size"][0] and h > 0, label
    if screen == "5":
        assert 230 <= w <= 350 and 140 <= h <= 180 and y >= 80, label
    else:
        assert y >= 0 and y + h <= case["size"][1], label
        for a, b, limit in zip(qt["geometry"], rust["geometry"], limits.get(screen, (5, 5, 5, 5)), strict=True):
            assert abs(a - b) <= limit, (label, qt["geometry"], rust["geometry"])


def check_controls(case, result):
    # Count duplicate labels such as Undo and Wiki? separately.
    key, screen = case["key"], case["screen"]
    actual = result["controls"]
    labels = Counter((t["text"], t.get("checked")) for t in actual)
    for widget in case["qt"]["controls"]:
        text, kind = widget["text"], widget["type"]
        if kind in ("QTextBrowser", "QTextEdit", "QAbstractButton") or text == "Calculate Raid Groups":
            continue
        if kind == "QLabel":
            if text.startswith("No ") or text in ("Min. DKP", "Source", "Level:"):
                label = "Roster" if text == "Source" else text
                assert label in result["text"], (key, text)
                continue
            text = text.removeprefix("<b>").removesuffix("</b>")
        text = {"-": "−", "1/2": "½"}.get(text, text)
        item = text, widget.get("checked")
        assert labels[item] > 0, (key, item, labels)
        labels[item] -= 1
        if "options" in widget:
            (combo,) = [n for n in actual if "options" in n and n["text"] == text]
            if screen == "2":
                equal(key, len(widget["options"]), len(combo["options"]))
            else:
                equal(key, ["WARN" if o == "WARNING" else o for o in widget["options"]], combo["options"])
    if screen == "7":
        assert "Monitoring Adam" in result["text"], key
    if screen == "6":
        assert "Check for updates" in result["text"], key
        (browser,) = [w for w in case["qt"]["controls"] if w["type"] == "QTextBrowser"]
        for text in ("v" + RELEASE["version"], "Synthetic raid note", "Second test entry"):
            assert text in browser["text"] and text in result["text"], (key, text)


def check_image(path, size, light):
    image = QImage(str(path))
    equal(str(path), size, [image.width(), image.height()])
    # Catch blank paints, load errors and unexpected theme changes.
    values = [image.pixelColor(x, y).lightness() for x in range(0, size[0], 4) for y in range(0, size[1], 4)]
    assert (sum(values) / len(values) > 145) == light and max(values) - min(values) > 100, path


def report(root, cases, light):
    pages, failures = [], []
    clicks = 0
    for case in cases:
        key, qt = case["key"], case.get("qt")
        actual = json.loads((root / f"{key}.json").read_text(encoding="utf-8"))
        try:
            assert "error" not in actual, actual
            equal(key, case["size"], actual["viewport"])
            if not qt:
                check_commands(case, actual["commands"])
                clicks += 1
                continue
            for path in [root / "qt" / qt["screenshot"], root / f"{key}.png"]:
                check_image(path, case["size"], light)
            equal(key + " table count", len(qt["tables"]), len(actual["tables"]))
            for i, table in enumerate(qt["tables"]):
                check_table(case, i, table, actual["tables"][i])
            check_controls(case, actual)
        except (AssertionError, KeyError, ValueError) as error:
            failures.append(f"{key} {error}")
        if qt:
            title = escape(qt["title"])
            phase = "Active" if "-active-" in key else "Completed" if "-history-" in key else "Detail"
            images = "".join(
                f'<a href="{path}"><img src="{path}" alt="{app} {title}"></a>'
                for path, app in [(f"qt/{qt['screenshot']}", "Qt"), (f"{key}.png", "Rust")]
            )
            pages.append(f"<section><h2>{phase} · {title}</h2><div>{images}</div></section>")
    summary = f"{len(pages)} screen pairs, {clicks} verified click sequences, {len(failures)} failures"
    html = """<!doctype html><meta charset=utf-8><title>NinjaLooter raid comparison</title>
    <style>body{font:16px system-ui;background:#161719;color:#eee;margin:2%}div,header{display:grid;
    grid-template-columns:1fr 1fr;gap:1rem}header{position:sticky;top:0;padding:12px 0;background:#161719}
    img{max-width:100%;margin:auto}h2{font-size:18px}pre{color:#ffb8ad;white-space:pre-wrap}</style>
    <h1>NinjaLooter raid comparison</h1><p>Qt offscreen and React in Chromium with real Rust raid data.
    The harness selects the same rows at matching client sizes. Both apps display synthetic release notes
    and their own log messages. Click a screenshot to view it at full size.</p>"""
    reference = (
        "Light · original Python 98a7fab · first roll 7" if light else "Dark · Python with zero-roll fix · first roll 0"
    )
    other = "dark" if light else "light"
    html += f'<p>{reference} · <a style="color:skyblue" href="../{other}/report.html">View {other} run</a></p>'
    html += f"<p>{summary}</p><pre>{escape(chr(10).join(failures))}</pre>"
    html += "<header><b>Python · Qt</b><b>Rust · React</b></header>" + "".join(pages)
    (root / "report.html").write_text(html, encoding="utf-8")
    print(summary, root / "report.html")
    if failures:
        raise AssertionError("\n".join(failures))
