import {
  createContext,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Button } from "./components";

export const dropChannels = ["say", "ooc", "auc", "shout", "gu"];
export const bidChannels = [...dropChannels, "tell"];
export type Options = Record<string, string>;
export type Alliance = { name: string; guilds: string[] };
export type Player = { class: string; level: number; guild: string | null };
export type Tick = {
  id: string;
  time: string;
  name: string;
  zone: string | null;
  players: Record<string, Player>;
  raidtick: boolean;
};
export type Message = {
  id: string;
  time: string;
  applied: boolean;
  user: string;
  text: string;
  raw: string;
};
export type Drop = {
  id: string;
  time: string;
  name: string;
  reporter: string;
  minimum: number | null;
};
export type Entry = [string, number];
export type Auction = {
  item: Drop;
  kind: { Dkp: { minimum: number } } | { Random: { target: number } };
  start: string;
  end: string | null;
  entries: Entry[];
  alliance: string;
};
export type Kill = {
  name: string;
  zone: string | null;
  island: number | null;
  time: string;
};
export type LogFile = {
  path: string;
  character: string;
  server: string;
  modified: number;
};
export type View = {
  activeHeight?: number;
  historyHeight?: number;
  creditHeight?: number;
  gratssHeight?: number;
  biddingSplit?: number[];
  attendanceSplit?: number[];
  tab?: number;
  expanded?: Record<string, boolean>;
  guilds?: Record<string, boolean>;
  pinned?: string;
  overview?: string;
  adjust?: Record<string, number>;
  filter?: string;
};
export type Snapshot = {
  revision: number;
  version: string;
  time: string;
  log: LogFile | null;
  error: string | null;
  monitor_error: string;
  options: Options;
  alliances: Alliance[];
  shipped: Alliance[];
  view: View;
  items: Record<
    string,
    { classes: string[]; min_dkp: number | null; nodrop: boolean | null }
  >;
  raid: {
    last_who: Tick["players"];
    ticks: Tick[];
    gratss: Message[];
    creditt: Message[];
    pending: Drop[];
    ignored: Drop[];
    active: Auction[];
    history: Auction[];
    kills: Kill[];
    zone: string | null;
  };
};
export const tabs: Record<number, string> = {
  0: "Bidding",
  1: "Attendance Logs",
  2: "Population Rolls",
  3: "Time of Death Tracking",
  5: "Raid Overview",
  6: "Changelog",
  7: "Logs",
};
export const tabId = (id?: number) =>
  id === 4 ? 5 : id != null && Object.hasOwn(tabs, id) ? id : 0;
export const yes = (s: string) => /^(1|true|y|on|yes|t)$/i.test(s);
export const stamp = (s: string) => s.slice(5, 19).replace("T", " ");
export const tickLabel = (t: Tick) =>
  [
    stamp(t.time),
    t.raidtick ? "★" : "",
    t.name,
    t.zone,
    countLabel(Object.keys(t.players).length, "player"),
  ]
    .filter(Boolean)
    .join("  ");
