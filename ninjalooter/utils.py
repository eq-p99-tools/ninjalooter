# pylint: disable=too-many-locals,too-many-branches

import collections
import csv
import datetime
import http
import inspect
import json
import os
import re
import tempfile
import threading
import webbrowser

import dateutil.parser
import pyperclip
import pytz
import requests
import xlsxwriter
import xlsxwriter.exceptions
from ahocorapy import keywordtree

from ninjalooter import config, logger, models
from ninjalooter.app_signals import signals

# This is the app logger, not related to EQ logs
LOG = logger.getLogger(__name__)

RE_EQ_LOGFILE = re.compile(r".*_(.*)_.*\.txt")
RE_EQ_LOGFILE_FULL = re.compile(r"eqlog_(.+?)_(.+)\.txt", re.IGNORECASE)
RE_TIMESTAMP = re.compile(config.TIMESTAMP)
BID_NUMBER_MATCHER = re.compile(r"\d+(?!nd)")
LOG.info("Project working directory: %s", config.PROJECT_DIR)


def ignore_pending_item(item: models.ItemDrop) -> None:
    config.IGNORED_AUCTIONS.append(item)
    config.PENDING_AUCTIONS.remove(item)


def start_auction_dkp(item: models.ItemDrop, alliance="") -> models.DKPAuction:
    names = (item.name() for item in config.ACTIVE_AUCTIONS.values())
    if item.name in names:
        LOG.warning("Item %s already pending bid, not starting another.", item.name)
        return None
    auc = models.DKPAuction(item, alliance)
    config.PENDING_AUCTIONS.remove(item)
    config.ACTIVE_AUCTIONS[item.uuid] = auc
    LOG.info("Started DKP bid for item: %s", item)
    return auc


def start_auction_random(item: models.ItemDrop) -> models.RandomAuction:
    names = (item.name() for item in config.ACTIVE_AUCTIONS.values())
    if item.name in names:
        LOG.warning("Item %s already pending roll, not starting another.", item.name)
        return None
    auc = models.RandomAuction(item)
    config.PENDING_AUCTIONS.remove(item)
    config.ACTIVE_AUCTIONS[item.uuid] = auc
    LOG.info("Started random roll for item: %s", item)
    return auc


def complete_old_auctions(cutoff_time: datetime.datetime):
    for auc in list(config.ACTIVE_AUCTIONS.values()):
        if auc.start_time < cutoff_time:
            LOG.debug("Completing old auction")
            auc.end_time = cutoff_time
            config.ACTIVE_AUCTIONS.pop(auc.item.uuid)
            config.HISTORICAL_AUCTIONS[auc.item.uuid] = auc


def get_pop_numbers(source=None, extras=None) -> dict:
    if source is None:
        source = config.LAST_WHO_SNAPSHOT
    extras = extras or dict()
    pops = collections.OrderedDict()
    for alliance in config.ALLIANCES:
        pops[alliance] = 0
    pops.update(extras)
    for guild in [p.guild for p in source.values()]:
        alliance = config.ALLIANCE_MAP.get(guild)
        if alliance:
            pops[alliance] += 1
    return pops


def pops_ascending(pops) -> list:
    """Alliances that have people, smallest first. Ties keep the alliance list order."""
    return sorted(((name, count) for name, count in pops.items() if count > 0), key=lambda item: item[1])


def format_population_list(pops) -> str:
    """One line for pasting in game, smallest alliance first."""
    return ", ".join(f"{alliance}: {pop}" for alliance, pop in pops_ascending(pops))


def generate_pop_roll(source=None, extras=None) -> tuple:
    pops = get_pop_numbers(source, extras)
    if set(pops.values()) == {0}:
        LOG.info("No population data exists, can't generate text.")
        return "", ""
    roll_text = None  # '1-2 Lineage // 3-5 Safe Space // 6-30 Castle'
    start = 1
    end = 1
    for alliance, pop in pops_ascending(pops):
        end = start + pop - 1
        alliance_text = "{}-{} {}".format(start, end, alliance)
        if not roll_text:
            roll_text = alliance_text
        else:
            roll_text = " // ".join((roll_text, alliance_text))
        start = end + 1
    if roll_text:
        roll_text = "/shout " + roll_text
    else:
        frame = inspect.currentframe()
        roll_text = "/tell Toald break in `{func}:{line}`".format(func=frame.f_code.co_name, line=frame.f_lineno - 1)
    rand_text = "/random 1 {}".format(end)
    LOG.info("Generated pop roll with %d players: %s", start - 1, roll_text)
    return roll_text, rand_text


def get_character_name_from_logfile(logfile: str) -> str:
    log_name = os.path.split(logfile)[-1]
    char_match = RE_EQ_LOGFILE.search(log_name)
    if char_match:
        char_name = char_match.group(1).capitalize()
    else:
        char_name = "NO MATCH"
    return char_name


