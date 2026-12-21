"""Compare live raids in Qt and Rust. See docs/rust-port.md for setup."""

import argparse
import io
import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path
from zipfile import ZipFile

import raid
from boundaries import run_boundaries
from compare import compare_step, equal
from visual import capture, report
from workbooks import compare_books

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
EXAMPLE = ROOT / "target/debug/examples" / ("raid_probe.exe" if os.name == "nt" else "raid_probe")


PYTHON_COMMIT = "98a7fab81b8e3240ed90b81572378261ed3641a7"


def original_python(root):
    """Read the original app without switching branches or installing it."""
    folder = root / "original"
    archive = subprocess.check_output(
        ["git", "archive", "--format=zip", PYTHON_COMMIT, "ninjalooter", "data"], cwd=ROOT
    )
    with ZipFile(io.BytesIO(archive)) as source:
        source.extractall(folder)
    return folder


class Pair:
    """Use the same write/poll boundaries and run both commands concurrently."""

    def __init__(self, root, source=ROOT, *, light=False):
        self.root = root
        self.source = source
        self.light = light
        self.profiles = [root / name for name in ("qt", "rust")]
        self.steps = []
        self.screens = []
        self.stack = ExitStack()
        self.pool = self.stack.enter_context(ThreadPoolExecutor(max_workers=2))
        ini = raid.INI
        if light:
            ini = ini.replace("mode = dark", "mode = light").replace("dark_mode = true", "dark_mode = false")
        for folder in self.profiles:
            (folder / "Logs").mkdir(parents=True)
            (folder / raid.LOG).write_bytes(raid.OLD)
            (folder / "ninjalooter.ini").write_text(ini, encoding="ascii")

    def open(self):
        self.apps = []
        for folder, cmd in zip(
            self.profiles, [[sys.executable, str(HERE / "qt_probe.py"), str(self.source)], [str(EXAMPLE)]], strict=True
        ):
            errors = self.stack.enter_context((folder / "stderr.log").open("a"))
            app = self.stack.enter_context(
                subprocess.Popen(
                    [*cmd, str(folder)],
                    cwd=folder,
                    stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE,
                    stderr=errors,
                    encoding="utf-8",
                    env=dict(os.environ, PYTHONIOENCODING="utf-8"),
                )
            )
            self.stack.callback(self.stop, app)
            self.apps.append(app)
        return self.step("attach" if not self.steps else "restart")

    @staticmethod
    def stop(app):
        if app.poll() is None:
            app.kill()

    def step(self, label, data=b"", op="poll", action=None):
        index = len(self.steps)
        print(f"{self.root.name} {index:02} {label}", flush=True)
        if data:
            for folder in self.profiles:
                with (folder / raid.LOG).open("ab") as stream:
                    stream.write(data)
        previous = getattr(self, "snapshot", None)
        commands = [{"op": op}, {"op": "poll" if op == "ui" else op}]
        rust = None
        if action:
            commands[0]["action"] = action
            rust = self.resolve(action)
            if action["type"] == "detail":
                commands[1] = {"op": "poll"}
            else:
                commands[1]["action"] = rust
        replies = []
        for app, cmd in zip(self.apps, commands, strict=True):
            app.stdin.write(json.dumps(cmd) + "\n")
            app.stdin.flush()
            replies.append(self.pool.submit(app.stdout.readline))
        result = []
        for folder, reply in zip(self.profiles, replies, strict=True):
            line = reply.result(timeout=30)
            if not line:
                raise RuntimeError(f"Unexpected EOF. See {folder / 'stderr.log'}")
            (folder / f"{index:02}.json").write_text(line, encoding="utf-8")
            response = json.loads(line)
            if "error" in response:
                raise RuntimeError(f"{folder.name} {label}: {response['error']}")
            result.append(response)
        qt, native = result
        self.steps.append((label, qt, native))
        self.snapshot = native["snapshot"]
        state = self.profiles[1] / "state-v2.json"
        if state.exists() or self.snapshot["raid"]["ticks"] or self.snapshot["raid"]["pending"]:
            saved = json.loads(state.read_text(encoding="utf-8"))["raid"]
            # Attaching resets the current zone without rewriting the last save.
            if label == "restart":
                equal(label + " previous save", previous["raid"], saved)
                saved["zone"] = None
            equal(label + " Rust save", self.snapshot["raid"], saved)
        if action or op == "ui":
            self.screens.extend(capture(f"{index:02}-{label}", qt["ui"], previous, rust, native["logs"]))
        if op == "quit":
            for app in self.apps:
                assert app.wait(timeout=10) == 0
        if op == "export":
            counts = compare_books(*self.profiles)
            print(counts)
            equal("populated exports", {"excel.xlsx": 58, "eqdkp.xlsx": 11}, counts)
        return self.snapshot["raid"]

    def resolve(self, action):
        state = self.snapshot["raid"]
        if "id" not in action or action.get("kind") == "ignored":
            return action
        name = action["id"]
        if isinstance(name, int):
            return dict(action, id=state["ticks"][name]["id"])
        drops = [*state["pending"], *state["ignored"], *(a["item"] for a in state["active"] + state["history"])]
        (item,) = [d for d in drops if d["name"] == name]
        return dict(action, id=item["id"])

    def act(self, operation, key, **kwargs):
        return self.step(f"{operation} {key}", op="act", action=dict(type=operation, id=key, **kwargs))


