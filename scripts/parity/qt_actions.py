"""Exercise legacy GUI actions in the disposable offscreen Python parity probe."""

import os
from contextlib import ExitStack
from pathlib import Path
from unittest.mock import patch

from PySide6.QtCore import QModelIndex, QPoint, Qt
from PySide6.QtGui import QFont, QFontDatabase
from PySide6.QtTest import QTest
from PySide6.QtWidgets import (
    QAbstractButton,
    QApplication,
    QComboBox,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPushButton,
    QSpinBox,
    QTableView,
    QTextEdit,
    QTreeView,
    QWidget,
)

from ninjalooter import config, utils
from ninjalooter.app_signals import signals
from ninjalooter.ui.attendance_frame import AttendanceDetailWindow
from ninjalooter.ui.bidding_frame import BidDetailWindow, IgnoredItemsWindow

LEFT = Qt.MouseButton.LeftButton
DETAILS = (BidDetailWindow, IgnoredItemsWindow, AttendanceDetailWindow)


def _tab(window, page):
    tabs = window._notebook
    bar = tabs.tabBar()
    QTest.mouseClick(bar, LEFT, pos=bar.tabRect(tabs.indexOf(page)).center())
    QApplication.processEvents()
    if tabs.currentWidget() is not page:
        raise RuntimeError(f"Cannot show {type(page).__name__}")


def _click(button):
    if not button.isVisible() or not button.isEnabled():
        raise RuntimeError(f"Unavailable control {button.text()!r}")
    QTest.mouseClick(button, LEFT)
    QApplication.processEvents()


def _press(scope, text):
    (button,) = [b for b in scope.findChildren(QPushButton) if b.text() == text and b.isVisible()]
    _click(button)


def _cell(view, index, double=False):
    view.scrollTo(index)
    QApplication.processEvents()
    point = view.visualRect(index).center()
    if not view.isVisible() or view.indexAt(point) != index:
        raise RuntimeError(f"Cannot click table row {index.row()}")
    QTest.mouseClick(view.viewport(), LEFT, pos=point)
    if double:
        QTest.mouseDClick(view.viewport(), LEFT, pos=point)
    QApplication.processEvents()


def _select(view, target, double=False):
    # Find the visible proxy row. Header sorting and filters can change its index.
    for row in range(view.model().rowCount()):
        index = view.model().index(row, 0)
        source = view.proxy_model.mapToSource(index) if view.proxy_model else index
        if view.object_model.get_object(source.row()) is target:
            _cell(view, index, double)
            if not double and view.get_selected_object() is not target:
                raise RuntimeError("Wrong row selected")
            return
    raise ValueError("Requested item is not visible in the table")


def _find(items, key):
    for obj in items:
        item = getattr(obj, "item", obj)
        if key in (item.name, str(item.uuid)):
            return obj
    raise ValueError(f"No item named {key!r}")


def _set(spinner, value):
    spinner.setValue(value)
    if spinner.value() != value:
        raise ValueError(f"Value {value} outside {spinner.minimum()}..{spinner.maximum()}")


def _rows(view, parent=QModelIndex()):
    model = view.model()
    for row in range(model.rowCount(parent)):
        if isinstance(view, QTreeView):
            if view.isRowHidden(row, parent):
                continue
        elif view.isRowHidden(row):
            continue
        yield model.index(row, 0, parent)
        if isinstance(view, QTreeView) and view.isExpanded(model.index(row, 0, parent)):
            yield from _rows(view, model.index(row, 0, parent))


def _table(view):
    model = view.model()
    columns = [i for i in range(model.columnCount()) if not view.isColumnHidden(i)]
    headers = [str(model.headerData(i, Qt.Orientation.Horizontal) or "") for i in columns]
    rows = []
    selected = []
    visible = 0
    height = None
    for index in _rows(view):
        if view.selectionModel().rowIntersectsSelection(index.row(), index.parent()):
            selected.append(len(rows))
        row = [index.siblingAtColumn(i).data() for i in columns]
        rows.append(["" if cell is None else str(cell) for cell in row])
        rect = view.visualRect(index)
        if rect.isValid():
            height = height or rect.height()
            visible += int(rect.top() >= 0 and rect.bottom() < view.viewport().height())
    return {"headers": headers, "rows": rows, "selected": selected, "row_height": height, "visible_rows": visible}


