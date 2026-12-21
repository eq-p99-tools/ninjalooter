import io
import logging
import os

from ninjalooter.tests import base


class TestLogFrame(base.NLTestBase):
    def setUp(self) -> None:
        super().setUp()
        os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
        from PySide6.QtWidgets import QApplication

        self._app = QApplication.instance() or QApplication([])
        self._root = logging.getLogger()
        self._old_level = self._root.level
        self._console = logging.StreamHandler(io.StringIO())
        self._root.addHandler(self._console)
        self.addCleanup(self._root.removeHandler, self._console)
        from ninjalooter.ui.log_frame import LogFrame

        self.frame = LogFrame()

    def tearDown(self) -> None:
        self.frame.shutdown()
        self._root.setLevel(self._old_level)
        super().tearDown()

    def _flush(self) -> None:
        self._app.processEvents()

    def test_info_view_hides_debug_until_the_level_is_lowered(self):
        log = logging.getLogger("ninjalooter.tests.logtab")
        log.debug("hidden debug line")
        log.info("visible info line")
        self._flush()

        text = self.frame.log_text.toPlainText()
        self.assertIn("visible info line", text)
        self.assertNotIn("hidden debug line", text)

        self.frame.log_level_choice.setCurrentText("DEBUG")
        self._flush()
        text = self.frame.log_text.toPlainText()
        self.assertIn("hidden debug line", text)
        self.assertIn("visible info line", text)
        debug_at = text.index("hidden debug line")
        info_at = text.index("visible info line")
        self.assertLess(debug_at, info_at)

    def test_clear_drops_history_so_a_lower_level_does_not_bring_it_back(self):
        log = logging.getLogger("ninjalooter.tests.logtab")
        log.warning("wipe me")
        self._flush()
        self.assertIn("wipe me", self.frame.log_text.toPlainText())

        self.frame._on_clear()
        self.frame.log_level_choice.setCurrentText("DEBUG")
        self._flush()
        self.assertNotIn("wipe me", self.frame.log_text.toPlainText())

    def test_console_handler_keeps_the_configured_level(self):
        from ninjalooter import config

        self.assertEqual(config.LOG_LEVEL, self._console.level)
