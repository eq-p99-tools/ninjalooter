// @vitest-environment jsdom
import { afterEach, beforeEach, it, expect, vi } from "vitest";
import {
  act,
  cleanup,
  render,
  screen,
  fireEvent,
  waitFor,
  within,
} from "@testing-library/react";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Channel } from "@tauri-apps/api/core";
import { App } from "./App";
import { THEME_OPTIONS } from "./app/theme";
import type { Snapshot } from "./raid";

beforeEach(() => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  mockWindows("main");
  const proto = HTMLDialogElement.prototype;
  const original = { showModal: proto.showModal, close: proto.close };
  proto.showModal = function () {
    this.open = true;
  };
  proto.close = function () {
    this.open = false;
  };
  return () => {
    cleanup();
    Object.assign(proto, original);
  };
});
afterEach(async () => {
  cleanup();
  await new Promise((resolve) => setTimeout(resolve, 0));
  clearMocks();
  vi.unstubAllGlobals();
});

const releaseURL = "https://github.com/eq-p99-tools/ninjalooter/tree/abc";
const provenanceURL =
  "https://github.com/eq-p99-tools/ninjalooter/actions/runs/123";
async function mount(
  exportFile?: string | Error,
  monitorError = "",
  responses = new Map<string, unknown>(),
) {
  const data: Snapshot = {
    revision: 1,
    version: "2.0.0",
    time: "2020-08-16T22:51:00",
    log: null,
    error: null,
    monitor_error: monitorError,
    options: {
      "theme.mode": "system",
      allow_excel_export: "true",
      default_alliance: "Red",
      primary_bid_channel: "gu",
      drop_channels: "",
      bid_channels: "",
    },
    alliances: [
      { name: "Red", guilds: ["One", "Two"] },
      { name: "Blue", guilds: ["Three"] },
    ],
    shipped: [
      { name: "Good Guys", guilds: ["Good Guys"] },
      { name: "Red", guilds: ["One"] },
    ],
    items: {},
    view: { tab: 6 },
    raid: {
      ticks: [],
      last_who: {},
      zone: null,
      pending: [],
      ignored: [],
      active: [],
      history: [],
      kills: [],
      creditt: [],
      gratss: [],
    },
  };
  const calls: [string, unknown][] = [];
  const fail = new Set<string>();
  const levels = ["DEBUG", "INFO", "WARN", "ERROR", "CRITICAL"];
  let logs = levels.map((level) => ({
    timestamp: "12:00:00",
    level,
    target: "raid",
    message: level + " test log",
  }));
  mockIPC(
    (cmd, payload) => {
      const args = payload as Record<string, unknown>;
      if (cmd === "snapshot")
        return args.since === data.revision ? null : structuredClone(data);
      calls.push([cmd, args]);
      if (fail.has(cmd) || fail.has(String(args.kind)))
        throw new Error(cmd + " failed");
      if (responses.has(cmd)) return responses.get(cmd);
      if (cmd === "history")
        return {
          notes: [
            {
              tag: "v2.1.0",
              body:
                "## Features\n* **Safe** <img src=x>\n[Source](" +
                releaseURL +
                ") · [Build and provenance](" +
                provenanceURL +
                ") [bad](javascript:test)",
            },
          ],
          update: { tag: "v2.1.0" },
        };
      if (cmd === "configure" || cmd === "view") {
        Object.assign(
          cmd === "configure" ? data.options : data.view,
          args.changes,
        );
        data.revision++;
      }
      if (
        cmd === "file_action" &&
        exportFile &&
        ["excel", "eqdkp"].includes(String(args.kind))
      ) {
        if (exportFile instanceof Error) throw exportFile;
        return exportFile;
      }
      if (cmd === "file_action")
        return args.kind === "directory"
          ? "/raid/logs"
          : args.kind === "sound"
            ? "/raid/bell.wav"
            : null;
      if (cmd === "clear_logs") logs = [];
      if (cmd === "get_recent_logs")
        return {
          lines: logs.filter(
            (l) =>
              levels.indexOf(l.level) >= levels.indexOf(String(args.minLevel)),
          ),
          file_path: "/raid/ninjalooter.log",
        };
      if (cmd === "install") return "Restart required";
      return null;
    },
    { shouldMockEvents: true },
  );
  render(<App />);
  await screen.findByRole("menubar");
  return { calls, data, fail, responses };
}
const menu = (name: string) =>
  fireEvent.click(screen.getByRole("menuitem", { name }));
const button = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
const set = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
const openEditor = () => {
  menu("Bidding");
  menu("Alliance");
  menu("Edit Alliances...");
};

