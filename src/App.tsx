import { useEffect, useRef, useState, useCallback } from "react";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AppProviders } from "./app/AppProviders";
import { ThemeModeSchema } from "./ipc/schemas";
import { Button } from "./components";
import { LogsPanel } from "./features/logs";
import { MenuBar } from "./MenuBar";
import { FilePicker, type PickKind, needsPicker } from "./FilePicker";
import { Bidding, Pending } from "./Bidding";
import { Attendance } from "./Attendance";
import { Population, Overview, Timers } from "./Rosters";
import { Settings, type Page } from "./Settings";
import { Replay } from "./Replay";
import {
  Confirm,
  Modal,
  RaidContext,
  countLabel,
  tabId,
  tabs,
  yes,
  type Snapshot,
  type Controller,
  type View,
  type Options,
} from "./raid";

type News = {
  notes: { tag: string; body: string }[];
  update: { tag: string } | null;
};
type Dialog =
  Page | "Ignored" | "Settings" | "Replay" | "Clear" | "Install" | "Installed";
export function App() {
  const [data, set] = useState<Snapshot>();
  const revision = useRef<number | null>(null);
  const [dialog, open] = useState<Dialog>();
  const [picker, pick] = useState<PickKind>();
  const nativeDialogs = data?.options["theme.native_file_dialogs"] ?? "true";
  const [failure, fail] = useState("");
  const [alert, notify] = useState("");
  const [monitor, warning] = useState("");
  const [news, publish] = useState<News>();
  const [offline, status] = useState("");
  const [checking, check] = useState(false);
  const [installing, busy] = useState(false);
  const [result, done] = useState("");
  const timer = useRef<number>(0);
  const error = useCallback((e: unknown) => fail(String(e)), []);
  const notice = useCallback((s: string) => {
    notify(s);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => notify(""), 6000);
  }, []);
  const refresh = useCallback(async () => {
    try {
      const next = await invoke<Snapshot | null>("snapshot", {
        since: revision.current,
      });
      if (next && next.revision > (revision.current ?? 0)) {
        revision.current = next.revision;
        set(next);
      }
    } catch (e) {
      error(e);
    }
  }, [error]);
  const view = useCallback(
    (changes: View) => {
      set((prev) =>
        prev ? { ...prev, view: { ...prev.view, ...changes } } : prev,
      );
      void invoke("view", { changes }).catch(error);
    },
    [error],
  );
  const updates = useCallback(
    async (explicit = false) => {
      if (explicit) view({ tab: 6 });
      status("");
      check(true);
      try {
        publish(await invoke<News>("history"));
      } catch (e) {
        status("Release notes unavailable. " + String(e));
      } finally {
        check(false);
      }
    },
    [view],
  );
  useEffect(() => {
    void refresh();
    void updates();
    const interval = setInterval(refresh, 500);
    const listeners = [
      listen<string>("alert", (e) => notice(e.payload)),
      listen<string>("monitor-failure", (e) => warning(e.payload)),
      listen("check-update", () => void updates(true)),
    ];
    return () => {
      clearInterval(interval);
      clearTimeout(timer.current);
      listeners.forEach((p) => void p.then((off) => off()));
    };
  }, [notice, updates, refresh]);
  const file = useCallback(
    async (kind: string, pathOverride?: string) => {
      if (!pathOverride && !yes(nativeDialogs) && needsPicker(kind)) {
        pick(kind);
        return;
      }
      pick(undefined);
      try {
        if (kind === "quit") {
          await invoke("exit_app");
          return;
        }
        const path = await invoke<string | null>("file_action", {
          kind,
          path: pathOverride,
        });
        if (!path) return;
        if (kind === "directory")
          await invoke("configure", { changes: { logdir: path } });
        await refresh();
        notice(path === "Done" ? "Done" : path);
      } catch (e) {
        error(e);
      }
    },
    [error, notice, refresh, nativeDialogs],
  );
  useEffect(() => {
    function shortcut(e: KeyboardEvent) {
      if (
        dialog ||
        picker ||
        document.querySelector("dialog[open]") ||
        !(e.ctrlKey || e.metaKey)
      )
        return;
      const kind: Record<string, string> = {
        p: "eqdkp",
        l: "load",
        s: "save",
        w: "quit",
      };
      if (yes(data?.options.allow_excel_export ?? "")) kind.e = "excel";
      if (kind[e.key]) {
        e.preventDefault();
        void file(kind[e.key]);
      }
    }
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [dialog, picker, data?.options.allow_excel_export, file]);
  if (!data) return <p className="empty-line">{failure || "Loading raid…"}</p>;
  const { options, log, version, raid } = data;
  const tab = tabId(data.view.tab);
  async function config(changes: Options) {
    try {
      await invoke("configure", { changes });
      return true;
    } catch (e) {
      error(e);
      return false;
    } finally {
      await refresh();
    }
  }
  const controller: Controller = {
    data,
    view,
    config,
    notice,
    error,
    act: async (type, args) => {
      try {
        const text = await invoke<string | null>("act", {
          action: { type, ...args },
        });
        if (text) notice("Copied · " + text);
        return true;
      } catch (e) {
        error(e);
        return false;
      } finally {
        await refresh();
      }
    },
  };
  const close = () => {
    fail("");
    open(undefined);
  };
  const modal = (name: Dialog) => {
    fail("");
    open(name);
  };
  const update = news?.update;
  async function install() {
    if (!update) return;
    busy(true);
    try {
      done(await invoke<string>("install", { tag: update.tag }));
      open("Installed");
      publish((n) => n && { ...n, update: null });
    } catch (e) {
      error(e);
    } finally {
      busy(false);
    }
  }
  const panel = () => {
    switch (tab) {
      case 1:
        return <Attendance />;
      case 2:
        return <Population />;
      case 3:
        return <Timers />;
      case 5:
        return <Overview />;
      case 6:
        return (
          <section className="panel">
            <div className="line">
              <strong>NinjaLooter {version}</strong>
              <span className="fill" />
              {update && (
                <Button onClick={() => modal("Install")}>
                  Install {update.tag}
                </Button>
              )}
              <Button
                variant="secondary"
                busy={checking}
                onClick={() => updates(true)}
              >
                {checking ? "Checking…" : "Check for updates"}
              </Button>
            </div>
            {offline && <p className="error-banner">{offline}</p>}
            <div className="changelog-view">
              <h2>Did you know?</h2>
              <ul>
                <li>
                  Starting or completing an auction copies the announcement to
                  the clipboard.
                </li>
                <li>
                  Double-click an auction to edit bids or rolls. Double-click a
                  tick to edit its roster.
                </li>
                <li>
                  Drag the divider between tables to resize them. Double-click
                  the divider to reset the layout.
                </li>
              </ul>
              {news?.notes.map((n) => (
                <article key={n.tag}>
                  <h1>{n.tag}</h1>
                  <ReleaseNotes body={n.body} />
                </article>
              ))}
              {!checking && !news?.notes.length && (
                <p>No release notes available.</p>
              )}
            </div>
          </section>
        );
      case 7:
        return <LogsPanel />;
      default:
        return <Bidding />;
    }
  };
  const problem = failure && (
    <div role="alert" className="error-banner line">
      <span className="fill">{failure}</span>
      <Button variant="secondary" onClick={() => fail("")}>
        Dismiss
      </Button>
    </div>
  );
  const activeDialog = document.querySelector("dialog[open]");
  const pages: Page[] = [
    "Options",
    "Bidding",
    "Alliances",
    "Item rules",
    "Messages",
    "Alerts",
  ];
  return (
    <AppProviders
      theme={ThemeModeSchema.catch("system").parse(options["theme.mode"])}
    >
      <RaidContext.Provider value={controller}>
        <div className="app-shell">
          <MenuBar file={(kind) => void file(kind)} modal={modal} />
          <nav className="nav-tabs" aria-label="Raid tools">
            {Object.entries(tabs).map(([id, label]) => (
              <button
                key={id}
                aria-current={+id === tab ? "page" : undefined}
                className={+id === tab ? "active" : ""}
                onClick={() => view({ tab: +id })}
              >
                {label}
              </button>
            ))}
          </nav>
          {(data.error || monitor) && (
            <div className="error-banner" role="alert">
              {data.error || monitor}
            </div>
          )}
          {problem &&
            (activeDialog ? createPortal(problem, activeDialog) : problem)}
          <main className="app-main">{panel()}</main>
          <footer className="app-footer">
            <div className="line">
              <span
                className={
                  "dot " +
                  (log && !data.monitor_error && !data.error ? "live" : "")
                }
              />
              <span title={log?.path ?? options.logdir} className="ellip">
                {data.monitor_error ||
                  (!log
                    ? "Starting log monitor…"
                    : log.character + " · " + log.server)}
              </span>
              {raid.zone && <span>{raid.zone}</span>}
              <span className="fill" />
              {data.monitor_error && (
                <Button variant="secondary" onClick={() => file("directory")}>
                  Choose log directory
                </Button>
              )}
              <span>
                {countLabel(
                  raid.ticks.filter((t) => t.raidtick).length,
                  "raid tick",
                )}
              </span>
              <Button variant="secondary" onClick={() => modal("Settings")}>
                Settings…
              </Button>
              {update ? (
                <Button onClick={() => view({ tab: 6 })}>
                  {update.tag} available
                </Button>
              ) : (
                <span className="muted">v{version}</span>
              )}
            </div>
          </footer>
          {alert && (
            <button
              role="status"
              className="toast"
              title={alert}
              onClick={() => notify("")}
            >
              {alert}
            </button>
          )}
          {picker && (
            <FilePicker
              kind={picker}
              close={() => pick(undefined)}
              choose={(path) => void file(picker, path)}
            />
          )}
          {dialog === "Ignored" ? (
            <Modal
              title="Ignored Auctions (Double Click to Restore)"
              close={close}
            >
              <Pending ignored />
            </Modal>
          ) : dialog === "Settings" ? (
            <Modal title="Settings" close={close}>
              <div className="settings-hub">
                {pages.map((page) => (
                  <Button
                    key={page}
                    variant="secondary"
                    onClick={() => modal(page)}
                  >
                    {page === "Bidding" ? "Bid settings" : page}
                  </Button>
                ))}
                <Button
                  variant="secondary"
                  onClick={() => {
                    close();
                    void file("save");
                  }}
                >
                  Save a copy… (Ctrl+S)
                </Button>
                <Button
                  variant="secondary"
                  onClick={() => {
                    close();
                    void file("sheet");
                  }}
                >
                  Refresh item rules
                </Button>
                <Button
                  variant="secondary"
                  onClick={() => {
                    close();
                    void updates(true);
                  }}
                >
                  Check for updates
                </Button>
                <Button
                  variant="secondary"
                  onClick={() => {
                    close();
                    void invoke("hide_to_tray").catch(error);
                  }}
                >
                  Hide to tray
                </Button>
              </div>
            </Modal>
          ) : dialog === "Clear" ? (
            <Confirm
              title="Clear raid"
              close={close}
              accept={() => file("clear")}
            >
              Clear all raid data?{" "}
              {yes(options.backup_on_clear)
                ? "A backup will be saved first."
                : "Automatic backup is disabled."}
            </Confirm>
          ) : dialog === "Replay" ? (
            <Replay close={close} />
          ) : dialog === "Install" ? (
            <Modal title="Install update" close={close} busy={installing}>
              <p>
                Download and verify NinjaLooter {update?.tag}? The raid will be
                saved before installation.
              </p>
              <Button busy={installing} onClick={install}>
                {installing ? "Verifying…" : "Install"}
              </Button>
            </Modal>
          ) : dialog === "Installed" ? (
            <Modal title="Update ready" close={close}>
              <p>{result}</p>
              <Button onClick={() => file("quit")}>Quit</Button>
            </Modal>
          ) : (
            dialog && <Settings page={dialog} close={close} />
          )}
        </div>
      </RaidContext.Provider>
    </AppProviders>
  );
}

