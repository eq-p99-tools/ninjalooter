// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { Channel } from "@tauri-apps/api/core";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { type ReactNode, useState } from "react";
import { Attendance, AttendanceDetail } from "./Attendance";
import { Overview, Population, Timers } from "./Rosters";
import { RaidContext, type Snapshot, type Tick, type View } from "./raid";
import { Replay } from "./Replay";

beforeEach(() => {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  mockWindows("main");
  const proto = HTMLDialogElement.prototype;
  const original = proto.showModal,
    close = proto.close;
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
afterEach(async () => {
  cleanup();
  await new Promise((resolve) => setTimeout(resolve, 0));
  clearMocks();
  vi.unstubAllGlobals();
});

const first: Tick = {
  id: "a",
  time: "2020-08-15T22:30:05",
  raidtick: true,
  zone: "Plane of Sky",
  name: "Sky",
  players: {
    Zed: { level: 20, class: "Monk", guild: "K" },
    Bob: { level: 60, class: "Warrior", guild: "K" },
    Jim: { level: 10, class: "Shaman", guild: null },
  },
};
const second: Tick = {
  ...first,
  id: "b",
  name: "Camp",
  time: "2020-08-16T22:30:05",
  players: {},
};
const final: Tick = { ...second, id: "c", name: "Hill", raidtick: false };
const message = {
  id: "cred",
  time: second.time,
  user: "Bob",
  text: "Eve for Bob",
  raw: "",
  applied: false,
};
const kill = { time: first.time, name: "Wisp", zone: null, island: null };
function mount(
  children: ReactNode,
  ticks = [first, second, final],
  ipc = (cmd: string, args: unknown): unknown => null,
  alliances = [{ name: "Kingdom", guilds: ["K"] }],
) {
  const action = vi.fn(async (_type: string, _args?: object) => true);
  const config = vi.fn(async (_options: object) => true);
  const view = vi.fn();
  const commands = vi.fn(ipc);
  mockIPC(commands, { shouldMockEvents: true });
  function Wrapper() {
    const [v, update] = useState<View>({});
    const [settings, change] = useState({});
    const data: Snapshot = {
      revision: 1,
      version: "2",
      time: first.time,
      log: null,
      error: null,
      monitor_error: "",
      options: { ...settings, overview_class_order: "Warrior,Monk,Class" },
      alliances,
      shipped: [],
      items: {},
      view: v,
      raid: {
        last_who: first.players,
        ticks,
        zone: null,
        pending: [],
        active: [],
        ignored: [],
        history: [],
        creditt: [
          {
            ...message,
            id: "first-credit",
            user: "Alice",
            time: first.time,
            text: "Other credit",
          },
          message,
        ],
        gratss: [
          {
            ...message,
            id: "first-gratss",
            user: "Alice",
            time: first.time,
            text: "Other award",
          },
          { ...message, id: "gratss" },
        ],
        kills: [
          kill,
          { ...kill, name: "Rat", zone: "Qeynos" },
          { ...kill, name: "Bees", island: 6 },
          { ...kill, name: "Eye", island: 2 },
        ],
      },
    };
    return (
      <RaidContext.Provider
        value={{
          data,
          act: action,
          view: (changes) => {
            view(changes);
            update({ ...v, ...changes });
          },
          config: (options) => {
            change(options);
            return config(options);
          },
          error: vi.fn(),
          notice: vi.fn(),
        }}
      >
        {children}
      </RaidContext.Provider>
    );
  }
  render(<Wrapper />);
  return { action, view, commands, config };
}
const button = (name: string) =>
  screen.getByRole("button", { name }) as HTMLButtonElement;
const input = (label: string) =>
  screen.getByLabelText(label) as HTMLInputElement;
const click = (name: string) => fireEvent.click(button(name));

it("opens a separate record and directs every action at the selected tick", async () => {
  const { action, commands, view, config } = mount(<Attendance />);
  const sky = screen.getByText("Sky");
  fireEvent.click(sky);
  fireEvent.doubleClick(sky);
  expect(commands).toHaveBeenCalledWith("open_detail", {
    kind: "attendance",
    id: "a",
  });
  fireEvent.keyDown(sky, { key: "Enter" });
  expect(commands).toHaveBeenCalledTimes(2);
  click("Toggle RaidTick");
  click("Copy Tick");
  expect(action.mock.calls).toEqual([
    ["toggle", { id: "a" }],
    ["copy_tick", { id: "a" }],
  ]);
  click("Use for Pop Roll");
  click("Show Raid Overview");
  expect(view.mock.calls).toEqual([
    [{ tab: 2, pinned: "a", adjust: {} }],
    [{ tab: 5, overview: "a" }],
  ]);
  fireEvent.click(input("Show RaidTicks Only"));
  expect(config).toHaveBeenCalledWith({ raidtick_filter: "true" });
  click("Delete Tick");
  expect(document.activeElement).toBe(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Delete Tick",
    }),
  );
  click("Cancel");
  expect(action).toHaveBeenCalledTimes(2);
  click("Delete Tick");
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Delete Tick",
    }),
  );
  await waitFor(() =>
    expect(
      screen.getByText("Camp").closest("tr")?.getAttribute("aria-selected"),
    ).toBe("true"),
  );
  expect(action).toHaveBeenLastCalledWith("delete_tick", { id: "a" });
});

