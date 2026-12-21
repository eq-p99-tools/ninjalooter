import {
  Activity,
  useEffect,
  useLayoutEffect,
  useState,
  useCallback,
  useRef,
} from "react";
import { createPortal } from "react-dom";
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useController } from "./useController";
import "./styles/releases.css";
import { AppProviders } from "./app/AppProviders";
import { ThemeModeSchema } from "./ipc/schemas";
import { Button } from "./components";
import { LogsPanel } from "./features/logs";
import { MenuBar } from "./MenuBar";
import { Bidding } from "./Bidding";
import { Attendance } from "./Attendance";
import { Population, Overview, Timers } from "./Rosters";
import { Alliances } from "./Alliances";
import { Settings } from "./Settings";
import { Replay } from "./Replay";
import {
  Modal,
  RaidContext,
  countLabel,
  tabId,
  tabs,
  useRaid,
  yes,
} from "./raid";

type News = {
  notes: { tag: string; body: string }[];
  update: { tag: string } | null;
};
type Dialog =
  | "Tools"
  | "Alliances"
  | "Settings"
  | "Replay"
  | "Clear"
  | "Install"
  | "Installed";
export function App() {
  const {
    controller,
    failure,
    fail,
    alert,
    refresh,
    error,
    notice,
    view,
    data,
  } = useController();
  const [dialog, open] = useState<Dialog>();
  const [previewTheme, preview] = useState<string>();
  const [exportResult, reportExport] = useState<{
    title: string;
    message: string;
  }>();
  const [monitor, warning] = useState("");
  const [news, publish] = useState<News>();
  const [offline, status] = useState("");
  const [checking, check] = useState(false);
  const checkId = useRef(0);
  const [updateFeedback, reportUpdate] = useState<{
    title: string;
    message: string;
  }>();
  const [installing, busy] = useState(false);
  const [result, done] = useState("");
  const updates = useCallback(
    async (explicit = false) => {
      const id = ++checkId.current;
      if (explicit) view({ tab: 6 });
      status("");
      reportUpdate(undefined);
      check(true);
      try {
        const next = await invoke<News>("history");
        if (checkId.current !== id) return;
        publish(next);
        if (explicit) {
          if (next.update)
            notice("Update available · NinjaLooter " + next.update.tag);
          else if (next.notes.length)
            reportUpdate({
              title: "No Update Available",
              message:
                "No compatible update is available for this installation.",
            });
          else
            reportUpdate({
              title: "Update Check",
              message: "Could not retrieve release information.",
            });
        }
      } catch (e) {
        if (checkId.current !== id) return;
        status("Release notes unavailable. " + String(e));
        if (explicit)
          reportUpdate({
            title: "Update Error",
            message: "Failed to check for updates. " + String(e),
          });
      } finally {
        if (checkId.current === id) check(false);
      }
    },
    [view, notice],
  );
  useEffect(() => {
    void updates();
    const listeners = [
      listen<string>("alert", (e) => notice(e.payload)),
      listen<string>("monitor-failure", (e) => warning(e.payload)),
      listen("check-update", () => void updates(true)),
    ];
    return () => {
      listeners.forEach((p) => void p.then((off) => off()));
    };
  }, [notice, updates]);
  const file = useCallback(
    async (kind: string) => {
      const exporting = kind === "excel" || kind === "eqdkp";
      try {
        if (kind === "quit") {
          await invoke("exit_app");
          return;
        }
        const path = await invoke<string | null>("file_action", { kind });
        if (!path) return;
        if (kind === "directory")
          await invoke("configure", { changes: { logdir: path } });
        await refresh();
        if (exporting)
          reportExport({
            title: "Export Complete",
            message: "Successfully exported data to:\n" + path,
          });
        else notice(path);
      } catch (e) {
        if (exporting)
          reportExport({
            title: "Failed to Export",
            message:
              "Check that the file is not already open in Excel.\n" + String(e),
          });
        else error(e);
      }
    },
    [error, notice, refresh],
  );
  // Keep shortcuts in sync with visible actions, including after a settings change.
  useLayoutEffect(() => {
    function shortcut(e: KeyboardEvent) {
      if (
        dialog ||
        document.querySelector("dialog[open]") ||
        e.altKey ||
        !(e.ctrlKey || e.metaKey)
      )
        return;
      if (e.key === "Tab") {
        const order = Object.keys(tabs).map(Number);
        const i = order.indexOf(tabId(data?.view.tab));
        e.preventDefault();
        view({
          tab: order[(i + (e.shiftKey ? -1 : 1) + order.length) % order.length],
        });
        return;
      }
      if (e.shiftKey) return;
      const kind: Record<string, string> = {
        p: "eqdkp",
        l: "load",
        s: "save",
        w: "quit",
      };
      if (yes(data?.options.allow_excel_export ?? "")) kind.e = "excel";
      const key = e.key.toLowerCase();
      if (Object.hasOwn(kind, key)) {
        e.preventDefault();
        void file(kind[key]);
      }
    }
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [dialog, data?.options.allow_excel_export, data?.view.tab, file, view]);
  if (!data || !controller)
    return <p className="empty-line">{failure || "Loading raid…"}</p>;
  const { options, log, version, raid } = data;
  const tab = tabId(data.view.tab);
  const close = () => {
    preview(undefined);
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
        return null;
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
  return (
    <AppProviders
      theme={ThemeModeSchema.catch("system").parse(
        previewTheme ?? options["theme.mode"],
      )}
    >
      <RaidContext.Provider value={controller}>
        <div className="app-shell">
          <MenuBar file={(kind) => void file(kind)} modal={modal} />
          <nav
            className="nav-tabs"
            aria-label="Raid tools"
            onKeyDown={(e) => {
              if (e.altKey || e.ctrlKey || e.metaKey) return;
              const buttons = Array.from(
                e.currentTarget.querySelectorAll("button"),
              );
              const index = buttons.indexOf(e.target as HTMLButtonElement);
              const target: Record<string, number> = {
                ArrowLeft: index - 1,
                ArrowRight: index + 1,
                Home: 0,
                End: buttons.length - 1,
              };
              if (index < 0 || !Object.hasOwn(target, e.key)) return;
              e.preventDefault();
              const next =
                buttons[(target[e.key] + buttons.length) % buttons.length];
              next.focus();
              next.click();
            }}
          >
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
          <main className="app-main">
            {panel()}
            {/* Preserve Qt's log filters between visits without polling off-tab. */}
            <Activity mode={tab === 7 ? "visible" : "hidden"}>
              <LogsPanel />
            </Activity>
          </main>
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
              <Button variant="secondary" onClick={() => modal("Tools")}>
                Tools…
              </Button>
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
              onClick={() => notice("")}
            >
              {alert}
            </button>
          )}
          {updateFeedback && !dialog && !exportResult && (
            <Modal
              title={updateFeedback.title}
              close={() => reportUpdate(undefined)}
            >
              <p>Version {version}</p>
              <p>{updateFeedback.message}</p>
              <div className="line end">
                <Button onClick={() => reportUpdate(undefined)}>OK</Button>
              </div>
            </Modal>
          )}
          {exportResult && !dialog && (
            <Modal
              title={exportResult.title}
              close={() => reportExport(undefined)}
            >
              <p style={{ whiteSpace: "pre-line" }}>{exportResult.message}</p>
              <div className="line end">
                <Button onClick={() => reportExport(undefined)}>OK</Button>
              </div>
            </Modal>
          )}
          {dialog === "Alliances" ? (
            <Alliances close={close} />
          ) : dialog === "Tools" ? (
            <Modal title="Tools" close={close}>
              <div className="tool-actions">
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
            <Modal title="Confirm Clear" close={close}>
              <p>Are you sure you want to clear all data?</p>
              <p>
                Cached players and kill timers will be kept.{" "}
                {yes(options.backup_on_clear)
                  ? "A backup will be saved first."
                  : "Automatic backup is disabled."}
              </p>
              <div className="line end">
                <Button
                  variant="danger"
                  onClick={() => {
                    close();
                    void file("clear");
                  }}
                >
                  OK
                </Button>
                <Button variant="secondary" onClick={close}>
                  Cancel
                </Button>
              </div>
            </Modal>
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
            dialog && (
              <Settings key={dialog} close={close} previewTheme={preview} />
            )
          )}
          <ExitDialog />
        </div>
      </RaidContext.Provider>
    </AppProviders>
  );
}