def _capture(root, page, title, filename):
    QApplication.processEvents()
    if not root.grab().save(str(filename)):
        raise RuntimeError(f"Could not capture {filename}")
    tables, controls = [], []
    for widget in page.findChildren(QWidget):
        if not widget.isVisible() or widget.window() is not root:
            continue
        pos = widget.mapTo(root, QPoint(0, 0))
        data = {"type": type(widget).__name__, "geometry": [pos.x(), pos.y(), widget.width(), widget.height()]}
        if isinstance(widget, (QTableView, QTreeView)):
            tables.append({**data, **_table(widget)})
            continue
        if isinstance(widget, QComboBox):
            data["text"] = widget.currentText()
            data["options"] = [widget.itemText(i) for i in range(widget.count())]
        elif isinstance(widget, QTextEdit):
            data["text"] = widget.toPlainText()
        elif isinstance(widget, QLineEdit) and not isinstance(widget.parent(), QSpinBox):
            data["text"] = widget.text()
            data["placeholder"] = widget.placeholderText()
        elif isinstance(widget, (QLabel, QAbstractButton, QSpinBox)):
            data["text"] = widget.text()
            if isinstance(widget, QAbstractButton) and widget.isCheckable():
                data["checked"] = widget.isChecked()
        else:
            continue
        data["enabled"] = widget.isEnabled()
        controls.append(data)

    def position(item):
        x, y, _, _ = item["geometry"]
        return y, x

    return {
        "title": title,
        "size": [root.width(), root.height()],
        "screenshot": filename.as_posix(),
        "controls": sorted(controls, key=position),
        "tables": sorted(tables, key=position),
    }


def _details(window):
    return [w for w in window.findChildren(QWidget) if isinstance(w, DETAILS) and w.isVisible()]


def _ui(window, include_tabs):
    # Each call, including calls after restarting the probe, keeps its own images.
    n = 1
    while (folder := Path(f"qt-ui-{n:03d}")).exists():
        n += 1
    folder.mkdir()
    result = {}
    if include_tabs:
        tabs = window._notebook
        previous = tabs.currentWidget()
        result["tabs"] = []
        try:
            for i in range(tabs.count()):
                page = tabs.widget(i)
                if page is window.raidgroups_frame:
                    continue
                _tab(window, page)
                result["tabs"].append(_capture(window, page, tabs.tabText(i), folder / f"tab-{i}.png"))
        finally:
            _tab(window, previous)
    result["details"] = [
        _capture(w, w, w.windowTitle(), folder / f"detail-{i}.png") for i, w in enumerate(_details(window))
    ]
    return result


def _ignored(window):
    if not any(isinstance(w, IgnoredItemsWindow) for w in _details(window)):
        window._menu_bar._show_ignored_action.trigger()
        QApplication.processEvents()
    return next(w for w in _details(window) if isinstance(w, IgnoredItemsWindow))


def _bid(window, action):
    frame = window.bidding_frame
    _tab(window, frame)
    kind, key = action["type"], action.get("id")
    if kind in ("start", "ignore"):
        _select(frame.pending_list, _find(config.PENDING_AUCTIONS, key))
        if kind == "ignore":
            _press(frame, "Ignore")
        else:
            if action.get("minimum") is not None:
                _set(frame.min_dkp_spinner, action["minimum"])
            _press(frame, "Roll" if action["random"] else "DKP Bid")
        return
    if kind == "restore":
        _select(_ignored(window).ignored_list, _find(config.IGNORED_AUCTIONS, key), True)
        return
    active = config.ACTIVE_AUCTIONS.values()
    history = config.HISTORICAL_AUCTIONS.values()
    historical = kind == "reopen" or action.get("history", False)
    if kind in ("copy", "detail") and not historical:
        historical = not any(key in (obj.item.name, str(obj.item.uuid)) for obj in active)
    view = frame.history_list if historical else frame.active_list
    target = _find(history if historical else active, key)
    if kind == "detail":
        _select(view, target, True)
        if not any(isinstance(w, BidDetailWindow) and w._item is target for w in _details(window)):
            raise RuntimeError("Double click did not open Bid Detail")
    else:
        _select(view, target)
        if kind == "time":
            _set(frame.time_spinner, abs(action["minutes"]))
            _press(frame, "+" if action["minutes"] > 0 else "-")
        elif kind == "copy":
            _press(frame, "Copy Text" if historical else "Copy Bid")
        elif kind == "complete":
            _press(frame, "Complete")
        elif kind == "reopen":
            _press(view.parentWidget(), "Undo")
        else:
            raise ValueError(f"Unsupported bid command {kind}")