def get_latest_logfile(logdir: str) -> tuple:
    latest_file = None
    latest_file_time = 0
    char_name = None
    if logdir.endswith(".txt"):
        latest_file = logdir
    else:
        for root, _, files in os.walk(logdir):
            for basename in files:
                if not basename.startswith("eqlog"):
                    continue
                filename = os.path.join(root, basename)
                status = os.stat(filename)
                if status.st_mtime > latest_file_time:
                    latest_file_time = status.st_mtime
                    latest_file = filename
    if latest_file:
        char_name = get_character_name_from_logfile(latest_file)
    return latest_file, char_name


def enumerate_logfiles(logdir: str) -> list:
    """Return all EQ logfiles in a directory as (filepath, charname, server, mtime) tuples.

    Sorted by mtime descending (most recently modified first).
    """
    results = []
    if not os.path.isdir(logdir):
        return results
    for root, _, files in os.walk(logdir):
        for basename in files:
            match = RE_EQ_LOGFILE_FULL.match(basename)
            if not match:
                continue
            filepath = os.path.join(root, basename)
            charname = match.group(1).capitalize()
            server = match.group(2)
            mtime = os.stat(filepath).st_mtime
            results.append((filepath, charname, server, mtime))
    results.sort(key=lambda x: x[3], reverse=True)
    return results


def _duplicate_backtick_apostrophes(items: list) -> list:
    backtick_items = {item: link for item, link in items.items() if "`" in item}
    apostrophe_items = {item: link for item, link in items.items() if "'" in item}
    for item, link in backtick_items.items():
        fixed_item_name = item.replace("`", "'")
        if fixed_item_name not in items:
            items[fixed_item_name] = link
    for item, link in apostrophe_items.items():
        fixed_item_name = item.replace("'", "`")
        if fixed_item_name not in items:
            items[fixed_item_name] = link
    return items


def load_item_data():
    with open(os.path.join(config.PROJECT_DIR, "data", "items.json")) as item_file:
        items = json.load(item_file)
    return _duplicate_backtick_apostrophes(items)


def load_spell_data():
    with open(os.path.join(config.PROJECT_DIR, "data", "spells.json")) as spell_file:
        spells = json.load(spell_file)
    return _duplicate_backtick_apostrophes(spells)


def setup_aho():
    config.TRIE = keywordtree.KeywordTree(case_insensitive=True)
    config.ITEMS = load_item_data()
    config.SPELLS = load_spell_data()
    for item in config.ITEMS:
        config.TRIE.add(item)
    for spell in config.SPELLS:
        config.TRIE.add("SPELL: %s" % spell)
    # Quick hack so I don't have to separate all the spells/songs
    for spell in config.SPELLS:
        config.TRIE.add("SONG: %s" % spell)
    config.TRIE.finalize()


def open_wiki_url(item: models.ItemDrop) -> None:
    url = config.BASE_WIKI_URL + config.ITEMS[item.name.upper()]
    webbrowser.open(url)


def open_generic_url(url: str) -> None:
    webbrowser.open(url)


def to_clipboard(text: str) -> None:
    pyperclip.copy(text)


def alert_message(title, message, msec=2000):
    if config.TEXT_ALERTS:
        try:
            signals.alert.emit(title, message, msec)
        except:  # noqa
            LOG.exception("Couldn't emit alert signal.")


def alert_sound(soundfile, block=False):
    if config.AUDIO_ALERTS and soundfile:
        try:
            _request_sound(soundfile)
        except:  # noqa
            LOG.exception("Couldn't play soundfile.")


def _request_sound(soundfile) -> None:
    signals.play_sound.emit(os.fspath(soundfile))


def clear_alerts():
    if config.RAIDTICK_ALERT_TIMER:
        config.RAIDTICK_ALERT_TIMER.cancel()
        config.RAIDTICK_REMINDER_COUNT = 0
    for timer in config.AUCTION_ALERT_TIMERS:
        timer.cancel()


# Thanks rici from StackOverflow for saving me time!
# Based on https://stackoverflow.com/a/30472781
def compose_ranges(ranges: list, text: str) -> list:
    starts, ends = [], []
    for start, end in ranges:
        starts.append(start)
        ends.append(end)
    starts.sort()
    ends.sort()
    i, j, active = 0, 0, 0
    combined = []
    while True:
        if i < len(ranges) and starts[i] < ends[j]:
            if active == 0:
                combined.append({"start": starts[i]})
            active += 1
            i += 1
        elif j < len(ranges):
            active -= 1
            if active == 0:
                combined[len(combined) - 1]["end"] = ends[j]
            j += 1
        else:
            break
    combined_texts = []
    for item_range in combined:
        combined_texts.append(text[item_range["start"] : item_range["end"]])
    return combined_texts


