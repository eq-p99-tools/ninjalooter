import { useState, type ReactNode } from "react";
import { Button } from "./components";
import { Players } from "./Attendance";
import {
  Box,
  Grid,
  populationCounts,
  countLabel,
  Confirm,
  RosterSelect,
  useRaid,
  type Kill,
  type Entry,
} from "./raid";

function useRoster(key: "pinned" | "overview") {
  const {
    data: { raid, view: v },
    view,
  } = useRaid();
  const tick = raid.ticks.find((t) => t.id === v[key]);
  const players = tick?.players ?? raid.last_who;
  function change(id: string) {
    view(key === "pinned" ? { pinned: id, adjust: {} } : { overview: id });
  }
  const control = (
    <div className="line roster">
      <RosterSelect value={tick?.id} change={change} />
      {tick && (
        <Button variant="secondary" onClick={() => change("")}>
          {tick !== raid.ticks.at(-1)
            ? "Newer /who available"
            : "Follow latest"}
        </Button>
      )}
      <span className="fill" />
      {countLabel(Object.keys(players).length, "player")}
    </div>
  );
  return { players, tick, control };
}
export function Population() {
  const {
    data: { alliances, view: v },
    act,
    view,
  } = useRaid();
  const { players, tick, control } = useRoster("pinned");
  const adjust = tick || !v.pinned ? (v.adjust ?? {}) : {};
  let total = 0;
  const rows = populationCounts(players, alliances).map(({ name, base }) => {
    const extra = Number(adjust[name]) || 0;
    const n = Math.max(base + extra, 0);
    const start = total + 1;
    total += n;
    return { name, n, base, extra, range: n ? start + "–" + total : "—" };
  });
  const change = (name: string, n: number) =>
    view({ adjust: { ...adjust, [name]: n } });
  function copy(roll: boolean) {
    const adjusted: Entry[] = rows.map((r) => [r.name, r.n]);
    void act("population", { tick: tick?.id ?? null, adjusted, roll });
  }
  const [draft, setDraft] = useState<{ name: string; value: string }>();
  const [selection, select] = useState("");
  const current = rows.find((r) => r.name === selection);
  return (
    <div className="panel population">
      <Box title="Population Count">
        {control}
        <Players tick={{ players }} />
      </Box>
      <Box title="Adjustments">
        {rows.map((r) => (
          <label className="adjust" key={r.name}>
            {r.name}
            <input
              aria-label={r.name + " adjustment"}
              type="number"
              min={-999}
              max={999}
              value={draft?.name === r.name ? draft.value : r.extra}
              onBlur={() => setDraft(undefined)}
              onFocus={() => select(r.name)}
              onChange={(e) => {
                select(r.name);
                setDraft({ name: r.name, value: e.target.value });
                change(
                  r.name,
                  Math.max(-999, Math.min(999, Math.trunc(+e.target.value))),
                );
              }}
            />
          </label>
        ))}
        <Grid
          label="Alliance populations"
          rows={rows}
          id={(r) => r.name}
          selected={current?.name}
          select={(r) => select(r.name)}
          empty="No alliances configured."
          columns={[
            ["Alliance", (r) => r.name],
            ["Pop", (r) => r.n],
            ["Range", (r) => r.range],
          ]}
        />
        <div className="line">
          <Button
            variant="secondary"
            disabled={!current?.n}
            onClick={() =>
              current &&
              change(current.name, Math.floor(current.n / 2) - current.base)
            }
          >
            ½
          </Button>
          <Button
            variant="secondary"
            disabled={!current?.n}
            onClick={() => current && change(current.name, -current.base)}
          >
            Zero
          </Button>
          <Button variant="secondary" onClick={() => view({ adjust: {} })}>
            Reset
          </Button>
        </div>
        <b>Total · {total}</b>
        <Button
          disabled={!total}
          variant="secondary"
          onClick={() => copy(false)}
        >
          Copy Populations
        </Button>
        <Button disabled={!total} onClick={() => copy(true)}>
          Copy Roll Text
        </Button>
      </Box>
    </div>
  );
}
export function Overview() {
  const {
    data: { options, view: v },
    view,
  } = useRaid();
  const { players, control } = useRoster("overview");
  const [selected, select] = useState<Record<string, string>>({});
  const guilds = Array.from(
    new Set(Object.values(players).map((p) => p.guild || "None")),
  ).sort();
  const enabled = (g: string) => v.guilds?.[g] !== false;
  const included = Object.entries(players).filter(([, p]) =>
    enabled(p.guild || "None"),
  );
  const classes = Array.from(
    new Set([
      ...options.overview_class_order
        .split(",")
        .map((c) => c.trim())
        .filter(Boolean),
      ...included.map(([, p]) => p.class || "Unknown").sort(),
    ]),
  );
  return (
    <div className="panel">
      {control}
      <div className="line">
        {guilds.map((g) => (
          <label key={g}>
            <input
              type="checkbox"
              checked={enabled(g)}
              onChange={(e) =>
                view({ guilds: { ...v.guilds, [g]: e.target.checked } })
              }
            />
            {g}
          </label>
        ))}
        <span className="fill" />
        <b>Showing {included.length}</b>
      </div>
      <div className="overview">
        {classes.map((c) => {
          const members = included
            .filter(([, p]) => (p.class || "Unknown") === c)
            .sort(([a], [b]) => a.localeCompare(b));
          return (
            <Box
              key={c}
              title={c + " (" + members.length + " / " + included.length + ")"}
            >
              {members.length ? (
                <Grid
                  label={c}
                  rows={members}
                  selected={selected[c]}
                  select={([name]) => select({ ...selected, [c]: name })}
                  id={(r) => r[0]}
                  empty=""
                  columns={[
                    ["Player", (r) => r[0]],
                    ["Lvl", (r) => r[1].level || "—"],
                    ["Guild", (r) => r[1].guild || ""],
                  ]}
                />
              ) : (
                <div className="absent">
                  No {c}
                  {c.endsWith("s") ? "" : "s"}
                </div>
              )}
            </Box>
          );
        })}
      </div>
    </div>
  );
}
function Section({
  name,
  path,
  children,
}: {
  name: string;
  path: string;
  children: ReactNode;
}) {
  const { data, view } = useRaid();
  const expanded = data.view.expanded ?? {};
  const open = expanded[path] !== false;
  return (
    <section className="zone">
      <button
        aria-expanded={open}
        onClick={() => view({ expanded: { ...expanded, [path]: !open } })}
      >
        {open ? "▾" : "▸"} {name}
      </button>
      {open && children}
    </section>
  );
}
function Deaths({
  rows,
  selected,
  select,
}: {
  rows: Kill[];
  selected: string;
  select: (id: string) => void;
}) {
  return (
    <table className="data-table">
      <tbody>
        {rows.map((k, i) => {
          const id = JSON.stringify([k.time, k.name, k.zone, k.island, i]);
          return (
            <tr
              key={id}
              tabIndex={0}
              aria-selected={id === selected}
              className={id === selected ? "selected" : ""}
              onClick={() => select(id)}
              onKeyDown={(e) => {
                if (e.key === " " || e.key === "Enter") {
                  e.preventDefault();
                  select(id);
                }
              }}
            >
              <td>{k.time.slice(0, 19).replace("T", " ")}</td>
              <td>{k.name}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}
export function Timers() {
  const {
    data: { raid },
    act,
  } = useRaid();
  const [query, set] = useState("");
  const [selected, select] = useState("");
  const [confirm, show] = useState(false);
  const rank = (zone: string) =>
    zone === "Plane of Sky" ? 0 : zone === "Unknown" ? 2 : 1;
  const zones = new Map<string, Kill[]>();
  const filter = query.trim().toLowerCase();
  for (const k of raid.kills) {
    const zone = k.island != null ? "Plane of Sky" : k.zone || "Unknown";
    if (
      !zone.toLowerCase().includes(filter) &&
      !k.name.toLowerCase().includes(filter)
    )
      continue;
    if (!zones.has(zone)) zones.set(zone, []);
    zones.get(zone)!.push(k);
  }
  return (
    <div className="panel timer-panel">
      <div className="line">
        <input
          type="search"
          aria-label="Filter kill timers"
          placeholder="Filter by mob or zone…"
          value={query}
          onChange={(e) => set(e.target.value)}
        />
        <span className="fill" />
        <Button
          variant="danger"
          disabled={!raid.kills.length}
          onClick={() => show(true)}
        >
          Clear Kill Timers
        </Button>
      </div>
      <div className="data-table-wrap raid-grid timers">
        <div className="timer-header">
          <span>Time / Zone</span>
          <span>Mob</span>
        </div>
        {[...zones]
          .sort(([a], [b]) => rank(a) - rank(b) || a.localeCompare(b))
          .map(([zone, rows]) => (
            <Section key={zone} name={zone} path={zone}>
              {zone === "Plane of Sky" ? (
                Array.from(new Set(rows.map((k) => k.island)))
                  .sort((a, b) => (a ?? 100) - (b ?? 100))
                  .map((n) => {
                    const label = "Island " + (n ?? "Other");
                    return (
                      <Section
                        key={label}
                        path={zone + "/" + label}
                        name={label}
                      >
                        <Deaths
                          selected={selected}
                          select={select}
                          rows={rows.filter((k) => k.island === n)}
                        />
                      </Section>
                    );
                  })
              ) : (
                <Deaths selected={selected} select={select} rows={rows} />
              )}
            </Section>
          ))}
        {!zones.size && (
          <div className="empty-line">
            {filter ? "No matching timers." : "Waiting for recorded kills."}
          </div>
        )}
      </div>
      {confirm && (
        <Confirm
          title="Clear Kill Timers"
          close={() => show(false)}
          accept={() => act("clear_kills")}
        >
          Remove all recorded kills, including hidden rows?
        </Confirm>
      )}
    </div>
  );
}
