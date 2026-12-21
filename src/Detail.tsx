import { AppProviders } from "./app/AppProviders";
import { createPortal } from "react-dom";
import { ThemeModeSchema } from "./ipc/schemas";
import { RaidContext } from "./raid";
import { useController } from "./useController";
import { Pending } from "./Bidding";
import { AttendanceDetail } from "./Attendance";
import { BidDetail } from "./BidDetail";
import "./styles/detail.css";

export function detailTarget(label: string) {
  const match = /^detail-(bid|attendance|ignored)-((?:[0-9a-f]{2})*)$/.exec(
    label,
  );
  if (!match) return null;
  const bytes = Uint8Array.from(match[2].match(/../g) ?? [], (pair) =>
    parseInt(pair, 16),
  );
  return { kind: match[1], id: new TextDecoder().decode(bytes) };
}

export function Detail({ kind, id }: { kind: string; id: string }) {
  const { controller, failure, fail, alert } = useController();
  if (!controller) return <p>{failure || "Loading…"}</p>;
  const { options, raid } = controller.data;
  const dialog = document.querySelector("dialog[open]");
  const problem = failure && (
    <div role="alert" className="error-banner line">
      <span className="fill">{failure}</span>
      <button onClick={() => fail("")}>Dismiss</button>
    </div>
  );
  const auction =
    kind === "bid" &&
    (raid.active.find((a) => a.item.id === id) ??
      raid.history.find((a) => a.item.id === id));
  return (
    <AppProviders
      theme={ThemeModeSchema.catch("system").parse(options["theme.mode"])}
    >
      <RaidContext.Provider value={controller}>
        <main className="detail-window">
          {problem && (dialog ? createPortal(problem, dialog) : problem)}
          {alert && <div role="status">{alert}</div>}
          {kind === "attendance" ? (
            <AttendanceDetail id={id} />
          ) : kind === "ignored" ? (
            <Pending ignored />
          ) : auction ? (
            <BidDetail auction={auction} />
          ) : (
            <p>This auction is no longer available.</p>
          )}
        </main>
      </RaidContext.Provider>
    </AppProviders>
  );
}