def select_item_spans(spans: list) -> list:
    """Longest non-overlapping matches, in the order they appear.

    Overlapping hits used to be stitched into one slice of the log line. A short
    name that sits across two real items then glues them together. "Djinni Blood"
    is inside "Bottled Djinni Bloodstained Hilt", so that line became one drop
    named "Bottled Djinni Bloodstained Hilt".
    """
    ordered = sorted(spans, key=lambda span: (span[0] - span[1], span[0]))
    chosen = []
    for start, end in ordered:
        if any(start < other_end and other_start < end for other_start, other_end in chosen):
            continue
        chosen.append((start, end))
    chosen.sort()
    return chosen


def get_items_from_text(text: str) -> list:
    spans = []
    for match in config.TRIE.search_all(text):
        keyword, start = match[0], match[1]
        spans.append((start, start + len(keyword)))
    return [text[start:end] for start, end in select_item_spans(spans)]


def strip_items_from_text(text: str, items: list) -> str:
    for item in items:
        text = text.replace(item, " ")
    return text


def get_bid_from_text(text: str, items: list):
    """Return the bid amount in text, ignoring digits inside item names."""
    bid_match = BID_NUMBER_MATCHER.search(strip_items_from_text(text, items))
    if not bid_match:
        return None
    return int(bid_match.group(0))


def get_pending_item_names() -> list:
    """Return all pending item drops as a list of lowercase item names."""
    pending_items = []
    for item in config.PENDING_AUCTIONS:
        pending_items.append(item.name.lower())
    return pending_items


def get_active_item_names() -> list:
    """Return all active item bids as a list of lowercase item names."""
    active_items = []
    for auc_item in config.ACTIVE_AUCTIONS.values():
        active_items.append(auc_item.name().lower())
    return active_items


def datetime_to_eq_format(some_datetime: datetime.datetime, allow_eastern: bool = True) -> str:
    if config.EXPORT_TIME_IN_EASTERN and allow_eastern:
        some_datetime = some_datetime + eastern_time_offset()
    return some_datetime.strftime("%a %b %d %H:%M:%S %Y")


def datetime_from_eq_format(some_datetime: str, allow_eastern: bool = True) -> datetime.datetime:
    dt = dateutil.parser.parse(some_datetime)
    if config.EXPORT_TIME_IN_EASTERN and allow_eastern:
        dt = dt + eastern_time_offset()
    return dt


def find_timestamp(lines: list, timestamp: datetime.datetime) -> (int, None):
    # If the list is empty, return None
    if not lines:
        return None

    # find the first timestamp, with line number (return None if no timestamps)
    for first_index, item in enumerate(lines):
        first_ts = get_timestamp(item)
        if first_ts:
            break
    else:
        return None
    # if the first timestamp is equal or after the timestamp, return it
    if first_ts >= timestamp:
        return first_index  # pylint: disable=undefined-loop-variable

    # find the last timestamp, with line number
    for item in reversed(lines):
        last_ts = get_timestamp(item)
        if last_ts:
            break
    else:  # not really necessary, but make pylint happy
        return None
    # if the last time is before the timestamp, return None
    if last_ts < timestamp:
        return None

    # if the list has 1 or less lines, return index 0
    if len(lines) <= 1:
        return 0

    # find the middle timestamp
    middle_index = int(len(lines) / 2)
    for item in lines[middle_index:]:
        middle_ts = get_timestamp(item)
        if middle_ts:
            break
    else:
        middle_ts = None

    if middle_ts and middle_ts > timestamp:
        # if the middle timestamp is after our goal, look at the first half
        left = find_timestamp(lines[:middle_index], timestamp)
        if left is not None:
            return left
        # if the middle timestamp was after our timestamp, but the stuff on the
        # left is all before it, then the middle timestamp must be our target
        return middle_index

    # the middle timestamp is equal or before our goal, so check the right
    right = find_timestamp(lines[middle_index:], timestamp)
    if right is not None:
        return middle_index + right
    LOG.error("Couldn't find a timestamp. How did we get here?")


def get_timestamp(logline: str) -> datetime.datetime:
    match = RE_TIMESTAMP.match(logline)
    if match:
        return datetime_from_eq_format(match.group("time"), allow_eastern=False)
    return None


def get_first_timestamp(iterable_obj) -> datetime.datetime:
    """Return the first parsed timestamp found.

    :param iterable_obj: an iterator or something otherwise iterable
    :type iterable_obj: iterable
    :raises TypeError, ValueError
    """
    for item in iterable_obj:
        timestamp = get_timestamp(item)
        if timestamp:
            return timestamp
    return datetime.datetime.fromtimestamp(0)


def purge_expired_kill_timers():
    """Remove kill timer entries older than the configured TTL."""
    if config.KILL_TIMER_TTL_DAYS <= 0:
        return
    cutoff = datetime.datetime.now() - datetime.timedelta(days=config.KILL_TIMER_TTL_DAYS)
    before = len(config.KILL_TIMERS)
    config.KILL_TIMERS[:] = [kt for kt in config.KILL_TIMERS if _parse_kill_time(kt.time) >= cutoff]
    removed = before - len(config.KILL_TIMERS)
    if removed:
        LOG.info("Purged %d expired kill timer(s) (TTL=%d days).", removed, config.KILL_TIMER_TTL_DAYS)


