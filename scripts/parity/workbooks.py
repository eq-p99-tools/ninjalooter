"""Compare the contents of the two application-generated XLSX exports."""

import math
import posixpath
import xml.etree.ElementTree as ET
from datetime import datetime
from pathlib import Path
from zipfile import ZipFile


def _text(node):
    # Plain text and rich-text runs may be encoded differently by each writer.
    return "".join(part.text or "" for part in node.iterfind(".//{*}t"))


def _value(cell, strings):
    raw = cell.findtext("{*}v")
    kind = cell.get("t", "n")
    formula = cell.findtext("{*}f")
    if formula is not None:
        return ("formula", formula, raw)
    if kind == "inlineStr":
        return _text(cell)
    if raw is None:
        return None
    if kind == "s":
        return strings[int(raw)]
    if kind == "n":
        return float(raw)
    return (kind, raw)


def _read(path):
    with ZipFile(path) as archive:
        strings = []
        if "xl/sharedStrings.xml" in archive.namelist():
            strings = [_text(item) for item in ET.fromstring(archive.read("xl/sharedStrings.xml"))]
        links = ET.fromstring(archive.read("xl/_rels/workbook.xml.rels"))
        targets = {link.attrib["Id"]: link.attrib["Target"] for link in links}
        workbook = ET.fromstring(archive.read("xl/workbook.xml"))
        sheets = {}
        for sheet in workbook.iterfind(".//{*}sheet"):
            rel = sheet.attrib["{http://schemas.openxmlformats.org/officeDocument/2006/relationships}id"]
            target = posixpath.normpath(posixpath.join("xl", targets[rel])).lstrip("/")
            cells = {}
            for cell in ET.fromstring(archive.read(target)).iterfind(".//{*}c"):
                value = _value(cell, strings)
                if value is not None and value != "":
                    cells[cell.attrib["r"]] = value
            sheets[sheet.attrib["name"]] = cells
        return sheets


def _same_loot(qt, rust):
    """Ignore only the clock skew of consecutive, live Complete clicks."""
    if not isinstance(qt, str) or not isinstance(rust, str):
        return False
    prefix = "] You say, 'LOOT:  "
    left, sep, qt_loot = qt.partition(prefix)
    right, _, rust_loot = rust.partition(prefix)
    if not sep or qt_loot != rust_loot:
        return False
    fmt = "[%a %b %d %H:%M:%S %Y"
    try:
        delta = datetime.strptime(left, fmt) - datetime.strptime(right, fmt)
    except ValueError:
        return False
    return abs(delta.total_seconds()) <= 2


def compare_books(qt_dir, rust_dir):
    """Return nonempty cell counts, comparing sheet order, addresses, types and values."""
    counts = {}
    for name in ("excel.xlsx", "eqdkp.xlsx"):
        qt = _read(Path(qt_dir) / name)
        rust = _read(Path(rust_dir) / name)
        if list(qt) != list(rust):
            raise AssertionError(f"{name} sheets: Qt {list(qt)!r}, Rust {list(rust)!r}")
        counts[name] = 0
        for title, cells in qt.items():
            other = rust[title]
            for address in dict.fromkeys([*cells, *other]):
                expected, actual = cells.get(address), other.get(address)
                if expected == actual:
                    continue
                # The two writers serialize Excel date fractions at different
                # precision. 1e-10 days is under 9 microseconds, far below a log second.
                if isinstance(expected, float) and isinstance(actual, float):
                    tolerance = 1e-10
                    if (
                        name == "excel.xlsx"
                        and title == "Completed Auctions"
                        and address.startswith("A")
                        and address[1:].isdigit()
                    ):
                        tolerance += 2 / 86400
                    if math.isclose(expected, actual, rel_tol=0, abs_tol=tolerance):
                        continue
                if name == "eqdkp.xlsx" and _same_loot(expected, actual):
                    continue
                raise AssertionError(f"{name} {title!r}!{address}: Qt {expected!r}, Rust {actual!r}")
            counts[name] += len(cells)
    return counts
