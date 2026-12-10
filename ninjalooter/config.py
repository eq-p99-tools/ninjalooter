import collections
import configparser
import datetime
import logging
import os
import pathlib
import re

import semver

from ninjalooter import constants

SEMVER = semver.VersionInfo(
    major=1,
    minor=18,
    patch=4,
    prerelease="rc2",
    build="console",
)
VERSION = str(SEMVER)


def release_build_metadata(prerelease, build):
    """Metadata to stamp when a tag is built.

    A prerelease keeps a console window. Stable tags stay windowed unless the
    tag itself sets build metadata. Any build metadata turns the console on.
    """
    if build:
        return build
    if prerelease:
        return "console"
    return None


PROJECT_DIR = pathlib.Path(__file__).parent.parent
NEEDS_WRITE = False
CONFIG_FILENAME = "ninjalooter.ini"
CONF = configparser.ConfigParser()
CONF.read(CONFIG_FILENAME)


def write():
    with open(CONFIG_FILENAME, "w") as file_pointer:
        CONF.write(file_pointer)


# Configurable Stuff
if not CONF.has_section("default"):
    CONF.add_section("default")
LOG_DIRECTORY = CONF.get("default", "logdir", fallback="C:\\Everquest\\")
LOG_LEVEL = CONF.getint("default", "loglevel", fallback=logging.INFO)
NUMBERS = CONF.get("default", "numbers", fallback="1111, 2222, 3333, 4444, 5555, 6666, 7777, 8888, 9999")
NUMBERS = [int(num.strip()) for num in NUMBERS.split(",")]
DEFAULT_BID_MESSAGE_NEW = (
    "[{item}]{classes} - BID IN /{channel}, MIN {min} DKP. "
    "You MUST include the item name in your bid! Closing in "
    "{time_remaining}. "
)
BID_MESSAGE_NEW = CONF.get("default", "bid_message_new", fallback=DEFAULT_BID_MESSAGE_NEW)
BID_MESSAGE_NEW = BID_MESSAGE_NEW.strip("\"'")
DEFAULT_BID_MESSAGE_REMINDER = (
    "[{item}]{classes} - BID IN /{channel}. "
    "You MUST include the item name in your bid! Currently: "
    "`{player}` with {number} DKP - Closing in {time_remaining}! "
)
BID_MESSAGE_REMINDER = CONF.get("default", "bid_message_reminder", fallback=DEFAULT_BID_MESSAGE_REMINDER)
BID_MESSAGE_REMINDER = BID_MESSAGE_REMINDER.strip("\"'")
DEFAULT_ROLL_MESSAGE = "[{item}]{classes} ROLL {target} NOW!"
ROLL_MESSAGE = CONF.get("default", "roll_message", fallback=DEFAULT_ROLL_MESSAGE)
ROLL_MESSAGE = ROLL_MESSAGE.strip("\"'")
DEFAULT_GRATS_MESSAGE_BID = "Gratss {player} on [{item}] ({number} DKP)!"
GRATS_MESSAGE_BID = CONF.get("default", "grats_message_bid", fallback=DEFAULT_GRATS_MESSAGE_BID)
GRATS_MESSAGE_BID = GRATS_MESSAGE_BID.strip("\"'")
DEFAULT_GRATS_MESSAGE_ROLL = "Gratss {player} on [{item}] with {roll} / {target}!"
GRATS_MESSAGE_ROLL = CONF.get("default", "grats_message_roll", fallback=DEFAULT_GRATS_MESSAGE_ROLL)
GRATS_MESSAGE_ROLL = GRATS_MESSAGE_ROLL.strip("\"'")
MIN_DKP_OLD = CONF.getint("default", "min_dkp", fallback=1)
MIN_BID_TIME = CONF.getint("default", "min_bid_time", fallback=150) + 1
RESTRICT_BIDS = CONF.getboolean("default", "restrict_bids", fallback=False)
RESTRICT_EXPORT = CONF.getboolean("default", "restrict_export", fallback=True)
NODROP_ONLY = CONF.getboolean("default", "nodrop_only", fallback=False)
TICK_BEFORE_LOOT = CONF.getboolean("default", "tick_before_loot", fallback=True)
ALWAYS_ON_TOP = CONF.getboolean("default", "always_on_top", fallback=False)
CONFIRM_EXIT = CONF.getboolean("default", "confirm_exit", fallback=True)
SHOW_RAIDTICK_ONLY = CONF.getboolean("default", "raidtick_filter", fallback=False)
HIDE_ROTS = CONF.getboolean("default", "hide_rots", fallback=False)
DROP_COOLDOWN = CONF.getint("default", "drop_cooldown", fallback=60)
BACKUP_ON_CLEAR = CONF.getboolean("default", "backup_on_clear", fallback=True)
AUTO_SWAP_LOGFILE = CONF.getboolean("default", "auto_swap_logfile", fallback=True)
ALLOW_EXCEL_EXPORT = CONF.getboolean("default", "allow_excel_export", fallback=False)
EXPORT_TIME_IN_EASTERN = CONF.getboolean("default", "export_time_in_eastern", fallback=True)
LAST_RUN_VERSION = CONF.get("default", "last_run_version", fallback=None)
OVERVIEW_CLASS_ORDER = CONF.get(
    "default", "overview_class_order", fallback=", ".join(constants.ALL_CLASSES_RAID_IMPORTANCE)
)
OVERVIEW_CLASS_ORDER = [pclass.strip() for pclass in OVERVIEW_CLASS_ORDER.split(",")]
CONF.set("default", "overview_class_order", ", ".join(OVERVIEW_CLASS_ORDER))
REMEMBER_PLAYER_DATA = CONF.getboolean("default", "remember_player_data", fallback=True)
KILL_TIMER_TTL_DAYS = CONF.getint("default", "kill_timer_ttl_days", fallback=7)