function ReleaseNotes({ body }: { body: string }) {
  // Render the subset used in GitHub release notes as text nodes, including any embedded HTML.
  const inline = (line: string) =>
    line
      .split(/(\*\*[^*]+\*\*|`[^`]+`)/g)
      .map((s, i) =>
        i % 2 === 0 ? (
          s
        ) : s.startsWith("`") ? (
          <code key={i}>{s.slice(1, -1)}</code>
        ) : (
          <strong key={i}>{s.slice(2, -2)}</strong>
        ),
      );
  const lines = body.split(/\r?\n/);
  const blocks = [];
  for (let i = 0; i < lines.length;) {
    const line = lines[i++].trim();
    if (!line) continue;
    if (/^#{1,6}\s/.test(line))
      blocks.push(<h2 key={i}>{inline(line.replace(/^#+\s+/, ""))}</h2>);
    else if (/^[*-]\s/.test(line)) {
      const items = [line];
      while (i < lines.length && /^[*-]\s/.test(lines[i]))
        items.push(lines[i++]);
      blocks.push(
        <ul key={i}>
          {items.map((s, j) => (
            <li key={j}>{inline(s.slice(2))}</li>
          ))}
        </ul>,
      );
    } else blocks.push(<p key={i}>{inline(line)}</p>);
  }
  return blocks;
}