def _parse_kill_time(time_str):
    """Parse an EQ timestamp string, returning now on failure (keeps the entry)."""
    try:
        return dateutil.parser.parse(time_str)
    except (ValueError, TypeError):
        return datetime.datetime.now()


def load_state(state_file=config.SAVE_STATE_FILE):
    try:
        with open(state_file) as ssfp:
            json_state = json.load(ssfp, cls=JSONDecoder)
        for key, value in json_state.items():
            # Handle conversion of history data prior to v1.14
            if key == "PLAYER_AFFILIATIONS":
                key = "LAST_WHO_SNAPSHOT"  # noqa: PLW2901
                value = {name: models.Player(name, guild=guild) for name, guild in value.items()}  # noqa: PLW2901
            elif key == "HISTORICAL_AFFILIATIONS":
                key = "PLAYER_DB"  # noqa: PLW2901
                value = {name: models.Player(name, guild=guild) for name, guild in value.items()}  # noqa: PLW2901
            elif key == "WHO_LOG":
                key = "ATTENDANCE_LOGS"  # noqa: PLW2901
                for entry in value:
                    entry.log = {name: models.Player(name, guild=guild) for name, guild in entry.log.items()}
            # Handle conversion of auction end data prior to v1.16.10
            elif key == "HISTORICAL_AUCTIONS":
                for entry in value.values():
                    if entry.end_time is None:
                        entry.end_time = entry.start_time
            setattr(config, key, value)
        LOG.info("Loaded state.")
    except FileNotFoundError:
        LOG.info("Failed to load state, no state file found.")
    except json.JSONDecodeError:
        LOG.exception("Failed to load state, couldn't parse JSON.")
    except Exception:
        LOG.exception("Failed to load state, unknown exception.")
    purge_expired_kill_timers()


# Log events arrive in bursts. One write per burst keeps the parser reading
# the log instead of rewriting the whole save file on every line.
_STATE_SAVE_DELAY = 1.0
_state_lock = threading.Lock()
_schedule_lock = threading.Lock()
_save_pending = False
_save_timer = None


def _capture_state():
    """Shallow-copy the containers a log line may append to while we write."""
    return {
        "PENDING_AUCTIONS": list(config.PENDING_AUCTIONS),
        "IGNORED_AUCTIONS": list(config.IGNORED_AUCTIONS),
        "ACTIVE_AUCTIONS": dict(config.ACTIVE_AUCTIONS),
        "HISTORICAL_AUCTIONS": dict(config.HISTORICAL_AUCTIONS),
        "LAST_WHO_SNAPSHOT": dict(config.LAST_WHO_SNAPSHOT),
        "PLAYER_DB": dict(config.PLAYER_DB),
        "ATTENDANCE_LOGS": list(config.ATTENDANCE_LOGS),
        "KILL_TIMERS": list(config.KILL_TIMERS),
        "CREDITT_LOG": list(config.CREDITT_LOG),
        "GRATSS_LOG": list(config.GRATSS_LOG),
        "CREDITT_SASH_POS": config.CREDITT_SASH_POS,
        "GRATSS_SASH_POS": config.GRATSS_SASH_POS,
        "ACTIVE_SASH_POS": config.ACTIVE_SASH_POS,
        "HISTORICAL_SASH_POS": config.HISTORICAL_SASH_POS,
        "RAID_OVERVIEW_GUILDS_ENABLED_CACHE": dict(config.RAID_OVERVIEW_GUILDS_ENABLED_CACHE),
        "KILL_TIMER_SECTIONS_EXPANDED_CACHE": dict(config.KILL_TIMER_SECTIONS_EXPANDED_CACHE),
        "TAB_SELECTION": config.TAB_SELECTION,
    }


def _write_json_atomic(path, payload):
    destination = os.path.abspath(path)
    directory = os.path.dirname(destination) or "."
    fd, tmp_path = tempfile.mkstemp(prefix=".ninjalooter-state-", suffix=".tmp", dir=directory)
    try:
        with os.fdopen(fd, "w") as handle:
            json.dump(payload, handle, cls=JSONEncoder)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp_path, destination)
    except Exception:
        try:
            os.unlink(tmp_path)
        except OSError:
            pass
        raise


def store_state(backup=False):
    """Write the save file now. Callers on the log thread should request a save instead."""
    with _state_lock:
        try:
            statefile_name = config.SAVE_STATE_FILE
            if backup and config.BACKUP_ON_CLEAR:
                now = datetime.datetime.now()
                timestr = now.isoformat().replace(":", "-").split(".")[0]
                statefile_name = "state_{}.json".format(timestr)
            _write_json_atomic(statefile_name, _capture_state())
        except Exception:
            LOG.exception("Failed to store state.")