// Keep this independent of the active editor. Canceling the OS close must
// restore the dialog underneath, including any unsaved edits or theme preview.
function ExitDialog() {
  const [prompt, setPrompt] = useState<string | null>();
  useEffect(() => {
    const channel = new Channel<string | null>(setPrompt);
    void invoke("register_exit_dialog", { channel }).catch((err) =>
      console.warn("Using native exit dialogs", err),
    );
  }, []);
  if (prompt === undefined) return null;
  const answer = (confirmed: boolean) => {
    setPrompt(undefined);
    void invoke("answer_exit", { confirmed }).catch((error) =>
      setPrompt(String(error)),
    );
  };
  const confirm = prompt === null;
  const close = () => (confirm ? answer(false) : setPrompt(undefined));
  const title = confirm ? "Confirm Exit" : "Could not save raid";
  return (
    <Modal key={title} title={title} close={close}>
      <p className="prompt-message">
        {prompt ?? "Do you really want to close this application?"}
      </p>
      <div className="line end">
        <Button
          data-initial-focus={confirm ? undefined : true}
          onClick={confirm ? () => answer(true) : close}
        >
          OK
        </Button>
        {confirm && (
          <Button data-initial-focus variant="secondary" onClick={close}>
            Cancel
          </Button>
        )}
      </div>
    </Modal>
  );
}

function ReleaseNotes({ body }: { body: string }) {
  const { error } = useRaid();
  // Render the subset used in GitHub release notes as text nodes, including any embedded HTML.
  const inline = (line: string) =>
    line
      .split(
        /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\(https:\/\/github\.com\/eq-p99-tools\/ninjalooter\/[^\s)]+\))/gi,
      )
      .map((s, i) =>
        i % 2 === 0 ? (
          s
        ) : s.startsWith("`") ? (
          <code key={i}>{s.slice(1, -1)}</code>
        ) : s.startsWith("[") ? (
          <button
            key={i}
            type="button"
            className="release-link"
            title={s.slice(s.indexOf("](") + 2, -1)}
            onClick={() =>
              void invoke("open_release_link", {
                url: s.slice(s.indexOf("](") + 2, -1),
              }).catch(error)
            }
          >
            {s.slice(1, s.indexOf("]("))}
          </button>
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
