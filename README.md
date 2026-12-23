NinjaLooter Raid Manager for EQ
===============================

The `rust` branch contains the Tauri 2 desktop app. It reads EverQuest logs,
tracks attendance, auctions and kill times, and exports raid data to EQDKPlus
or Excel. Python is only needed to run the legacy app and its reference tests.

## Running the Rust app

With stable Rust, the native Tauri 2 build prerequisites, Node 22 or newer
and pnpm 11 installed, run these commands from the repository root.

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
```

For a standalone Windows build, run `pnpm tauri build --no-bundle` and open
`target/release/ninjalooter.exe`. Use a writable folder. Choose **File → Configure Log Directory** and enable logging in EQ with `/log on`. Live monitoring
begins at the end of the latest EQ log. Use **File → Replay Attendance Log**
to import earlier lines. Replaying the same time range twice can duplicate data.

Windows and Linux portable builds keep data beside the executable or AppImage.
On macOS the default is `~/Library/Application Support/NinjaLooter`.
`NINJALOOTER_HOME` overrides the data directory for testing. A copied
`ninjalooter.ini` and `state.json` can be used to migrate. The new app saves
to `state-v2.json` and leaves the Python save in place. Settings are shared
when both apps use the same folder.

The menu bar follows the Qt version. Use **Bidding → Alliance** to change or
edit alliances. Use **Options → Theme** to switch immediately. In the footer, **Settings… → Options** lets you preview
themes. The other advanced pages cover auction timing, default minimum DKP,
messages and alert sounds.

Use `item_data.json` beside `ninjalooter.ini` for per-item minimums, class
restrictions and NO DROP flags. **Tools… → Refresh item rules** reloads the
file without restarting. NinjaLooter 2 ignores legacy Google Sheets settings.

**File → Configure Log Directory** starts watching the new folder immediately.
NinjaLooter uses your operating system’s file picker for log folders, raid
files, exports and alert sounds.

Under **Settings… → Raid data**, **Export filename** defaults to
`yyyy-mm-dd_{tick1name}`. For a first raid tick named Vulak on December 24,
2026, both spreadsheet exports suggest `2026-12-24_Vulak.xlsx`. The date
uses your export time zone. An unnamed tick uses `Raid`. With no raid ticks,
the date is today’s. Leave the field blank for the old timestamped names.
NinjaLooter shortens long suggestions and replaces invalid filename characters
without changing the raid.

See [the port notes](docs/rust-port.md) for behavior changes, tests and packaging.
For player-facing changes, [add a release note](releasenotes/README.md) to your pull request.

## Python reference app

Copy `ninjalooter.ini.example` to `ninjalooter.ini` and configure
your log path, run `pip install -e .`, and you should be good to go!

The following screenshots show the Python interface.

Bidding
-------
![Bidding Tab](ninjalooter_bid_tab.png)

Attendance Management
---------------------
![Attendance Management Tab](ninjalooter_attendance_tab.png)

Population Rolls
----------------
![Population Roll Tab](ninjalooter_pop_tab.png)

Time of Death Tracking
----------------------
![Time of Death Tracking](ninjalooter_tod_tracking_tab.png)

Python tests
------------

Install `tox`

Run `tox -e lint,coverage`.

Python build
------------

Install `pyinstaller`

Run `pyinstaller --onefile ninjalooter_py.spec`.
