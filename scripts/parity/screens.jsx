// Load one screen per document. The runner checks the emitted Tauri commands
// against the actions submitted to the runtime probe.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import React from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { App } from "../../src/App";
import { Detail } from "../../src/Detail";
import { tabId, tabs, yes } from "../../src/raid";
import "../../src/styles/raid.css";

const commands = [];
const all = (selector, parent = document) => [
  ...parent.querySelectorAll(selector),
];
const text = (node) => node.textContent.trim();
const visible = (node) =>
  node.getClientRects().length &&
  getComputedStyle(node).visibility === "visible";
const grids = () => all(".raid-grid").filter(visible);
const displayed = (grid) =>
  all("tbody tr, .zone > button", grid).filter(visible);
function geometry(node) {
  const { x, y, width, height } = node.getBoundingClientRect();
  return [x, y, width, height].map(Math.round);
}
function table(grid) {
  // A timer tree has one HTML table per leaf but only one scroll area.
  // Exclude vertical row numbers in Bid Detail, just as in a Qt model.
  const headers = all(
    'thead th:not([aria-label="Row"]), .timer-header span',
    grid,
  ).map((th) => text(th).replace(/ [▲▼]$/, ""));
  const contents = displayed(grid);
  const selected = contents.flatMap((row, index) =>
    row.getAttribute("aria-selected") === "true" ? [index] : [],
  );
  const rows = contents.map((row) =>
    row.matches("button") || row.querySelector(".attendance-group")
      ? [text(row).replace(/^[▾▸] /, ""), ...Array(headers.length - 1).fill("")]
      : all("td", row).map(text),
  );
  const bounds = grid.getBoundingClientRect();
  const visibleRows = contents.filter((row) => {
    const rect = row.getBoundingClientRect();
    return rect.top >= bounds.top && rect.bottom <= bounds.bottom;
  }).length;
  return { headers, rows, selected, visibleRows, geometry: geometry(grid) };
}
function control(node) {
  const checkbox = node.type === "checkbox";
  const label = checkbox ? node.closest("label") : node;
  const value = node.matches("select")
    ? node.selectedOptions.length
      ? text(node.selectedOptions[0])
      : ""
    : node.matches("input") && !checkbox
      ? node.value
      : text(label);
  return {
    text: value,
    geometry: geometry(label),
    enabled: !node.disabled,
    ...(checkbox && { checked: node.checked }),
    ...(node.matches("select") && { options: [...node.options].map(text) }),
    ...(node.matches("input") && { placeholder: node.placeholder }),
  };
}

// Row IDs are React keys, not DOM attributes. Locate the target in the
// default display order, then let React derive the command from the selection.
function locate({ raid, options }, action) {
  const { id, type, kind } = action;
  const ordered = (rows, key) =>
    [...rows].sort((a, b) => a[key].localeCompare(b[key]));
  const row = (name, rows) => {
    const index = rows.findIndex((r) => (r.item ?? r).id === id);
    const target = all(`table[aria-label="${name}"] tbody tr`)[index];
    if (!target) throw Error(`No visible ${name} row for ${id}`);
    return target;
  };
  if (type === "copy_tick" || type === "toggle" || kind === "attendance")
    return row(
      "Attendance logs",
      raid.ticks.filter((t) => t.raidtick || !yes(options.raidtick_filter)),
    );
  if (type === "ignore" || type === "start")
    return row("Drops", ordered(raid.pending, "time"));
  if (type === "restore")
    return row("Ignored drops", ordered(raid.ignored, "time"));
  if (raid.active.some((a) => a.item.id === id))
    return row("Active auctions", ordered(raid.active, "start"));
  const history = raid.history.filter(
    (a) => a.entries.length || !yes(options.hide_rots),
  );
  return row("Historical auctions", ordered(history, "end"));
}
function press(box, name) {
  const button = all("button", box).find((b) => text(b) === name);
  if (!button || button.disabled) throw Error(`Unavailable button: ${name}`);
  flushSync(() => button.click());
}
function enterNumber(input, value) {
  // Use the browser's setter so React observes an actual input change.
  input.focus();
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(
    input,
    String(value),
  );
  flushSync(() => input.dispatchEvent(new Event("input", { bubbles: true })));
  flushSync(() => input.blur());
}
function population({ tick, adjusted, roll }) {
  const box = document.querySelector(".population");
  const roster = box.querySelector('select[aria-label="Roster"]');
  roster.value = tick ?? "";
  if (roster.selectedIndex < 0) throw Error("Missing roster " + tick);
  flushSync(() => roster.dispatchEvent(new Event("change", { bubbles: true })));
  press(box, "Reset");
  // The API accepts totals while the spinners accept offsets.
  for (const [alliance, total] of adjusted) {
    const row = all(
      'table[aria-label="Alliance populations"] tbody tr',
      box,
    ).find((r) => text(r.cells[0]) === alliance);
    const base = Number(text(row.cells[1]));
    if (base !== total) {
      const input = all(".adjust input", box).find(
        (n) => n.getAttribute("aria-label") === alliance + " adjustment",
      );
      enterNumber(input, total - base);
    }
  }
  press(box, roll ? "Copy Roll Text" : "Copy Populations");
}
function exercise(snapshot, action) {
  if (action.type === "population") return population(action);
  if (action.type === "detail" && action.kind === "ignored") {
    for (const label of ["Bidding", "Show Ignored Items..."]) {
      const button = document.querySelector(
        `[role="menuitem"][aria-label="${label}"]`,
      );
      flushSync(() => button.click());
    }
    return;
  }
  const row = locate(snapshot, action);
  const { type, minimum, random } = action;
  flushSync(() => row.click());
  if (type === "restore" || type === "detail") {
    row.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, detail: 2 }));
    return;
  }
  const box = row.closest(".raid-box");
  const name = {
    start: random ? "Roll" : "DKP Bid",
    ignore: "Ignore",
    copy:
      row.closest("table").ariaLabel === "Active auctions"
        ? "Copy Bid"
        : "Copy Text",
    complete: "Complete",
    copy_tick: "Copy Tick",
    toggle: "Toggle RaidTick",
    time: action.minutes > 0 ? "+" : "−",
    reopen: "Undo",
  }[type];
  if (type === "start" && minimum != null)
    enterNumber(box.querySelector('input[type="number"]'), minimum);
  if (type === "time")
    enterNumber(
      box.querySelector('input[aria-label="Minutes"]'),
      Math.abs(action.minutes),
    );
  press(box, name);
}

