"""Synthetic EQ writes. Each batch is a separate append to a monitored file."""

from datetime import datetime, timedelta

RELEASE = {"version": "1.18.5", "body": "## Changes\n- Synthetic raid note\n- Second test entry"}
LOG = "Logs/eqlog_Adam_P1999Green.txt"
INI = """[default]
logdir = Logs
default_alliance = Kingdom
kill_timer_ttl_days = 0
confirm_exit = false
primary_bid_channel = auc
restrict_export = false
export_time_in_eastern = false
numbers = 1111
allow_excel_export = true
auto_swap_logfile = false
[theme]
mode = dark
dark_mode = true
[alerts]
text_enabled = true
audio_enabled = false
[min_dkp]
default = 1
"""


def batch(seconds, *messages):
    time = datetime(2020, 8, 16, 22, 46, 0) + timedelta(seconds=seconds)
    return "".join(f"[Sun Aug 16 {time:%H:%M:%S} 2020] {line}\r\n" for line in messages).encode("ascii")


def roster(seconds, *players):
    return batch(
        seconds,
        "Players on EverQuest:",
        "---------------------------",
        *players,
        f"There are {len(players)} players in Plane of Sky.",
    )


def roll(player, number, target=1111):
    return (
        f"**A Magic Die is rolled by {player}.",
        f"**It could have been any number from 0 to {target}, but this time it turned up a {number}.",
    )


BILL = "[50 Warrior] Bill (Dark Elf) <Kingdom> LFG"
ZOE = "[60 Druid] Zoe (Wood Elf) <Castle>"
JIM = "[59 Bard] Jim (Half Elf) <Kingdom>"
PETER = "[60 Cleric] Peter (Dwarf) <Lineage>"
OLD = batch(0, "Oldtimer says, 'Copper Disc'", "Oldtimer -> Adam: creditt Oldtimer 10")
TICK = batch(29, "Toald tells the guild, 'RAIDTICK'") + roster(32, ZOE, BILL, JIM, PETER)
EVENTS = batch(
    60,
    "Bill -> Toald: creditt Bill 10 for tanking",
    "Jim auctions, 'Gratss Bill on Blade of Carnage'",
    "Eye of Bill has been slain by an azarack!",
    "Eye of Veeshan has been slain by Bill!",
    "Jim says, 'Copper Disc, Jade Reaver'",
    "Peter says out of character, 'Blade of Carnage'",
)


def bids(first_roll):
    return batch(
        90,
        "Jim auctions, 'Copper Disc 9'",
        "Bill auctions, 'Copper Disc 12'",
        "Peter auctions, 'Copper Disc 11'",
        "Jim auctions, 'Copper Disc 25'",
        *roll("Peter", 18, 100),
        *roll("Zoe", first_roll),
        *roll("Zoe", 999),
        *roll("Peter", 42),
        *roll("Bill", 42),
    )


FOLLOWUP = (
    batch(599, "Toald tells the guild, 'RAIDTICK'")
    + roster(600, BILL, PETER)
    + batch(610, "Zoe auctions, 'Copper Disc 35'")
)
