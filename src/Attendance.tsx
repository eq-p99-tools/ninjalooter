import { useState } from "react";
import { Button } from "./components";
import {
  Box,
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

export function Players({
  tick,
  selected,
  select,
}: {
  tick: Pick<Tick, "players">;
  selected?: string;
  select?: (name: string) => void;
}) {
  return (
    <Grid
      label="Players"
      rows={Object.entries(tick.players)}
      id={(r) => r[0]}
      selected={selected}
      select={select ? (r) => select(r[0]) : undefined}
      empty="No players recorded."
      columns={[
        ["Name", (r) => r[0]],
        ["Class", (r) => r[1].class || "Unknown"],
        ["Level", (r) => r[1].level || "—"],
        ["Guild", (r) => r[1].guild || "None"],
      ]}
    />
  );
}
function TickEditor({ tick, close }: { tick: Tick; close: () => void }) {
  const { act } = useRaid();
  const [name, set] = useState(tick.name);
  const [selected, select] = useState("");
  const [player, add] = useState("");
  const id = tick.id;
  return (
    <Modal title={"Edit /who · " + stamp(tick.time)} close={close}>
      <div className="line">
        <label>
          Tick name <input value={name} onChange={(e) => set(e.target.value)} />
        </label>
        <Button onClick={() => act("name", { id, name })}>Save name</Button>
        <CheckTick tick={tick} />
      </div>
      <Players tick={tick} selected={selected} select={select} />
      <form
        className="line"
        onSubmit={async (e) => {
          e.preventDefault();
          if (await act("add_player", { id, player })) add("");
        }}
      >
        <input
          placeholder="Character name"
          aria-label="Character name"
          required
          value={player}
          onChange={(e) => add(e.target.value)}
        />
        <Button type="submit">Add Player</Button>
        <span className="fill" />
        <Button
          variant="danger"
          disabled={!tick.players[selected]}
          onClick={() => act("remove_player", { id, player: selected })}
        >
          Remove Player
        </Button>
      </form>
    </Modal>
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
    ticks.filter((t) => t.time <= m.time).at(-1)?.id ?? ticks[0]?.id,
  );
  const tick = ticks.find((t) => t.id === id);
  const [player, add] = useState(m.user);
  const [replace, remove] = useState("");
  return (
    <Modal title="Apply Creditt" close={close}>
      <p>
        {stamp(m.time)} · {m.user} · {m.text}
      </p>
      <form
        className="fields"
        onSubmit={async (e) => {
          e.preventDefault();
          if (await act("credit", { id: m.id, player, tick: id, replace }))
            close();
        }}
      >
        <label>
          Raid tick
          <select
            className="field-select"
            value={id}
            onChange={(e) => {
              set(e.target.value);
              remove("");
            }}
          >
            {ticks.map((t) => (
              <option key={t.id} value={t.id}>
                {tickLabel(t)}
              </option>
            ))}
          </select>
        </label>
        <label>
          Player to add
          <input
            required
            value={player}
            onChange={(e) => add(e.target.value)}
          />
        </label>
        <label>
          Replace player
          <select
            className="field-select"
            value={replace}
            onChange={(e) => remove(e.target.value)}
          >
            <option value="">Keep all players</option>
            {Object.keys(tick?.players ?? {}).map((p) => (
              <option key={p}>{p}</option>
            ))}
          </select>
        </label>
        {tick?.players[player] && <p>{player} is already on this tick.</p>}
        <Button type="submit" disabled={!tick}>
          Apply Creditt
        </Button>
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
  if (credit) columns.push(["Applied", (m) => (m.applied ? "✓" : "")]);
  const ready = credit && raid.ticks.some((t) => t.raidtick);
  return (
    <Box
      title={label + " (" + rows.length + ")"}
      tools={
        <>
          {credit && (
            <Button
              disabled={!ready || !selected || selected.applied}
              title={ready ? "" : "Mark a raid tick first"}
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
          if (ready && !m.applied) open(m.id);
        }}
        empty={"No " + label + " messages."}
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
  } = useRaid();
  const [id, set] = useState("");
  const [edit, open] = useState("");
  const [del, confirm] = useState<Tick>();
  const rows = raid.ticks.filter(
    (t) => t.raidtick || !yes(options.raidtick_filter),
  );
  const t = rows.find((t) => t.id === id) ?? rows.at(-1);
  const editing = raid.ticks.find((t) => t.id === edit);
  return (
    <Panes kind="attendance">
      <Box
        title={"Attendance logs (" + rows.length + ")"}
        tools={
          <>
            <Button
              variant="secondary"
              disabled={!t}
              onClick={() => open(t!.id)}
            >
              Edit
            </Button>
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
              Raid Overview
            </Button>
            <Button variant="danger" disabled={!t} onClick={() => confirm(t)}>
              Delete Tick
            </Button>
            <span className="fill" />
            <Check name="raidtick_filter" label="Raid ticks only" />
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
        {editing && <TickEditor tick={editing} close={() => open("")} />}
        {del && (
          <Confirm
            title="Delete Tick"
            close={() => confirm(undefined)}
            accept={() => act("delete_tick", { id: del.id })}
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
