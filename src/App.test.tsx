// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  render,
  screen,
  within,
  fireEvent,
  cleanup,
  waitFor,
} from "@testing-library/react";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { App } from "./App";
import { tabId, type Snapshot, type Auction, type Tick } from "./raid";

afterEach(async () => {
  cleanup();
  // The event API returns promises for its unlisten callbacks.
  await new Promise((resolve) => setTimeout(resolve, 0));
  clearMocks();
  vi.unstubAllGlobals();
});
function fixture(): Snapshot {
  const time = "2020-08-16T22:51:00";
  const first: Tick = {
    id: "old",
    name: "Sky",
    time,
    zone: "Plane of Sky",
    raidtick: true,
    players: { Bill: { class: "Warrior", level: 50, guild: "Kingdom" } },
  };
  const last = {
    ...first,
    id: "last",
    name: "Camp",
    time: "2020-08-16T22:52:00",
    players: { Jim: { class: "Monk", level: 55, guild: null } },
  };
  const roll: Auction = {
    item: {
      name: "Copper Disc",
      reporter: "Peter",
      time,
      id: "one",
      minimum: null,
    },
    kind: { Random: { target: 1111 } },
    entries: [["Bill", 0]],
    start: time,
    end: time,
    alliance: "Kingdom",
  };
  const rot = {
    ...roll,
    item: { ...roll.item, id: "two", name: "Jade Reaver" },
    entries: [],
  };
  return {
    revision: 1,
    version: "2.0.0-rc.4",
    time,
    log: null,
    error: null,
    monitor_error: "",
    options: {
      drop_channels: "say,ooc",
      default_alliance: "Kingdom",
      min_bid_time: "150",
      overview_class_order: "Warrior,Monk",
      hide_rots: "true",
      "min_dkp.default": "1",
    },
    alliances: [{ name: "Kingdom", guilds: ["Kingdom"] }],
    shipped: [],
    items: {},
    view: {},
    raid: {
      ticks: [first, last],
      last_who: last.players,
      zone: null,
      pending: [],
      ignored: [],
      active: [],
      history: [rot, roll],
      kills: [{ name: "an azarack", zone: null, island: 2, time }],
      creditt: [],
      gratss: [],
    },
  };
}
function mount(data: Snapshot) {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  mockWindows("main");
  const calls: object[] = [];
  mockIPC(
    (cmd, payload) => {
      const args = payload as Record<string, unknown>;
      if (cmd === "snapshot")
        return args.since === data.revision ? null : structuredClone(data);
      if (cmd === "history")
        return {
          notes: [{ tag: "v1.0", body: "Release notes" }],
          update: null,
        };
      if (cmd === "get_recent_logs") return { lines: [], file_path: null };
      if (cmd === "files")
        return [
          {
            path: "/raid/log.txt",
            character: "Bill",
            server: "Green",
            modified: 0,
          },
        ];
      if (cmd === "import_log") {
        calls.push(args);
        return {
          source: {
            path: "/raid/log.txt",
            len: 100,
            digest: Array(32).fill(17),
          },
          first: "2020-08-16T22:51:00",
          last: "2020-08-16T22:52:00",
          lines: 7,
          scan: {
            total_whos: 1,
            raidtick_whos: 1,
            creditt_count: 0,
            gratss_count: 0,
          },
        };
      }
      if (cmd === "browse_directory")
        return {
          folder: "/raid",
          up: "/",
          home: "/raid",
          separator: "/",
          rows: [
            [false, "Logs"],
            [true, "state.json"],
          ],
          suggestion: "",
        };
      if (cmd === "file_action") {
        calls.push(args);
        return null;
      }
      if (cmd === "act") {
        calls.push(args.action as object);
        return null;
      }
      if (cmd === "view") {
        Object.assign(data.view, args.changes);
        data.revision++;
      }
      if (cmd === "configure") {
        Object.assign(data.options, args.changes);
        data.revision++;
      }
    },
    { shouldMockEvents: true },
  );
  render(<App />);
  return calls;
}
const button = (name: string) => screen.getByRole("button", { name });
it("keeps named zero rolls visible when filtering rots and copies the right award", async () => {
  const calls = mount(fixture());
  const history = within(
    await screen.findByRole("table", { name: "Historical auctions" }),
  );
  expect(history.getByText("Bill")).toBeTruthy();
  expect(history.getByText("0")).toBeTruthy();
  expect(history.queryByText("ROT")).toBeNull();
  fireEvent.click(history.getByText("Bill"));
  fireEvent.click(button("Copy Text"));
  await waitFor(() => expect(calls).toEqual([{ type: "copy", id: "one" }]));
  fireEvent.click(screen.getByLabelText("Hide Rots"));
  expect(await history.findByText("ROT")).toBeTruthy();
});
it("pins a tick across tabs and uses the adjusted numbers in both clipboard commands", async () => {
  const data = fixture();
  data.view.tab = 1;
  const calls = mount(data);
  fireEvent.click(await screen.findByText("Sky"));
  fireEvent.click(button("Use for Pop Roll"));
  expect(screen.getByText("Bill")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Kingdom adjustment"), {
    target: { value: "4" },
  });
  fireEvent.click(button("½"));
  fireEvent.click(button("Attendance Logs"));
  fireEvent.click(button("Population Rolls"));
  expect(screen.getByText("1–2")).toBeTruthy();
  fireEvent.click(button("Copy Roll Text"));
  fireEvent.click(button("Copy Populations"));
  await waitFor(() =>
    expect(calls).toEqual(
      [true, false].map((roll) => ({
        type: "population",
        tick: "old",
        adjusted: [["Kingdom", 2]],
        roll,
      })),
    ),
  );
  fireEvent.click(button("Newer /who available"));
  expect(screen.getByText("Jim")).toBeTruthy();
  expect(screen.queryByText("Bill")).toBeNull();
});
it("preserves legacy tab numbers and guildless filters after retiring raid groups", async () => {
  expect([0, 1, 2, 3, 4, 5, 6, 7].map(tabId)).toEqual([0, 1, 2, 3, 5, 5, 6, 7]);
  const data = fixture();
  data.view.tab = 4;
  mount(data);
  expect(await screen.findByText("Jim")).toBeTruthy();
  expect(screen.getByText("No Warriors")).toBeTruthy();
  expect(screen.getByText("Monk (1 / 1)")).toBeTruthy();
  fireEvent.click(screen.getByLabelText("None"));
  expect(screen.queryByText("Jim")).toBeNull();
  fireEvent.click(button("Time of Death Tracking"));
  fireEvent.click(button("▾ Island 2"));
  fireEvent.click(button("Raid Overview"));
  expect(screen.queryByText("Jim")).toBeNull();
  fireEvent.click(button("Time of Death Tracking"));
  expect(screen.queryByText("an azarack")).toBeNull();
  fireEvent.click(button("▸ Island 2"));
  expect(screen.getByText("an azarack")).toBeTruthy();
  fireEvent.click(button("Logs"));
  expect(await screen.findByText("No log lines yet.")).toBeTruthy();
  fireEvent.click(button("Changelog"));
  expect(screen.getByText("Release notes")).toBeTruthy();
});
it("orders expired auctions by start time and cycles history back to completion order", async () => {
  const data = fixture();
  const [rot, roll] = data.raid.history;
  data.options.hide_rots = "false";
  data.raid.active = [
    { ...rot, start: "2020-08-16T23:00:00", end: null },
    { ...roll, end: null },
  ];
  mount(data);
  const active = within(
    await screen.findByRole("table", { name: "Active auctions" }),
  );
  expect(active.getAllByRole("row")[1].textContent).toContain("Copper Disc");
  expect(active.getAllByText("0s")).toHaveLength(2);
  expect(active.getAllByRole("row")[1].classList.contains("ending")).toBe(true);
  const history = within(
    screen.getByRole("table", { name: "Historical auctions" }),
  );
  const item = history.getByRole("button", { name: "Item" });
  const first = () => history.getAllByRole("row")[1].textContent;
  fireEvent.click(item);
  expect(first()).toContain("Copper Disc");
  fireEvent.click(item);
  expect(first()).toContain("Jade Reaver");
  fireEvent.click(item);
  expect(first()).toContain("Jade Reaver");
  expect(item.parentElement?.getAttribute("aria-sort")).toBe("none");
});