def request_store_state():
    """Schedule a single save. Further requests before it runs share that save."""
    global _save_pending, _save_timer
    with _schedule_lock:
        if _save_pending:
            return
        _save_pending = True
        timer = threading.Timer(_STATE_SAVE_DELAY, _deliver_pending_save)
        timer.daemon = True
        _save_timer = timer
        timer.start()


def _deliver_pending_save():
    global _save_pending, _save_timer
    with _schedule_lock:
        _save_pending = False
        _save_timer = None
    store_state()


def cancel_pending_state_save():
    """Drop a scheduled save without writing."""
    global _save_pending, _save_timer
    with _schedule_lock:
        timer = _save_timer
        _save_pending = False
        _save_timer = None
    if timer is not None:
        timer.cancel()


def flush_store_state():
    """Write immediately, including anything a log line scheduled."""
    cancel_pending_state_save()
    store_state()


def consider_logfile_switch(path, current):
    """Return (path, character) when *path* is a newer EQ log than *current*.

    The file being tailed changes on every line. Comparing that path avoids
    walking the log directory on each write.
    """
    if not path:
        return None
    try:
        candidate = os.path.abspath(path)
    except OSError:
        return None
    if current:
        try:
            if os.path.normcase(candidate) == os.path.normcase(os.path.abspath(current)):
                return None
        except OSError:
            return None
    if not RE_EQ_LOGFILE_FULL.match(os.path.basename(candidate)):
        return None
    try:
        mtime = os.stat(candidate).st_mtime
    except OSError:
        return None
    if current and os.path.isfile(current):
        try:
            if mtime <= os.stat(current).st_mtime:
                return None
        except OSError:
            pass
    name = get_character_name_from_logfile(candidate)
    if name == "NO MATCH":
        return None
    return candidate, name


def eastern_time_offset():
    now = datetime.datetime.utcnow()
    here = now.astimezone().utcoffset()
    eastern = now.astimezone(pytz.timezone("US/Eastern")).utcoffset()
    seconds = (eastern - here).total_seconds()
    return datetime.timedelta(seconds=seconds)


def export_to_excel(filename):
    LOG.info("Exporting to Excel file: %s", filename)

    # Completed Auctions
    excel_data = {
        "Completed Auctions": [],
        "Kill Times": [],
        "Creditt & Gratss": [],
    }

    # Prepare Completed Auctions
    for auc in config.HISTORICAL_AUCTIONS.values():
        dkp_auc = isinstance(auc, models.DKPAuction)
        auc_data = {
            "time": (auc.end_time + eastern_time_offset() if config.EXPORT_TIME_IN_EASTERN else auc.end_time),
            # 'time': datetime_from_eq_format(auc.item.timestamp),
            "item": auc.name(),
            "winner": auc.highest_players(),
            "type": "DKP" if dkp_auc else "Random",
            "bid": auc.highest_number() if dkp_auc else "N/A",
        }
        excel_data["Completed Auctions"].append(auc_data)

    # Prepare Kill Times
    for killtime in config.KILL_TIMERS:
        killtime_data = {
            "time": datetime_from_eq_format(killtime.time),
            "mob": killtime.name,
            "island": killtime.island(),
            "zone": killtime.effective_zone(),
        }
        excel_data["Kill Times"].append(killtime_data)

    # Get all raw creditt/gratss messages
    for creditt in config.CREDITT_LOG:
        adjusted_message = creditt.raw_message
        if config.EXPORT_TIME_IN_EASTERN:
            m = config.MATCH_CREDITT.match(adjusted_message)
            if not m:
                continue
            time_part = m.groupdict()["time"]
            new_time = datetime_to_eq_format(datetime_from_eq_format(time_part, allow_eastern=False))
            adjusted_message = adjusted_message.replace(time_part, new_time)
        creditt_data = {"creditt/gratss": adjusted_message}
        excel_data["Creditt & Gratss"].append(creditt_data)
    # Get all raw creditt/gratss messages
    for gratss in config.GRATSS_LOG:
        adjusted_message = gratss.raw_message
        if config.EXPORT_TIME_IN_EASTERN:
            m = config.MATCH_GRATSS.match(adjusted_message)
            if not m:
                continue
            time_part = m.groupdict()["time"]
            new_time = datetime_to_eq_format(datetime_from_eq_format(time_part, allow_eastern=False))
            adjusted_message = adjusted_message.replace(time_part, new_time)
        gratss_data = {"creditt/gratss": adjusted_message}
        excel_data["Creditt & Gratss"].append(gratss_data)

    # Set up the workbook
    workbook = xlsxwriter.Workbook(filename, {"default_date_format": "m/d/yyyy h:mm:ss AM/PM"})
    bold = workbook.add_format({"bold": True})

    # Write "Basic Data" into the workbook
    for page, data in excel_data.items():
        if data:
            worksheet = workbook.add_worksheet(page)
            worksheet.write_row(0, 0, data[0].keys(), bold)
            worksheet.set_column(0, 0, 22)
            worksheet.set_column(1, 1, 30)
            worksheet.set_column(2, 2, 16)
            row_num = 1
            for row in data:
                worksheet.write_row(row_num, 0, row.values())
                row_num += 1
            worksheet.autofilter(0, 0, len(data), len(data[0].keys()) - 1)

    # Write Attendance Logs
    for entry in config.ATTENDANCE_LOGS:
        if entry.log:
            if config.EXPORT_TIME_IN_EASTERN:
                time_str = (entry.time + eastern_time_offset()).strftime("%Y.%m.%d %I.%M.%S %p")
            else:
                time_str = entry.time.strftime("%Y.%m.%d %I.%M.%S %p")
            worksheet_name = time_str
            worksheet_name_append = 0
            attendance_sheet = None
            while attendance_sheet is None:
                try:
                    if worksheet_name_append > 0:
                        worksheet_name = "{} ({})".format(time_str, worksheet_name_append)
                    attendance_sheet = workbook.add_worksheet(worksheet_name)
                except xlsxwriter.exceptions.DuplicateWorksheetName:
                    worksheet_name_append += 1
                except Exception:
                    workbook.close()
                    return False

            attendance_sheet.write_row(0, 0, ("name", "level", "class", "guild"), bold)
            attendance_sheet.set_column(0, 0, 18)
            attendance_sheet.set_column(1, 1, 8)
            attendance_sheet.set_column(2, 3, 18)
            row_num = 1
            for name, player_obj in entry.log.items():
                attendance_sheet.write_row(
                    row_num,
                    0,
                    (
                        name,
                        player_obj.level if player_obj.level != 0 else "",
                        player_obj.pclass,
                        player_obj.guild,
                    ),
                )
                row_num += 1
            attendance_sheet.autofilter(0, 0, row_num - 1, 3)

    # Save the workbook
    try:
        workbook.close()
        return True
    except xlsxwriter.exceptions.FileCreateError:
        return False