it("matches the Qt guild move, rename, ordering and serialization including empty alliances", async () => {
  const { calls } = await mount();
  openEditor();
  expect(screen.getByText("Two is not in Red in this version.")).toBeTruthy();
  button("Add");
  set("Alliance name:", "Blue");
  button("OK");
  expect(screen.getByRole("alert").textContent).toMatch(/already an alliance/);
  set("Alliance name:", "New");
  button("OK");
  set("Guild tag", "Three");
  button("Add guild");
  expect(screen.getByText("Moved Three out of Blue.")).toBeTruthy();
  fireEvent.doubleClick(screen.getByLabelText("Yours"));
  expect(document.activeElement).toBe(screen.getByLabelText("Alliance name:"));
  set("Alliance name:", "Green");
  button("OK");
  button("Up");
  button("Save");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(calls).toContainEqual([
    "configure",
    {
      changes: {
        alliances: "Red:One,Two;Green:Three;Blue:;",
        extra_alliances: "",
      },
    },
  ]);
});

it("compares the shipped lists, handles remove, and only saves a confirmed reset", async () => {
  const { calls } = await mount();
  openEditor();
  set("Your guilds", "Two");
  button("Remove guild");
  expect(screen.getByText("Same guilds as this version.")).toBeTruthy();
  button("Down");
  button("Remove");
  expect(
    screen.getByRole("button", { name: "Remove" }).hasAttribute("disabled"),
  ).toBe(true);
  button("Reset to defaults");
  expect(document.activeElement).toBe(
    screen.getByRole("button", { name: "OK" }),
  );
  fireEvent.click(
    within(screen.getByRole("dialog", { name: "Reset alliances" })).getByText(
      "Cancel",
    ),
  );
  expect(calls.filter(([cmd]) => cmd === "configure")).toHaveLength(0);
  button("Reset to defaults");
  button("OK");
  await screen.findByText(/Using the version defaults/);
  expect(calls).toContainEqual([
    "configure",
    { changes: { alliances: "", extra_alliances: "" } },
  ]);
  button("Cancel");
});

it("toggles each Qt check and both channel submenus independently", async () => {
  const { data } = await mount();
  for (const [root, label, key] of [
    ["Options", "Always On Top", "always_on_top"],
    ["Options", "Auto-Switch Characters", "auto_swap_logfile"],
    ["Options", "Confirm Exit", "confirm_exit"],
    ["Options", "Export in Eastern Time", "export_time_in_eastern"],
    ["Bidding", "Restrict Bids to Alliance", "restrict_bids"],
    ["Bidding", "Restrict Export to Alliance", "restrict_export"],
    ["Bidding", "Ignore Droppable Items", "nodrop_only"],
    ["Bidding", "Tick Before Loot (Quake Mode)", "tick_before_loot"],
    ["Bidding", "Use Cached Player Data", "remember_player_data"],
    ["Alerts", "Audio Alerts", "alerts.audio_enabled"],
    ["Alerts", "Text Alerts", "alerts.text_enabled"],
  ]) {
    menu(root);
    const old = data.options[key] === "true";
    fireEvent.click(
      screen.getByRole("menuitemcheckbox", { name: label, checked: old }),
    );
    await waitFor(() => expect(data.options[key]).toBe(String(!old)));
  }
  for (const [name, key] of [
    ["Drop Channels", "drop_channels"],
    ["Bid Channels", "bid_channels"],
  ]) {
    const channels = ["say", "ooc", "auc", "shout", "gu"];
    if (key === "bid_channels") channels.push("tell");
    for (const [i, label] of channels.entries()) {
      menu("Bidding");
      menu(name);
      fireEvent.click(
        screen.getByRole("menuitemcheckbox", { name: label, checked: false }),
      );
      await waitFor(() =>
        expect(data.options[key]).toBe(channels.slice(0, i + 1).join(",")),
      );
    }
  }
});

