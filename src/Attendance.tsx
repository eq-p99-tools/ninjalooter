import {
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
  type Ref,
} from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import "./styles/attendance.css";
import { Button } from "./components";
import {
  Box,
  ColumnGrip,
  Panes,
  populationCounts,
  Check,
  Confirm,
  Grid,
  Modal,
  stamp,
  tickLabel,
  useRaid,
  yes,
  type Tick,
  type Message,
  type Column,
} from "./raid";

export function Players({ tick }: { tick: Pick<Tick, "players"> }) {
  const [selected, select] = useState("");
  return (
    <Grid
      label="Players"
      rows={Object.entries(tick.players).sort(([a], [b]) => b.localeCompare(a))}
      id={(r) => r[0]}
      selected={selected}
      select={(r) => select(r[0])}
      empty="No players recorded."
      columns={[
        ["Name", (r) => r[0]],
        ["Class", (r) => r[1].class],
        ["Level", (r) => r[1].level || ""],
        ["Guild", (r) => r[1].guild || ""],
      ]}
    />
  );
}
function AddPlayer({ id, close }: { id: string; close: () => void }) {
  const { act } = useRaid();
  const [name, setName] = useState("");
  return (
    <Modal title="Add Player" close={close}>
      <form
        className="fields"
        onSubmit={async (e) => {
          e.preventDefault();
          if (await act("add_player", { id, player: name.trim() })) close();
        }}
      >
        <label>
          Player name:
          <input
            data-initial-focus
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <div className="line end">
          <Button type="submit" disabled={!name.trim()}>
            OK
          </Button>
          <Button variant="secondary" onClick={close}>
            Cancel
          </Button>
        </div>
      </form>
    </Modal>
  );
}
export function AttendanceDetail({ id }: { id: string }) {
  const { data, error } = useRaid();
  const tick = data.raid.ticks.find((t) => t.id === id);
  const editor = useRef<() => Promise<boolean>>(null);
  useEffect(() => {
    // A record can disappear while the window is open. The close handler
    // still works, and a failed save leaves the editor available for retry.
    let closing = false;
    const channel = new Channel<null>(async () => {
      if (closing) return;
      closing = true;
      try {
        if (editor.current && !(await editor.current())) {
          closing = false;
          return;
        }
        await invoke("close_attendance");
      } catch (e) {
        closing = false;
        error(e);
      }
    });
    void invoke("register_attendance_close", { channel }).catch(error);
  }, [error]);
  return tick ? (
    <TickEditor tick={tick} saveOnClose={editor} />
  ) : (
    <p role="alert">This attendance record is no longer available.</p>
  );
}
function TickEditor({
  tick,
  saveOnClose,
}: {
  tick: Tick;
  saveOnClose: Ref<() => Promise<boolean>>;
}) {
  const { act, data } = useRaid();
  const id = tick.id;
  const [selected, select] = useState("");
  const [adding, add] = useState(false);
  const [collapsed, collapse] = useState(new Set<string>());
  const [widths, resize] = useState<number[]>([]);
  const [sort, setSort] = useState({ col: 0, dir: 1 });
  const [draft, setDraft] = useState<string>();
  const [busy, setBusy] = useState(false);
  const saving = useRef<Promise<boolean> | null>(null);
  const save = () => {
    if (saving.current) return saving.current;
    if (draft == null || draft === tick.name) return Promise.resolve(true);
    setBusy(true);
    saving.current = act("name", { id, name: draft })
      .then((ok) => {
        if (ok) setDraft(undefined);
        return ok;
      })
      .finally(() => {
        saving.current = null;
        setBusy(false);
      });
    return saving.current;
  };
  useImperativeHandle(saveOnClose, () => save);
  const byGuild = new Map(
    data.alliances.flatMap((a) => a.guilds.map((g) => [g, a.name] as const)),
  );
  const groups = new Map<string, string[][]>();
  for (const [name, p] of Object.entries(tick.players)) {
    const group = byGuild.get(p.guild ?? "") ?? "No Alliance";
    const rows = groups.get(group) ?? [];
    rows.push([name, p.guild ?? "", p.level ? String(p.level) : "", p.class]);
    groups.set(group, rows);
  }
  return (
    <div className="attendance-record">
      <div className="line">
        <Button variant="secondary" onClick={() => add(true)}>
          Add Player
        </Button>
        <Button
          variant="secondary"
          disabled={!Object.hasOwn(tick.players, selected)}
          onClick={async () => {
            if (await act("remove_player", { id, player: selected }))
              select("");
          }}
        >
          Remove Player
        </Button>
        <input
          aria-label="Tick name"
          className="picker-input"
          placeholder={tick.zone ? tick.zone + "?" : "Tick Name?"}
          value={draft ?? tick.name}
          disabled={busy}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={() => void save()}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") setDraft(undefined);
          }}
        />
        <CheckTick tick={tick} />
      </div>
      <div className="data-table-wrap raid-grid">
        <table className="data-table" aria-label="Attendance record">
          <thead>
            <tr className="column-header-row">
              {["Name", "Guild", "Level", "Class"].map((label, col) => (
                <th
                  key={label}
                  style={{ width: widths[col] }}
                  aria-sort={
                    sort.col === col
                      ? sort.dir === 1
                        ? "ascending"
                        : "descending"
                      : "none"
                  }
                >
                  <button
                    className="th-sort"
                    onClick={() =>
                      setSort({ col, dir: sort.col === col ? -sort.dir : 1 })
                    }
                  >
                    {label}
                    {sort.col === col ? (sort.dir === 1 ? " ▲" : " ▼") : ""}
                  </button>
                  {col < 3 && (
                    <ColumnGrip
                      remaining={3 - col}
                      resize={(width) =>
                        resize((prev) =>
                          Object.assign([...prev], { [col]: width }),
                        )
                      }
                    />
                  )}
                </th>
              ))}
            </tr>
          </thead>
          {[...groups]
            .sort(([a], [b]) => a.localeCompare(b))
            .map(([group, rows]) => {
              const open = !collapsed.has(group);
              return (
                <tbody key={group}>
                  <tr>
                    <td colSpan={4} className="attendance-group">
                      <button
                        aria-expanded={open}
                        onClick={() => {
                          const next = new Set(collapsed);
                          if (open) next.add(group);
                          else next.delete(group);
                          collapse(next);
                          select("");
                        }}
                      >
                        {open ? "▾" : "▸"} {group} ({rows.length})
                      </button>
                    </td>
                  </tr>
                  {open &&
                    rows
                      .sort(
                        (a, b) =>
                          sort.dir *
                            a[sort.col].localeCompare(b[sort.col], undefined, {
                              numeric: true,
                            }) || a[0].localeCompare(b[0]),
                      )
                      .map((row) => (
                        <tr
                          key={row[0]}
                          aria-selected={selected === row[0]}
                          tabIndex={0}
                          className={selected === row[0] ? "selected" : ""}
                          onClick={() => select(row[0])}
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              select(row[0]);
                            }
                          }}
                        >
                          {row.map((cell, i) => (
                            <td key={i} title={cell}>
                              {cell}
                            </td>
                          ))}
                        </tr>
                      ))}
                </tbody>
              );
            })}
        </table>
      </div>
      {adding && <AddPlayer id={id} close={() => add(false)} />}
    </div>
  );
}
function CheckTick({ tick }: { tick: Tick }) {
  const { act } = useRaid();
  return (
    <label className="checkbox-inline">
      <input
        type="checkbox"
        checked={tick.raidtick}
        onChange={() => act("toggle", { id: tick.id })}
      />
      RaidTick
    </label>
  );
}
function Credit({ m, close }: { m: Message; close: () => void }) {
  const { data, act } = useRaid();
  const ticks = data.raid.ticks.filter((t) => t.raidtick);
  const [id, set] = useState(
    ticks.filter((t) => t.time < m.time).at(-1)?.id ?? ticks[0]?.id,
  );
  const tick = ticks.find((t) => t.id === id);
  const [player, add] = useState(m.user);
  const [replace, remove] = useState(m.user);
  const normalized = (s: string) =>
    s.trim().slice(0, 1).toUpperCase() + s.trim().slice(1).toLowerCase();
  const old = normalized(replace),
    name = normalized(player);
  const found = tick && Object.hasOwn(tick.players, old);
  return (
    <Modal title="Apply Creditt" close={close}>
      <div className="credit-details">
        <span>From</span>
        <b>{m.user}</b>
        <span>Time</span>
        <span>{m.time.replace("T", " ")}</span>
        <span>Message</span>
        <i>{m.text}</i>
      </div>
      <form
        className="fields"
        onSubmit={async (e) => {
          e.preventDefault();
          if (
            tick &&
            name &&
            (await act("credit", {
              id: m.id,
              player: name,
              tick: id,
              replace: found ? old : "",
            }))
          )
            close();
        }}
      >
        <label>
          Target tick:
          <select
            className="field-select"
            value={id}
            onChange={(e) => set(e.target.value)}
          >
            {ticks.map((t) => (
              <option key={t.id} value={t.id}>
                {t.time.replace("T", " ")} {t.name || t.zone}
              </option>
            ))}
          </select>
        </label>
        <label>
          Player name to add:
          <input
            required
            value={player}
            onChange={(e) => add(e.target.value)}
          />
        </label>
        <label>
          Replace existing player:
          <input
            list="tick-players"
            value={replace}
            onChange={(e) => remove(e.target.value)}
          />
        </label>
        <datalist id="tick-players">
          {Object.keys(tick?.players ?? {}).map((p) => (
            <option key={p} value={p} />
          ))}
        </datalist>
        <div role="status">
          {!tick ? (
            <p className="error-banner">No raidticks available.</p>
          ) : (
            <>
              {old &&
                (found ? (
                  <p>
                    <b className="credit-remove">✓ {old}</b> found on tick (will
                    be removed)
                  </p>
                ) : (
                  <p>
                    <span className="credit-missing">✗ {old}</span> not found on
                    tick
                  </p>
                ))}
              {name && (
                <p
                  className={
                    Object.hasOwn(tick.players, name)
                      ? name === old
                        ? "credit-none"
                        : "credit-missing"
                      : "credit-add"
                  }
                >
                  {Object.hasOwn(tick.players, name)
                    ? name === old
                      ? "↔ " + name + " will be re-added (no net change)"
                      : "⚠ " + name + " is already on this tick"
                    : "✓ " + name + " will be added"}
                </p>
              )}
            </>
          )}
        </div>
        <div className="line end">
          <Button data-initial-focus type="submit" disabled={!tick || !name}>
            OK
          </Button>
          <Button variant="secondary" onClick={close}>
            Cancel
          </Button>
        </div>
      </form>
    </Modal>
  );
}
function Messages({ credit = false }: { credit?: boolean }) {
  const {
    data: { raid },
    act,
  } = useRaid();
  const [id, set] = useState("");
  const [edit, open] = useState("");
  const rows = credit ? raid.creditt : raid.gratss;
  const selected = rows.find((m) => m.id === id) ?? rows.at(-1);
  const m = rows.find((m) => m.id === edit);
  const label = credit ? "Creditt" : "Gratss";
  const columns: Column<Message>[] = [
    ["Time", (m) => m.time, (m) => stamp(m.time)],
    ["From", (m) => m.user],
    ["Message", (m) => m.text],
  ];
  if (credit) columns.push(["✓", (m) => (m.applied ? "✓" : "")]);

  return (
    <Box
      title={label + " (" + rows.length + ")"}
      tools={
        <>
          {credit && (
            <Button
              disabled={!selected || selected.applied}

              onClick={() => open(selected!.id)}
            >
              Apply Creditt
            </Button>
          )}
          <Button
            variant="secondary"
            disabled={!selected}
            onClick={() => act("ignore_message", { id: selected!.id })}
          >
            Ignore {label}
          </Button>
        </>
      }
    >
      <Grid
        rows={rows}
        label={label}
        id={(m) => m.id}
        selected={selected?.id}
        select={(m) => set(m.id)}
        edit={(m) => {
          if (credit && !m.applied) open(m.id);
        }}
        empty="No messages received"
        columns={columns}
      />
      {m && <Credit m={m} close={() => open("")} />}
    </Box>
  );
}
export function Attendance() {
  const {
    data: { raid, options, alliances },
    act,
    view,
    error,
  } = useRaid();
  const [id, set] = useState("");
  const open = (id: string) =>
    void invoke("open_detail", { kind: "attendance", id }).catch(error);
  const [del, confirm] = useState<Tick>();
  const rows = raid.ticks.filter(
    (t) => t.raidtick || !yes(options.raidtick_filter),
  );
  const t = rows.find((t) => t.id === id) ?? rows.at(-1);
  return (
    <Panes kind="attendance">
      <Box
        title={"Attendance logs (" + rows.length + ")"}
        tools={
          <>
            <Check name="raidtick_filter" label="Show RaidTicks Only" />
            <Button
              variant="secondary"
              disabled={!t}
              onClick={() => act("toggle", { id: t!.id })}
            >
              Toggle RaidTick
            </Button>
            <Button
              disabled={!t}
              onClick={() => act("copy_tick", { id: t!.id })}
            >
              Copy Tick
            </Button>
            <Button
              variant="secondary"
              disabled={!t}
              onClick={() => view({ tab: 2, pinned: t!.id, adjust: {} })}
            >
              Use for Pop Roll
            </Button>
            <Button
              variant="secondary"
              disabled={!t}
              onClick={() => view({ tab: 5, overview: t!.id })}
            >
              Show Raid Overview
            </Button>
            <Button variant="danger" disabled={!t} onClick={() => confirm(t)}>
              Delete Tick
            </Button>
            <span className="fill" />
          </>
        }
      >
        <Grid
          label="Attendance logs"
          rows={rows}
          id={(t) => t.id}
          selected={t?.id}
          select={(t) => set(t.id)}
          edit={(t) => open(t.id)}
          empty="Waiting for /who snapshots."
          columns={[
            ["Time", (t) => t.time, (t) => stamp(t.time)],
            ["Name", (t) => t.name],
            ["RT", (t) => (t.raidtick ? "✓" : "")],
            ["Zone", (t) => t.zone ?? "—"],
            [
              "Populations",
              (t) =>
                populationCounts(t.players, alliances)
                  .map((r) => r.name + ": " + r.base)
                  .join(" // "),
            ],
          ]}
        />
        {del && (
          <Confirm
            title="Delete Tick"
            close={() => confirm(undefined)}
            accept={async () => {
              const index = rows.findIndex((r) => r.id === del.id);
              if (await act("delete_tick", { id: del.id }))
                set(rows[index + 1]?.id ?? rows[index - 1]?.id ?? "");
            }}
          >
            Delete {tickLabel(del)}?
          </Confirm>
        )}
      </Box>
      <Messages credit />
      <Messages />
    </Panes>
  );
}