if not CONF.has_section("min_dkp"):
    CONF.add_section("min_dkp")
MIN_DKP = CONF.getint("min_dkp", "default", fallback=MIN_DKP_OLD)
MIN_DKP_SHEET_URL = CONF.get("min_dkp", "sheet_url", fallback=None)
MIN_DKP_NAME_COL = CONF.get("min_dkp", "sheet_name_column", fallback="Item")
MIN_DKP_VAL_COL = CONF.get("min_dkp", "sheet_value_column", fallback="Minimum")
MIN_DKP_RESTR_COL = CONF.get("min_dkp", "sheet_restrictions_column", fallback="Restrictions")
MIN_DKP_DROP_COL = CONF.get("min_dkp", "sheet_droppable_column", fallback="Droppable")

SAFE_COLOR = CONF.get("theme", "safe_color", fallback="#CCE2CB")
WARN_COLOR = CONF.get("theme", "warn_color", fallback="#F6EAC2")
DANGER_COLOR = CONF.get("theme", "danger_color", fallback="#FFAEA5")
# Writeback new theme data
if not CONF.has_section("theme"):
    CONF.add_section("theme")
    CONF.set("theme", "safe_color", SAFE_COLOR)
    CONF.set("theme", "warn_color", WARN_COLOR)
    CONF.set("theme", "danger_color", DANGER_COLOR)
    NEEDS_WRITE = True

# Alerts
AUDIO_ALERTS = CONF.getboolean("alerts", "audio_enabled", fallback=True)
TEXT_ALERTS = CONF.getboolean("alerts", "text_enabled", fallback=True)
SECOND_MAIN_REMINDER_DKP = CONF.getint("alerts", "second_main_reminder_dkp", fallback=None)
ALT_REMINDER_DKP = CONF.getint("alerts", "alt_reminder_dkp", fallback=None)
MAX_RAIDTICK_REMINDERS = CONF.getint("alerts", "max_raidtick_reminders", fallback=5)
if not CONF.has_section("alerts"):
    CONF.add_section("alerts")
    CONF.set("alerts", "audio_enabled", str(AUDIO_ALERTS))
    CONF.set("alerts", "text_enabled", str(TEXT_ALERTS))
    NEEDS_WRITE = True

NEW_DROP_SOUND = CONF.get("alerts", "new_drop", fallback=os.path.join(PROJECT_DIR, "data", "sounds", "new_drop.mp3"))
AUC_EXPIRING_SOUND = CONF.get(
    "alerts",
    "auction_expiring",
    fallback=os.path.join(PROJECT_DIR, "data", "sounds", "auc_expiring.mp3"),
)
RAIDTICK_REMINDER_SOUND = CONF.get(
    "alerts",
    "raidtick_reminder",
    fallback=os.path.join(PROJECT_DIR, "data", "sounds", "raidtick_reminder.mp3"),
)
NEW_RAIDTICK_SOUND = CONF.get(
    "alerts",
    "new_raidtick",
    fallback=os.path.join(PROJECT_DIR, "data", "sounds", "new_raidtick.mp3"),
)