export type Controller = {
  data: Snapshot;
  view: (changes: View) => void;
  act: (type: string, args?: object) => Promise<boolean>;
  config: (changes: Options) => Promise<boolean>;
  error: (err: unknown) => void;
  notice: (text: string) => void;
};
export const RaidContext = createContext<Controller | null>(null);
export function useRaid() {
  return useContext(RaidContext)!;
}
export function Modal({
  title,
  close,
  children,
  busy = false,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
  busy?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current!;
    d.showModal();
    d.querySelector<HTMLElement>("[data-initial-focus]")?.focus();
    return () => d.close();
  }, []);
  return (
    <dialog
      className="raid-dialog"
      ref={ref}
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) close();
      }}
    >
      <div className="line">
        <h2>{title}</h2>
        <span className="fill" />
        <Button
          variant="secondary"
          disabled={busy}
          aria-label="Close"
          onClick={close}
        >
          ×
        </Button>
      </div>
      {children}
    </dialog>
  );
}
export function Confirm({
  title,
  children,
  close,
  accept,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
  accept: () => void;
}) {
  return (
    <Modal title={title} close={close}>
      <p>{children}</p>
      <div className="line end">
        <Button variant="secondary" onClick={close}>
          Cancel
        </Button>
        <Button
          variant="danger"
          onClick={() => {
            close();
            accept();
          }}
        >
          {title}
        </Button>
      </div>
    </Modal>
  );
}
export function Box({
  title,
  children,
  tools,
}: {
  title: string;
  children: ReactNode;
  tools?: ReactNode;
}) {
  return (
    <section className="group-box raid-box">
      <h3 className="group-box-title">{title}</h3>
      {children}
      {tools && <div className="line button-row">{tools}</div>}
    </section>
  );
}
export type Column<T> = [
  string,
  (item: T) => string | number,
  (((item: T) => ReactNode) | undefined)?,
];
// The final column stretches to fill the remaining space, as in QHeaderView.
export function ColumnGrip({
  remaining,
  resize,
}: {
  remaining: number;
  resize: (width: number) => void;
}) {
  return (
    <span
      className="resize-column"
      onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
      onPointerMove={(e) => {
        if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
        const th = e.currentTarget.parentElement!;
        const left = th.getBoundingClientRect().left;
        const table = th.closest("table")!;
        const right = table.getBoundingClientRect().right || table.clientWidth;
        resize(
          Math.max(
            45,
            Math.min(right - left - remaining * 45, e.clientX - left),
          ),
        );
      }}
    />
  );
}
export function Grid<T>({
  rows,
  id,
  columns,
  selected,
  select,
  edit,
  empty,
  rowClass,
  label,
  keepPosition,
  tooltip,
}: {
  rows: T[];
  id: (t: T) => string;
  columns: Column<T>[];
  selected?: string;
  select?: (row: T) => void;
  edit?: (row: T) => void;
  rowClass?: (row: T) => string;
  empty: string;
  label: string;
  keepPosition?: boolean;
  tooltip?: string;
}) {
  const [sort, set] = useState<[number, number]>([-1, 1]);
  const [widths, resize] = useState<number[]>([]);
  const [col, dir] = sort;
  const value = columns[col]?.[1];
  const sorted = value
    ? [...rows].sort((a, b) => {
        const x = value(a),
          y = value(b);
        return (
          dir *
          (typeof x === "number" && typeof y === "number"
            ? x - y
            : String(x).localeCompare(String(y), undefined, { numeric: true }))
        );
      })
    : rows;
  // When an action removes a row, Qt keeps the next item at the same
  // visual position selected, including when the list is sorted.
  const position = useRef(-1);
  useEffect(() => {
    if (!keepPosition || !select) return;
    const index = sorted.findIndex((row) => id(row) === selected);
    if (index < 0 && position.current >= 0 && sorted.length) {
      select(sorted[Math.min(position.current, sorted.length - 1)]);
    }
    position.current = index;
  }, [keepPosition, select, sorted, id, selected]);
  return (
    <div className="data-table-wrap raid-grid">
      <table className="data-table" aria-label={label}>
        <thead>
          <tr className="column-header-row">
            {columns.map(([name], i) => (
              <th
                key={name}
                style={{ width: widths[i] }}
                aria-sort={
                  i === col ? (dir === 1 ? "ascending" : "descending") : "none"
                }
              >
                <button
                  className="th-sort"
                  onClick={() =>
                    set(i !== col ? [i, 1] : dir === 1 ? [i, -1] : [-1, 1])
                  }
                >
                  {name}
                  {i === col ? (dir === 1 ? " ▲" : " ▼") : ""}
                </button>
                {i < columns.length - 1 && (
                  <ColumnGrip
                    remaining={columns.length - 1 - i}
                    resize={(width) =>
                      resize((prev) => Object.assign([...prev], { [i]: width }))
                    }
                  />
                )}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {sorted.map((row) => (
            <tr
              key={id(row)}
              tabIndex={select ? 0 : undefined}
              aria-selected={selected === id(row)}
              className={[
                selected === id(row) ? "selected" : "",
                rowClass?.(row),
              ].join(" ")}
              onClick={() => select?.(row)}
              onDoubleClick={() => edit?.(row)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  select?.(row);
                  edit?.(row);
                }
                if (e.key === " ") {
                  e.preventDefault();
                  select?.(row);
                }
              }}
            >
              {columns.map(([name, get, show]) => (
                <td
                  key={name}
                  title={
                    tooltip ? [get(row), tooltip].join("\n") : String(get(row))
                  }
                >
                  {show ? show(row) : get(row)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
      {!rows.length && <div className="empty-line">{empty}</div>}
    </div>
  );
}
export function Check({ name, label }: { name: string; label: string }) {
  const { data, config } = useRaid();
  return (
    <label className="checkbox-inline">
      <input
        type="checkbox"
        checked={yes(data.options[name])}
        onChange={(e) => void config({ [name]: String(e.target.checked) })}
      />
      {label}
    </label>
  );
}
export function RosterSelect({
  value,
  change,
}: {
  value?: string;
  change: (id: string) => void;
}) {
  const {
    data: {
      raid: { ticks },
    },
  } = useRaid();
  return (
    <label className="line">
      Roster
      <select
        aria-label="Roster"
        className="field-select"
        value={ticks.some((t) => t.id === value) ? value : ""}
        onChange={(e) => change(e.target.value)}
      >
        <option value="">Latest /who</option>
        {ticks
          .slice()
          .reverse()
          .map((t) => (
            <option key={t.id} value={t.id}>
              {tickLabel(t)}
            </option>
          ))}
      </select>
    </label>
  );
}
export const countLabel = (n: number, label: string) =>
  n + " " + label + (n === 1 ? "" : "s");

// Keep the legacy split sizes as starting weights. Store both dividers together.
export function Panes({
  kind,
  children,
}: {
  kind: "bidding" | "attendance";
  children: [ReactNode, ReactNode, ReactNode];
}) {
  const { data, view } = useRaid();
  const v = data.view;
  const key = kind === "bidding" ? "biddingSplit" : "attendanceSplit";
  const defaults =
    kind === "bidding"
      ? [v.activeHeight || 215, v.historyHeight || 215, 215]
      : [v.creditHeight || 400, v.gratssHeight || 150, 150];
  const [weights, set] = useState(v[key] ?? defaults);
  const drag = useRef<{ top: number; heights: number[] } | null>(null);
  function measure(handle: HTMLElement) {
    return Array.from(
      handle.parentElement!.querySelectorAll(":scope > section"),
      (e) =>
        e.getBoundingClientRect().height +
        parseFloat(getComputedStyle(e).marginTop || "0"),
    );
  }
  function change(heights: number[], i: number, dy: number) {
    const next = heights.slice();
    const delta = Math.max(
      100 - heights[i],
      Math.min(heights[i + 1] - 100, dy),
    );
    next[i] += delta;
    next[i + 1] -= delta;
    set(next);
    return next;
  }
  function splitter(i: number) {
    return (
      <div
        role="separator"
        aria-label={"Resize " + kind + " rows " + (i + 1) + " and " + (i + 2)}
        aria-orientation="horizontal"
        aria-valuenow={Math.round(
          (100 * weights[i]) / (weights[i] + weights[i + 1]),
        )}
        className="splitter"
        tabIndex={0}
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { top: e.clientY, heights: measure(e.currentTarget) };
        }}
        onPointerMove={(e) => {
          if (drag.current)
            change(drag.current.heights, i, e.clientY - drag.current.top);
        }}
        onLostPointerCapture={() => {
          if (drag.current) view({ [key]: weights });
          drag.current = null;
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            view({
              [key]: change(
                measure(e.currentTarget),
                i,
                e.key === "ArrowUp" ? -15 : 15,
              ),
            });
          }
        }}
        onDoubleClick={() => {
          set(defaults);
          view({ [key]: defaults });
        }}
      />
    );
  }
  return (
    <div
      className={"panel panes " + kind}
      style={{
        gridTemplateRows: weights
          .map((n) => "minmax(100px," + n + "fr)")
          .join(" 7px "),
      }}
    >
      {children[0]}
      {splitter(0)}
      {children[1]}
      {splitter(1)}
      {children[2]}
    </div>
  );
}
export function populationCounts(
  players: Tick["players"],
  alliances: Alliance[],
) {
  const counts = new Map<string, number>();
  for (const { guild } of Object.values(players))
    if (guild) counts.set(guild, (counts.get(guild) ?? 0) + 1);
  return alliances.map(({ name, guilds }) => ({
    name,
    base: guilds.reduce((n, g) => n + (counts.get(g) ?? 0), 0),
  }));
}