def run(pair, first_roll):
    initial = pair.open()
    assert not initial["pending"] and not initial["creditt"]
    ticks = pair.step("raidtick", raid.TICK)["ticks"]
    assert len(ticks) == 1 and ticks[0]["raidtick"] and len(ticks[0]["players"]) == 4
    events = pair.step("drops", raid.EVENTS)
    assert [k["name"] for k in events["kills"]] == ["Eye of Veeshan"]
    assert len(events["creditt"]) == len(events["gratss"]) == 1
    assert len(events["pending"]) == 3
    pair.act("ignore", "Blade of Carnage")
    pair.act("detail", "ignored", kind="ignored")
    pair.act("restore", "Blade of Carnage")
    pair.act("start", "Copper Disc", random=False, minimum=10)
    pair.act("start", "Jade Reaver", random=True, minimum=1)
    bid, roll = pair.step("bids", raid.bids(first_roll))["active"]
    assert bid["entries"] == [["Bill", 12], ["Jim", 25]]
    assert roll["entries"] == [["Zoe", first_roll], ["Peter", 42], ["Bill", 42]]
    pair.act("time", "Copper Disc", minutes=1)
    pair.act("time", "Copper Disc", minutes=-1)
    pair.act("copy", "Copper Disc")
    assert not pair.act("toggle", 0)["ticks"][0]["raidtick"]
    assert pair.act("toggle", 0)["ticks"][0]["raidtick"]
    for roll in (False, True):
        pair.step(
            "population-roll" if roll else "population-counts",
            op="act",
            action=dict(
                type="population",
                adjusted=[["Good Guys", 0], ["Lineage", 1], ["Castle", 1], ["Kingdom", 2]],
                tick=None,
                roll=roll,
            ),
        )
    pair.act("copy_tick", 0)
    pair.act("detail", "Copper Disc", kind="bid")
    pair.act("detail", "Jade Reaver", kind="bid")
    pair.act("detail", 0, kind="attendance")
    pair.step("active", op="ui")
    saved = pair.step("close", op="quit")
    equal("restart", dict(saved, zone=None), pair.open())
    pair.step("followup", raid.FOLLOWUP)
    pair.act("complete", "Copper Disc")
    pair.act("complete", "Jade Reaver")
    pair.act("reopen", "Jade Reaver")
    pair.act("complete", "Jade Reaver")
    pair.act("copy", "Jade Reaver")
    pair.step("history", op="ui")
    pair.step("export", op="export")
    final = pair.step("quit", op="quit")
    assert len(final["ticks"]) == len(final["history"]) == 2 and not final["active"]
    assert final["history"][0]["entries"][-1] == ["Zoe", 35]
    copies = []
    for label, qt, rust in pair.steps:
        compare_step(label, qt, rust)
        if qt["clipboard"]:
            copies.append(qt["clipboard"])
    assert "/AUC ~Gratss Zoe on [Copper Disc] (35 DKP)!" in copies
    assert "/AUC ~Gratss Peter, Bill on [Jade Reaver] with 42 / 1111!" in copies
    assert len(copies) == 10
    print(f"{len(pair.steps)} raid checkpoints, {len(copies)} clipboard comparisons")


def main():
    if not __debug__:
        raise RuntimeError("Run without -O so assertions are active")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--no-browser", action="store_true", help="Skip Chromium UI comparisons")
    args = parser.parse_args()
    subprocess.run(
        ["cargo", "build", "--locked", "-p", "ninjalooter-runtime", "--example", "raid_probe"], cwd=ROOT, check=True
    )
    root = Path(tempfile.mkdtemp(prefix="parity-", dir=ROOT / "target"))
    print(root)
    original = original_python(root)
    dark = Pair(root / "dark")
    light = Pair(root / "light", original, light=True)
    boundary = Pair(root / "boundaries", original)
    with dark.stack, light.stack, boundary.stack, ThreadPoolExecutor(max_workers=3) as pool:
        # Unmodified master rejects zero. Keep that behavior visible in the boundary suite.
        jobs = [pool.submit(run, light, 7), pool.submit(run, dark, 0), pool.submit(run_boundaries, boundary)]
        for job in jobs:
            job.result()
    print(f"{len(boundary.steps)} boundary checkpoints")
    if not args.no_browser:
        for pair in (light, dark):
            (pair.root / "cases.json").write_text(json.dumps(pair.screens), encoding="utf-8")
            subprocess.run(["node", str(HERE / "screens.mjs"), str(pair.root)], cwd=ROOT, check=True)
            report(pair.root, pair.screens, pair.light)


if __name__ == "__main__":
    main()