DEFAULT_ALLIANCES_TEXT = (
    "Good Guys:Good Guys;"
    "Lineage:Lineage,Venerate,Syndicate,Smoking Lounge;"
    "Castle:Castle,Ancient Blood,Gathered Might,Freya's Chariot,"
    "Black Lotus,Akatsuki,Dungeon Crawlers of Norrath,Senpai;"
    "Kingdom:Kingdom,Karens of Karana;"
)


def parse_alliances(text: str) -> collections.OrderedDict:
    """Parse ``Name:Guild,Guild;`` into an ordered alliance map."""
    alliances = collections.OrderedDict()
    for alliance_entry in text.split(";"):
        if ":" not in alliance_entry:
            continue
        alliance_name, members = alliance_entry.split(":", 1)
        alliance_name = alliance_name.strip()
        if not alliance_name:
            continue
        guilds = []
        for member in members.split(","):
            guild = member.strip()
            if guild and guild not in guilds:
                guilds.append(guild)
        alliances[alliance_name] = guilds
    return alliances


def merge_extra_alliances(alliances: collections.OrderedDict, extra_text: str) -> collections.OrderedDict:
    """Append ``extra_alliances`` the way the ini has always done."""
    merged = collections.OrderedDict((name, list(guilds)) for name, guilds in alliances.items())
    for alliance_name, members in parse_alliances(extra_text).items():
        if alliance_name in merged:
            for member in members:
                if member not in merged[alliance_name]:
                    merged[alliance_name].append(member)
        else:
            merged[alliance_name] = list(members)
    return merged


def effective_alliances(alliances) -> collections.OrderedDict:
    """Keep each guild tag in one alliance. The later alliance wins."""
    winner = {}
    for alliance_name, guilds in alliances.items():
        for guild in guilds:
            if guild:
                winner[guild] = alliance_name
    cleaned = collections.OrderedDict()
    for alliance_name, guilds in alliances.items():
        kept = []
        for guild in guilds:
            if guild and winner.get(guild) == alliance_name and guild not in kept:
                kept.append(guild)
        cleaned[alliance_name] = kept
    return cleaned


def format_alliances(alliances) -> str:
    parts = [f"{name}:{','.join(guilds)}" for name, guilds in alliances.items()]
    if not parts:
        return ""
    return ";".join(parts) + ";"


def alliances_match(left, right) -> bool:
    left_items = [(name, list(guilds)) for name, guilds in left.items()]
    right_items = [(name, list(guilds)) for name, guilds in right.items()]
    return left_items == right_items


def shipped_alliances() -> collections.OrderedDict:
    return effective_alliances(parse_alliances(DEFAULT_ALLIANCES_TEXT))


def apply_alliance_config() -> None:
    """Load alliances from the ini, falling back to the list shipped with this version."""
    global ALLIANCES, ALLIANCE_MAP, DEFAULT_ALLIANCE, CONF_ALLIANCES, CONF_EXTRA_ALLIANCES
    CONF_ALLIANCES = CONF.get("default", "alliances", fallback=DEFAULT_ALLIANCES_TEXT)
    CONF_EXTRA_ALLIANCES = CONF.get("default", "extra_alliances", fallback="")
    merged = merge_extra_alliances(parse_alliances(CONF_ALLIANCES), CONF_EXTRA_ALLIANCES)
    ALLIANCES = effective_alliances(merged)
    if not ALLIANCES:
        ALLIANCES = shipped_alliances()
    ALLIANCE_MAP = {}
    for alliance_name, guilds in ALLIANCES.items():
        for guild in guilds:
            ALLIANCE_MAP[guild] = alliance_name
    saved_default = CONF.get("default", "default_alliance", fallback="")
    if saved_default in ALLIANCES:
        DEFAULT_ALLIANCE = saved_default
    else:
        DEFAULT_ALLIANCE = next(iter(ALLIANCES))


def using_shipped_alliances() -> bool:
    return alliances_match(ALLIANCES, shipped_alliances())


def _drop_invalid_default_alliance(alliances) -> None:
    if not CONF.has_option("default", "default_alliance"):
        return
    if CONF.get("default", "default_alliance") not in alliances:
        CONF.set("default", "default_alliance", next(iter(alliances)))


