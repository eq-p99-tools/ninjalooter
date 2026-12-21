# Menu and dialog comparison

Run `pnpm exec vitest run src/MenuDialogs.test.tsx src/App.test.tsx src/features/logs/LogsPanel.test.tsx`. The tests exercise the rendered React controls using clicks, double-clicks, selection changes and keyboard events. They check the resulting screen state and desktop command arguments with a synthetic raid. The desktop commands are mocked.

| Area | Interactions checked |
| --- | --- |
| File | Configure Log Directory, both exports, Load State, Replay Attendance Log, Clear Data and Quit. Check shortcuts, disabled Excel export, cancellation, export results, failed clear, confirmation and error dismissal. |
| Options, Bidding and Alerts | Toggle all 11 switches and 11 channel choices. Select all nine theme entries, switch alliances, open the ignored list and open Edit Alliances. Test keyboard and pointer dismissal. |
| Edit Alliances | Compare both lists, add, double-click to rename, reorder, remove, assign and move guilds. Check invalid names, save with an empty alliance, cancel, confirmed reset and failed writes. |
| Settings | Visit all eight sections. Change every field, switch and channel. Browse each alert sound, preview themes, cancel, retry a failed save and verify the combined changes. |
| Tools and file pickers | Save a copy, refresh rules, check for updates and hide to tray. Check native picker requests from shortcuts, File, Tools, Settings and the status bar. Test cancel, retry and successful selection. |
| Changelog | Follow the update badge, check again after a failed request, activate source and provenance links, cancel, retry a failed install and request quit. Untrusted markup stays inert. |
| Logs | Toggle auto-scroll and word wrap, select every level, switch away and back, recover a failed read and clear the test buffer. |

The Windows comparison also exercised Qt widgets offscreen for menu toggles, alliance editing, logs, export feedback, canceled pickers and clear confirmation. Headless Edge rendered the Rust menus, submenus and sample dialogs at 855 × 800. These checks do not establish pixel identity, native OS picker behavior, tray behavior, audible playback, external navigation or live installation. The alliance dialog retains web controls. File selection always uses the operating system’s picker. Logs uses the shared proxy panel’s WARN label in place of Qt’s WARNING.
