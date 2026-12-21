import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import { App } from "../src/App";
import "../src/styles/raid.css";

// Full rows under the header in the original Qt widgets with default splitters.
// Pending, active, history, ticks, Creditt, Gratss, players, alliances, timers, class.
const qt = {
  "855x800": [8, 8, 7, 17, 5, 4, 29, 6, 42, 6],
  "960x800": [8, 8, 7, 17, 5, 4, 29, 6, 42, 6],
  "960x720": [7, 7, 6, 15, 4, 4, 26, 6, 37, 6],
  "1024x768": [7, 7, 7, 16, 5, 4, 28, 6, 40, 6],
  "1280x900": [9, 9, 9, 20, 6, 5, 34, 6, 48, 6],
  "1280x1024": [11, 11, 11, 23, 7, 7, 39, 6, 56, 6],
  "720x634": [5, 6, 2, 12, 3, 2, 22, 6, 31, 6],
};

const many = (fn) => Array.from({ length: 80 }, (_, i) => fn(String(i)));
const time = "2020-08-16T22:51:00";
const players = Object.fromEntries(
  many((id) => [
    "Player" + id,
    { guild: "Kingdom", class: "Warrior", level: 55 },
  ]),
);
const pending = many((id) => ({
  id,
  time,
  name: "Item " + id,
  reporter: "Peter",
  minimum: null,
}));
const active = pending.map((item) => ({
  item,
  start: time,
  end: null,
  kind: { Dkp: { minimum: 1 } },
  entries: [],
  alliance: "Kingdom",
}));
const messages = many((id) => ({
  id,
  time,
  user: "Bill",
  text: "Message",
  applied: false,
}));
const data = {
  revision: 1,
  version: "2.0.0",
  time,
  log: { character: "Test", server: "p1999green" },
  monitor_error: "",
  options: {
    drop_channels: "say,ooc",
    min_bid_time: "150",
    primary_bid_channel: "auc",
    overview_class_order: "Warrior,Monk,Cleric,Magician",
    "min_dkp.default": "1",
    "theme.mode": "dark",
  },
  alliances: ["Kingdom", "Castle", "Lineage", "Good Guys", "Five", "Six"].map(
    (name) => ({ name, guilds: [name] }),
  ),
  items: {},
  view: {},
  raid: {
    last_who: players,
    ticks: many((id) => ({ id, name: "Sky", time, players, raidtick: true })),
    pending,
    active,
    history: active.map((a) => ({ ...a, end: time })),
    ignored: [],
    creditt: messages,
    gratss: messages,
    kills: many((id) => ({
      name: "Mob " + id,
      time,
      zone: "Plane of Sky",
      island: 1,
    })),
  },
};

window.__TAURI_INTERNALS__ = {};
mockWindows("main");
mockIPC(
  (cmd, p) =>
    cmd === "snapshot" && !p.since
      ? data
      : cmd === "history"
        ? { notes: [], update: null }
        : null,
  { shouldMockEvents: true },
);
createRoot(document.getElementById("root")).render(<App />);
function capacity(grid) {
  const top = grid
    .querySelector("thead,.timer-header")
    .getBoundingClientRect().bottom;
  let bottom = innerHeight;
  for (let box = grid; box; box = box.parentElement) {
    if (getComputedStyle(box).overflowY !== "visible")
      bottom = Math.min(
        bottom,
        box.getBoundingClientRect().top + box.clientTop + box.clientHeight,
      );
  }
  return [...grid.querySelectorAll("tbody tr,.zone button")].filter((row) => {
    const rect = row.getBoundingClientRect();
    return (
      rect.height > 0 && rect.top >= top - 0.01 && rect.bottom <= bottom + 0.01
    );
  }).length;
}
function measure() {
  const tabs = document.querySelectorAll(".nav-tabs button");
  if (!tabs.length) return setTimeout(measure, 50);
  const report = [],
    failures = [];
  for (const [size, minimum] of Object.entries(qt)) {
    const [width, height] = size.split("x");
    window.frameElement.width = width;
    window.frameElement.height = height;
    window.frameElement.getBoundingClientRect();
    if (innerWidth !== Number(width) || innerHeight !== Number(height))
      failures.push(size + " incorrect viewport");
    const counts = [],
      labels = [];
    for (const tab of [...tabs].slice(0, 5)) {
      flushSync(() => tab.click());
      if (size === "855x800") {
        for (const control of document.querySelectorAll(
          ".bidding .th-sort, .panes .button-row, .nav-tabs",
        )) {
          if (control.scrollWidth > control.clientWidth + 1) {
            failures.push(size + " clipped " + control.textContent);
          }
        }
      }
      for (const grid of document.querySelectorAll(".raid-grid")) {
        labels.push(grid.querySelector("table").ariaLabel || "Timers");
        counts.push(capacity(grid));
      }
    }
    if (!report.length) report.push(labels.join(" | "));
    report.push(size + "  " + counts.join("  "));
    if (counts.length !== minimum.length)
      failures.push(size + " unexpected table count");
    minimum.forEach((n, i) => {
      if (counts[i] < n)
        failures.push(
          size + " " + labels[i] + " " + counts[i] + " below Qt " + n,
        );
    });
  }
  parent.document.querySelector("pre").textContent = report
    .concat(failures.length ? failures : ["PASS"])
    .join("\n");
}
measure();
