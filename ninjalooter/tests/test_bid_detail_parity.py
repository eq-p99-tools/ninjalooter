"""Exercise the original Qt bid editor against the shared Rust port fixture."""

import json
import os
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtCore import Qt, QTimer
from PySide6.QtTest import QTest
from PySide6.QtWidgets import QApplication, QDialog, QDialogButtonBox, QLineEdit, QPushButton, QSpinBox

from ninjalooter import models
from ninjalooter.ui.bidding_frame import BidDetailWindow

APP = QApplication.instance() or QApplication([])
REFERENCE = json.loads((Path(__file__).parent / "fixtures" / "bid_detail.json").read_text(encoding="utf-8"))
START = "2020-08-16T22:51:00"


def _click(window, label):
    button = next(b for b in window.findChildren(QPushButton) if b.text() == label)
    QTest.mouseClick(button, Qt.MouseButton.LeftButton)


def _add(window, amount, button):
    # Run inside QDialog.exec(). Always close the modal and report errors back
    # to unittest instead of letting Qt swallow an exception in the callback.
    errors = []

    def interact(dialog):
        try:
            player = dialog.findChild(QLineEdit, options=Qt.FindChildOption.FindDirectChildrenOnly)
            QTest.keyClicks(player, "Tim")
            dialog.findChild(QSpinBox).setValue(amount)
            QTest.mouseClick(dialog.findChild(QDialogButtonBox).button(button), Qt.MouseButton.LeftButton)
        except Exception as exc:
            errors.append(exc)
        finally:
            if dialog.isVisible():
                dialog.reject()

    class AddDialog(QDialog):
        def exec(self):
            # Bind to this dialog, even if Qt has other hidden windows from earlier tests.
            QTimer.singleShot(0, lambda: interact(self))
            return super().exec()

    with patch("ninjalooter.ui.bidding_frame.QDialog", AddDialog):
        _click(window, "Add")
    if errors:
        raise errors[0]


def _edit(table, row, column, value):
    point = table.visualItemRect(table.item(row, column)).center()
    QTest.mouseClick(table.viewport(), Qt.MouseButton.LeftButton, pos=point)
    QTest.mouseDClick(table.viewport(), Qt.MouseButton.LeftButton, pos=point)
    editor = next(edit for edit in table.findChildren(QLineEdit) if edit.isVisible())
    editor.selectAll()
    QTest.keyClicks(editor, value)
    QTest.keyClick(editor, Qt.Key.Key_Return)
    APP.processEvents()


class TestBidDetailParity(unittest.TestCase):
    def test_dkp(self):
        item = models.ItemDrop("Belt of Iniquity", "Jim", START)
        auction = models.DKPAuction(item, "VCR", bids={10: "Bill", 25: "Mary"}, start_time=START)
        self._exercise(auction, "dkp", amount=45, revised=23, player_column=1)

    def test_roll_including_zero(self):
        item = models.ItemDrop("Platinum Disc", "Tim", START)
        auction = models.RandomAuction(item, rolls={"Jim": 0, "Ogey": 806}, number=1111, start_time=START)
        self._exercise(auction, "roll", amount=500, revised=888, player_column=0)

    @patch("ninjalooter.ui.bidding_frame.apply_windows_window_frame")
    @patch("ninjalooter.ui.bidding_frame.utils.store_state")
    def _exercise(self, auction, kind, save, _frame, *, amount, revised, player_column):
        expected = REFERENCE[kind]
        listing = Mock()
        window = BidDetailWindow(auction, listing)
        self.addCleanup(window.deleteLater)
        self.addCleanup(window.close)
        APP.processEvents()
        table = window._table
        self.assertEqual(window.windowTitle(), expected["title"])
        self.assertEqual([window.width(), window.height()], expected["size"])
        self.assertEqual(
            [table.horizontalHeaderItem(i).text() for i in range(table.columnCount())], expected["columns"]
        )

        def check(stage):
            rows = [[table.item(i, j).text() for j in range(table.columnCount())] for i in range(table.rowCount())]
            self.assertEqual(rows, expected[stage], stage)

        def find_player(name):
            return next(i for i in range(table.rowCount()) if table.item(i, player_column).text() == name)

        check("initial")
        _add(window, amount, QDialogButtonBox.StandardButton.Cancel)
        check("cancel")
        save.assert_not_called()
        _add(window, amount, QDialogButtonBox.StandardButton.Ok)
        check("add")
        _edit(table, find_player("Tim"), player_column, "Sam")
        check("rename")
        _edit(table, find_player("Sam"), 1 - player_column, str(revised))
        check("edit")
        point = table.visualItemRect(table.item(find_player("Sam"), 0)).center()
        QTest.mouseClick(table.viewport(), Qt.MouseButton.LeftButton, pos=point)
        _click(window, "Remove")
        check("remove")
        self.assertEqual(save.call_count, 4)
        self.assertEqual(listing.object_model.refresh_object.call_count, 4)
