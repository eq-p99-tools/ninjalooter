# Runtime parity checks

Run `cargo test --workspace --locked` from the repository root. The [UI action tests](../crates/runtime/tests/ui_actions.rs) use synthetic log lines and temporary saves. They deserialize the JSON sent by the UI and call `Session::act` for all 20 [action variants](../crates/runtime/src/actions.rs). They check saved results across restarts, confirm that copying leaves the revision unchanged, and compare snapshots before and after rejected actions.

| Area | Actions | Checks |
| --- | --- | --- |
| Pending drops | `minimum`, `ignore`, `restore`, `start` | Set and clear a minimum, restore an ignored drop, reject low bids and conflicting roll targets. |
| Auction detail and history | `time`, `entries`, `copy`, `complete`, `reopen`, `undo_start` | Adjust a running or expired timer, reject stale edits, correct a bidder, copy an award, undo both stages and keep a zero roll. |
| Attendance | `toggle`, `name`, `add_player`, `remove_player`, `copy_tick`, `delete_tick` | Edit a tick, copy only eligible players and clear references to a deleted tick. |
| Messages | `credit`, `ignore_message` | Replace a player once on a raid tick and remove individual Creditt and Gratss entries. |
| Population and timers | `population`, `clear_kills` | Copy latest counts and adjusted roll ranges, reject stale selections and clear timers without losing attendance. |

[Portable tests](../crates/runtime/tests/portable.rs) also cover migration, backup recovery, worksheet names and log changes. The [shared Python fixture](rust-port.md#reference-replay) checks a representative replay. In a separate local comparison with Python at `98a7fab`, both exporters produced matching worksheet names, roster order and awards with alliance restrictions and Eastern time conversion disabled. Three Excel date serials differed by less than a microsecond.

These tests check returned clipboard text and persisted filter settings. Window interactions, visible filtering, OS clipboard delivery, actual notifications and audio require separate UI checks. Updater tests use local package fixtures and temporary files. They do not exercise network transfers, live signing, notarization or installation of a release.
