// @vitest-environment jsdom
import { beforeEach, afterEach, expect, it, vi } from "vitest";
import {
  fireEvent,
  render,
  screen,
  within,
  cleanup,
  waitFor,
} from "@testing-library/react";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { App } from "./App";
import { Detail, detailTarget } from "./Detail";
import { type Auction, type Entry, type Snapshot } from "./raid";

import qt from "../ninjalooter/tests/fixtures/bid_detail.json";

const time = "2020-08-16T22:51:00";
const drop = (name: string) => ({
  name,
  id: name,
  time,
  reporter: "Bill",
  minimum: null,
});
function auction(name: string, random: boolean): Auction {
  return {
    item: drop(name),
    kind: random ? { Random: { target: 1111 } } : { Dkp: { minimum: 10 } },
    start: time,
    end: null,
    alliance: "Kingdom",
    entries: random
      ? [
          ["Jim", 0],
          ["Ogey", 806],
        ]
      : [
          ["Bill", 10],
          ["Mary", 25],
        ],
  };
}
function setup() {
  vi.stubGlobal("__TAURI_INTERNALS__", {});
  mockWindows("main");
  const data: Snapshot = {
    revision: 1,
    version: "2.0.0",
    time,
    log: null,
    error: null,
    monitor_error: "",
    options: {
      min_bid_time: "150",
      "min_dkp.default": "1",
      primary_bid_channel: "auc",
      drop_channels: "ooc,say",
      hide_rots: "false",
    },
    alliances: [],
    shipped: [],
    items: {},
    view: {},
    raid: {
      pending: ["Ochre Tessera", "Songbird Statuette", "Copper Disc"].map(drop),
      active: [
        auction("Belt of Iniquity", false),
        auction("Platinum Disc", true),
      ],
      history: [
        { ...auction("Blade of Carnage", false), end: time },
        { ...auction("Jade Reaver", true), end: time, entries: [["Bill", 0]] },
      ],
      ticks: [],
      ignored: [],
      creditt: [],
      gratss: [],
      last_who: {},
      zone: null,
      kills: [],
    },
  };
  const calls = vi.fn();
  const { raid } = data;
  mockIPC(
    (cmd, payload) => {
      const args = payload as Record<string, unknown>;
      if (cmd === "snapshot")
        return args.since === data.revision ? null : structuredClone(data);
      if (cmd === "history") return { notes: [], update: null };
      if (cmd === "get_recent_logs") return { lines: [], file_path: null };
      if (cmd === "act") {
        const a = args.action as {
          type: string;
          id: string;
          entries: Entry[];
          previous: Entry[];
        };
        calls(cmd, a);
        if (a.type === "entries") {
          const item = [...raid.active, ...raid.history].find(
            (r) => r.item.id === a.id,
          )!;
          expect(item.entries).toEqual(a.previous);
          if (
            "Dkp" in item.kind &&
            new Set(a.entries.map((e) => e[1])).size !== a.entries.length
          )
            throw new Error("Enter distinct positive bids");
          item.entries = a.entries;
        }
        data.revision++;
      } else if (["view", "configure", "open_detail", "wiki"].includes(cmd)) {
        calls(cmd, args);
        if (cmd === "configure") Object.assign(data.options, args.changes);
        if (cmd === "view") Object.assign(data.view, args.changes);
        data.revision++;
      }
      return null;
    },
    { shouldMockEvents: true },
  );
  return { data, calls, raid };
}
const click = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
const change = (node: HTMLElement, value: string) =>
  fireEvent.change(node, { target: { value } });