def parse_auction_for_loot_export(auction):
    highest = auction.highest()
    # if config.EXPORT_TIME_IN_EASTERN:
    #     item_time = datetime_from_eq_format(
    #         auction.item.timestamp, allow_eastern=False)
    #     timestamp = datetime_to_eq_format(item_time)
    # else:
    #     timestamp = auction.item.timestamp
    timestamp = datetime_to_eq_format(auction.end_time or auction.start_time)
    text = None
    if highest and isinstance(auction, models.DKPAuction):
        winner, dkp = highest[0]
        text = f"[{timestamp}] You say, 'LOOT:  {auction.item.name} {winner} {dkp}'"
    elif highest:
        winner, _ = highest[0]
        text = f"[{timestamp}] You say, 'LOOT:  {auction.item.name} {winner} 0'"
    return text


def parse_tick_for_export(wholog):
    tick_time = wholog.eqtime(allow_eastern=True)
    tick_lines = []
    for member, player_obj in wholog.log.items():
        guild = player_obj.guild
        if config.RESTRICT_EXPORT and guild not in config.ALLIANCES[config.DEFAULT_ALLIANCE]:
            continue
        level_class = None
        if player_obj.level:
            level_class = f"{player_obj.level} {player_obj.pclass}"
        tick_line = f"[{tick_time}] [ANONYMOUS] {member}"
        if guild:
            tick_line += f" <{guild}>"
        if level_class:
            tick_line += " {%s}" % level_class
        tick_lines.append(tick_line)
    return tick_lines


def _workbook_sheet_name_taken_case_insensitive(workbook, name: str) -> bool:
    """True if workbook already has a sheet whose name matches case-insensitively."""
    key = name.lower()
    return any(sn.lower() == key for sn in workbook.sheetnames)