it("themes exit and save errors without discarding the settings underneath", async () => {
  const { calls } = await mount();
  const { channel } = calls.find(
    ([cmd]) => cmd === "register_exit_dialog",
  )![1] as {
    channel: Channel<string | null>;
  };
  const prompt = (message: string | null) =>
    act(() => channel.onmessage(message));
  button("Settings…");
  fill("Theme", "kelethin");
  dialogClick("Messages");
  fill("Reminder", "Unsaved {item}");
  prompt(null);
  prompt(null);
  const confirm = screen.getByRole("dialog", { name: "Confirm Exit" });
  expect(confirm.classList.contains("raid-dialog")).toBe(true);
  expect(document.documentElement.dataset.theme).toBe("kelethin");
  expect(document.activeElement).toBe(within(confirm).getByText("OK"));
  dialogClick("Cancel", "Confirm Exit");
  expect((screen.getByLabelText("Reminder") as HTMLInputElement).value).toBe(
    "Unsaved {item}",
  );
  prompt(null);
  fireEvent(
    screen.getByRole("dialog", { name: "Confirm Exit" }),
    new Event("cancel", { cancelable: true }),
  );
  prompt(null);
  dialogClick("OK", "Confirm Exit");
  prompt("Disk full");
  const failure = screen.getByRole("dialog", { name: "Could not save raid" });
  expect(within(failure).getByText("Disk full")).toBeTruthy();
  expect(document.activeElement).toBe(within(failure).getByText("OK"));
  dialogClick("OK", "Could not save raid");
  expect((screen.getByLabelText("Reminder") as HTMLInputElement).value).toBe(
    "Unsaved {item}",
  );
  expect(calls.filter(([cmd]) => cmd === "answer_exit")).toEqual([
    ["answer_exit", { confirmed: false }],
    ["answer_exit", { confirmed: false }],
    ["answer_exit", { confirmed: true }],
  ]);
});