it("keeps the Qt attendance breakdown and saves the resized pane pair", async () => {
  const data = fixture();
  data.view.tab = 1;
  mount(data);
  expect(await screen.findByText("Kingdom: 1")).toBeTruthy();
  expect(screen.getByText("Kingdom: 0")).toBeTruthy();
  const separator = screen.getAllByRole("separator")[0];
  const sections =
    separator.parentElement!.querySelectorAll(":scope > section");
  for (const [i, h] of [400, 150, 150].entries())
    vi.spyOn(sections[i], "getBoundingClientRect").mockReturnValue({
      height: h,
    } as DOMRect);
  fireEvent.keyDown(separator, { key: "ArrowDown" });
  await waitFor(() =>
    expect(data.view.attendanceSplit).toEqual([415, 135, 150]),
  );
  fireEvent.doubleClick(separator);
  await waitFor(() =>
    expect(data.view.attendanceSplit).toEqual([400, 150, 150]),
  );
});
it("shows drop restrictions, tradability and the active announcement channel", async () => {
  const data = fixture();
  data.options.primary_bid_channel = "gu";
  const item = data.raid.history[1].item;
  data.raid.pending = [item];
  data.items[item.name] = {
    classes: ["DRU", "SHD"],
    nodrop: false,
    min_dkp: 1,
  };
  mount(data);
  const drops = within(await screen.findByRole("table", { name: "Drops" }));
  expect(drops.getByText("DRU, SHD")).toBeTruthy();
  expect(drops.getByText("Yes")).toBeTruthy();
  const channel = screen.getByRole("combobox", {
    name: "Announcement channel",
  });
  expect((channel as HTMLSelectElement).value).toBe("gu");
  fireEvent.change(channel, { target: { value: "auc" } });
  await waitFor(() => expect(data.options.primary_bid_channel).toBe("auc"));
});