def export_to_eqdkp(filename):
    LOG.info("Exporting to EQDKP file: %s", filename)

    # Recreate /who lines for each recorded raidtick
    raidtick_logs = []
    for wholog in config.ATTENDANCE_LOGS:
        if wholog.raidtick:
            tick_lines = parse_tick_for_export(wholog)
            if tick_lines:
                raidtick_logs.append((wholog.tick_name, tick_lines))

    # Get all raw creditt/gratss messages
    creditt_messages = []
    for message in config.CREDITT_LOG:
        adjusted_message = message.raw_message
        if config.EXPORT_TIME_IN_EASTERN:
            m = config.MATCH_CREDITT.match(adjusted_message)
            if not m:
                continue
            time_part = m.groupdict()["time"]
            new_time = datetime_to_eq_format(datetime_from_eq_format(time_part, allow_eastern=False))
            adjusted_message = adjusted_message.replace(time_part, new_time)
        creditt_messages.append(adjusted_message)
    gratss_messages = []
    for message in config.GRATSS_LOG:
        adjusted_message = message.raw_message
        if config.EXPORT_TIME_IN_EASTERN:
            m = config.MATCH_GRATSS.match(adjusted_message)
            if not m:
                continue
            time_part = m.groupdict()["time"]
            new_time = datetime_to_eq_format(datetime_from_eq_format(time_part, allow_eastern=False))
            adjusted_message = adjusted_message.replace(time_part, new_time)
        gratss_messages.append(adjusted_message)

    # Assemble all recorded loots into parsable format
    closed_loots = []
    for auction in config.HISTORICAL_AUCTIONS.values():
        loot_text = parse_auction_for_loot_export(auction)
        if loot_text:
            closed_loots.append(loot_text)

    # Set up the workbook
    workbook = xlsxwriter.Workbook(filename, {"default_date_format": "m/d/yyyy h:mm:ss AM/PM"})
    sheets = collections.OrderedDict()
    sheet_rows = {}

    # Make a sheet for creditt and gratss adjustments
    creditt_sheet = workbook.add_worksheet("Creditt & Gratss")
    for row, creditt in enumerate(creditt_messages):
        creditt_sheet.write_string(row, 0, creditt)
    for row, gratss in enumerate(gratss_messages):
        creditt_sheet.write_string(len(creditt_messages) + row + 1, 0, gratss)

    # Create a page per raidtick
    for tick_name, tick in raidtick_logs:
        tick_timestamp = re.match(config.TIMESTAMP, tick[0]).group("time")
        parsed_time = datetime_from_eq_format(tick_timestamp)
        alt_sheet_name = parsed_time.strftime("%Y.%m.%d %I.%M.%S %p")
        if tick_name:
            sheet_name = tick_name[:32]
            # the following aren't allowed: []:*?/\
            for c in "[]:?/\\":
                sheet_name = sheet_name.replace(c, "-")
            sheet_name = sheet_name.replace("*", "")
        else:
            sheet_name = alt_sheet_name
        while _workbook_sheet_name_taken_case_insensitive(workbook, sheet_name):
            suffix_match = re.search(r"(\d+)$", sheet_name)
            if suffix_match:
                num = int(suffix_match.group(1))
                sheet_name = sheet_name[: suffix_match.start()] + str(num + 1)
            else:
                sheet_name += " 2"
        try:
            worksheet = workbook.add_worksheet(sheet_name)
        except xlsxwriter.exceptions.InvalidWorksheetName:
            worksheet = workbook.add_worksheet(alt_sheet_name)
        sheets[parsed_time] = worksheet
        # Write /who logs
        for row, line in enumerate(tick):
            worksheet.write_string(row, 0, line)
            sheet_rows[worksheet.name] = row + 1
    # If there weren't any ticks, just make one sheet to hold loot
    if not sheets and closed_loots:
        sheets["Loot"] = workbook.add_worksheet("Loot")
        sheet_rows["Loot"] = -1
    try:
        first_sheet = list(sheets.values())[0]
        last_sheet = list(sheets.values())[-1]
    except IndexError:
        first_sheet = last_sheet = creditt_sheet

    # Loop through sheets and add creditts to them
    for sheet_timestamp in reversed(sheets):
        if sheet_timestamp == "Loot":
            continue
        sheet = sheets[sheet_timestamp]
        # Write creditts after each tick, working backwards
        for creditt in creditt_messages.copy():
            cred_timestamp = re.match(config.TIMESTAMP, creditt).group("time")
            parsed_time = datetime_from_eq_format(cred_timestamp)
            if parsed_time > sheet_timestamp:
                sheet_rows[sheet.name] += 1
                sheet.write_string(sheet_rows[sheet.name], 0, creditt)
                creditt_messages.remove(creditt)

    # Write any remaining creditts to the first sheet -- do we want this?
    for creditt in creditt_messages:
        if first_sheet.name == "Loot":
            break
        sheet_rows[first_sheet.name] += 1
        first_sheet.write_string(sheet_rows[first_sheet.name], 0, creditt)

    # Loop through sheets and add loots to them
    if config.TICK_BEFORE_LOOT:
        for sheet_timestamp in reversed(sheets):
            sheet = sheets[sheet_timestamp]
            # Write loots after each tick, working backwards
            for loot in closed_loots.copy():
                loot_timestamp = re.match(config.TIMESTAMP, loot).group("time")
                parsed_time = datetime_from_eq_format(loot_timestamp)
                if sheet_timestamp == "Loot" or parsed_time > sheet_timestamp:
                    sheet_rows[sheet.name] += 1
                    sheet.write_string(sheet_rows[sheet.name], 0, loot)
                    closed_loots.remove(loot)
        # Write any remaining loots to the earliest sheet
        if sheets:
            first_sheet = list(sheets.values())[0]
        for loot in closed_loots:
            sheet_rows[first_sheet.name] += 1
            first_sheet.write_string(sheet_rows[first_sheet.name], 0, loot)
    else:
        for sheet_timestamp in sheets:
            sheet = sheets[sheet_timestamp]
            # Write loots to the current sheet
            for loot in closed_loots.copy():
                loot_timestamp = re.match(config.TIMESTAMP, loot).group("time")
                parsed_time = datetime_from_eq_format(loot_timestamp)
                if sheet_timestamp == "Loot" or parsed_time < sheet_timestamp:
                    sheet_rows[sheet.name] += 1
                    sheet.write_string(sheet_rows[sheet.name], 0, loot)
                    closed_loots.remove(loot)
        # Write any remaining loots to the last sheet
        for loot in closed_loots:
            sheet_rows[last_sheet.name] += 1
            last_sheet.write_string(sheet_rows[last_sheet.name], 0, loot)

    # Save the workbook
    try:
        workbook.close()
        return True
    except xlsxwriter.exceptions.FileCreateError:
        return False


