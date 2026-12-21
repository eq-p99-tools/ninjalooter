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
  const { notice } = useRaid();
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
  const busy = progress != null;
  const time = (v: string) => (v.length === 16 ? v + ":00" : v || null);
  async function run(scan: boolean) {
    fail("");
    update(0);
    try {
      const value = await invoke<Preview>("import_log", {
        request: {
          path,
          start: time(start),
          end: time(end),
          mode: scan ? "scan" : mode,
          source: scan ? null : preview?.source,
        },
      });
      if (scan) {
        show(value);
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
        close();
      }
    } catch (e) {
      fail(String(e));
    } finally {
      update(null);
    }
  }
  return (
    <Modal title="Replay attendance log" close={close} busy={busy}>
      <fieldset className="fields" disabled={busy}>
        <label>
          EQ log
          <select
            className="field-select"
            value={path}
            onChange={(e) => {
              choose(e.target.value);
              from("");
              to("");
              show(undefined);
            }}
          >
            {logs.map((f) => (
              <option key={f.path} value={f.path}>
                {f.character} · {f.server} ·{" "}
                {new Date(f.modified).toLocaleString()}
              </option>
            ))}
          </select>
        </label>
        <small>{path || "Choose an EQ log directory under File first."}</small>
        <label>
          From
          <input
            type="datetime-local"
            step="1"
            value={start}
            onChange={(e) => {
              from(e.target.value);
              show(undefined);
            }}
          />
        </label>
        <label>
          Through
          <input
            type="datetime-local"
            step="1"
            value={end}
            onChange={(e) => {
              to(e.target.value);
              show(undefined);
            }}
          />
        </label>
        <div className="line">
          <Button
            variant="secondary"
            disabled={!path}
            onClick={() => run(true)}
          >
            Scan log
          </Button>
          <span>Inclusive local times. Leave blank for the whole file.</span>
        </div>
        {preview && (
          <p>
            {preview.lines} lines · {preview.scan.total_whos} snapshots ·{" "}
            {preview.scan.raidtick_whos} raid ticks ·{" "}
            {preview.scan.creditt_count} Creditt · {preview.scan.gratss_count}{" "}
            Gratss
          </p>
        )}
        <label>
          Import
          <select
            className="field-select"
            value={mode}
            onChange={(e) => select(e.target.value)}
          >
            <option value="attendance">Attendance and messages</option>
            <option value="full">Full raid including auctions and kills</option>
          </select>
        </label>
        <p>
          Import appends to this raid after saving a backup. Overlapping time
          ranges can duplicate records.
        </p>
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
          <Button disabled={!preview?.lines} onClick={() => run(false)}>
            Import
          </Button>
        )}
      </div>
    </Modal>
  );
}