const menuItem = (name: string) => screen.getByRole("menuitem", { name });
const menuLabels = (name: string) =>
  Array.from(
    screen.getByRole("menu", { name }).children,
    (el) => el.querySelector("button")?.getAttribute("aria-label") ?? "-",
  );
it("keeps Qt menu order and shortcuts with Theme in the Dark Mode slot", async () => {
  const data = fixture();
  data.options["theme.native_file_dialogs"] = "true";
  const calls = mount(data);
  const bar = await screen.findByRole("menubar");
  expect(
    within(bar)
      .getAllByRole("menuitem")
      .map((b) => b.getAttribute("aria-label")),
  ).toEqual(["File", "Options", "Bidding", "Alerts"]);
  fireEvent.click(menuItem("File"));
  expect(menuLabels("File")).toEqual([
    "Configure Log Directory",
    "-",
    "Export to Excel",
    "Export to EQDKPlus",
    "-",
    "Load State",
    "Replay Attendance Log",
    "Clear Data",
    "-",
    "Quit",
  ]);
  expect(menuItem("Export to Excel").hasAttribute("disabled")).toBe(true);
  expect(
    within(bar)
      .getAllByText(/^Ctrl\+/)
      .map((b) => b.textContent),
  ).toEqual(["Ctrl+E", "Ctrl+P", "Ctrl+L", "Ctrl+W"]);
  fireEvent.keyDown(window, { key: "p", ctrlKey: true });
  await waitFor(() => expect(calls[0]).toMatchObject({ kind: "eqdkp" }));
  fireEvent.click(menuItem("Options"));
  expect(menuLabels("Options")).toEqual([
    "Always On Top",
    "Auto-Switch Characters",
    "Confirm Exit",
    "Theme",
    "Use Native File Dialogs",
    "Export in Eastern Time",
  ]);
  fireEvent.click(
    screen.getByRole("menuitemcheckbox", { name: "Always On Top" }),
  );
  await waitFor(() => expect(data.options.always_on_top).toBe("true"));
  fireEvent.keyDown(window, { altKey: true, key: "l" });
  expect(menuLabels("Alerts")).toEqual(["Audio Alerts", "Text Alerts"]);
  fireEvent.click(
    screen.getByRole("menuitemcheckbox", { name: "Text Alerts" }),
  );
  await waitFor(() => expect(data.options["alerts.text_enabled"]).toBe("true"));
});
it("follows the Qt keyboard path past disabled Excel into and back out of Alliance", async () => {
  const data = fixture();
  data.options.allow_excel_export = "false";
  const calls = mount(data);
  await screen.findByRole("menubar");
  fireEvent.keyDown(window, { altKey: true, key: "f" });
  expect(document.activeElement).toBe(menuItem("Configure Log Directory"));
  for (const [key, label] of [
    ["ArrowDown", "Export to EQDKPlus"],
    ["ArrowRight", "Always On Top"],
    ["ArrowRight", "Show Ignored Items..."],
    ["ArrowDown", "Alliance"],
    ["ArrowRight", "Kingdom"],
    ["ArrowLeft", "Alliance"],
    ["Escape", "Bidding"],
  ]) {
    fireEvent.keyDown(document.activeElement!, { key });
    expect(document.activeElement?.getAttribute("aria-label")).toBe(label);
  }
  expect(screen.queryByRole("menu")).toBeNull();
  expect(calls).toEqual([]);
});