it("groups players by alliance, sorts, collapses and dispatches record edits", async () => {
  const { action } = mount(<AttendanceDetail id="a" />);
  expect(button("▾ No Alliance (1)")).toBeTruthy();
  const players = () =>
    screen.getAllByText(/^(Bob|Zed)$/).map((p) => p.textContent);
  expect(players()).toEqual(["Bob", "Zed"]);
  click("Level");
  expect(players()).toEqual(["Zed", "Bob"]);
  click("▾ Kingdom (2)");
  expect(screen.queryByText("Bob")).toBeNull();
  click("▸ Kingdom (2)");
  fireEvent.keyDown(screen.getByText("Bob"), { key: " " });
  click("Remove Player");
  expect(action).toHaveBeenCalledWith("remove_player", {
    id: "a",
    player: "Bob",
  });
  click("Add Player");
  expect(button("OK").disabled).toBe(true);
  fireEvent.change(input("Player name:"), { target: { value: " Eve " } });
  click("OK");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(action).toHaveBeenCalledWith("add_player", { id: "a", player: "Eve" });
  fireEvent.click(input("RaidTick"));
  expect(action).toHaveBeenCalledWith("toggle", { id: "a" });
  const name = input("Tick name");
  fireEvent.change(name, { target: { value: "Other" } });
  fireEvent.keyDown(name, { key: "Escape" });
  expect(name.value).toBe("Sky");
  fireEvent.change(name, { target: { value: "New name" } });
  fireEvent.blur(name);
  await waitFor(() =>
    expect(action).toHaveBeenLastCalledWith("name", {
      id: "a",
      name: "New name",
    }),
  );
});
it("defaults Creditt to the last tick strictly before the message and previews both changes", () => {
  const { action } = mount(<Attendance />);
  click("Apply Creditt");
  expect(document.activeElement).toBe(button("OK"));
  expect(input("Target tick:").value).toBe("a");
  expect(input("Replace existing player:").value).toBe("Bob");
  expect(screen.getByText(/no net change/)).toBeTruthy();
  fireEvent.change(input("Player name to add:"), {
    target: { value: " eve " },
  });
  expect(screen.getByText(/Eve will be added/)).toBeTruthy();
  click("OK");
  expect(action).toHaveBeenCalledWith("credit", {
    id: "cred",
    player: "Eve",
    tick: "a",
    replace: "Bob",
  });
});
it("does not try to remove a missing player when Creditt is retargeted", () => {
  const { action } = mount(<Attendance />);
  click("Apply Creditt");
  edit("Target tick:", "b");
  expect(screen.getByText(/not found on tick/)).toBeTruthy();
  click("OK");
  expect(action).toHaveBeenCalledWith("credit", {
    id: "cred",
    player: "Bob",
    tick: "b",
    replace: "",
  });
});
it("prevents applying credit without a raidtick and ignores only the intended message", () => {
  const { action } = mount(<Attendance />, [final]);
  click("Apply Creditt");
  expect(button("OK").disabled).toBe(true);
  click("Cancel");
  click("Ignore Creditt");
  click("Ignore Gratss");
  expect(action.mock.calls).toEqual([
    ["ignore_message", { id: "cred" }],
    ["ignore_message", { id: "gratss" }],
  ]);
});
it("selects a population before halving or zeroing and resets when following the newest roster", () => {
  const { action } = mount(<Population />);
  expect(
    screen.getAllByText(/^(Bob|Jim|Zed)$/).map((p) => p.textContent),
  ).toEqual(["Zed", "Jim", "Bob"]);
  expect(button("Zero").disabled).toBe(true);
  fireEvent.click(screen.getByText("Kingdom", { selector: "td" }));
  click("½");
  click("Copy Roll Text");
  expect(action).toHaveBeenCalledWith("population", {
    tick: null,
    adjusted: [["Kingdom", 1]],
    roll: true,
  });
  click("Zero");
  expect(button("Copy Roll Text").disabled).toBe(true);
  click("Reset");
  expect(screen.getByText("1–2")).toBeTruthy();
  fireEvent.change(input("Roster"), { target: { value: "b" } });
  fireEvent.change(input("Kingdom adjustment"), { target: { value: "3" } });
  expect(screen.getByText("1–3")).toBeTruthy();
  click("Newer /who available");
  expect(screen.getByText("1–2")).toBeTruthy();
});
it("orders classes and keeps guildless filtering and empty watermarks", () => {
  const { view } = mount(<Overview />);
  expect(screen.getByText("No Class")).toBeTruthy();
  expect(screen.getByText("Shaman (1 / 3)")).toBeTruthy();
  fireEvent.click(input("None"));
  expect(view).toHaveBeenCalledWith({ guilds: { None: false } });
  expect(screen.queryByText("Jim")).toBeNull();
  expect(screen.getByText("Monk (1 / 2)")).toBeTruthy();
});
it("orders Sky islands, trims filters, and confirms clearing all timers", () => {
  const { action, view } = mount(<Timers />);
  expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual([
    "Clear Kill Timers",
    "▾ Plane of Sky",
    "▾ Island 2",
    "▾ Island 6",
    "▾ Qeynos",
    "▾ Unknown",
  ]);
  click("▾ Island 6");
  expect(view).toHaveBeenCalledWith({
    expanded: { "Plane of Sky/Island 6": false },
  });
  fireEvent.change(input("Filter kill timers"), {
    target: { value: " QeYnOs " },
  });
  expect(screen.queryByText("Eye")).toBeNull();
  expect(screen.getByText("Rat")).toBeTruthy();
  click("Clear Kill Timers");
  expect(document.activeElement).toBe(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Clear Kill Timers",
    }),
  );
  click("Cancel");
  expect(action).not.toHaveBeenCalled();
  click("Clear Kill Timers");
  fireEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Clear Kill Timers",
    }),
  );
  expect(action).toHaveBeenCalledWith("clear_kills");
});
const file = {
  path: "log.txt",
  character: "Bob",
  server: "Green",
  modified: 0,
};
const preview = {
  first: first.time,
  last: second.time,
  source: { path: file.path, len: 100, digest: Array(32).fill(4) },
  lines: 10,
  scan: { total_whos: 0, raidtick_whos: 0, creditt_count: 0, gratss_count: 0 },
};
it("uses file time presets, invalidates scans and imports auction-only logs in full mode", async () => {
  const close = vi.fn();
  const { commands, view } = mount(<Replay close={close} />, [], (cmd) =>
    cmd === "files"
      ? [file]
      : cmd === "replay_bounds"
        ? [first.time, second.time]
        : preview,
  );
  await waitFor(() =>
    expect(input("Start:").value.slice(0, 19)).toBe(first.time),
  );
  for (const label of ["1w", "1m", "24h"]) {
    click(label);
    expect(input("Start:").value.slice(0, 19)).toBe(first.time);
  }
  click("6h");
  expect(input("Start:").value.slice(0, 19)).toBe("2020-08-16T16:30:05");
  click("1h");
  expect(input("Start:").value.slice(0, 19)).toBe("2020-08-16T21:30:05");
  click("Scan log");
  await screen.findByText(/10 lines/);
  expect(button("Import").disabled).toBe(true);
  fireEvent.click(input("Include auctions (full replay)"));
  expect(screen.queryByText(/10 lines/)).toBeNull();
  click("Scan log");
  await screen.findByText(/10 lines/);
  click("Import");
  await waitFor(() => expect(close).toHaveBeenCalled());
  expect(view).toHaveBeenCalledWith({ tab: 1 });
  expect(commands).toHaveBeenCalledWith("import_log", {
    request: {
      mode: "full",
      source: preview.source,
      path: file.path,
      start: "2020-08-16T21:30:05",
      end: second.time,
    },
  });
});
it("cancels a scan and leaves the editor available for another attempt", async () => {
  const close = vi.fn();
  let cancel: () => void;
  const { commands } = mount(<Replay close={close} />, [], (cmd) => {
    if (cmd === "files") return [file];
    if (cmd === "import_log")
      return new Promise((_, reject) => {
        cancel = () => reject("Import cancelled");
      });
    if (cmd === "cancel_import") cancel();
  });
  await waitFor(() => expect(button("Scan log").disabled).toBe(false));
  click("Scan log");
  await act(async () => {
    click("Cancel import");
  });
  expect(commands).toHaveBeenCalledWith("cancel_import", expect.anything());
  expect(screen.getByRole("alert").textContent).toBe("Import cancelled");
  expect(button("Import").disabled).toBe(true);
  expect(close).not.toHaveBeenCalled();
});

