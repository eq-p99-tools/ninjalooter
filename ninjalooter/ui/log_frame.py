"""In-app log viewer.

Copied from the SSO Proxy Logs tab: a level filter, per-level ring buffers,
and colored lines. Records are captured at DEBUG and the combo box chooses
how much of that history is shown.
"""

from __future__ import annotations

import logging
from collections import deque
from heapq import merge as _heapmerge

from PySide6.QtCore import QObject, Qt, Signal, Slot
from PySide6.QtGui import QFont, QTextCharFormat, QTextCursor
from PySide6.QtWidgets import (
    QCheckBox,
    QComboBox,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QTextEdit,
    QVBoxLayout,
    QWidget,
)

from ninjalooter import config
from ninjalooter.ui.theme import semantic

_LOG_LEVEL_NAMES = ["DEBUG", "INFO", "WARNING", "ERROR", "CRITICAL"]
_LEVELS = (logging.DEBUG, logging.INFO, logging.WARNING, logging.ERROR, logging.CRITICAL)


def _bucket(levelno: int) -> int:
    for lvl in reversed(_LEVELS):
        if levelno >= lvl:
            return lvl
    return _LEVELS[0]


class _LogEmitBridge(QObject):
    """Marshals logging.Handler.emit from arbitrary threads to the GUI thread."""

    record_received = Signal(str, int)

    def __init__(self, parent=None):
        super().__init__(parent)
        self._handler: QtLogHandler | None = None
        self.record_received.connect(self._deliver, Qt.ConnectionType.QueuedConnection)

    def attach(self, handler: QtLogHandler) -> None:
        self._handler = handler

    def post(self, msg: str, levelno: int) -> None:
        self.record_received.emit(msg, levelno)

    @Slot(str, int)
    def _deliver(self, msg: str, levelno: int) -> None:
        if self._handler is not None:
            self._handler.on_record(msg, levelno)


class QtLogHandler(logging.Handler):
    """Logging handler with per-level ring buffers and colored QTextEdit output."""

    MAX_PER_LEVEL = 5_000
    MAX_DISPLAY_CHARS = 500_000

    def __init__(
        self, text_edit: QTextEdit, auto_scroll_cb: QCheckBox, level_choice: QComboBox, bridge: _LogEmitBridge
    ):
        super().__init__(level=logging.DEBUG)
        self._text_edit = text_edit
        self._auto_scroll_cb = auto_scroll_cb
        self._level_choice = level_choice
        self._bridge = bridge
        self._buffers: dict[int, deque[tuple[int, str, int]]] = {
            lvl: deque(maxlen=self.MAX_PER_LEVEL) for lvl in _LEVELS
        }
        self._seq = 0
        self.setFormatter(
            logging.Formatter(
                "%(asctime)s [%(levelname)-8s] %(name)s: %(message)s",
                datefmt="%H:%M:%S",
            )
        )
        bridge.attach(self)

    @property
    def display_level(self) -> int:
        name = self._level_choice.currentText()
        return getattr(logging, name, logging.INFO)

    def emit(self, record: logging.LogRecord) -> None:
        try:
            self._bridge.post(self.format(record), record.levelno)
        except Exception:
            self.handleError(record)

    def on_record(self, msg: str, levelno: int) -> None:
        self._seq += 1
        self._buffers[_bucket(levelno)].append((self._seq, msg, levelno))
        if levelno >= self.display_level:
            self._write_line(msg, levelno)

    def _write_line(self, msg: str, levelno: int) -> None:
        ctrl = self._text_edit
        auto = self._auto_scroll_cb.isChecked()
        scrollbar = ctrl.verticalScrollBar()
        kept = scrollbar.value()
        colour = semantic.log_level_colors.get(levelno, semantic.log_level_colors[logging.INFO])

        cursor = ctrl.textCursor()
        cursor.movePosition(QTextCursor.MoveOperation.End)
        fmt = QTextCharFormat()
        fmt.setForeground(colour)
        cursor.setCharFormat(fmt)
        cursor.insertText(msg + "\n")
        self._trim_display()

        if auto:
            scrollbar.setValue(scrollbar.maximum())
        else:
            scrollbar.setValue(kept)

    def _trim_display(self) -> None:
        doc = self._text_edit.document()
        extra = doc.characterCount() - self.MAX_DISPLAY_CHARS
        if extra <= 0:
            return
        cursor = QTextCursor(doc)
        cursor.movePosition(QTextCursor.MoveOperation.Start)
        cursor.movePosition(QTextCursor.MoveOperation.NextCharacter, QTextCursor.MoveMode.KeepAnchor, extra)
        cursor.removeSelectedText()

    def refilter(self) -> None:
        """Re-render the display by merging per-level buffers chronologically."""
        ctrl = self._text_edit
        display_level = self.display_level
        merged = _heapmerge(*(buf for lvl, buf in self._buffers.items() if lvl >= display_level))

        ctrl.clear()
        for _seq, msg, levelno in merged:
            colour = semantic.log_level_colors.get(levelno, semantic.log_level_colors[logging.INFO])
            cursor = ctrl.textCursor()
            cursor.movePosition(QTextCursor.MoveOperation.End)
            fmt = QTextCharFormat()
            fmt.setForeground(colour)
            cursor.setCharFormat(fmt)
            cursor.insertText(msg + "\n")
        self._trim_display()

        if self._auto_scroll_cb.isChecked():
            scrollbar = ctrl.verticalScrollBar()
            scrollbar.setValue(scrollbar.maximum())
        else:
            ctrl.moveCursor(QTextCursor.MoveOperation.Start)

    def clear_buffer(self) -> None:
        for buf in self._buffers.values():
            buf.clear()
        self._seq = 0
        self._text_edit.clear()