const table = (name: string) => screen.getByRole("table", { name });
beforeEach(() => {
  HTMLDialogElement.prototype.showModal = function () {
    this.open = true;
  };
  HTMLDialogElement.prototype.close = function () {
    this.open = false;
  };
});
afterEach(async () => {
  cleanup();
  await new Promise((r) => setTimeout(r, 0));
  clearMocks();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it.each(["dkp", "roll"] as const)(
  "replays Qt's %s editor changes row for row",
  async (mode) => {
    const { raid } = setup();
    const expected = qt[mode];
    const id = raid.active[mode === "dkp" ? 0 : 1].item.id;
    render(<Detail kind="bid" id={id} />);
    const grid = await screen.findByRole("table", { name: "Bid Detail" });
    const values = () =>
      within(grid)
        .getAllByRole("row")
        .slice(1)
        .map((row) =>
          within(row)
            .getAllByRole("cell")
            .map((cell) => cell.textContent),
        );
    expect(
      within(grid)
        .getAllByRole("columnheader")
        .slice(1)
        .map((h) => h.textContent),
    ).toEqual(expected.columns);
    expect(values()).toEqual(expected.initial);
    click("Remove");
    expect(values()).toEqual(expected.initial);
    for (const cancel of [true, false]) {
      click("Add");
      expect(
        screen.getByRole("dialog", {
          name: mode === "dkp" ? "Add Bid" : "Add Roll",
        }),
      ).toBeTruthy();
      change(screen.getByRole("textbox"), "Tim");
      change(screen.getByRole("spinbutton"), mode === "dkp" ? "45" : "500");
      click(cancel ? "Cancel" : "OK");
      await waitFor(() =>
        expect(values()).toEqual(cancel ? expected.cancel : expected.add),
      );
    }
    const edit = async (text: string, value: string) => {
      fireEvent.doubleClick(within(grid).getByText(text));
      const input = screen.getByRole("textbox");
      change(input, value);
      fireEvent.keyDown(input, { key: "Enter" });
    };
    await edit("Tim", "Sam");
    await waitFor(() => expect(values()).toEqual(expected.rename));
    await edit(mode === "dkp" ? "45" : "500", mode === "dkp" ? "23" : "888");
    await waitFor(() => expect(values()).toEqual(expected.edit));
    fireEvent.click(within(grid).getByText("Sam"));
    click("Remove");
    await waitFor(() => expect(values()).toEqual(expected.remove));
  },
);

it("keeps the edited player attached to the same bid across a live reorder and completion", async () => {
  const { data, raid } = setup();
  const current = raid.active[0];
  render(<Detail kind="bid" id={current.item.id} />);
  fireEvent.doubleClick(await screen.findByText("Mary"));
  change(screen.getByRole("textbox"), "Kay");
  current.entries.push(["Peter", 55]);
  data.revision++;
  await screen.findByText("Peter");
  fireEvent.blur(screen.getByRole("textbox"));
  await screen.findByText("Kay");
  expect(current.entries).toEqual([
    ["Bill", 10],
    ["Kay", 25],
    ["Peter", 55],
  ]);
  raid.history.push({ ...raid.active.shift()!, end: time });
  data.revision++;
  fireEvent.doubleClick(screen.getByText("55"));
  const field = screen.getByRole("textbox");
  change(field, "-1");
  fireEvent.blur(field);
  expect(screen.getByRole("alert").textContent).toContain("whole number");
  click("Dismiss");
  fireEvent.doubleClick(screen.getByText("55"));
  fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
  expect(screen.getByText("55")).toBeTruthy();
  raid.history.pop();
  data.revision++;
  await screen.findByText("This auction is no longer available.");
});

it("renders imported item names that coincide with inherited object keys", async () => {
  const { raid } = setup();
  raid.pending.push(drop("constructor"));
  raid.active.push(auction("__proto__", false));
  render(<App />);
  await screen.findByText("constructor");
  expect(within(table("Active auctions")).getByText("__proto__")).toBeTruthy();
});

it("opens the exact auction and sends the selected drop, timer, clipboard, undo and Wiki commands", async () => {
  const { calls } = setup();
  render(<App />);
  await screen.findByText("Belt of Iniquity");
  const pane = (name: string) => within(table(name).closest("section")!);
  const press = (section: string, name: string) =>
    fireEvent.click(pane(section).getByRole("button", { name }));
  const check = (type: string, id: string, extra = {}) =>
    expect(calls).toHaveBeenCalledWith("act", { type, id, ...extra });
  for (const [section, id] of [
    ["Drops", "Songbird Statuette"],
    ["Active auctions", "Platinum Disc"],
    ["Historical auctions", "Jade Reaver"],
  ]) {
    const row = pane(section).getByText(id);
    fireEvent.click(row);
    press(section, "Wiki?");
    expect(calls).toHaveBeenCalledWith("wiki", { item: id });
    fireEvent.doubleClick(row);
    if (section === "Drops") check("ignore", id);
    else expect(calls).toHaveBeenCalledWith("open_detail", { kind: "bid", id });
  }
  const name = "Songbird Statuette";
  click("Ignore");
  check("ignore", name);
  const minimum = screen.getByRole("spinbutton", { name: "Min. DKP" });
  change(minimum, "20");
  fireEvent.blur(minimum);
  check("minimum", name, { value: 20 });
  click("DKP Bid");
  check("start", name, { random: false, minimum: 20 });
  click("Roll");
  check("start", name, { random: true, minimum: 20 });
  const active = "Platinum Disc";
  change(screen.getByLabelText("Minutes"), "3");
  click("Add minutes");
  check("time", active, { minutes: 3 });
  click("Subtract minutes");
  check("time", active, { minutes: -3 });
  click("Copy Bid");
  check("copy", active);
  click("Complete");
  check("complete", active);
  press("Active auctions", "Undo");
  check("undo_start", active);
  click("Copy Text");
  check("copy", "Jade Reaver");
  press("Historical auctions", "Undo");
  check("reopen", "Jade Reaver");
  fireEvent.click(screen.getByLabelText("Hide Rots"));
  expect(calls).toHaveBeenCalledWith("configure", {
    changes: { hide_rots: "true" },
  });
  for (const channel of Array.from(
    screen.getByLabelText("Announcement channel").querySelectorAll("option"),
  )) {
    change(screen.getByLabelText("Announcement channel"), channel.value);
    expect(calls).toHaveBeenCalledWith("configure", {
      changes: { primary_bid_channel: channel.value },
    });
  }
});

it("cycles each header and restores an ignored item by double-click", async () => {
  const { calls, raid } = setup();
  raid.ignored = raid.pending.splice(0, 2);
  const view = render(<App />);
  await screen.findByText("Belt of Iniquity");
  const sort = () => {
    for (const header of screen.getAllByRole("columnheader")) {
      const b = within(header).getByRole("button");
      for (const direction of ["ascending", "descending", "none"]) {
        fireEvent.click(b);
        expect(header.getAttribute("aria-sort")).toBe(direction);
      }
    }
  };
  sort();
  view.unmount();
  render(<Detail kind="ignored" id="" />);
  await screen.findByText("Ochre Tessera");
  sort();
  fireEvent.doubleClick(screen.getByText("Songbird Statuette"));
  expect(calls).toHaveBeenCalledWith("act", {
    type: "restore",
    id: "Songbird Statuette",
  });
});
it("maps native labels back to the original save IDs", () => {
  expect(detailTarget("main")).toBeNull();
  expect(detailTarget("detail-bid-412023c3a9")).toEqual({
    kind: "bid",
    id: "A #é",
  });
  expect(detailTarget("detail-ignored-")).toEqual({ kind: "ignored", id: "" });
});

it("leaves a rejected Add open for correction, without losing other bids", async () => {
  const { raid } = setup();
  render(<Detail kind="bid" id={raid.active[0].item.id} />);
  await screen.findByText("Bill");
  click("Add");
  const form = screen.getByRole("dialog");
  expect(document.activeElement).toBe(screen.getByRole("textbox"));
  change(screen.getByRole("textbox"), "Tim");
  change(screen.getByRole("spinbutton"), "25");
  click("OK");
  expect((await within(form).findByRole("alert")).textContent).toContain(
    "distinct",
  );
  expect((screen.getByRole("textbox") as HTMLInputElement).value).toBe("Tim");
  click("Dismiss");
  change(screen.getByRole("spinbutton"), "27");
  click("OK");
  await screen.findByText("Tim");
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.doubleClick(screen.getByText("Tim"));
  const input = screen.getByRole("textbox") as HTMLInputElement;
  change(input, "Sam");
  fireEvent.doubleClick(input);
  expect(input.value).toBe("Sam");
  fireEvent.keyDown(input, { key: "Escape" });
  expect(screen.getByText("Tim")).toBeTruthy();
  click("Add");
  click("Close");
  expect(screen.queryByRole("dialog")).toBeNull();
});
it("opens both dividers to adjustment, restores the Qt defaults and resizes bid columns", async () => {
  const { raid, calls } = setup();
  const app = render(<App />);
  await screen.findByText("Belt of Iniquity");
  const [first, last] = screen.getAllByRole("separator");
  for (const s of [first, last]) {
    for (const element of s.parentElement!.querySelectorAll("section"))
      vi.spyOn(element, "getBoundingClientRect").mockReturnValue({
        height: 215,
      } as DOMRect);
    s.setPointerCapture = vi.fn();
    const drag = (type: string, y: number) =>
      fireEvent(
        s,
        Object.assign(new Event(type, { bubbles: true }), {
          clientY: y,
          pointerId: 1,
        }),
      );
    drag("pointerdown", 0);
    drag("pointermove", 20);
    drag("lostpointercapture", 20);
    expect(calls).toHaveBeenCalledWith("view", {
      changes: {
        biddingSplit: s === first ? [235, 195, 215] : [215, 235, 195],
      },
    });
    fireEvent.doubleClick(s);
    expect(calls).toHaveBeenLastCalledWith("view", {
      changes: { biddingSplit: [215, 215, 215] },
    });
  }
  app.unmount();
  render(<Detail kind="bid" id={raid.active[0].item.id} />);
  const header = await screen.findByRole("columnheader", { name: "Bid" });
  Object.defineProperty(table("Bid Detail"), "clientWidth", { value: 360 });
  const grip = header.querySelector("span")!;
  grip.setPointerCapture = vi.fn();
  grip.hasPointerCapture = () => true;
  fireEvent.pointerDown(grip);
  fireEvent(
    grip,
    Object.assign(new Event("pointermove", { bubbles: true }), {
      clientX: 127,
    }),
  );
  expect(header.style.width).toBe("127px");
});
it("selects the next visible drop after ignoring a middle row", async () => {
  const { raid, calls, data } = setup();
  render(<App />);
  fireEvent.click(await screen.findByText("Songbird Statuette"));
  raid.pending.splice(1, 1);
  data.revision++;
  click("Ignore");
  await waitFor(() =>
    expect(
      screen
        .getByText("Copper Disc")
        .closest("tr")
        ?.getAttribute("aria-selected"),
    ).toBe("true"),
  );
  click("Roll");
  expect(calls).toHaveBeenCalledWith("act", {
    type: "start",
    id: "Copper Disc",
    random: true,
    minimum: 1,
  });
});