it("defaults File → Clear Data to OK on each open and lets Escape cancel", async () => {
  const { calls } = await mount();
  const clear = () => {
    menu("File");
    menu("Clear Data");
    const dialog = screen.getByRole("dialog", { name: "Confirm Clear" });
    expect(document.activeElement).toBe(within(dialog).getByText("OK"));
    return dialog;
  };
  const actions = () => calls.filter(([cmd]) => cmd === "file_action");
  fireEvent(clear(), new Event("cancel", { cancelable: true }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(actions()).toHaveLength(0);
  clear();
  // jsdom does not synthesize the browser click from an Enter keydown.
  fireEvent.click(document.activeElement!);
  expect(actions()).toEqual([["file_action", { kind: "clear" }]]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("cycles the ambiguous File mnemonic, respects dialogs and dispatches Qt shortcuts", async () => {
  const { calls, data } = await mount();
  fireEvent.keyDown(window, { altKey: true, key: "f" });
  fireEvent.keyDown(document.activeElement!, { key: "c" });
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Clear Data");
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  menu("File");
  menu("Clear Data");
  fireEvent.keyDown(window, { ctrlKey: true, key: "w" });
  button("Cancel");
  expect(calls.some(([cmd]) => cmd === "exit_app")).toBe(false);
  for (const key of ["E", "p", "l", "s", "w"])
    fireEvent.keyDown(window, { ctrlKey: true, key });
  menu("File");
  menu("Configure Log Directory");
  await waitFor(() => expect(data.options.logdir).toBe("/raid/logs"));
  expect(
    calls
      .filter(([cmd]) => cmd === "file_action")
      .map(([, p]) => (p as { kind: string }).kind),
  ).toEqual(["excel", "eqdkp", "load", "save", "directory"]);
  expect(calls.filter(([cmd]) => cmd === "exit_app")).toHaveLength(1);
  menu("Bidding");
  menu("Show Ignored Items...");
  await waitFor(() =>
    expect(calls).toContainEqual(["open_detail", { kind: "ignored", id: "" }]),
  );
});

it("cycles the tabs, checks for updates, follows trusted source links, and dispatches an explicit install", async () => {
  const { calls, data } = await mount();
  fireEvent.keyDown(window, { ctrlKey: true, key: "Tab" });
  await waitFor(() => expect(data.view.tab).toBe(7));
  fireEvent.keyDown(window, { ctrlKey: true, shiftKey: true, key: "Tab" });
  await waitFor(() => expect(data.view.tab).toBe(6));
  fireEvent.keyDown(screen.getByText("Changelog"), { key: "ArrowRight" });
  expect(document.activeElement?.textContent).toBe("Logs");
  fireEvent.keyDown(document.activeElement!, { key: "ArrowLeft" });
  expect(document.activeElement?.textContent).toBe("Changelog");
  button("Tools…");
  fireEvent.click(
    within(screen.getByRole("dialog")).getByText("Check for updates"),
  );
  await screen.findByText("Safe");
  expect(document.querySelector("article img")).toBeNull();
  expect(screen.queryByRole("button", { name: "bad" })).toBeNull();
  button("Source");
  await waitFor(() =>
    expect(calls).toContainEqual(["open_release_link", { url: releaseURL }]),
  );
  button("Build and provenance");
  await waitFor(() =>
    expect(calls).toContainEqual(["open_release_link", { url: provenanceURL }]),
  );
  button("Install v2.1.0");
  expect(document.activeElement).toBe(
    screen.getByRole("button", { name: "Install" }),
  );
  expect(calls.some(([cmd]) => cmd === "install")).toBe(false);
  button("Install");
  await screen.findByText("Restart required");
  expect(document.activeElement).toBe(
    screen.getByRole("button", { name: "Quit" }),
  );
  expect(calls).toContainEqual(["install", { tag: "v2.1.0" }]);
});

it("keeps edits from all settings pages and uses the native alert picker", async () => {
  const { data } = await mount();
  button("Settings…");
  button("Raid data");
  set("Class order", "Warrior,Monk");
  fireEvent.click(within(screen.getByRole("dialog")).getByText("Bidding"));
  set("Announce in", "say");
  button("Alerts");
  fireEvent.click(screen.getByLabelText("Audio alerts"));
  button("Auction timing");
  set("Roll targets", "111,222");
  button("Item rules");
  set("Default minimum DKP", "5");
  button("Messages");
  set("Roll award", "You won {item}");
  button("Alert details");
  fireEvent.click(screen.getAllByText("Browse")[0]);
  await waitFor(() =>
    expect((screen.getByLabelText("New drop") as HTMLInputElement).value).toBe(
      "/raid/bell.wav",
    ),
  );
  button("Save");
  await waitFor(() =>
    expect(data.options).toMatchObject({
      overview_class_order: "Warrior,Monk",
      primary_bid_channel: "say",
      "alerts.audio_enabled": "true",
      numbers: "111,222",
      "min_dkp.default": "5",
      grats_message_roll: "You won {item}",
      "alerts.new_drop": "/raid/bell.wav",
    }),
  );
});

it("preserves all Logs toolbar choices when switching away and back", async () => {
  await mount();
  button("Logs");
  fireEvent.click(screen.getByLabelText("Word wrap"));
  fireEvent.click(screen.getByLabelText("Auto-scroll"));
  fireEvent.change(screen.getByRole("combobox"), {
    target: { value: "DEBUG" },
  });
  button("Changelog");
  expect(screen.queryByRole("log")).toBeNull();
  button("Logs");
  expect((screen.getByLabelText("Word wrap") as HTMLInputElement).checked).toBe(
    true,
  );
  expect(
    (screen.getByLabelText("Auto-scroll") as HTMLInputElement).checked,
  ).toBe(false);
  expect((screen.getByRole("combobox") as HTMLSelectElement).value).toBe(
    "DEBUG",
  );
});

it("dispatches native exports and Tools actions with explicit clear confirmation", async () => {
  const { calls } = await mount();
  for (const key of ["e", "p", "s"]) {
    fireEvent.keyDown(window, { ctrlKey: true, key });
  }
  button("Tools…");
  button("Refresh item rules");
  button("Tools…");
  button("Hide to tray");
  menu("File");
  menu("Clear Data");
  button("OK");
  await waitFor(() =>
    expect(
      calls.filter(([cmd]) => cmd === "file_action").map(([, args]) => args),
    ).toEqual([
      { kind: "excel" },
      { kind: "eqdkp" },
      { kind: "save" },
      { kind: "reload_items" },
      { kind: "clear" },
    ]),
  );
  expect(calls.some(([cmd]) => cmd === "hide_to_tray")).toBe(true);
});

it("leaves the log directory unchanged on cancel and retries the native chooser", async () => {
  const { calls, responses, data } = await mount();
  responses.set("file_action", null);
  menu("File");
  menu("Configure Log Directory");
  expect(calls).toContainEqual(["file_action", { kind: "directory" }]);
  expect(calls.some(([cmd]) => cmd === "configure")).toBe(false);
  responses.set("file_action", "/raid/new");
  menu("File");
  menu("Configure Log Directory");
  await waitFor(() => expect(data.options.logdir).toBe("/raid/new"));
  expect(calls.filter(([cmd]) => cmd === "configure")).toHaveLength(1);
});

it.each([
  ["/raid/attendance.xlsx", "Export Complete", "/raid/attendance.xlsx"],
  [new Error("file in use"), "Failed to Export", "file in use"],
] as const)(
  "shows the Qt export result for %s",
  async (result, title, expected) => {
    await mount(result);
    menu("File");
    menu("Export to EQDKPlus");
    const dialog = await screen.findByRole("dialog", { name: title });
    expect(dialog.textContent).toContain(expected);
    expect(document.activeElement).toBe(within(dialog).getByText("OK"));
    button("OK");
    expect(screen.queryByRole("dialog")).toBeNull();
  },
);

function dialogClick(name: string, title?: string) {
  const dialog = screen.getByRole("dialog", { name: title });
  fireEvent.click(within(dialog).getByRole("button", { name }));
}
function fill(label: string, value: string) {
  const field = screen.getByLabelText(label);
  fireEvent.click(field);
  fireEvent.change(field, { target: { value } });
  expect((field as HTMLInputElement).value).toBe(value);
}
async function dismiss(message: RegExp) {
  expect((await screen.findByRole("alert")).textContent).toMatch(message);
  button("Dismiss");
  expect(screen.queryByRole("alert")).toBeNull();
}

it("selects every theme and both example alliances through the actual submenus", async () => {
  const { data } = await mount();
  for (const { label, value } of THEME_OPTIONS) {
    menu("Options");
    menu("Theme");
    fireEvent.click(screen.getByRole("menuitemradio", { name: label }));
    await waitFor(() => expect(data.options["theme.mode"]).toBe(value));
    menu("Options");
    menu("Theme");
    expect(
      screen.getByRole("menuitemradio", { name: label, checked: true }),
    ).toBeTruthy();
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("menu")).toBeNull();
  }
  for (const name of ["Blue", "Red"]) {
    menu("Bidding");
    menu("Alliance");
    fireEvent.click(screen.getByRole("menuitemradio", { name }));
    await waitFor(() => expect(data.options.default_alliance).toBe(name));
  }
});

it("returns to invalid settings across pages and saves only corrected edits", async () => {
  const { calls } = await mount();
  button("Settings…");
  dialogClick("Auction timing");
  fill("Bid time in seconds", "1000000");
  fill("Roll targets", "111,0");
  dialogClick("Alert details");
  fill("Maximum tick reminders", "-1");
  dialogClick("Messages");
  fill("Reminder", "Still open for {item}");

  for (const [label, correction] of [
    ["Bid time in seconds", "999999"],
    ["Roll targets", "111, 222,"],
    ["Maximum tick reminders", "2"],
  ]) {
    dialogClick("Save");
    const field = screen.getByLabelText(label);
    expect(document.activeElement).toBe(field);
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(within(screen.getByRole("dialog")).getByRole("alert")).toBeTruthy();
    expect(calls.some(([cmd]) => cmd === "configure")).toBe(false);
    fill(label, correction);
    expect(field.hasAttribute("aria-invalid")).toBe(false);
  }

  dialogClick("Save");
  await screen.findByText("Settings saved");
  expect(calls.filter(([cmd]) => cmd === "configure")).toEqual([
    [
      "configure",
      {
        changes: {
          min_bid_time: "999999",
          numbers: "111, 222,",
          "alerts.max_raidtick_reminders": "2",
          bid_message_reminder: "Still open for {item}",
        },
      },
    ],
  ]);
});

it("edits every checkbox, list and field in Settings and retries a rejected save", async () => {
  const { data, fail, calls } = await mount();
  button("Settings…");
  const expected: Record<string, string> = {};
  function toggle(keys: string[]) {
    const controls = within(screen.getByRole("dialog")).getAllByRole(
      "checkbox",
    ) as HTMLInputElement[];
    expect(controls).toHaveLength(keys.length);
    controls.forEach((element, i) => {
      expected[keys[i]] = String(!element.checked);
      fireEvent.click(element);
      expect(String(element.checked)).toBe(expected[keys[i]]);
    });
  }
  function fields(rows: [string, string, string][]) {
    for (const [label, key, value] of rows) {
      fill(label, value);
      expected[key] = value;
    }
  }
  dialogClick("Options");
  for (const { value } of THEME_OPTIONS) fill("Theme", value);
  expected["theme.mode"] = "erudin";
  toggle([
    "always_on_top",
    "auto_swap_logfile",
    "confirm_exit",
    "export_time_in_eastern",
  ]);
  dialogClick("Bidding");
  for (const channel of ["gu", "say", "auc", "ooc", "tell", "shout"])
    fill("Announce in", channel);
  expected.primary_bid_channel = "shout";
  for (const [label, key] of [
    ["Drops", "drop_channels"],
    ["Bids", "bid_channels"],
  ]) {
    const group = screen.getByText(label).parentElement!;
    const choices = within(group).getAllByRole("checkbox");
    expect(choices).toHaveLength(key === "drop_channels" ? 5 : 6);
    for (const choice of choices) fireEvent.click(choice);
    expected[key] =
      "say,ooc,auc,shout,gu" + (key === "bid_channels" ? ",tell" : "");
  }
  for (const [label, key] of [
    ["Restrict bids to alliance", "restrict_bids"],
    ["Restrict export to alliance", "restrict_export"],
    ["Ignore droppable items", "nodrop_only"],
    ["Tick before loot (Quake mode)", "tick_before_loot"],
    ["Use cached player data", "remember_player_data"],
  ]) {
    fireEvent.click(screen.getByLabelText(label));
    expected[key] = "true";
  }
  dialogClick("Alerts");
  toggle(["alerts.audio_enabled", "alerts.text_enabled"]);
  dialogClick("Raid data");
  toggle(["backup_on_clear", "allow_excel_export"]);
  fields([
    ["Keep kill timers for days (0 keeps all)", "kill_timer_ttl_days", "7"],
    ["Class order", "overview_class_order", "Warrior,Cleric"],
    ["Export filename", "export_filename", "Raid_{tick1name}_yyyy-mm-dd"],
  ]);
  dialogClick("Auction timing");
  fields([
    ["Bid time in seconds", "min_bid_time", "120"],
    ["Drop cooldown in seconds", "drop_cooldown", "10"],
    ["Roll targets", "numbers", "1111,2222"],
  ]);
  dialogClick("Item rules");
  fields([["Default minimum DKP", "min_dkp.default", "20"]]);
  dialogClick("Messages");
  fields([
    ["New auction", "bid_message_new", "Bid {item}"],
    ["Reminder", "bid_message_reminder", "Closing {item}"],
    ["Roll", "roll_message", "Roll {target}"],
    ["DKP award", "grats_message_bid", "Award {number}"],
    ["Roll award", "grats_message_roll", "Award {roll}"],
  ]);
  dialogClick("Alert details");
  fields([["Maximum tick reminders", "alerts.max_raidtick_reminders", "3"]]);
  for (const [label, key] of [
    ["New drop", "alerts.new_drop"],
    ["Auction expiring", "alerts.auction_expiring"],
    ["New raid tick", "alerts.new_raidtick"],
    ["Raid tick reminder", "alerts.raidtick_reminder"],
  ]) {
    const field = screen.getByLabelText(label) as HTMLInputElement;
    const row = field.closest(".line") as HTMLElement;
    fireEvent.click(within(row).getByRole("button", { name: "Browse" }));
    await waitFor(() => expect(field.value).toBe("/raid/bell.wav"));
    expected[key] = "/raid/" + key + ".wav";
    fill(label, expected[key]);
  }
  fail.add("configure");
  button("Save");
  await dismiss(/configure failed/);
  expect(screen.getByRole("dialog", { name: "Settings" })).toBeTruthy();
  expect(data.options["theme.mode"]).toBe("system");
  fail.clear();
  button("Save");
  await screen.findByText("Settings saved");
  expect(calls.filter(([cmd]) => cmd === "configure")).toEqual([
    ["configure", { changes: expected }],
    ["configure", { changes: expected }],
  ]);
  expect(data.options).toMatchObject(expected);
  fireEvent.click(screen.getByRole("status"));
  menu("File");
  expect(
    screen
      .getByRole("menuitem", { name: "Export to Excel" })
      .hasAttribute("disabled"),
  ).toBe(true);
});

it("selects both alliance lists, rejects reserved tokens, cancels prompts and keeps unsaved edits private", async () => {
  const { calls, fail } = await mount();
  openEditor();
  fill("Yours", "Blue");
  fill("Shipped with this version", "Good Guys");
  fill("Shipped guilds", "Good Guys");
  expect(screen.getByText("Guilds in Blue")).toBeTruthy();
  button("Add");
  button("OK");
  expect(screen.getByRole("alert").textContent).toContain("cannot be empty");
  set("Alliance name:", "bad;");
  button("OK");
  expect(screen.getByRole("alert").textContent).toContain("semicolon");
  dialogClick("Cancel", "Add alliance");
  fireEvent.doubleClick(screen.getByLabelText("Yours"));
  dialogClick("Close", "Rename alliance");
  fill("Guild tag", "bad,tag");
  button("Add guild");
  expect(screen.getByRole("status").textContent).toContain("cannot include");
  fill("Guild tag", "Four");
  button("Add guild");
  expect(
    (screen.getByLabelText("Your guilds") as HTMLSelectElement).value,
  ).toBe("Four");
  button("Cancel");
  expect(calls.some(([cmd]) => cmd === "configure")).toBe(false);
  openEditor();
  expect(screen.queryByText("Four")).toBeNull();
  fail.add("configure");
  button("Save");
  await dismiss(/configure failed/);
  dialogClick("Close");
});

it("uses the native chooser from the status bar, File and Tools", async () => {
  const { calls, data } = await mount(undefined, "Log directory unavailable");
  button("Choose log directory");
  await waitFor(() => expect(data.options.logdir).toBe("/raid/logs"));
  menu("File");
  menu("Load State");
  button("Tools…");
  button("Save a copy… (Ctrl+S)");
  menu("File");
  menu("Export to Excel");
  expect(calls.filter(([cmd]) => cmd === "file_action")).toStrictEqual([
    ["file_action", { kind: "directory" }],
    ["file_action", { kind: "load" }],
    ["file_action", { kind: "save" }],
    ["file_action", { kind: "excel" }],
  ]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("handles canceled native pickers and unsuccessful actions without losing the app", async () => {
  const { calls, fail } = await mount();
  menu("File");
  menu("Load State");
  expect(calls).toContainEqual(["file_action", { kind: "load" }]);
  menu("File");
  menu("Export to Excel");
  expect(calls).toContainEqual(["file_action", { kind: "excel" }]);
  fail.add("load");
  menu("File");
  menu("Load State");
  await dismiss(/file_action failed/);
  fail.add("reload_items");
  button("Tools…");
  button("Refresh item rules");
  await dismiss(/file_action failed/);
  fail.add("hide_to_tray");
  button("Tools…");
  button("Hide to tray");
  await dismiss(/hide_to_tray failed/);
  fail.add("open_detail");
  menu("Bidding");
  menu("Show Ignored Items...");
  await dismiss(/open_detail failed/);
  fail.add("sound");
  button("Settings…");
  button("Alert details");
  fireEvent.click(screen.getAllByText("Browse")[0]);
  await dismiss(/file_action failed/);
  dialogClick("Close");
  menu("File");
  menu("Quit");
  await waitFor(() =>
    expect(calls.some(([cmd]) => cmd === "exit_app")).toBe(true),
  );
});

it("tries the update badge, offline retry, source failure, cancel, failed install and explicit retry and quit", async () => {
  const { calls, fail, data } = await mount();
  button("Logs");
  button("v2.1.0 available");
  await waitFor(() => expect(data.view.tab).toBe(6));
  fail.add("history");
  button("Check for updates");
  await screen.findByText(/Release notes unavailable/);
  dialogClick("OK", "Update Error");
  fail.clear();
  button("Check for updates");
  await screen.findByText("Update available · NinjaLooter v2.1.0");
  await waitFor(() =>
    expect(screen.queryByText(/Release notes unavailable/)).toBeNull(),
  );
  fail.add("open_release_link");
  button("Source");
  await dismiss(/open_release_link failed/);
  button("Install v2.1.0");
  button("Close");
  expect(calls.some(([cmd]) => cmd === "install")).toBe(false);
  fail.add("install");
  button("Install v2.1.0");
  button("Install");
  await dismiss(/install failed/);
  fail.clear();
  button("Install");
  await screen.findByText("Restart required");
  button("Quit");
  await waitFor(() =>
    expect(calls.filter(([cmd]) => cmd === "exit_app")).toHaveLength(1),
  );
});

it("recovers a failed log read, checks all five thresholds and clears the buffer", async () => {
  const { calls, fail } = await mount();
  fail.add("get_recent_logs");
  button("Logs");
  await screen.findByText(/get_recent_logs failed/);
  fail.clear();
  const levels = ["DEBUG", "INFO", "WARN", "ERROR", "CRITICAL"];
  for (const [index, level] of levels.entries()) {
    const input = screen.getByRole("combobox");
    fireEvent.click(input);
    fireEvent.change(input, { target: { value: level } });
    await waitFor(() =>
      expect(screen.getAllByText(/test log$/)).toHaveLength(
        levels.length - index,
      ),
    );
    expect(calls).toContainEqual([
      "get_recent_logs",
      { limit: 5000, minLevel: level },
    ]);
  }
  button("Clear");
  await screen.findByText("No log lines yet.");
  expect(calls.some(([cmd]) => cmd === "clear_logs")).toBe(true);
});

it("keeps an edited sound when the native picker is canceled and discards it on Close", async () => {
  const { calls, responses } = await mount();
  menu("File");
  menu("Clear Data");
  button("Close");
  button("Tools…");
  button("Close");
  button("Settings…");
  button("Alert details");
  const sound = screen.getByLabelText("New drop") as HTMLInputElement;
  fill("New drop", "/raid/original.wav");
  responses.set("file_action", null);
  fireEvent.click(screen.getAllByText("Browse")[0]);
  await waitFor(() =>
    expect(calls).toContainEqual(["file_action", { kind: "sound" }]),
  );
  expect(sound.value).toBe("/raid/original.wav");
  button("Close");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(calls.some(([cmd]) => cmd === "configure")).toBe(false);
});

it("distinguishes disabled, canceled, failed and successful export or clear actions", async () => {
  const { calls, data, fail } = await mount("/raid/prior.xlsx");
  menu("File");
  menu("Export to Excel");
  await screen.findByRole("dialog", { name: "Export Complete" });
  button("Close");
  expect(calls).toContainEqual(["file_action", { kind: "excel" }]);
  fail.add("clear");
  menu("File");
  menu("Clear Data");
  button("OK");
  await dismiss(/file_action failed/);
  fail.clear();
  button("Settings…");
  button("Raid data");
  fireEvent.click(screen.getByLabelText("Enable legacy Excel export"));
  button("Save");
  await waitFor(() => expect(data.options.allow_excel_export).toBe("false"));
  menu("File");
  fireEvent.click(screen.getByRole("menuitem", { name: "Export to Excel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.keyDown(window, { key: "e", ctrlKey: true });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(
    calls.filter(
      ([cmd, args]) =>
        cmd === "file_action" && (args as { kind: string }).kind === "excel",
    ),
  ).toHaveLength(1);
});

it("returns to a selected theme after cancel and keeps dialogs open on failed reset", async () => {
  const { data, fail } = await mount();
  menu("Options");
  menu("Theme");
  fireEvent.click(
    screen.getByRole("menuitemradio", { name: "Kelethin Treetops" }),
  );
  await waitFor(() =>
    expect(document.documentElement.dataset.theme).toBe("kelethin"),
  );
  button("Settings…");
  fill("Theme", "paineel");
  expect(document.documentElement.dataset.theme).toBe("paineel");
  button("Close");
  expect(document.documentElement.dataset.theme).toBe("kelethin");
  fail.add("configure");
  menu("Alerts");
  fireEvent.click(
    screen.getByRole("menuitemcheckbox", { name: "Text Alerts" }),
  );
  await dismiss(/configure failed/);
  expect(data.options["alerts.text_enabled"]).toBeUndefined();
  openEditor();
  button("Reset to defaults");
  button("OK");
  await dismiss(/configure failed/);
  expect(screen.getByText(/Custom alliances/)).toBeTruthy();
  button("Cancel");
});

it("locks the complete settings form during delayed validation and restores edits on failure", async () => {
  const { calls, responses } = await mount();
  let reject!: (reason: Error) => void;
  responses.set(
    "configure",
    new Promise((_, fail) => {
      reject = fail;
    }),
  );
  button("Settings…");
  button("Item rules");
  const label = "Default minimum DKP";
  fill(label, "37");
  button("Save");
  const field = screen.getByLabelText(label) as HTMLInputElement;
  expect(field.matches(":disabled")).toBe(true);
  expect(
    screen.getByRole("button", { name: "Saving…" }).matches(":disabled"),
  ).toBe(true);
  expect(
    screen.getByRole("button", { name: "Cancel" }).matches(":disabled"),
  ).toBe(true);
  fireEvent.submit(field.form!);
  expect(calls.filter(([cmd]) => cmd === "configure")).toHaveLength(1);
  reject(new Error("Settings changed on disk"));
  await dismiss(/Settings changed on disk/);
  expect(field.matches(":disabled")).toBe(false);
  expect(field.value).toBe("37");
  button("Cancel");
});

it.each([
  ["No Update Available", [{ tag: "v2.0.0", body: "Current build" }]],
  ["Update Check", []],
] as const)(
  "keeps startup quiet and reports %s on explicit checks",
  async (title, notes) => {
    const responses = new Map<string, unknown>([
      ["history", { notes, update: null }],
    ]);
    const { calls } = await mount(undefined, "", responses);
    await screen.findByText(
      notes.length ? "Current build" : "No release notes available.",
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    button("Check for updates");
    const feedback = await screen.findByRole("dialog", { name: title });
    expect(feedback.textContent).toContain("Version 2.0.0");
    expect(document.activeElement).toBe(within(feedback).getByText("OK"));
    expect(calls.filter(([cmd]) => cmd === "history")).toHaveLength(2);
    dialogClick("OK", title);
    expect(screen.queryByRole("dialog")).toBeNull();
  },
);

it("keeps a manual check newer than a late startup response", async () => {
  let finish!: (result: unknown) => void;
  const startup = new Promise((resolve) => {
    finish = resolve;
  });
  const responses = new Map<string, unknown>([["history", startup]]);
  const { calls } = await mount(undefined, "", responses);
  button("Tools…");
  responses.delete("history");
  dialogClick("Check for updates", "Tools");
  await screen.findByText("Update available · NinjaLooter v2.1.0");
  finish({ notes: [], update: null });
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(calls.filter(([cmd]) => cmd === "history")).toHaveLength(2);
  expect(screen.getByRole("button", { name: "Install v2.1.0" })).toBeTruthy();
});
