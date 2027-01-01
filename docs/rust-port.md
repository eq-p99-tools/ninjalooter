# NinjaLooter Rust port

Use [Python at 98a7fab](https://github.com/eq-p99-tools/ninjalooter/tree/98a7fab81b8e3240ed90b81572378261ed3641a7) as the behavior reference. Preserve the decisions a raid leader can make, the messages they paste into EQ, and the data they take home. Layout, scheduling, storage internals and algorithms can change. Record any deliberate behavior change here with its rationale and a test.

## Settings

[settings.json](../crates/runtime/src/config/settings.json) defines the Settings dialog in display order. To add a standard control, put its INI key, label, kind and default in the appropriate page and block. Defaults are strings, including booleans and numbers. Integer fields require an inclusive maximum and can allow an empty value with `"optional": true`. Keep checkboxes together in their own block for the two-column layout. A block can include a heading and help text.

Rust reads the same schema for defaults and numeric limits. Keys managed elsewhere, such as the log directory, stay in `OUTSIDE_DIALOG` in [schema.rs](../crates/runtime/src/config/schema.rs). The UI checks changed values across pages before saving so an invalid edit returns focus to the affected field. Rust validates the configuration again on load and save. [MenuDialogs.test.tsx](../src/MenuDialogs.test.tsx) checks the submitted keys and corrections across pages.

## Live raid and desktop comparison

On Windows, use a checkout containing commit `98a7fab`, Rust, Node, pnpm, Edge and a Python environment with the dependencies from `pyproject.toml`. The Windows checks job runs the same suite. From the repository root in a fresh virtual environment run

```powershell
python -m pip install .
pnpm install --frozen-lockfile --ignore-scripts
python scripts/parity/run.py
```

An existing tox environment also works with `.tox\py3\Scripts\python.exe scripts/parity/run.py`. Use `--no-browser` to run just the paired Qt and Rust processes. Set `CHROMIUM` to select another Chromium executable. The runner builds the Rust example and prints a unique directory under `target/parity-*`. Open `light/report.html` or `dark/report.html` there to compare screenshots. Keep their adjacent image files together. Checkpoint JSON, input files, process logs and exports stay in the same disposable directory.

The [runner](../scripts/parity/run.py) starts three comparisons concurrently. Each has separate INIs and log directories. The Python parser and Rust session attach at EOF, then read identical byte batches from real files. The test controls when each poll happens. A restart launches fresh processes against their own saves. The [fixture](../scripts/parity/raid.py) covers rosters, messages, kills, multiple drops, simultaneous auctions, ties, rejected bids, copy actions and reopening a completed auction.

| Run | Python reference | What to expect |
| --- | --- | --- |
| Light | Original source extracted by Git at 98a7fab | First roll of 7 counts. The retry of 999 loses to the first attempt. |
| Dark | Python in the Rust checkout | First roll of 0 counts. The retry is ignored. Both runs award the tie to Peter and Bill. |
| Split writes | Original source at 98a7fab | [Explicit assertions](../scripts/parity/boundaries.py) cover original Python rejecting zero, losing a split drop or roller, consuming CR before LF and marking an old unmarked roster as a raid tick. Rust retains the partial input and requires a real tick marker. |

Raid comparisons retain entry order, roster order, winners, messages and log timestamps. Generated IDs differ. The tests allow up to one second of countdown skew and two seconds between wall-clock clicks, check batched drop notifications and compare populated cells in both workbook formats. They do not compare Excel styles.

Qt runs its real widgets offscreen, with clipboard, tray, audio and release fetches isolated. Chromium renders the app from Rust snapshots with a simulated Tauri bridge. It checks the commands emitted by clicks against the actions exercised on the runtime. The suite aligns row selections for screenshots and compares table content, dimensions, visible rows, controls and theme on the seven shared tabs and four detail views. It allows the Rust status bar, compact timestamps, default attendance selections, extra columns and population ranges. Raid Groups remains excluded. The apps render their own diagnostic logs and the same synthetic release note. A passing run still leaves native dialogs, real clipboard and tray integration, operating-system scheduling and other display scales to desktop testing.

## When NinjaLooter stops responding on Windows

If NinjaLooter freezes, check `ninjalooter.log` next to the raid save for
`Main window not responding` and, if it recovers, `Main window responding again`.
The first line gives the Windows UI thread ID, visibility, minimized state,
last instrumented UI operation and active operations across threads at
both the first missed reply and the five-second warning. These
are clues. An operation can be waiting for the thread that actually hung.

The next line, `Main window wait chain`, gives a Windows
[wait chain](https://learn.microsoft.com/en-us/windows/win32/api/wct/nf-wct-getthreadwaitchain)
for the UI thread at the warning. Read left to right to see what each thread
was waiting on, including sent messages, COM calls and locks. Thread nodes
include thread and process IDs and the executable's filename when available.
`cycle=true` means Windows detected a circular wait. `no observed wait`
can mean the thread was busy or Windows could not identify the wait.
Limited access can shorten the chain. A failed query logs the Windows error
number. The watchdog requests no extra privileges.

The watchdog adds no raid names, paths, lock names, window titles or chat. It appends
directly to the file, so these entries do not appear in the in-app viewer.

On Windows 11 a stand-in for a hung foreground window blocked the Alt+Tab
list in a controlled test, even when the original was minimized. To keep
switching available, NinjaLooter calls
[DisableProcessWindowsGhosting](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-disableprocesswindowsghosting)
for its own GUI process. This lasts until exit and does not prevent a freeze.
During a hang you lose the stand-in's move, minimize and close controls.
The usual close request may wait in the message queue. If the window never
recovers, press **Ctrl+Shift+Esc** and use **End task** in Task Manager.
Unsaved changes can be lost.

An independent thread sends a bounded `WM_NULL` to the main window once
per second. It reports five seconds of unanswered probes once per outage.
If a one-second probe takes more than two seconds, the watchdog discards
it and starts counting again. A pause longer than two seconds between
probes also resets the count, so time asleep cannot trigger a warning.
It never calls Tauri or locks the session. A page or worker that stalls
while the window still pumps messages may go undetected.

Run the logic tests with `cargo test --locked -p window-watch`. On a Windows
desktop with WebView2, build the frontend with `pnpm build` and run this
test in its own process. It deliberately stalls only its temporary window,
checks for one warning and one wait chain with the session lock held,
then verifies a single recovery. Check
Alt+Tab separately on a disposable desktop.

```powershell
cargo test --locked -p ninjalooter --features custom-protocol detail_stress::log_unresponsive_window -- --ignored --exact --nocapture
```

## Detail windows on Windows

Closing a bid, attendance or ignored-items window hides it and queues its removal. Attendance first saves the edited name and stays open if that fails. The next detail window waits for the previous removal to finish. This avoids dropping a webview while another is being created, the suspected freeze in [Tauri issue 16609](https://github.com/tauri-apps/tauri/issues/16609).

On an interactive Windows desktop with WebView2 and the frontend dependencies installed, run the following from the repository root. Use a separate test process so the watchdog can fail the run even if the UI thread hangs.

```powershell
pnpm build
cargo test --locked -p ninjalooter --features custom-protocol detail_stress::rapid_detail_windows -- --ignored --exact --nocapture
```

The [desktop test](../src-tauri/src/detail_stress.rs) uses a temporary home and the synthetic raid fixture. It first closes a window during a simulated failed creation and checks that it hides before removal. It then opens 300 real detail windows, varying when it closes the previous window. It checks that old windows disappear and the main window minimizes, restores and closes. A separate thread asks the main window for its size every 200 ms. Ten seconds without a reply after startup or 30 seconds without progress fails the test with the last completed round.

This checks NinjaLooter's own window responsiveness. Check the Windows Alt+Tab switcher separately during a run. A passing run cannot establish what caused the reported raid freeze.

## Audio checks

`cargo test -p ninjalooter audio::` feeds a drop and a raid tick through the log monitor, advances the auction and reminder clocks, and checks the four expected recordings through a Rodio mixer. The stress test plays 10,000 short custom WAV cues into one in-memory output, then simulates a device failure, a failed reconnect and recovery. A separate test switches the default between two working outputs and checks that a failed switch is retried on the next cue. These checks need no audio hardware.

To check routing on Windows, trigger an alert on speakers. Leave them connected, change the default output to a headset and trigger another alert without restarting the monitor. Confirm the second alert plays on the headset. Switch back and repeat.

On a machine with speakers or headphones, run `cargo test -p ninjalooter audio::tests::silent_device_smoke -- --ignored --exact`. It sends 100 silent cues through the system output, checks for a single successful open and waits for playback to drain. This does not measure audible volume or verify the physical speakers.

## Reference replay

Run [one synthetic raid](../ninjalooter/tests/fixtures/raid_replay.json) through a Rust library without a webview. The [Python tests](../ninjalooter/tests/test_replay_parity.py) verify the same expectations. Run them with `python -m tox -e py3` from the project virtual environment. The fixture uses unrestricted bidding, allows droppable items, and starts with empty state for each case. Times are inclusive EQ local timestamps. Compare the fields in each case, ignoring generated UUIDs.

| Case | Required result |
| --- | --- |
| Scan | One raid tick, one Creditt, one Gratss. Scanning leaves raid data unchanged. |
| Attendance only | Record Bill and the two messages. Leave auctions and kill timers empty. |
| Full replay through 22:53 | Jim leads at 25 DKP. Record Eye of Veeshan, ignore Eye of Bill. |
| Full replay through 22:55 | The operator awards Bill the item at 15 DKP. Close it once at the log time, without a duplicate Gratss entry. |
| Replay starting after the drop | Reconstruct the item from the opening announcement and preserve the same award. |

Both implementations pass these cases. [Rust's fixture test](../crates/raid-core/tests/replay.rs) compares the projected fields directly. [Additional regression tests](../crates/raid-core/tests/regressions.rs) cover live input and operator actions. The reference Python implementation remains available for compatibility tests.

### Run locally

From the repository root, run `cargo test --workspace --locked`. To inspect a real log, run the following command with a local path. Append `attendance` to skip auction and kill processing.

```powershell
cargo run --locked -p raid-core --example replay -- "C:\EverQuest\Logs\eqlog_charname_P1999Green.txt"
```

The example reads the file once, uses default settings and writes a diagnostic JSON snapshot to stdout. Its output includes character names and messages. Keep it local. It does not load the user's INI, replace `state.json`, or monitor the directory. For live input, `Engine::push_line` expects complete lines. The [live reader](../crates/runtime/src/tail.rs) buffers partial lines and tracks file offsets across rotation and character changes.

### Regression history

| Reference | Behavior covered |
| --- | --- |
| `9051157`, `66f4fc1` | Ignore numbers inside linked items and keep Bottled Djinni and Bloodstained Hilt separate. The monitor reuses one playback device across alerts. |
| `0c302dd`, `e12c7d6` | Use remembered guilds during a new /who. Filter player deaths and pets while retaining Eye of Veeshan. |
| `a3c7dc8` | The operator's announcement wins over unrelated bids in full replay. The export test checks the worksheet containing the winning entry. |
| [Issue 8](https://github.com/eq-p99-tools/ninjalooter/issues/8), `2781d65`, `4f6733b` | Calculate from a selected roster with current alliance membership and explicit ordering. [UI tests](../src/App.test.tsx) exercise pinning, adjustments and copying. The runtime tests verify deletion. |
| [Issue 9](https://github.com/eq-p99-tools/ninjalooter/issues/9), [issue 10](https://github.com/eq-p99-tools/ninjalooter/issues/10), `d63a44e` | Rust retains three simultaneous auctions and uses civil timestamps. The UI sorts on start time so countdowns reaching zero do not change order. |
| `0e2f0b4` | One reader tails the current log. The runtime coalesces saves and the UI keys rows by ID. No disk writes occur inside the engine. |

Rust uses elapsed **log time** for the drop cooldown so old logs replay consistently. A full replay counts an award once when the same speaker posts the same award in different channels within that cooldown. Repeating it in the same channel or reopening the auction can award another copy. Only a completed /who with an opening header creates a snapshot. A raid tick must precede or coincide with that snapshot by at most three seconds. Population roll text uses the same adjusted counts as the preview. The Python UI currently recomputes the text without its half and zero overrides.

### How to interpret passing tests

- The shared fixture checks the opening time, accepted bids, leader, final award, close time and absence of duplicate entries. Its scan test starts with a live auction. One synthetic log cannot establish compatibility with every guild's templates.
- The Python cancellation tests stop at known boundaries and inspect the completed tick or still-active auction. The Rust dialog cancels the isolated import before merge. A file write failure leaves the live raid unchanged.
- The Python EQDKP test checks both case-colliding sheet names and their distinct attendance timestamps. The Rust tests read the workbook XML, resolve shared strings and check which tick received each award.
- The Rust app omits the Raid Groups generator. Its roster-size rules could recommend a Cleric group with no clerics. Legacy tab 4 opens Raid Overview. The other tab IDs stay unchanged.
- A roll of zero counts and uses the player's attempt. A named winner with zero is distinct from a ROT. Zero DKP bids remain invalid. Both engines recognize matching award announcements from other speakers in full replay.

### Shared Logs UI

The source is [p99-login-proxy at 68dade5](https://github.com/eq-p99-tools/p99-login-proxy/tree/68dade5c22768379c44cea2d80f3b3fd20f87c9f). Keep `src/styles/app.css`, `src/styles/tokens.css`, `src/app/theme.ts`, `Button.tsx` and the Logs hook and barrel identical. The sole panel change is the empty message, “No log lines yet.” Keep application-specific CSS in a separate file. The Rust log store reuses the proxy's buckets, filtering and tests, omitting its proxy event formatter.

Run `pnpm install --frozen-lockfile`, `pnpm run check` and `pnpm test` for the UI tests. [Logs tests](../src/features/logs/LogsPanel.test.tsx) exercise the Tauri command contract. The [native shell](../src-tauri/src/main.rs) exposes the same log levels and clear operation.

## Tab comparison

Launch each app in dark mode with its own directory, INI and copy of the same Python save. Measure the untouched startup size first. Both clients should open at 855 × 800 logical pixels. The Windows comparison used a 25-player roster with three attendance snapshots, three pending drops, two active auctions, two awards and four kills. The Rust app adds a persistent status bar and keeps the Qt menus across the top. The footer’s **Settings…** button opens additional settings.

- Bidding and Attendance Logs keep the three vertically stacked tables, draggable dividers and actions on the right. Double-click a divider to reset the proportions. Bidding colors active rows by remaining time and shows completion times in history.
- Population Rolls keeps the roster beside the adjustments. The preview includes zero-count alliances, the total and each roll range. Raid Overview uses three columns at the default width and shows empty classes. Player names initially sort in ascending order.
- Time of Death Tracking keeps Plane of Sky and its numbered islands first. The filter also searches zones.
- Changelog includes app-specific tips and an update check. Both apps have Logs after Changelog. The shared proxy panel also shows the log path.

### Table capacity

Run `node scripts/check-rows.mjs` from the repository root after installing the UI dependencies. It uses Edge on Windows and Chromium elsewhere. Set `CHROMIUM` to override the executable. The test renders the raid tabs with synthetic data, default dividers and a separate browser profile. It counts complete rows below the sticky headers, including zone and island rows in Time of Death Tracking. It checks 720 × 634, 855 × 800, 960 × 720, 960 × 800, 1024 × 768, 1280 × 900 and 1280 × 1024.

The Qt reference uses the table viewport height divided by the row height, rounded down. The 855 × 800 and 960 × 800 Windows runs produced the same counts in both implementations. RC2 was measured at 960 × 800 only. The Qt rows were 22 px and the timer tree rows were 16 px.

| Table | Qt | RC2 | Updated |
| --- | ---: | ---: | ---: |
| Pending / Active / History | 8 / 8 / 7 | 7 / 7 / 7 | 9 / 9 / 9 |
| Ticks / Creditt / Gratss | 17 / 5 / 4 | 14 / 3 / 3 | 17 / 5 / 5 |
| Players / Alliance preview | 29 / 6 | 25 / 5 | 32 / 6 |
| Time of Death Tracking | 42 | 26 | 43 |
| Raid Overview per class | 6 | 5 | 6 |

## Interaction comparisons

Use Python `master` at `98a7fab` as the behavior reference. Exercise the visible controls with synthetic raid data, then compare what the user can observe, including the text copied, exports and state after restart. Check child windows and canceled or rejected edits separately. An assertion about a mocked command only checks what the UI requested.

| Checks | Coverage |
| --- | --- |
| [Bidding and child windows](parity-bidding.md) | Shared Qt and React bid examples, controls, native Windows checks and differences |
| [Attendance and rosters](parity-attendance.md) | Attendance Record, messages, replay, population, timers and overview |
| [Menus and dialogs](parity-menus.md) | Options, shortcuts, file actions, alliances, settings, logs and updates |
| [Runtime](parity-runtime.md) | All 20 raid action variants, persistence, export and migration |

## Desktop checks

Use `cargo test --workspace --locked` for the replay, recovery, log switching and update regressions. The Windows process test launches copies of its own test binary in temporary directories. It checks both a successful installation and rejection of changed staged bytes. No installed copy is replaced.

The monitor captures its read position and directory before doing filesystem work. It discards results from a previous raid or directory. Per-file offsets advance only on reads. Autosaves take a snapshot under the session lock and write it after releasing the lock. A separate writer lock serializes autosaves with raid replacement, replay commits and shutdown. On exit, wait for any in-flight monitor read before taking the writer lock. Take the writer lock before the session lock when both are required.

Replay verifies the scanned byte prefix during import. Timestamped class and guild observations let imports fill missing player data without overwriting a newer live observation. For older saves NinjaLooter infers observation times from stored ticks where possible.

Run `pnpm tauri dev` with `NINJALOOTER_HOME` pointing to a writable test directory. The native app reads `state-v2.json` first and falls back to `state.json` only if the native save is absent. On a load error it pauses monitoring. Use **File → Load State** to select `state-v2.previous.json` or another valid snapshot. Loading or clearing a corrupt native file preserves the unreadable bytes in a separate file.

The [runtime tests](../crates/runtime/tests/portable.rs) cover file changes, timer thresholds, legacy formats, imports, edits, saved filters and workbook contents. The [Python-generated save](../ninjalooter/tests/fixtures/python_state.json) uses fixed IDs for comparison. The [React tests](../src/App.test.tsx) cover table sorting, zero winners, population and overview behavior, tab migration, kill timer expansion, Logs and Changelog.

For a manual check, select a directory containing a copy of the fixture lines in `eqlog_Test_P1999Green.txt`. Disable expiry for historical kills by setting the timer lifetime to zero in Settings → Raid data. Use File → Replay Attendance Log, scan and select Full raid. Check Bill's award at 15 DKP. For live monitoring, start with an empty file and append lines after the character appears in the footer. A live auction starts when the operator clicks DKP Bid or Roll. Start, reminder and completion copy text for the operator to paste into EQ. Replay recognizes the standard announcement formats. Custom templates can change how an old log is interpreted.

| Workflow | What to verify before switching |
| --- | --- |
| Live log and replay | Start at EOF, select and switch characters, handle missing or rotated files, split lines and two-line rolls. Check time bounds, scan counts, progress and cancellation while live data arrives. |
| Bidding | Detect multiple linked items and names containing numbers. Respect cooldowns, ignored items, NO DROP, configured channels, alliance limits and proxy bids. Verify local overrides, minimums, random and bank items, and offline startup. Check that legacy Google Sheets settings are ignored and a failed local refresh preserves the active rules. |
| Auction controls | Start, edit, adjust time, remind, complete, undo and handle ties or rots. Keep row selection stable as timers change. Compare copied auction, reminder and award text exactly, including custom templates. Check totals, history, item links and alerts. |
| Attendance Logs | Match the three-second raid tick window. Retain player history for anonymous entries. Toggle, edit, copy and delete ticks. Apply or ignore Creditt, ignore Gratss, and preserve applied status across restart. |
| Population Rolls | Pin a tick while newer snapshots arrive. Delete it and fall back to the latest snapshot. Check alliance edits, adjustments, half, zero, reset, ranges and copied text. |
| Time of Death Tracking | Recognize zones and Sky islands, exclude player and pet deaths, filter, expire, clear and restore timers and collapsed sections. |
| Raid Overview | Check the selected roster, guild filters, guildless players, class order and totals. |
| Exports | Compare EQDKP workbook sheet names, row order and cell values. Cover case-only duplicate tick names, loot without a tick, before/after attribution, Eastern time, alliance filtering, adjustments and optional legacy Excel export. |
| Settings and recovery | Read existing `ninjalooter.ini` and `state.json`, including pre-1.14 player history and pre-1.16.10 auction end times. Preserve custom alliances, unknown settings, active and ignored items, filters and selected tab. Test manual load and backup on clear. |
| Desktop, Logs and Changelog | Verify tray actions, always-on-top, exit confirmation, themes, file dialogs, sound and text alerts. Lower the log level to reveal buffered messages, clear history, and verify release notes and update prompts. |

## Lessons from the proxy after the rewrite

- [Duplicate reads](https://github.com/eq-p99-tools/p99-login-proxy/pull/31) came from notifications during a write and again when it finished. For a growing EQ log, track file identity and byte offset, retain incomplete lines and drain complete lines promptly. Test two notifications for one write and two identical legitimate lines at different offsets.
- [Watcher recovery](https://github.com/eq-p99-tools/p99-login-proxy/commit/7db5910abe824edd2ec00e2154385311ec3eb502) and [Windows resume](https://github.com/eq-p99-tools/p99-login-proxy/commit/24437998a919ec3bebc5c44bc542ee8249b11e21) needed explicit handling. Simulate sleep and character changes. Check that exactly one reader continues and old callbacks cannot update the new character.
- [Local data loss](https://github.com/eq-p99-tools/p99-login-proxy/commit/ecd6414f5e6bc139a6114bf3b6773ebde01ffcb6) led to atomic saves and backups. Keep NinjaLooter's existing batched atomic writes. A corrupt load or failed migration must leave the last good file available. Distinguish an explicit clear from an empty load after an error.
- [Release parsing](https://github.com/eq-p99-tools/p99-login-proxy/commit/c8ee2848b5bec4a99bbabfd703c53db6657ecd34) and [Windows file locks](https://github.com/eq-p99-tools/p99-login-proxy/commit/ebafb73d16463b39e7f0165c28f49e1d60ff4541) affected upgrades. Test existing `rc1` tags as well as `rc.N`, skip malformed entries, verify the exact artifact before replacement and retain a rollback copy. See the proxy's [release workflow changes](https://github.com/eq-p99-tools/p99-login-proxy/pull/34).

### Menus

Check the four top-level menus, all three Bidding submenus and the tray against `ninjalooter/ui/menu_bar.py` and `ninjalooter/ui/window.py`. Keep the labels, order, shortcuts, separators and disabled states except for **Options → Theme**, which replaces Dark Mode, and the retired **Use Native File Dialogs** toggle. All file and folder pickers use the operating system, even with an old INI that disabled native dialogs. Open **File → Configure Log Directory** and check both cancel and selection. Switching directories must update the character and start reading new lines without restarting or replaying historical lines.

**Settings…** separates advanced options from settings available in the menus. Preview a theme in **Options**, then cancel to restore the saved theme. **Tools…** contains **Save a copy…**, **Refresh item rules**, **Check for updates** and **Hide to tray**. Ctrl+S still saves a copy.

## Release contract

Release titles use the full version without the leading `v` or app name. For example, tag `v2.0.0-rc.4` gets the title `2.0.0-rc.4`, and tag `v2.0.0` gets `2.0.0`.

[Rust and UI checks](../.github/workflows/checks.yml) runs on pull requests and pushes to the development branch with read-only repository access. It tests on Windows and Linux and compares Windows table capacity with Qt. It has no signing or draft jobs.

macOS jobs are off by default. Set the GitHub Actions repository variable `ENABLE_MACOS` to `true` before starting a run to add macOS to CI and tagged releases. A normal draft contains the Windows ZIP, Linux AppImage and `SHA256SUMS`. When macOS is enabled, the draft also requires the signed and notarized DMG. A failed or skipped Mac build or signing job then blocks the draft.

CI and the pull request notes preview follow the shared `v1` tag. The release workflow uses a full commit SHA for the build, signing and draft notes.

Add [release note fragments](../releasenotes/README.md) with player-facing changes. The [read-only pull request check](../.github/workflows/release-notes.yml) validates them. The shared workflow uses Reno to build each candidate’s notes from changes since the previous candidate in the same series, falling back to the previous stable release. Stable releases collect all changes since the previous stable release, including the one-time `releasenotes/notes/rollup/` entries for earlier candidates. Keep fragments in Git and make corrections in the repository before tagging.

The shared draft job appends [setup instructions](../.github/RELEASE_FOOTER.md) and links to the source, build and full changelog. Check the generated draft before publishing.

[The release caller](../.github/workflows/release.yml) uses the same pinned Tauri build, signing and draft workflow as P99 Login Proxy. Rust tags use `vX.Y.Z` or `vX.Y.Z-rc.N` with major version 2 or higher. The workspace version must match the tag without the leading v. The remote source branch is rust while the default branch is master or rust, then main after that transition. Coordinate tags, branch changes and publication with Adam.

The Windows signing job verifies the build digest, timestamped signature and single root EXE in the ZIP. The macOS signing job verifies the universal app identity and stapled disk image. The app uses WKWebView and requires no special JIT or unsigned-memory entitlements. The Linux build produces an x86_64 AppImage. Only final packages reach the shared checksum, attestation and draft steps. The legacy Python release path is limited to version 1 and its Discord job stays disabled.

The [update code](../crates/runtime/src/releases.rs) checks the GitHub asset digest and SHA256SUMS before extracting or staging an update. On Windows and Linux it retains the previous executable as a backup. Restart the app to run the installed build. On macOS the verified disk image opens for installation. A local unsigned build cannot exercise the protected signing environments or validate a published upgrade end to end.