def _attendance(window, action):
    frame = window.attendance_frame
    _tab(window, frame)
    tick = config.ATTENDANCE_LOGS[int(action["id"])]
    if not tick.raidtick and frame.raidtick_only_cb.isChecked():
        _click(frame.raidtick_only_cb)
    kind = action["type"]
    buttons = {
        "copy_tick": "Copy Tick",
        "toggle": "Toggle RaidTick",
    }
    if kind in buttons:
        _select(frame.attendance_list, tick)
        _press(frame, buttons[kind])
        return
    _select(frame.attendance_list, tick, True)
    if not any(isinstance(w, AttendanceDetailWindow) and w._item is tick for w in _details(window)):
        raise RuntimeError("Double click did not open Attendance Record")


def _population(window, action):
    frame = window.population_frame
    _tab(window, frame)
    tick = action.get("tick")
    source = 0 if tick is None else len(config.ATTENDANCE_LOGS) - int(tick)
    if not 0 <= source < frame._source_combo.count() or (source == 0 and tick is not None):
        raise ValueError("Population source out of range")
    frame._source_combo.setCurrentIndex(source)
    _press(frame, "Reset")
    base = frame._effective_pops()
    for name, count in action.get("adjusted", []):
        _set(frame._alliance_spinners[name], count - base.get(name, 0))
    _press(frame, "Copy Roll Text" if action["roll"] else "Copy Populations")


class ProbeActions(ExitStack):
    """Capture actual Qt notifications and isolate both clipboard APIs before app startup."""

    def __init__(self):
        super().__init__()
        # Qt's offscreen Windows backend has no system fonts by default.
        if os.name == "nt" and "Segoe UI" not in QFontDatabase.families():
            fonts = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
            for name in ("segoeui", "segoeuib", "consola", "arial", "seguisym"):
                QFontDatabase.addApplicationFont(str(fonts / f"{name}.ttf"))
            QApplication.setFont(QFont("Segoe UI", 9))
        self.clipboard = None
        self.alerts = []
        self.enter_context(patch.object(utils, "to_clipboard", self._copy))
        clipboard = self.enter_context(patch.object(QApplication, "clipboard"))
        clipboard.return_value.setText.side_effect = self._copy
        self.enter_context(patch.object(QMessageBox, "critical", side_effect=self._error))
        self.enter_context(patch.object(QMessageBox, "warning", side_effect=self._error))
        self.enter_context(patch.object(QMessageBox, "information", return_value=QMessageBox.StandardButton.Ok))
        self.enter_context(patch.object(QMessageBox, "question", return_value=QMessageBox.StandardButton.Ok))
        self.enter_context(patch("ninjalooter.ui.bidding_frame.apply_windows_window_frame"))
        self.enter_context(patch("ninjalooter.ui.attendance_frame.apply_windows_window_frame"))
        signals.alert.connect(self._alert)
        self.callback(signals.alert.disconnect, self._alert)

    def _copy(self, text):
        self.clipboard = text

    @staticmethod
    def _error(_parent, title, message, *_):
        raise RuntimeError(f"{title}: {message}")

    def _alert(self, title, message, _msec):
        kind = {
            "New Drops Detected": "new_drop",
            "RaidTick Recorded": "new_raidtick",
            "Auction Ending Soon": "auction_expiring",
        }.get(title, "")
        if title.startswith("RaidTick Reminder #"):
            kind = "raidtick_reminder"
        self.alerts.append({"kind": kind, "title": title, "message": message})

    def perform(self, window, command):
        if command["op"] == "ui":
            return _ui(window, True)
        if command["op"] == "export":
            if not utils.export_to_excel("excel.xlsx"):
                raise RuntimeError("Excel export failed")
            if not utils.export_to_eqdkp("eqdkp.xlsx"):
                raise RuntimeError("EQDKP export failed")
            return None
        action = command["action"]
        kind = action["type"]
        if kind == "detail":
            if action["kind"] == "ignored":
                _ignored(window)
            elif action["kind"] == "attendance":
                _attendance(window, action)
            elif action["kind"] == "bid":
                _bid(window, action)
            else:
                raise ValueError(f"Unknown detail {action['kind']}")
            return _ui(window, False)
        if kind in ("copy_tick", "toggle"):
            _attendance(window, action)
        elif kind == "population":
            _population(window, action)
        else:
            _bid(window, action)
        return None
