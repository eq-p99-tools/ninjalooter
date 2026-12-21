# Bidding and desktop comparison

## Shared expectations

The [Qt test](../ninjalooter/tests/test_bid_detail_parity.py), [React test](../src/Bidding.test.tsx) and [Tauri window test](../src-tauri/src/main.rs) share [bid_detail.json](../ninjalooter/tests/fixtures/bid_detail.json). The expected values came from the original Qt widgets. Confirm any proposed change against the old app before changing those values.

Run the following with the Python test dependencies installed. Use a disposable directory for each app so a settings write by one cannot affect the other.

```powershell
$env:QT_QPA_PLATFORM = "offscreen"
python -m unittest ninjalooter.tests.test_bid_detail_parity ninjalooter.tests.test_replay_parity
pnpm exec vitest run src/Bidding.test.tsx src/App.test.tsx
cargo test --workspace --locked
node scripts/check-rows.mjs
```

| Case | Expected observation |
| --- | --- |
| DKP | Open Belt of Iniquity. The 400 × 400 window shows Bid then Player. Mary 25 precedes Bill 10. Cancel an addition, add Tim at 45, rename him Sam, lower his bid to 23 and remove him from his new position. |
| Roll | Open Platinum Disc. Player precedes Roll. Jim's zero remains behind Ogey's 806. Add Tim at 500, rename him Sam, change the roll to 888 and remove him from the top row. |
| Concurrent changes | With a player cell open, receive a higher bid. Commit the name change to the original player. A stale snapshot must never replace the live bid. Keep the window synchronized after completion. |
| Invalid edits | Cancel an inline change, reject an invalid amount and correct a rejected entry without losing other bids. |

The React tests also exercise Pending Drops, minimum changes, Ignore and restore, DKP Bid and Roll, Wiki targets, both Undo actions, timer controls, Copy Bid and Copy Text, Complete, all announcement channels, Hide Rots, both splitters, header sorting and detail column resizing. They verify command payloads with a mocked desktop. The [runtime tests](parity-runtime.md) apply the commands independently.

## Windows checks with synthetic data

- Measured the original Qt startup size and the Rust client at 855 × 800. Opened all seven retained tabs. Checked the three child windows and that closing a child leaves the main app running.
- Double-clicked an active auction in the built Windows app. A new 55 DKP log bid updated the open detail window, leader and total. Double-clicked a historical roll and checked that Bill's winning zero was present.
- Used the native directory picker to change from First to Third. Checked the title, status, log path, INI and monitoring messages. An independent test with a concurrently edited INI triggered the settings conflict warning.
- On upgrade, checked that Changelog opened. Entered Tim's 45 DKP bid in a fresh test raid. Canceled exit, then exited and reopened. Checked that Bidding, the monitored character and the winning bid persisted. Hid to tray and confirmed that a second launch restored the same window.

## Remaining differences and limits

The editor uses the app theme and an embedded Add form. Opening the same detail again focuses the existing window. Manual entries retain Rust validation for positive, distinct DKP amounts, character names, one roll per player and rolls within the die range. Qt can silently overwrite conflicting entries. Zero remains valid for rolls. Raid Groups remains intentionally absent. The Rust footer, theme choices and population previews are intentional additions.

The interactive desktop checks used Windows. The native Add form and live updates were exercised there. Inline editing and removal were compared in automated widget tests. These checks do not cover real EQ activity, OS clipboard delivery, all tray menu commands, audible playback, physical device changes, live update installation or macOS and Linux window behavior.