def _make_log_text_edit(parent: QWidget, word_wrap: bool) -> QTextEdit:
    te = QTextEdit(parent)
    te.setReadOnly(True)
    te.setFont(QFont("Consolas", 9))
    if word_wrap:
        te.setLineWrapMode(QTextEdit.LineWrapMode.WidgetWidth)
    else:
        te.setLineWrapMode(QTextEdit.LineWrapMode.NoWrap)
    return te


class LogFrame(QWidget):
    """Logs tab: level, auto-scroll, word wrap, and clear."""

    def __init__(self, parent=None):
        super().__init__(parent)
        layout = QVBoxLayout(self)
        controls = QHBoxLayout()

        self.log_auto_scroll_cb = QCheckBox("Auto-scroll")
        self.log_auto_scroll_cb.setChecked(True)
        controls.addWidget(self.log_auto_scroll_cb)

        self.log_word_wrap_cb = QCheckBox("Word wrap")
        self.log_word_wrap_cb.setChecked(False)
        self.log_word_wrap_cb.toggled.connect(self._on_word_wrap)
        controls.addWidget(self.log_word_wrap_cb)

        controls.addWidget(QLabel("Level:"))
        self.log_level_choice = QComboBox()
        self.log_level_choice.addItems(_LOG_LEVEL_NAMES)
        self.log_level_choice.setCurrentText("INFO")
        self.log_level_choice.currentIndexChanged.connect(self._on_level_changed)
        controls.addWidget(self.log_level_choice)

        clear_btn = QPushButton("Clear")
        clear_btn.clicked.connect(self._on_clear)
        controls.addWidget(clear_btn)
        controls.addStretch()
        layout.addLayout(controls)

        self.log_text = _make_log_text_edit(self, word_wrap=False)
        layout.addWidget(self.log_text, 1)

        self._bridge = _LogEmitBridge(self)
        self._handler = QtLogHandler(self.log_text, self.log_auto_scroll_cb, self.log_level_choice, self._bridge)
        self._installed = False
        self.install()

    def install(self) -> None:
        if self._installed:
            return
        root = logging.getLogger()
        for handler in root.handlers:
            if isinstance(handler, logging.StreamHandler) and handler.level == logging.NOTSET:
                handler.setLevel(config.LOG_LEVEL)
        if root.level > logging.DEBUG:
            root.setLevel(logging.DEBUG)
        root.addHandler(self._handler)
        self._installed = True

    def shutdown(self) -> None:
        if self._installed:
            logging.getLogger().removeHandler(self._handler)
            self._installed = False

    def refilter(self) -> None:
        self._handler.refilter()

    def _on_level_changed(self, _index: int = 0) -> None:
        self._handler.refilter()

    def _on_clear(self) -> None:
        self._handler.clear_buffer()

    def _on_word_wrap(self, checked: bool) -> None:
        layout = self.layout()
        idx = layout.indexOf(self.log_text)
        layout.removeWidget(self.log_text)
        self.log_text.deleteLater()
        self.log_text = _make_log_text_edit(self, word_wrap=checked)
        layout.insertWidget(idx, self.log_text, 1)
        self._handler._text_edit = self.log_text
        self._handler.refilter()