it("preserves empty channel lists and restores individual channels like Qt", async () => {
  const data = fixture();
  data.options.drop_channels = "OOC , say";
  data.options.bid_channels = "tell";
  mount(data);
  await screen.findByRole("menubar");
  async function toggle(
    group: "Drop" | "Bid",
    name: string,
    checked: boolean,
    expected: string,
  ) {
    fireEvent.click(menuItem("Bidding"));
    fireEvent.click(menuItem(group + " Channels"));
    fireEvent.click(screen.getByRole("menuitemcheckbox", { name, checked }));
    const key = group === "Drop" ? "drop_channels" : "bid_channels";
    await waitFor(() => expect(data.options[key]).toBe(expected));
  }
  await toggle("Drop", "ooc", true, "say");
  await toggle("Drop", "say", true, "");
  await toggle("Bid", "tell", true, "");
  await toggle("Drop", "ooc", false, "ooc");
  await toggle("Bid", "gu", false, "gu");
  expect(data.options.drop_channels).toBe("ooc");
});

it("selects a named theme from Options and keeps System Default distinct", async () => {
  const data = fixture();
  data.options["theme.mode"] = "system";
  mount(data);
  await screen.findByRole("menubar");
  fireEvent.click(menuItem("Options"));
  fireEvent.keyDown(menuItem("Theme"), { key: "ArrowRight" });
  expect(menuLabels("Theme")).toEqual([
    "System Default",
    "Qeynos Harbor",
    "Nektulos Forest",
    "Gnomish Terminal",
    "Iceclad Ocean",
    "Kelethin Treetops",
    "Lavastorm Mountains",
    "Paineel Undercity",
    "Erudin Library",
  ]);
  expect(screen.getByRole("menuitemradio", { checked: true })).toBe(
    document.activeElement,
  );
  fireEvent.click(
    screen.getByRole("menuitemradio", { name: "Kelethin Treetops" }),
  );
  await waitFor(() =>
    expect(document.documentElement.dataset.theme).toBe("kelethin"),
  );
  expect(data.options["theme.mode"]).toBe("kelethin");
  fireEvent.click(menuItem("Options"));
  fireEvent.mouseEnter(menuItem("Theme"));
  expect(
    screen.getByRole("menuitemradio", { checked: true }).textContent,
  ).toContain("Kelethin Treetops");
  fireEvent.click(
    screen.getByRole("menuitemradio", { name: "System Default" }),
  );
  await waitFor(() => expect(data.options["theme.mode"]).toBe("system"));
});
it("navigates Qt Bidding submenus, updates channels and restores the checked alliance", async () => {
  const data = fixture();
  data.alliances.push({ name: "Castle", guilds: ["Castle"] });
  mount(data);
  await screen.findByRole("menubar");
  fireEvent.keyDown(window, { altKey: true, key: "b" });
  expect(menuLabels("Bidding")).toEqual([
    "Show Ignored Items...",
    "-",
    "Alliance",
    "Drop Channels",
    "Bid Channels",
    "Restrict Bids to Alliance",
    "Restrict Export to Alliance",
    "Ignore Droppable Items",
    "Tick Before Loot (Quake Mode)",
    "Use Cached Player Data",
  ]);
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(menuItem("Alliance"));
  fireEvent.keyDown(document.activeElement!, { key: "ArrowRight" });
  expect(menuLabels("Alliance")).toEqual([
    "Kingdom",
    "Castle",
    "-",
    "Edit Alliances...",
  ]);
  expect(
    screen.getByRole("menuitemradio", { checked: true }).textContent,
  ).toContain("Kingdom");
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Castle" }));
  await waitFor(() => expect(data.options.default_alliance).toBe("Castle"));
  fireEvent.click(menuItem("Bidding"));
  fireEvent.mouseEnter(menuItem("Bid Channels"));
  expect(menuLabels("Bid Channels")).toEqual([
    "say",
    "ooc",
    "auc",
    "shout",
    "gu",
    "tell",
  ]);
  fireEvent.mouseEnter(menuItem("Drop Channels"));
  expect(menuLabels("Drop Channels")).toEqual([
    "say",
    "ooc",
    "auc",
    "shout",
    "gu",
  ]);
  fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "auc" }));
  await waitFor(() => expect(data.options.drop_channels).toBe("say,ooc,auc"));
});
describe("desktop dialogs", () => {
  beforeEach(() => {
    const proto = HTMLDialogElement.prototype;
    const original = proto.showModal;
    const close = proto.close;
    proto.showModal = function () {
      this.open = true;
    };
    proto.close = function () {
      this.open = false;
    };

    return () => {
      cleanup();
      proto.showModal = original;
      proto.close = close;
    };
  });
  it("loads a selected raid through the themed picker when native dialogs are off", async () => {
    const data = fixture();
    data.options["theme.native_file_dialogs"] = "false";
    const calls = mount(data);

    await screen.findByRole("menubar");
    fireEvent.keyDown(window, { key: "l", ctrlKey: true });
    fireEvent.click(await screen.findByText("state.json"));
    fireEvent.click(button("Open"));
    await waitFor(() =>
      expect(calls).toEqual([{ kind: "load", path: "/raid/state.json" }]),
    );
  });

  it("uses the next picker immediately after switching in Options", async () => {
    const data = fixture();
    data.options["theme.native_file_dialogs"] = "false";
    const calls = mount(data);
    await screen.findByRole("menubar");
    const choose = () => {
      fireEvent.click(menuItem("File"));
      fireEvent.click(menuItem("Configure Log Directory"));
    };
    choose();
    await screen.findByText("Select Log Directory");
    fireEvent.click(button("Cancel"));
    fireEvent.click(menuItem("Options"));
    fireEvent.click(
      screen.getByRole("menuitemcheckbox", { name: "Use Native File Dialogs" }),
    );
    await waitFor(() =>
      expect(data.options["theme.native_file_dialogs"]).toBe("true"),
    );
    choose();
    await waitFor(() =>
      expect(calls).toEqual([{ kind: "directory", path: undefined }]),
    );
    expect(screen.queryByText("Select Log Directory")).toBeNull();
  });

  it("passes the exact scanned prefix back on import", async () => {
    const calls = mount(fixture());
    await screen.findByRole("menubar");
    fireEvent.click(menuItem("File"));
    fireEvent.click(menuItem("Replay Attendance Log"));
    await screen.findByText("/raid/log.txt");
    fireEvent.click(button("Scan log"));
    await screen.findByText(/7 lines/);
    fireEvent.click(button("Import"));
    await waitFor(() => expect(calls).toHaveLength(2));
    expect(calls[1]).toMatchObject({
      request: {
        mode: "attendance",
        path: "/raid/log.txt",
        source: { path: "/raid/log.txt", len: 100, digest: Array(32).fill(17) },
      },
    });
  });
  it("previews each theme, restores on cancel and saves across settings pages", async () => {
    const data = fixture();
    data.options["theme.mode"] = "dark";
    mount(data);
    await screen.findByRole("menubar");
    fireEvent.click(button("Settings…"));
    const theme = screen.getByLabelText("Theme") as HTMLSelectElement;
    expect(theme.options).toHaveLength(9);
    expect(screen.queryByLabelText("Back up on clear")).toBeNull();
    for (const name of [
      "light",
      "dark",
      "gnomish",
      "iceclad",
      "kelethin",
      "lavastorm",
      "paineel",
      "erudin",
    ]) {
      fireEvent.change(theme, { target: { value: name } });
      expect(document.documentElement.dataset.theme).toBe(name);
    }
    fireEvent.click(button("Cancel"));
    expect(document.documentElement.dataset.theme).toBe("dark");
    fireEvent.click(button("Settings…"));
    fireEvent.change(screen.getByLabelText("Theme"), {
      target: { value: "iceclad" },
    });
    fireEvent.click(button("Raid data"));
    expect(screen.queryByLabelText("Always on top")).toBeNull();
    fireEvent.click(screen.getByLabelText("Back up on clear"));
    fireEvent.click(button("Save"));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.documentElement.dataset.theme).toBe("iceclad");
    expect(data.options.backup_on_clear).toBe("true");
    expect(data.options["theme.mode"]).toBe("iceclad");
    expect(data.options.alliances).toBeUndefined();
  });
});
