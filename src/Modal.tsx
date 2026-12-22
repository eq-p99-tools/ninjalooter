import { useId, useLayoutEffect, useRef, type ReactNode } from "react";
import { Button } from "./components";

export function Modal({
  title,
  close,
  children,
  busy = false,
  messageId,
}: {
  title: string;
  close: () => void;
  children: ReactNode;
  busy?: boolean;
  messageId?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const d = ref.current!;
    d.showModal();
    // Set focus before paint so Enter activates the default button. Leave
    // keyboard handling to the browser once the user moves focus.
    d.querySelector<HTMLElement>("[data-initial-focus]")?.focus();
    return () => d.close();
  }, []);
  return (
    <dialog
      className={messageId ? "raid-dialog message-box" : "raid-dialog"}
      aria-describedby={messageId}
      ref={ref}
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) close();
      }}
    >
      <div className="line dialog-title">
        <h2>{title}</h2>
        <span className="fill" />
        <Button
          variant="secondary"
          disabled={busy}
          aria-label="Close"
          onClick={close}
        >
          ×
        </Button>
      </div>
      {children}
    </dialog>
  );
}
type Icon = "question" | "info" | "warning" | "error";

function MessageIcon({ kind }: { kind: Icon }) {
  return (
    <svg
      aria-hidden="true"
      className={`message-icon ${kind}`}
      width="32"
      height="32"
      viewBox="0 0 32 32"
    >
      {kind === "warning" ? (
        <>
          <path
            fill="var(--warning)"
            d="M14.1 3.9a2.2 2.2 0 0 1 3.8 0l13 22A2.1 2.1 0 0 1 29 29H3a2.1 2.1 0 0 1-1.9-3.1z"
          />
          <path
            d="M16 11v8m0 4.8v.1"
            stroke="#241a08"
            strokeWidth="3"
            strokeLinecap="round"
          />
        </>
      ) : (
        <>
          <circle cx="16" cy="16" r="15" fill="currentColor" />
          <path
            d={
              {
                question: "M11.5 11a4.6 4.4 0 1 1 7 3.8Q16 16.2 16 18.5m0 5v.1",
                info: "M16 8.5v.1m0 5V24",
                error: "M10.5 10.5l11 11m0-11-11 11",
              }[kind]
            }
            fill="none"
            stroke="white"
            strokeWidth="2.7"
            strokeLinecap="round"
          />
        </>
      )}
    </svg>
  );
}

// Keep the default action, button order and dismissal behavior together for
// message boxes. Editors use Modal directly and choose their initial field.
export function MessageBox({
  title,
  children,
  close,
  accept,
  action = "OK",
  icon = accept ? "question" : "info",
  busy = false,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
  accept?: () => void;
  action?: string;
  icon?: Icon;
  busy?: boolean;
}) {
  const id = useId();
  return (
    <Modal key={title} title={title} close={close} busy={busy} messageId={id}>
      <div className="message-body">
        <MessageIcon kind={icon} />
        <div id={id} className="message-text">
          {children}
        </div>
      </div>
      <div className="message-actions">
        <Button data-initial-focus busy={busy} onClick={accept ?? close}>
          {action}
        </Button>
        {accept && (
          <Button variant="secondary" disabled={busy} onClick={close}>
            Cancel
          </Button>
        )}
      </div>
    </Modal>
  );
}

export function Confirm({
  title,
  children,
  close,
  accept,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
  accept: () => void;
}) {
  return (
    <MessageBox
      title={title}
      action={title}
      icon="warning"
      close={close}
      accept={() => {
        close();
        accept();
      }}
    >
      {children}
    </MessageBox>
  );
}
