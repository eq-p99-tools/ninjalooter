import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "./components";
import {
  Box,
  bidChannels,
  Panes,
  Check,
  Grid,
  useRaid,
  yes,
  type Auction,
  type Drop,
  type Column,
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
  return left < 60
    ? `${left}s`
    : `${Math.floor(left / 60)}m${String(left % 60).padStart(2, "0")}s`;
}
function Wiki({ item }: { item?: Drop }) {
  const { error } = useRaid();
  return (
    <Button
      variant="secondary"
      disabled={!item}
      onClick={() => invoke("wiki", { item: item?.name }).catch(error)}
    >
      Wiki?
    </Button>
  );
}
function reportTime(time: string) {
  const date = new Date(time);
  return (
    date.toDateString().slice(0, 10) +
    " " +
    time.slice(11, 19) +
    " " +
    time.slice(0, 4)
  );
}
function droppable(meta?: { nodrop: boolean | null }) {
  return meta?.nodrop == null ? "" : meta.nodrop ? "NO" : "Yes";
}
export function Pending({ ignored = false }: { ignored?: boolean }) {
  const {
    data: { items, options, raid },
    act,
  } = useRaid();
  const [id, select] = useState("");
  const rows = [...(ignored ? raid.ignored : raid.pending)].sort((a, b) =>
    a.time.localeCompare(b.time),
  );
  const d = rows.find((r) => r.id === id);
  const minimum = (r: Drop) =>
    r.minimum ?? items[r.name]?.min_dkp ?? Number(options["min_dkp.default"]);
  const rule = (r: Drop) =>
    ({ [-1]: "Roll", [-2]: "Bank", [-3]: "Unknown" })[minimum(r)] ?? minimum(r);
  const columns: Column<Drop>[] = [
    ["Report Time", (r) => r.time, (r) => reportTime(r.time)],
    ["Reporter", (r) => r.reporter],
    ["Item", (r) => r.name],
  ];
  if (!ignored) columns.push(["Min. DKP", rule]);
  columns.push(
    ["Restrictions", (r) => items[r.name]?.classes?.join(", ") || ""],
    ["Droppable", (r) => droppable(items[r.name])],
  );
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
            : Number(options["min_dkp.default"]),
        );
  const start = (random: boolean) => {
    if (d)
      void act("start", {
        id: d.id,
        random,
        minimum: amount === "" ? null : Number(amount),
      });
  };
  const grid = (
    <Grid
      label={ignored ? "Ignored drops" : "Drops"}
      keepPosition
      tooltip={
        ignored
          ? "Double click to restore"
          : "Double click an item to ignore it"
      }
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
      columns={columns}
    />
  );
  if (ignored) return grid;
  return (
    <Box
      title="Pending Drops"
      tools={
        <>
          <Button
            disabled={!d}
            variant="secondary"
            onClick={() => d && act("ignore", { id: d.id })}
          >
            Ignore
          </Button>
          <Button disabled={!d} onClick={() => start(false)}>
            DKP Bid
          </Button>
          <Button disabled={!d} onClick={() => start(true)}>
            Roll
          </Button>
          <Wiki item={d} />
          <label>
            Min. DKP{" "}
            <input
              key={d?.id}
              type="number"
              min={0}
              max={10000}
              disabled={!d}
              value={amount}
              onChange={(e) => d && set({ id: d.id, amount: e.target.value })}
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
        </>
      }
    >
      {grid}
    </Box>
  );
}
function Auctions({ history = false }: { history?: boolean }) {
  const {
    data: { raid, options, items },
    act,
    config,
    error,
  } = useRaid();
  const [id, select] = useState("");
  const openDetail = (row: Auction) => {
    void invoke("open_detail", { kind: "bid", id: row.item.id }).catch(error);
  };
  const [mins, minutes] = useState(1);
  const [now, tick] = useState(Date.now);
  useEffect(() => {
    if (history) return;
    const timer = setInterval(() => tick(Date.now()), 500);
    return () => clearInterval(timer);
  }, [history]);
  const rows = history
    ? raid.history
        .filter((a) => !yes(options.hide_rots) || a.entries.length > 0)
        .sort((a, b) => (a.end ?? "").localeCompare(b.end ?? ""))
    : [...raid.active].sort((a, b) => a.start.localeCompare(b.start));
  const a = rows.find((a) => a.item.id === id);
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
      title={`${history ? "Historical" : "Active"} Auctions (DKP: ${total})`}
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
              {bidChannels.map((c) => (
                <option key={c} value={c}>
                  {c}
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
        keepPosition={!history}
        tooltip="Double click an auction to view bid history"
        rows={rows}
        id={(r) => r.item.id}
        selected={a?.item.id}
        select={(r) => select(r.item.id)}
        edit={openDetail}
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
          ["Restrictions", (r) => items[r.item.name]?.classes?.join(", ") || ""],
          ["Droppable", (r) => droppable(items[r.item.name])],
          [
            "Rand/Min",
            (r) =>
              "Dkp" in r.kind ? r.kind.Dkp.minimum : r.kind.Random.target,
          ],
          ["Bid/Roll", value],
          [history ? "Winner" : "Leading", leader],

          history
            ? [
                "Completed",
                (r) => r.end!,
                (r) => r.end!.slice(0, 19).replace("T", " "),
              ]
            : [
                "Time Left",
                (r) => r.start,
                (r) => (
                  <span className={time(r) === "0s" ? "expired" : ""}>
                    {time(r)}
                  </span>
                ),
              ],
        ]}
      />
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