it("retains an edited name on a failed close and closes only after a successful retry", async () => {
  mockWindows("detail-attendance-61");
  const { commands, action } = mount(<AttendanceDetail id="a" />);
  const { channel } = commands.mock.calls.find(
    ([cmd]) => cmd === "register_attendance_close",
  )![1] as { channel: Channel<null> };
  commands.mockClear();
  action.mockResolvedValueOnce(false);
  const name = input("Tick name");
  fireEvent.change(name, { target: { value: "Sky record" } });
  await act(async () => {
    await channel.onmessage(null);
  });
  expect(action).toHaveBeenCalledWith("name", { id: "a", name: "Sky record" });
  expect(commands).not.toHaveBeenCalled();
  expect(name.value).toBe("Sky record");
  await act(async () => {
    await channel.onmessage(null);
  });
  expect(commands.mock.calls.map(([cmd]) => cmd)).toEqual(["close_attendance"]);
});
it("closes a missing attendance record without trying to save it", async () => {
  mockWindows("detail-attendance-61");
  const { commands, action } = mount(<AttendanceDetail id="a" />, []);
  const { channel } = commands.mock.calls.find(
    ([cmd]) => cmd === "register_attendance_close",
  )![1] as { channel: Channel<null> };
  commands.mockClear();
  await act(async () => {
    await channel.onmessage(null);
    await channel.onmessage(null);
  });
  expect(action).not.toHaveBeenCalled();
  expect(commands.mock.calls.map(([cmd]) => cmd)).toEqual(["close_attendance"]);
});
it("discards late ranges after changing log files and rejects reversed intervals", async () => {
  const close = vi.fn();
  let resolveOld: (range: string[]) => void;
  mount(<Replay close={close} />, [], (cmd, args) => {
    if (cmd === "files")
      return [file, { ...file, path: "second.txt", character: "Eve" }];
    if (cmd === "replay_bounds") {
      if ((args as { path: string }).path === file.path)
        return new Promise<string[]>((resolve) => {
          resolveOld = resolve;
        });
      return [second.time, second.time];
    }
  });
  await screen.findByText(file.path);
  edit("Character:", "second.txt");
  await waitFor(() =>
    expect(input("Start:").value.slice(0, 19)).toBe(second.time),
  );
  await act(async () => {
    resolveOld([first.time, second.time]);
  });
  expect(input("Start:").value.slice(0, 19)).toBe(second.time);
  fireEvent.change(input("End:"), { target: { value: first.time } });
  expect(button("Scan log").disabled).toBe(true);
  expect(screen.getByRole("alert").textContent).toMatch(/Start must/);
  click("Cancel");
  expect(close).toHaveBeenCalled();
});