def save_alliances(alliances, *, persist: bool = True) -> None:
    """Store the edited list. Matching the shipped list clears the custom settings."""
    cleaned = effective_alliances(alliances)
    if not cleaned:
        cleaned = shipped_alliances()
    if alliances_match(cleaned, shipped_alliances()):
        for key in ("alliances", "extra_alliances"):
            if CONF.has_option("default", key):
                CONF.remove_option("default", key)
    else:
        CONF.set("default", "alliances", format_alliances(cleaned))
        if CONF.has_option("default", "extra_alliances"):
            CONF.remove_option("default", "extra_alliances")
    _drop_invalid_default_alliance(cleaned)
    apply_alliance_config()
    if persist:
        write()


def reset_alliances(*, persist: bool = True) -> None:
    """Drop custom alliance settings so this version's list is used."""
    for key in ("alliances", "extra_alliances"):
        if CONF.has_option("default", key):
            CONF.remove_option("default", key)
    _drop_invalid_default_alliance(shipped_alliances())
    apply_alliance_config()
    if persist:
        write()


CONF_ALLIANCES = ""
CONF_EXTRA_ALLIANCES = ""
ALLIANCES = collections.OrderedDict()
ALLIANCE_MAP = {}
DEFAULT_ALLIANCE = ""
apply_alliance_config()

# Data store variables
PENDING_AUCTIONS = list()
IGNORED_AUCTIONS = list()
ACTIVE_AUCTIONS = dict()
HISTORICAL_AUCTIONS = dict()
LAST_WHO_SNAPSHOT = dict()
PLAYER_DB = dict()
ATTENDANCE_LOGS = list()
CREDITT_LOG = list()
GRATSS_LOG = list()
KILL_TIMERS = list()
CURRENT_ZONE = None
RAID_GROUPS = None
CREDITT_SASH_POS = 400
GRATSS_SASH_POS = 150
ACTIVE_SASH_POS = 215
HISTORICAL_SASH_POS = 215
RAIDTICK_ALERT_TIMER = None
RAIDTICK_REMINDER_COUNT = 0
AUCTION_ALERT_TIMERS = list()
RAID_OVERVIEW_GUILDS_ENABLED_CACHE = dict()
KILL_TIMER_SECTIONS_EXPANDED_CACHE = dict()
TAB_SELECTION = 0

# Calculated variables
TRIE = None
ITEMS = dict()
SPELLS = dict()
LAST_RAIDTICK = datetime.datetime.now()
LAST_NUMBER = 0
PLAYER_NAME = ""
LATEST_LOGFILE = None
PARSER_THREAD = None

# Theme
DARK_MODE = CONF.getboolean("theme", "dark_mode", fallback=True)
NATIVE_FILE_DIALOGS = CONF.getboolean("theme", "native_file_dialogs", fallback=False)

# Constants
BASE_WIKI_URL = "http://wiki.project1999.com"
SAVE_STATE_FILE = "state.json"

# Regexes
TIMESTAMP = r"\[(?P<time>\w{3} \w{3} \d{2} \d\d:\d\d:\d\d \d{4})\] +"

# Drop Matchers
MATCH_DROP_SAY = re.compile(TIMESTAMP + r"(?P<name>\w+) says?, '(?P<text>.*)'")
MATCH_DROP_OOC = re.compile(TIMESTAMP + r"(?P<name>\w+) says? out of character, '(?P<text>.*)'")
MATCH_DROP_AUC = re.compile(TIMESTAMP + r"(?P<name>\w+) auctions?, '(?P<text>.*)'")
MATCH_DROP_SHOUT = re.compile(TIMESTAMP + r"(?P<name>\w+) shouts?, '(?P<text>.*)'")
MATCH_DROP_GU = re.compile(
    TIMESTAMP + r"(?P<name>\w+) (tells the guild|say to your guild),"
    r" '(?P<text>.*)'"
)

# Bid Matchers
MATCH_BID_SAY = re.compile(TIMESTAMP + r"(?P<name>\w+) says?, '(?P<text>.*?(?P<bid>\d+(?!nd)).*)'")
MATCH_BID_OOC = re.compile(
    TIMESTAMP + r"(?P<name>\w+) says? out of character, "
    r"'(?P<text>.*?(?P<bid>\d+(?!nd)).*)'"
)
MATCH_BID_AUC = re.compile(TIMESTAMP + r"(?P<name>\w+) auctions?, '(?P<text>.*?(?P<bid>\d+(?!nd)).*)'")
MATCH_BID_SHOUT = re.compile(TIMESTAMP + r"(?P<name>\w+) shouts?, '(?P<text>.*?(?P<bid>\d+(?!nd)).*)'")
MATCH_BID_GU = re.compile(
    TIMESTAMP + r"(?P<name>\w+) (tells the guild|say to your guild),"
    r" '(?P<text>.*?(?P<bid>\d+(?!nd)).*)'"
)
MATCH_BID_TELL = re.compile(
    TIMESTAMP + r"(?P<name>\w+) (-> \w+: |tells you, ')"
    r"(?P<text>.*?(?P<bid>\d+(?!nd)).*)'?$"
)

