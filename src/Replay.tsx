import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Button } from "./components";
import { Modal, useRaid, type LogFile } from "./raid";
type Preview = {
  source: { path: string; len: number; digest: number[] };
  first: string | null;
  last: string | null;
  lines: number;
  scan: {
    total_whos: number;
    raidtick_whos: number;
    creditt_count: number;
    gratss_count: number;
  };
};
export function Replay({ close }: { close: () => void }) {
  const { notice, view } = useRaid();
  type Bounds = [string, string];
  const [bounds, setBounds] = useState<Bounds>();
  const [loading, setLoading] = useState(false);
  const [logs, set] = useState<LogFile[]>([]);
  const [path, choose] = useState("");
  const [start, from] = useState("");
  const [end, to] = useState("");
  const [mode, select] = useState("attendance");
  const [preview, show] = useState<Preview>();
  const [progress, update] = useState<number | null>(null);
  const [error, fail] = useState("");
  useEffect(() => {
    invoke<LogFile[]>("files")
      .then((files) => {
        set(files);
        choose(files[0]?.path ?? "");
      })
      .catch((e) => fail(String(e)));
    const unsubscribe = listen<number>("progress", (e) =>
      update((n) => (n == null ? null : e.payload)),
    );
    return () => {
      void unsubscribe.then((off) => off());
    };
  }, []);
  useEffect(() => {
    if (!path) return;
    let current = true;
    setLoading(true);
    fail("");
    invoke<Bounds | null>("replay_bounds", { path })
      .then((value) => {
        if (!current || !value) return;
        setBounds(value);
        from(value[0]);
        to(value[1]);
      })
      .catch((e) => {
        if (current) fail(String(e));
      })
      .finally(() => {
        if (current) setLoading(false);
      });
    return () => {
      current = false;
    };
  }, [path]);
  function quick(hours: number) {
    if (!bounds) return;
    // EQ log times are civil. UTC arithmetic avoids daylight saving jumps.
    const wanted = new Date(Date.parse(bounds[1] + "Z") - hours * 3600000)
      .toISOString()
      .slice(0, 19);
    from(wanted > bounds[0] ? wanted : bounds[0]);
    to(bounds[1]);
    show(undefined);
  }
  const busy = progress != null;
  const time = (v: string) => (v.length === 16 ? v + ":00" : v.slice(0, 19));
  const reversed = !!(start && end && time(start) > time(end));
  async function run(scan: boolean) {
    fail("");
    update(0);
    if (scan) show(undefined);
    try {
      const value = await invoke<Preview>("import_log", {
        request: {
          path,
          start: time(start) || null,
          end: time(end) || null,
          mode: scan ? "scan" : mode,
          source: scan ? null : preview?.source,
        },
      });
      if (scan) {
        show(value);
        if (value.first && value.last) setBounds([value.first, value.last]);
        if (!start) from(value.first ?? "");
        if (!end) to(value.last ?? "");
      } else {
        notice(
          "Imported " +
            value.lines +
            " lines · " +
            value.scan.total_whos +
            " snapshots",
        );
        view({ tab: 1 });
        close();
      }
    } catch (e) {
      fail(String(e));
      show(undefined);
    } finally {
      update(null);
    }
  }
  return (
    <Modal title="Replay Attendance Log" close={close} busy={busy}>
      <fieldset className="fields replay-fields" disabled={busy}>
        <label>
          Character:
          <select
            className="field-select"
            value={path}
            onChange={(e) => {
              choose(e.target.value);
              setBounds(undefined);
              from("");
              to("");
              show(undefined);
            }}
          >
            {logs.map((f) => (
              <option key={f.path} value={f.path}>
                {f.character} ({f.server})
              </option>
            ))}
          </select>
        </label>
        <small title={path}>
          {path || "No log files found in log directory."}
        </small>
        <div>
          File range:{" "}
          {loading
            ? "Reading…"
            : bounds
              ? bounds.map((t) => t.slice(0, 16).replace("T", " ")).join(" — ")
              : "—"}
        </div>
        <label>
          Start:
          <input
            type="datetime-local"
            step="1"
            disabled={loading}
            value={start}
            onChange={(e) => {
              from(e.target.value);
              show(undefined);
            }}
          />
        </label>
        <label>
          End:
          <input
            type="datetime-local"
            step="1"
            disabled={loading}
            value={end}
            onChange={(e) => {
              to(e.target.value);
              show(undefined);
            }}
          />
        </label>
        <div className="line">
          Last:
          {(
            [
              ["1h", 1],
              ["6h", 6],
              ["24h", 24],
              ["1w", 168],
              ["1m", 720],
            ] as const
          ).map(([label, hours]) => (
            <Button
              key={label}
              disabled={!bounds || loading}
              variant="secondary"
              onClick={() => quick(hours)}
            >
              {label}
            </Button>
          ))}
        </div>
        <div className="line">
          <label>
            <input
              type="checkbox"
              checked={mode === "full"}
              onChange={(e) => {
                select(e.target.checked ? "full" : "attendance");
                show(undefined);
              }}
            />{" "}
            Include auctions (full replay)
          </label>
        </div>
        <div className="line">
          <Button
            variant="secondary"
            disabled={!path || loading || reversed}
            aria-label="Scan log"
            onClick={() => run(true)}
          >
            Scan
          </Button>
          {reversed && (
            <span role="alert">Start must be at or before end.</span>
          )}
          {preview && (
            <p className="fill">
              Found {preview.scan.total_whos} /who snapshot(s),{" "}
              {preview.scan.raidtick_whos} raid tick(s),{" "}
              {preview.scan.creditt_count} creditt(s),{" "}
              {preview.scan.gratss_count} gratss ({preview.lines} lines)
            </p>
          )}
        </div>
        {preview && (
          <p>
            Import appends to this raid after saving a backup. Overlapping time
            ranges can duplicate records.
          </p>
        )}
      </fieldset>
      {error && (
        <p className="error-banner" role="alert">
          {error}
        </p>
      )}
      <div className="line end">
        {busy ? (
          <>
            <progress value={progress} max={100} />
            {progress}%
            <Button
              variant="secondary"
              onClick={() =>
                invoke("cancel_import").catch((e) => fail(String(e)))
              }
            >
              Cancel import
            </Button>
          </>
        ) : (
          <>
            <Button
              disabled={
                !preview?.lines ||
                (mode === "attendance" &&
                  !preview.scan.total_whos &&
                  !preview.scan.creditt_count &&
                  !preview.scan.gratss_count)
              }
              onClick={() => run(false)}
            >
              Import
            </Button>
            <Button variant="secondary" onClick={close}>
              Cancel
            </Button>
          </>
        )}
      </div>
    </Modal>
  );
}