// Exercise the actual section controls, including every rendered header and
// selectable row. Fixed dimensions stand in for layout and pointer capture in jsdom.
function sortGrid(label: string, columns: string[]) {
  const table = screen.getByRole("table", { name: label });
  const headers = within(table).getAllByRole("columnheader");
  expect(headers.map((h) => h.textContent)).toEqual(columns);
  for (const [col, header] of headers.entries()) {
    const sort = within(header).getByRole("button");
    const cells = () =>
      Array.from(table.querySelectorAll("tbody tr"), (tr) =>
        tr.children[col].getAttribute("title")!,
      );
    const original = cells();
    const expected = original
      .slice()
      .sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
    for (const [dir, values] of [
      ["ascending", expected],
      ["descending", expected.slice().reverse()],
      ["none", original],
    ] as const) {
      fireEvent.click(sort);
      expect(header.getAttribute("aria-sort")).toBe(dir);
      expect(cells()).toEqual(values);
    }
  }
  for (const row of table.querySelectorAll("tbody tr")) {
    fireEvent.click(row);
    expect(row.getAttribute("aria-selected")).toBe("true");
  }
}
function edit(label: string, value: string) {
  const field = input(label);
  fireEvent.click(field);
  fireEvent.change(field, { target: { value } });
  fireEvent.blur(field);
}
function drag(handle: HTMLElement, dx: number, dy: number) {
  handle.setPointerCapture = vi.fn();
  handle.hasPointerCapture = () => true;
  vi.stubGlobal("PointerEvent", MouseEvent);
  fireEvent.pointerDown(handle, { clientX: 0, clientY: 0 });
  fireEvent.pointerMove(handle, { clientX: dx, clientY: dy });
  fireEvent.pointerUp(handle);
  fireEvent.lostPointerCapture(handle);
  expect(handle.setPointerCapture).toHaveBeenCalled();
}
it("sorts all three attendance tables and filters without losing the selected record", () => {
  const { action, config } = mount(<Attendance />);
  sortGrid("Attendance logs", ["Time", "Name", "RT", "Zone", "Populations"]);
  sortGrid("Creditt", ["Time", "From", "Message", "✓"]);
  sortGrid("Gratss", ["Time", "From", "Message"]);
  fireEvent.click(screen.getByText("Sky"));
  fireEvent.click(screen.getByText("Show RaidTicks Only"));
  expect(screen.queryByText("Hill")).toBeNull();
  fireEvent.click(input("Show RaidTicks Only"));
  expect(screen.getByText("Hill")).toBeTruthy();
  expect(config.mock.calls.map(([options]) => options)).toEqual([
    { raidtick_filter: "true" },
    { raidtick_filter: "false" },
  ]);
  click("Copy Tick");
  expect(action).toHaveBeenCalledWith("copy_tick", { id: "a" });
  click("Delete Tick");
  click("Close");
  expect(action).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByText("Other award"));
  click("Ignore Gratss");
  expect(action).toHaveBeenLastCalledWith("ignore_message", {
    id: "first-gratss",
  });
  fireEvent.click(screen.getByText("Other credit"));
  click("Ignore Creditt");
  expect(action).toHaveBeenLastCalledWith("ignore_message", {
    id: "first-credit",
  });
});
it("drags and resets both attendance splitters", () => {
  const { view } = mount(<Attendance />);
  for (const [index, handle] of screen.getAllByRole("separator").entries()) {
    const panels = handle.parentElement!.querySelectorAll(":scope > section");
    [400, 150, 150].forEach((height, i) =>
      vi
        .spyOn(panels[i], "getBoundingClientRect")
        .mockReturnValue({ height } as DOMRect),
    );
    drag(handle, 0, 20);
    expect(view).toHaveBeenLastCalledWith({
      attendanceSplit: index === 0 ? [420, 130, 150] : [400, 170, 130],
    });
    fireEvent.doubleClick(handle);
    expect(view).toHaveBeenLastCalledWith({ attendanceSplit: [400, 150, 150] });
  }
});
it("double-clicks a Creditt, edits both names and applies only after confirming", async () => {
  const { action } = mount(<Attendance />);
  const row = screen.getByText("Other credit");
  fireEvent.click(row);
  fireEvent.doubleClick(row);
  expect(input("Player name to add:").value).toBe("Alice");
  edit("Replace existing player:", "zed");
  edit("Player name to add:", "Bob");
  expect(screen.getByText(/already on this tick/)).toBeTruthy();
  click("Close");
  click("Apply Creditt");
  expect(input("Replace existing player:").value).toBe("Alice");
  edit("Player name to add:", " ");
  expect(button("OK").disabled).toBe(true);
  edit("Player name to add:", "Kate");
  edit("Replace existing player:", "Zed");
  expect(action).not.toHaveBeenCalled();
  click("OK");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(action).toHaveBeenCalledExactlyOnceWith("credit", {
    id: "first-credit",
    tick: "a",
    player: "Kate",
    replace: "Zed",
  });
});
it("resizes all adjustable columns and sorts the attendance tree before selecting a player", async () => {
  const { action } = mount(<AttendanceDetail id="a" />);
  const table = screen.getByRole("table");
  vi.spyOn(table, "getBoundingClientRect").mockReturnValue({
    right: 500,
  } as DOMRect);
  const handles = table.querySelectorAll<HTMLElement>(".resize-column");
  expect(handles.length).toBe(3);
  handles.forEach((handle, i) => {
    drag(handle, 105 + i, 0);
    expect(handle.parentElement!.style.width).toBe(105 + i + "px");
  });
  for (const header of screen.getAllByRole("columnheader")) {
    const sort = within(header).getByRole("button");
    const before = header.getAttribute("aria-sort");
    fireEvent.click(sort);
    expect(header.getAttribute("aria-sort")).not.toBe(before);
    fireEvent.click(sort);
    expect(header.getAttribute("aria-sort")).toBe(
      before === "ascending" ? "ascending" : "descending",
    );
  }
  for (const name of ["Bob", "Zed", "Jim"]) {
    const row = screen.getByText(name).closest("tr")!;
    fireEvent.click(row);
    expect(row.getAttribute("aria-selected")).toBe("true");
  }
  click("▾ No Alliance (1)");
  expect(button("Remove Player").disabled).toBe(true);
  click("▸ No Alliance (1)");
  click("Add Player");
  edit("Player name:", "Jim");
  click("Cancel");
  click("Add Player");
  expect(input("Player name:").value).toBe("");
  click("Close");
  expect(action).not.toHaveBeenCalled();
  const name = input("Tick name");
  fireEvent.click(name);
  name.focus();
  fireEvent.change(name, { target: { value: "Revised" } });
  fireEvent.keyDown(name, { key: "Enter" });
  await waitFor(() =>
    expect(action).toHaveBeenCalledExactlyOnceWith("name", {
      id: "a",
      name: "Revised",
    }),
  );
});
it("repeats adjustment and clipboard actions and returns to live population", () => {
  const { action, view } = mount(<Population />);
  sortGrid("Players", ["Name", "Class", "Level", "Guild"]);
  sortGrid("Alliance populations", ["Alliance", "Pop", "Range"]);
  edit("Roster", "a");
  edit("Kingdom adjustment", "6");
  expect(screen.getByText("1–8")).toBeTruthy();
  click("½");
  click("½");
  click("Copy Populations");
  click("Copy Roll Text");
  expect(action.mock.calls).toEqual(
    [false, true].map((roll) => [
      "population",
      { tick: "a", adjusted: [["Kingdom", 2]], roll },
    ]),
  );
  edit("Kingdom adjustment", "-2");
  expect(button("Copy Populations").disabled).toBe(true);
  click("Reset");
  expect(input("Kingdom adjustment").value).toBe("0");
  edit("Roster", "c");
  click("Follow latest");
  expect(view).toHaveBeenLastCalledWith({ pinned: "", adjust: {} });
  edit("Roster", "b");
  edit("Roster", "");
  expect(screen.getByText("1–2")).toBeTruthy();
});
it("sorts every class, toggles every guild, pins and unpins overview rosters", () => {
  const { view } = mount(<Overview />);
  for (const c of ["Monk", "Shaman", "Warrior"])
    sortGrid(c, ["Player", "Lvl", "Guild"]);
  for (const [guild, player] of [
    ["K", "Bob"],
    ["None", "Jim"],
  ]) {
    fireEvent.click(input(guild));
    expect(screen.queryByText(player)).toBeNull();
    fireEvent.click(input(guild));
    expect(screen.getByText(player)).toBeTruthy();
  }
  edit("Roster", "b");
  expect(screen.getByText("No Monks")).toBeTruthy();
  click("Newer /who available");
  expect(view).toHaveBeenLastCalledWith({ overview: "" });
  edit("Roster", "c");
  click("Follow latest");
  expect(screen.getByText("Bob")).toBeTruthy();
});
it("collapses and restores each timer group, searches by mob and cancels clearing", () => {
  const { action } = mount(<Timers />);
  for (const [section, mob] of [
    ["Island 2", "Eye"],
    ["Island 6", "Bees"],
    ["Plane of Sky", "Bees"],
    ["Qeynos", "Rat"],
    ["Unknown", "Wisp"],
  ]) {
    click("▾ " + section);
    expect(screen.queryByText(mob)).toBeNull();
    click("▸ " + section);
    const row = screen.getByText(mob).closest("tr")!;
    fireEvent.click(row);
    expect(row.getAttribute("aria-selected")).toBe("true");
    expect(document.querySelectorAll("tr.selected")).toHaveLength(1);
  }
  edit("Filter kill timers", "WISP");
  expect(screen.queryByText("Rat")).toBeNull();
  expect(screen.getByText("Wisp")).toBeTruthy();
  edit("Filter kill timers", "");
  expect(screen.getByText("Rat")).toBeTruthy();
  click("Clear Kill Timers");
  click("Close");
  expect(action).not.toHaveBeenCalled();
});
it("edits both replay bounds, rescans, cancels an attendance import, and retries the same range", async () => {
  let rejectImport: () => void;
  const close = vi.fn();
  const result = { ...preview, scan: { ...preview.scan, total_whos: 2 } };
  const { commands, view } = mount(
    <Replay close={close} />,
    [],
    (cmd, args) => {
      if (cmd === "files") return [file];
      if (cmd === "replay_bounds") return [first.time, second.time];
      if (cmd === "import_log") {
        if ((args as { request: { mode: string } }).request.mode === "scan")
          return result;
        return new Promise((_, reject) => {
          rejectImport = () => reject("Import cancelled");
        });
      }
      if (cmd === "cancel_import") rejectImport();
    },
  );
  await waitFor(() => expect(button("Scan log").disabled).toBe(false));
  click("Scan log");
  await screen.findByText(/10 lines/);
  edit("Start:", "2020-08-16T01:00");
  expect(button("Import").disabled).toBe(true);
  edit("End:", "2020-08-16T02:00");
  click("Scan log");
  await screen.findByText(/10 lines/);
  click("Import");
  expect(button("Close").disabled).toBe(true);
  await act(async () => {
    click("Cancel import");
  });
  expect(view).not.toHaveBeenCalled();
  expect(close).not.toHaveBeenCalled();
  expect(commands).toHaveBeenCalledWith("import_log", {
    request: {
      mode: "attendance",
      source: preview.source,
      path: file.path,
      start: "2020-08-16T01:00:00",
      end: "2020-08-16T02:00:00",
    },
  });
  click("Scan log");
  await screen.findByText(/10 lines/);
  expect(button("Import").disabled).toBe(false);
  click("Close");
  expect(close).toHaveBeenCalledOnce();
});

it("changes each alliance independently before copying the adjusted preview", () => {
  const { action } = mount(<Population />, [first], undefined, [
    { name: "Kingdom", guilds: ["K"] },
    { name: "Castle", guilds: ["C"] },
  ]);
  edit("Castle adjustment", "3");
  edit("Kingdom adjustment", "2");
  expect(screen.getByText("1–4")).toBeTruthy();
  expect(screen.getByText("5–7")).toBeTruthy();
  fireEvent.click(screen.getByText("Castle", { selector: "td" }));
  click("½");
  expect(screen.getByText("5–5")).toBeTruthy();
  click("Copy Roll Text");
  expect(action).toHaveBeenLastCalledWith("population", {
    tick: null,
    roll: true,
    adjusted: [
      ["Kingdom", 4],
      ["Castle", 1],
    ],
  });
  click("Zero");
  click("Copy Populations");
  expect(action).toHaveBeenLastCalledWith("population", {
    tick: null,
    roll: false,
    adjusted: [
      ["Kingdom", 4],
      ["Castle", 0],
    ],
  });
  click("Reset");
  expect(input("Castle adjustment").value).toBe("0");
  expect(input("Kingdom adjustment").value).toBe("0");
});
