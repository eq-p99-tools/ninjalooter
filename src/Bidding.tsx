import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "./components";
import {
  Box,
  channels,
  Panes,
  Check,
  Grid,
  Modal,
  stamp,
  useRaid,
  yes,
  type Auction,
  type Drop,
  type Entry,
} from "./raid";

export function winners(a: Auction) {
  const high = a.entries.reduce((n, e) => Math.max(n, e[1]), -1);
  return a.entries.filter((e) => e[1] === high);
}
function leader(a: Auction) {
  return (
    winners(a)
      .map((e) => e[0])
      .join(", ") || (a.end ? "ROT" : "—")
  );
}
function value(a: Auction) {
  return winners(a)[0]?.[1] ?? "—";
}
function countdown(a: Auction, seconds: number, now: number) {
  const left = Math.max(
    0,
    seconds + 1 - Math.ceil((now - Date.parse(a.start)) / 1000),
  );
  return Math.floor(left / 60) + ":" + String(left % 60).padStart(2, "0");
}
function Wiki({ item }: { item?: Drop }) {
  const { error } = useRaid();
  return (
    <Button
      variant="secondary"
      disabled={!item}
      onClick={() => invoke("wiki", { item: item?.name }).catch(error)}
    >
      Wiki
    </Button>
  );
}
function Editor({ a, close }: { a: Auction; close: () => void }) {
  const { act } = useRaid();
  const [entries, set] = useState<Entry[]>(a.entries);
  const random = "Random" in a.kind;
  return (
    <Modal title={a.item.name} close={close}>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          if (
            await act("entries", {
              id: a.item.id,
              previous: a.entries,
              entries,
            })
          )
            close();
        }}
      >
        <p>
          {random
            ? "One roll per player. Zero is a valid roll."
            : "Enter each bid once. The highest amount wins."}
        </p>
        {entries.map(([name, n], i) => (
          <div className="line" key={i}>
            <input
              aria-label="Player"
              required
              value={name}
              onChange={(e) =>
                set(
                  entries.map((pair, j) =>
                    i === j ? [e.target.value, n] : pair,
                  ),
                )
              }
            />
            <input
              type="number"
              aria-label={random ? "Roll" : "Bid"}
              min={random ? 0 : 1}
              max={"Random" in a.kind ? a.kind.Random.target : 4294967295}
              required
              value={n}
              onChange={(e) =>
                set(
                  entries.map((pair, j) =>
                    i === j ? [name, +e.target.value] : pair,
                  ),
                )
              }
            />
            <Button
              variant="secondary"
              onClick={() => set(entries.filter((_, j) => j !== i))}
            >
              Remove
            </Button>
          </div>
        ))}
        <div className="line">
          <Button
            variant="secondary"
            onClick={() => set([...entries, ["", random ? 0 : 1]])}
          >
            Add {random ? "roll" : "bid"}
          </Button>
          <span className="fill" />
          <Button type="submit">Save</Button>
        </div>
      </form>
    </Modal>
  );
}
function droppable(meta?: { nodrop: boolean | null }) {
  return meta?.nodrop == null ? "—" : meta.nodrop ? "No" : "Yes";
}
function Pending() {
  const {
    data: { items, options, raid },
    act,
  } = useRaid();
  const [ignored, show] = useState(false);
  const [id, select] = useState("");
  const rows = ignored ? raid.ignored : raid.pending;
  const d = rows.find((r) => r.id === id) ?? rows[0];
  const minimum = (r: Drop) =>
    r.minimum ?? items[r.name]?.min_dkp ?? Number(options["min_dkp.default"]);
  const rule = (r: Drop) =>
    ({ [-1]: "Roll", [-2]: "Bank", [-3]: "Unknown" })[minimum(r)] ?? minimum(r);
  const [edit, set] = useState<{ id: string; amount: string } | null>(null);
  const amount =
    edit?.id === d?.id && edit
      ? edit.amount
      : String(
          d
            ? Math.max(
                0,
                typeof rule(d) === "number"
                  ? minimum(d)
                  : Number(options["min_dkp.default"]),
              )
            : 0,
        );
  const start = (random: boolean) => {
    if (d)
      void act("start", {
        id: d.id,
        random,
        minimum: amount === "" ? null : Number(amount),
      });
  };
  return (
    <Box
      title={(ignored ? "Ignored" : "Pending") + " drops (" + rows.length + ")"}
      tools={
        <>
          {ignored ? (
            <Button disabled={!d} onClick={() => act("restore", { id: d.id })}>
              Restore
            </Button>
          ) : (
            <>
              <Button
                disabled={!d}
                variant="secondary"
                onClick={() => act("ignore", { id: d.id })}
              >
                Ignore
              </Button>
              <label>
                Min DKP{" "}
                <input
                  key={d?.id}
                  type="number"
                  min={0}
                  max={10000}
                  disabled={!d}
                  value={amount}
                  onChange={(e) => set({ id: d.id, amount: e.target.value })}
                  onBlur={() => {
                    if (edit?.id === d?.id && d) {
                      void act("minimum", {
                        id: d.id,
                        value: amount === "" ? null : Number(amount),
                      });
                    }
                  }}
                />
              </label>
              <Button disabled={!d} onClick={() => start(false)}>
                DKP Bid
              </Button>
              <Button disabled={!d} onClick={() => start(true)}>
                Roll
              </Button>
            </>
          )}
          <Wiki item={d} />
          <span className="fill" />
          <label>
            <input
              type="checkbox"
              checked={ignored}
              onChange={(e) => show(e.target.checked)}
            />{" "}
            Show ignored
          </label>
        </>
      }
    >
      <Grid
        label="Drops"
        rows={rows}
        id={(r) => r.id}
        selected={d?.id}
        select={(r) => select(r.id)}
        edit={(r) => void act(ignored ? "restore" : "ignore", { id: r.id })}
        empty={
          ignored
            ? "No ignored drops."
            : "Waiting for linked items in " +
              options.drop_channels
                .split(",")
                .map((c) => "/" + c.trim())
                .join(", ") +
              "."
        }
        columns={[
          ["Report time", (r) => r.time, (r) => stamp(r.time)],
          ["Reporter", (r) => r.reporter],
          ["Item", (r) => r.name],
          ["Min DKP", rule],
          ["Restrictions", (r) => items[r.name]?.classes.join(", ") || "—"],
          ["Droppable", (r) => droppable(items[r.name])],
        ]}
      />
    </Box>
  );
}
function Auctions({ history = false }: { history?: boolean }) {
  const {
    data: { raid, options, items },
    act,
    config,
  } = useRaid();
  const [id, select] = useState("");
  const [edit, set] = useState<Auction>();
  const [mins, minutes] = useState(1);
  const [now, tick] = useState(Date.now);
  useEffect(() => {
    if (history) return;
    const timer = setInterval(() => tick(Date.now()), 500);
    return () => clearInterval(timer);
  }, [history]);
  const rows = history
    ? raid.history.filter(
        (a) => !yes(options.hide_rots) || a.entries.length > 0,
      )
    : [...raid.active].sort((a, b) => a.start.localeCompare(b.start));
  const a = rows.find((a) => a.item.id === id) ?? rows[0];
  const selectedId = a?.item.id ?? "";
  useEffect(() => select(selectedId), [selectedId]);
  const total = rows.reduce(
    (sum, a) => sum + ("Dkp" in a.kind ? (winners(a)[0]?.[1] ?? 0) : 0),
    0,
  );
  const doAction = (type: string, params?: object) =>
    a && act(type, { id: a.item.id, ...params });
  const title = history ? "Historical auctions" : "Active auctions";
  const time = (a: Auction) => countdown(a, Number(options.min_bid_time), now);
  return (
    <Box
      title={title + " (" + rows.length + ") · " + total + " DKP"}
      tools={
        <>
          <Button
            disabled={!a}
            variant="secondary"
            onClick={() => doAction(history ? "reopen" : "undo_start")}
          >
            Undo
          </Button>
          {!history && (
            <div className="stepper">
              <Button
                disabled={!a}
                variant="secondary"
                aria-label="Subtract minutes"
                onClick={() => doAction("time", { minutes: -mins })}
              >
                −
              </Button>
              <label>
                <input
                  type="number"
                  aria-label="Minutes"
                  value={mins}
                  min={1}
                  max={30}
                  onChange={(e) =>
                    minutes(Math.min(30, Math.max(1, +e.target.value)))
                  }
                />{" "}
              </label>
              <Button
                disabled={!a}
                variant="secondary"
                aria-label="Add minutes"
                onClick={() => doAction("time", { minutes: mins })}
              >
                +
              </Button>
            </div>
          )}
          {history && (
            <Button disabled={!a} variant="secondary" onClick={() => set(a)}>
              Edit
            </Button>
          )}
          <Button
            disabled={!a}
            variant="secondary"
            onClick={() => doAction("copy")}
          >
            {history ? "Copy Text" : "Copy Bid"}
          </Button>
          {!history && (
            <Button disabled={!a} onClick={() => doAction("complete")}>
              Complete
            </Button>
          )}
          <Wiki item={a?.item} />
          {!history && (
            <select
              className="field-select"
              aria-label="Announcement channel"
              value={options.primary_bid_channel}
              onChange={(e) => config({ primary_bid_channel: e.target.value })}
            >
              {channels.map((c) => (
                <option key={c} value={c}>
                  /{c}
                </option>
              ))}
            </select>
          )}
          {history && <Check name="hide_rots" label="Hide Rots" />}
        </>
      }
    >
      <Grid
        label={title}
        rows={rows}
        id={(r) => r.item.id}
        selected={a?.item.id}
        select={(r) => select(r.item.id)}
        edit={set}
        rowClass={
          history
            ? undefined
            : (r) => {
                const duration = Number(options.min_bid_time) + 1;
                const remaining = duration - (now - Date.parse(r.start)) / 1000;
                return remaining < duration / 3
                  ? "ending"
                  : remaining < (duration * 2) / 3
                    ? "warning-time"
                    : "safe-time";
              }
        }
        empty={
          history
            ? "Completed auctions will appear here."
            : "Select a drop to start bidding or rolling."
        }
        columns={[
          ["Item", (r) => r.item.name],
          [
            "Restrictions",
            (r) => items[r.item.name]?.classes.join(", ") || "—",
          ],
          ["Droppable", (r) => droppable(items[r.item.name])],
          [
            "Rand/Min",
            (r) =>
              "Dkp" in r.kind
                ? "DKP ≥ " + r.kind.Dkp.minimum
                : "Roll " + r.kind.Random.target,
          ],
          ["Bid/Roll", value],
          [history ? "Winner" : "Leading", leader],

          history
            ? ["Completed", (r) => r.end!, (r) => stamp(r.end!)]
            : [
                "Time left",
                (r) => r.start,
                (r) => (
                  <span className={time(r) === "0:00" ? "expired" : ""}>
                    {time(r)}
                  </span>
                ),
              ],
        ]}
      />
      {edit && <Editor a={edit} close={() => set(undefined)} />}
    </Box>
  );
}
export function Bidding() {
  return (
    <Panes kind="bidding">
      <Pending />
      <Auctions />
      <Auctions history />
    </Panes>
  );
}