async function capture({ snapshot, screen, id, action, select = [] }) {
  // Capture remaining time as of the poll, not the later screenshot.
  const captured = Date.parse(snapshot.time);
  Date.now = () => captured;
  mockWindows("main");
  mockIPC(
    (cmd, p) => {
      if (cmd === "snapshot") return p.since == null ? snapshot : null;
      if (cmd === "history") {
        const note = window.fixture.release;
        return {
          notes: note ? [{ tag: "v" + note.version, body: note.body }] : [],
          update: null,
        };
      }
      if (cmd === "get_recent_logs") return window.fixture.logs;
      if (cmd === "act" || cmd === "open_detail") commands.push({ cmd, p });
      return null;
    },
    { shouldMockEvents: true },
  );
  const detail = ["attendance", "bid", "ignored"].includes(screen);
  const root = document.getElementById("root");
  createRoot(root).render(detail ? <Detail kind={screen} id={id} /> : <App />);
  const ready = detail ? ".detail-window" : ".nav-tabs";
  const start = performance.now();
  while (!root.querySelector(ready)) {
    if (performance.now() - start > 5000)
      throw Error("Mount failed: " + text(root));
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  if (!detail) {
    const tab = all(".nav-tabs button").find(
      (b) => text(b) === tabs[tabId(Number(screen))],
    );
    flushSync(() => tab.click());
  }
  for (const [tableIndex, rowIndex] of select) {
    const grid = grids()[tableIndex];
    const row = grid && displayed(grid)[rowIndex];
    if (!row) throw Error(`Missing table ${tableIndex} row ${rowIndex}`);
    flushSync(() => row.click());
  }
  if (action) exercise(snapshot, action);
  await document.fonts.ready;
  // Logs and release notes load asynchronously after the first paint.
  if (screen === "6" || screen === "7") {
    while (
      !root.querySelector(
        screen === "6" ? ".changelog-view article" : ".log-path",
      ) &&
      performance.now() - start < 5000
    )
      await new Promise((resolve) => setTimeout(resolve, 10));
  }
  return {
    viewport: [innerWidth, innerHeight],
    text: root.innerText,
    tables: grids().map(table),
    controls: all(
      "main .btn, main input, main select, main .group-box-title, main .adjust, main b",
    )
      .filter(visible)
      .map(control),
    commands,
  };
}

function report(result) {
  const pre =
    document.getElementById("report") ?? document.createElement("pre");
  pre.id = "report";
  pre.hidden = true;
  pre.textContent = JSON.stringify(result);
  parent.document.body.append(pre);
}
capture(window.fixture).then(report, (error) =>
  report({ error: String(error) }),
);