def fetch_google_sheet_data(url):
    # Parse out the spreadsheet ID
    pattern1 = r".*/spreadsheets/d/([\w\-]+)/.*"
    pattern2 = r"^([\w\-]+)$"
    match = re.match(pattern1, url) or re.match(pattern2, url)
    if not match:
        LOG.error("Couldn't parse spreadsheet ID from URL: %s", url)
        return None
    sheet_id = match.group(1)

    # Get the data in CSV format
    new_url = ("https://docs.google.com/spreadsheets/d/{id}/export?format=csv").format(id=sheet_id)
    req = requests.get(new_url, timeout=10)
    if req.status_code != http.HTTPStatus.OK:
        LOG.error("Couldn't fetch spreadsheet `%s`: %d", sheet_id, req.status_code)
        return None

    # Load the csv
    try:
        data = csv.DictReader(req.text.splitlines())
    except:  # noqa
        LOG.exception("Couldn't parse spreadsheet data.")
        return None

    return data


def translate_sheet_csv_to_mindkp_json(csv_data):
    output = {}
    for row in csv_data:
        try:
            mindkp_row = row[config.MIN_DKP_VAL_COL] or "1"
            try:
                mindkp_row = int(mindkp_row)
            except ValueError:
                if mindkp_row.lower().strip() == "random":
                    mindkp_row = -1
                elif mindkp_row.lower().strip() == "bank":
                    mindkp_row = -2
                else:
                    mindkp_row = -3
            item = {"min_dkp": mindkp_row}
            try:
                if config.MIN_DKP_RESTR_COL and row[config.MIN_DKP_RESTR_COL]:
                    item["classes"] = list(map(lambda x: x.strip(), row[config.MIN_DKP_RESTR_COL].split(",")))
            except:  # noqa
                LOG.warning("Couldn't parse column `%s` for row: %s", config.MIN_DKP_DROP_COL, row)
            try:
                if config.MIN_DKP_DROP_COL and row[config.MIN_DKP_DROP_COL]:
                    item["nodrop"] = row[config.MIN_DKP_DROP_COL].strip().lower() not in (
                        "y",
                        "yes",
                        "t",
                        "true",
                        "on",
                        "1",
                    )
            except:  # noqa
                LOG.warning("Couldn't parse column `%s` for row: %s", config.MIN_DKP_DROP_COL, row)
            output[row[config.MIN_DKP_NAME_COL]] = item
        except:  # noqa
            LOG.warning("Couldn't parse row: %s", row)
            continue
    return output


def add_sample_data():
    copper_disc = models.ItemDrop("Copper Disc", "Bob", "Mon Aug 17 07:15:39 2020")
    platinum_disc1 = models.ItemDrop("Platinum Disc", "Jim", "Mon Aug 17 07:16:05 2020")
    platinum_disc2 = models.ItemDrop("Platinum Disc", "Bill", "Mon Aug 17 07:16:05 2020")
    config.PENDING_AUCTIONS.append(copper_disc)
    config.PENDING_AUCTIONS.append(platinum_disc1)
    config.PENDING_AUCTIONS.append(platinum_disc2)


class JSONEncoder(json.JSONEncoder):
    def default(self, o):  # pylint: disable=arguments-differ
        try:
            return o.to_json()
        except AttributeError:
            if isinstance(o, datetime.datetime):
                return o.isoformat()
            return json.JSONEncoder.default(self, o)


# Mutated from https://github.com/AlexisGomes/JsonEncoder/
class JSONDecoder(json.JSONDecoder):
    def __init__(self, *args, **kwargs):
        json.JSONDecoder.__init__(self, object_hook=self.object_hook, *args, **kwargs)

    def object_hook(self, obj):  # pylint: disable=method-hidden
        if isinstance(obj, dict):
            if "json_type" in obj:
                json_type = obj.pop("json_type")
                model_type = getattr(models, json_type, None)
                if model_type and issubclass(model_type, models.DictEquals):
                    return model_type.from_json(**obj)

        # handling the resolution of nested objects
        if isinstance(obj, dict):
            for key in list(obj):
                obj[key] = self.object_hook(obj[key])

        return obj