# Random Matchers
MATCH_RAND1 = re.compile(TIMESTAMP + r"\*\*A Magic Die is rolled by (?P<name>\w+)\.")
MATCH_RAND2 = re.compile(
    TIMESTAMP + r"\*\*It could have been any number from (?P<from>\d+) to (?P<to>\d+), "
    r"but this time it turned up a (?P<result>\d+)\.(?P<name>\w+)"
)

# Other Matchers
MATCH_START_WHO = re.compile(TIMESTAMP + r"Players [oi]n EverQuest:")
MATCH_WHO = re.compile(
    TIMESTAMP
    # AFK, <LINKDEAD>, and "* GM *" may appear, in any order, before the class.
    + r"(?:(?:AFK\s+|<LINKDEAD>\s*|\*\s*GM\s*\*\s*))*"
    # "[60 Arch Mage]" or "[60 Arch Mage (Magician)]". The parenthetical is the
    # real class when a server prints a title plus the class name.
    + r"\[(?P<level>\d+ )?(?P<class>[A-Za-z][A-Za-z ]*?)"
    + r"(?: \((?P<base_class>[A-Za-z][A-Za-z ]*)\))?\] +"
    + r"(?P<name>\w+)(?: *\((?P<race>[\w ]+)\))?(?: *<(?P<guild>[\w \']+)>)?"
)
MATCH_END_WHO = re.compile(TIMESTAMP + r"There (are|is) (?P<count>\d+) players? in (?P<zone>[\w' ]+)\.")
MATCH_KILL = re.compile(TIMESTAMP + r"(?P<victim>[\w ]+) has been slain by (?P<killer>[\w ]+)!")
MATCH_ZONE_CHANGE = re.compile(TIMESTAMP + r"You have entered (?P<zone>[\w' ]+)\.")
MATCH_RAIDTICK = re.compile(TIMESTAMP + r".*RAID ?TICK.*", flags=re.IGNORECASE)
MATCH_CREDITT = re.compile(
    TIMESTAMP + r"(?P<from>.*) (-> (?P<name>\w+): |tells you, ')"
    r"(?P<message>.*creditt.*?)'?$",
    flags=re.IGNORECASE,
)
MATCH_GRATSS = re.compile(TIMESTAMP + r"(?P<from>.*?) .*?(, '|: )(?P<message>.*gratss.*?)'?$", flags=re.IGNORECASE)

DROP_CHANNEL_OPTIONS = {
    "say": MATCH_DROP_SAY,
    "ooc": MATCH_DROP_OOC,
    "auc": MATCH_DROP_AUC,
    "shout": MATCH_DROP_SHOUT,
    "gu": MATCH_DROP_GU,
}
BID_CHANNEL_OPTIONS = {
    "say": MATCH_BID_SAY,
    "ooc": MATCH_BID_OOC,
    "auc": MATCH_BID_AUC,
    "shout": MATCH_BID_SHOUT,
    "gu": MATCH_BID_GU,
    "tell": MATCH_BID_TELL,
}

MATCH_DROP = CONF.get("default", "drop_channels", fallback="say, ooc")
MATCH_DROP = [
    DROP_CHANNEL_OPTIONS[chan.strip().lower()]
    for chan in MATCH_DROP.split(",")
    if chan.strip().lower() in DROP_CHANNEL_OPTIONS
]
MATCH_BID = CONF.get("default", "bid_channels", fallback="say, auc, shout, gu")
MATCH_BID = [
    BID_CHANNEL_OPTIONS[chan.strip().lower()]
    for chan in MATCH_BID.split(",")
    if chan.strip().lower() in BID_CHANNEL_OPTIONS
]
PRIMARY_BID_CHANNEL = CONF.get("default", "primary_bid_channel", fallback="unset")

if NEEDS_WRITE:
    write()
