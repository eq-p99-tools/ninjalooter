"""Drive the Python application offscreen over newline-delimited JSON.

Start in a disposable profile with its own INI and one EQ log. Wait for the
first poll reply before appending anything. Each poll lets the real ParseThread
read one batch and dispatch its handlers, then pumps queued Qt signals.
"""

import json
import logging
import os
import sys
import threading
from contextlib import ExitStack, redirect_stdout
from pathlib import Path
from unittest.mock import patch

from raid import RELEASE

ROOT = Path(sys.argv[1]).resolve(strict=True)
sys.path.insert(0, str(ROOT))
os.environ["QT_QPA_PLATFORM"] = "offscreen"

from PySide6.QtCore import Qt  # noqa: E402
from PySide6.QtWidgets import QApplication, QSystemTrayIcon  # noqa: E402


class Checkpoints:
    """Replace only logparse's polling delay, leaving all reads and parsing intact."""

    def __init__(self):
        self.parked = threading.Event()
        self.resume = threading.Event()

    def sleep(self, _delay):
        self.parked.set()
        self.resume.wait()
        self.resume.clear()

    def wait(self, parser):
        if not self.parked.wait(timeout=15) or not parser.is_alive():
            raise RuntimeError("Python parser did not reach its next log checkpoint")

    def advance(self, parser):
        self.parked.clear()
        self.resume.set()
        self.wait(parser)


def serve(profile, output):
    if not profile.is_absolute() or profile.resolve() == ROOT:
        raise ValueError("Expected an absolute path to a disposable test profile")
    profile = profile.resolve(strict=True)
    os.chdir(profile)
    logfile = Path("Logs/eqlog_Adam_P1999Green.txt").resolve(strict=True)
    if not logfile.is_relative_to(profile) or not Path("ninjalooter.ini").is_file():
        raise ValueError("Expected a private log and ninjalooter.ini in the test profile")

    app = QApplication([])
    # Import after chdir. The original app reads and may write its INI at import.
    from qt_actions import ProbeActions  # noqa: PLC0415

    from ninjalooter import config, extra_data, logparse, utils  # noqa: PLC0415
    from ninjalooter.ui.changelog_frame import ChangelogFrame  # noqa: PLC0415
    from ninjalooter.ui.theme import apply_app_theme  # noqa: PLC0415
    from ninjalooter.ui.window import MainWindow  # noqa: PLC0415

    if not Path(config.__file__).resolve().is_relative_to(ROOT):
        raise RuntimeError("Wrong Python reference loaded")
    apply_app_theme(app, dark_mode=config.DARK_MODE)
    config.CONFIRM_EXIT = False
    config.LOG_DIRECTORY = str(logfile.parent)
    actual, _ = utils.get_latest_logfile(config.LOG_DIRECTORY)
    if not actual or Path(actual).resolve() != logfile:
        raise ValueError("The active log must be eqlog_Adam_P1999Green.txt")
    checkpoints = Checkpoints()
    errors = []
    state = Path(config.SAVE_STATE_FILE)
    with ExitStack() as stack:
        stack.enter_context(patch.object(logparse, "time", checkpoints))
        stack.enter_context(patch.object(logparse.ParseThread, "_restart"))
        stack.enter_context(patch.object(MainWindow, "_start_log_observer"))
        stack.enter_context(patch.object(MainWindow, "_show_tray_notification"))
        stack.enter_context(patch.object(QSystemTrayIcon, "show"))
        stack.enter_context(
            patch.object(ChangelogFrame, "_load_releases", lambda frame: frame._on_fetch_finished([RELEASE]))
        )
        stack.enter_context(patch("ninjalooter.ui.window.apply_windows_window_frame"))
        stack.enter_context(patch("ninjalooter.ui.window.AlertSoundPlayer"))
        stack.enter_context(patch.object(sys, "excepthook", lambda _, exc, _tb: errors.append(str(exc))))
        # Parser errors are normally logged and swallowed so monitoring can continue.
        # Make the failing command visible in the differential test instead.
        handler = logging.Handler(level=logging.ERROR)
        handler.emit = lambda record: errors.append(record.getMessage())
        logging.getLogger().addHandler(handler)
        stack.callback(logging.getLogger().removeHandler, handler)
        actions = stack.enter_context(ProbeActions())
        extra_data.apply_custom_overrides()
        utils.load_state()
        stack.callback(utils.clear_alerts)
        window = MainWindow()
        window.setAttribute(Qt.WidgetAttribute.WA_DontShowOnScreen)
        window.show()
        parser = config.PARSER_THREAD

        def close():
            # Unblock the reader before MainWindow.closeEvent joins its thread.
            parser.abort()
            checkpoints.resume.set()
            if not window.close() or parser.is_alive():
                raise RuntimeError("The Python app did not shut down cleanly")

        try:
            checkpoints.wait(parser)
            for line in sys.stdin:
                quitting = False
                try:
                    command = json.loads(line)
                    op = command["op"]
                    checkpoints.advance(parser)
                    app.processEvents()
                    ui = {}
                    if op in ("act", "export", "ui"):
                        ui = actions.perform(window, command) or {}
                    elif op == "quit":
                        quitting = True
                        close()
                    elif op != "poll":
                        raise ValueError(f"Unknown Qt probe operation: {op}")
                    app.processEvents()
                    if not quitting:
                        utils.flush_store_state()
                    if errors:
                        raise RuntimeError("; ".join(errors))
                    snapshot = json.loads(state.read_text())
                    if snapshot != json.loads(json.dumps(utils._capture_state(), cls=utils.JSONEncoder)):
                        raise RuntimeError("Python state on disk differs from live raid")
                    response = {
                        "snapshot": snapshot,
                        "clipboard": actions.clipboard,
                        "alerts": actions.alerts,
                        "ui": ui,
                    }
                except Exception as exc:
                    response = {"error": f"{type(exc).__name__}: {exc}"}
                print(json.dumps(response), file=output, flush=True)
                actions.clipboard = None
                actions.alerts.clear()
                errors.clear()
                if quitting:
                    break
        finally:
            if parser.is_alive():
                close()


if __name__ == "__main__":
    logging.basicConfig(level=logging.WARNING)
    for handler in logging.getLogger().handlers:
        handler.setLevel(logging.WARNING)
    sys.stdin.reconfigure(encoding="utf-8")
    stream = sys.stdout
    with redirect_stdout(sys.stderr):
        try:
            serve(Path(sys.argv[2]), stream)
        except Exception as error:
            print(json.dumps({"error": f"{type(error).__name__}: {error}"}), file=stream, flush=True)
            sys.exit(1)
