import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { THEME_OPTIONS } from "./app/theme";
import { ThemeModeSchema } from "./ipc/schemas";
import { useRaid, yes } from "./raid";

type Action = {
  label: string;
  run?: () => void;
  icon?: string;
  shortcut?: string;
  disabled?: boolean;
  checked?: boolean;
  radio?: boolean;
  children?: Entry[];
  literal?: boolean;
};
type Entry = Action | null;
const roots = ["&File", "&Options", "&Bidding", "A&lerts"];
const text = (a: Action) => (a.literal ? a.label : a.label.replace("&", ""));
const mnemonic = (label: string) => label.match(/&(.)/)?.[1].toLowerCase();
const icons = import.meta.glob<string>(
  "../data/icons/{gear,excel,export,import,reload,clear,exit}.png",
  {
    eager: true,
    query: "?url",
    import: "default",
  },
);

export function MenuBar({
  file,
  modal,
}: {
  file: (kind: string) => void;
  modal: (kind: "Replay" | "Clear" | "Alliances") => void;
}) {
  const {
    data: { options, alliances },
    config,
    error,
  } = useRaid();
  const [root, open] = useState(-1);
  const [child, expand] = useState(-1);
  const bar = useRef<HTMLElement>(null);
  const labels = useRef<Array<HTMLButtonElement | null>>([]);
  const focusFirst = useRef(false);
  const hoverOpened = useRef(false);
  const excel = yes(options.allow_excel_export);
  const toggle = (label: string, key: string): Action => ({
    label,
    checked: yes(options[key]),
    run: () => config({ [key]: String(!yes(options[key])) }),
  });
  const channels = (key: string, names: string[]) => {
    const selected = (options[key] ?? "")
      .toLowerCase()
      .split(",")
      .map((c) => c.trim());
    return names.map((label) => ({
      label,
      checked: selected.includes(label),
      run: () =>
        config({
          [key]: names
            .filter((n) => selected.includes(n) !== (n === label))
            .join(","),
        }),
    }));
  };
  const common = ["say", "ooc", "auc", "shout", "gu"];
  const theme = ThemeModeSchema.catch("system").parse(options["theme.mode"]);
  const menus: Entry[][] = [
    [
      {
        label: "&Configure Log Directory",
        icon: "gear",
        run: () => file("directory"),
      },
      null,
      {
        label: "Export to &Excel",
        icon: "excel",
        shortcut: "Ctrl+E",
        disabled: !excel,
        run: () => file("excel"),
      },
      {
        label: "Export to EQDKPlus",
        icon: "export",
        shortcut: "Ctrl+P",
        run: () => file("eqdkp"),
      },
      null,
      {
        label: "&Load State",
        icon: "import",
        shortcut: "Ctrl+L",
        run: () => file("load"),
      },
      {
        label: "Replay &Attendance Log",
        icon: "reload",
        run: () => modal("Replay"),
      },
      { label: "&Clear Data", icon: "clear", run: () => modal("Clear") },
      null,
      {
        label: "&Quit",
        icon: "exit",
        shortcut: "Ctrl+W",
        run: () => file("quit"),
      },
    ],
    [
      toggle("&Always On Top", "always_on_top"),
      toggle("Auto-Switch &Characters", "auto_swap_logfile"),
      toggle("Confirm Exit", "confirm_exit"),
      {
        label: "&Theme",
        children: THEME_OPTIONS.map(({ label, value }) => ({
          label,
          literal: true,
          radio: true,
          checked: theme === value,
          run: () => config({ "theme.mode": value }),
        })),
      },
      toggle("Use &Native File Dialogs", "theme.native_file_dialogs"),
      toggle("Export in &Eastern Time", "export_time_in_eastern"),
    ],
    [
      {
        label: "&Show Ignored Items...",
        run: () =>
          void invoke("open_detail", { kind: "ignored", id: "" }).catch(error),
      },
      null,
      {
        label: "&Alliance",
        children: [
          ...alliances.map(({ name }) => ({
            label: name,
            literal: true,
            radio: true,
            checked: options.default_alliance === name,
            run: () => config({ default_alliance: name }),
          })),
          null,
          { label: "Edit Alliances...", run: () => modal("Alliances") },
        ],
      },
      { label: "&Drop Channels", children: channels("drop_channels", common) },
      {
        label: "&Bid Channels",
        children: channels("bid_channels", [...common, "tell"]),
      },
      toggle("Restrict Bids to Alliance", "restrict_bids"),
      toggle("Restrict &Export to Alliance", "restrict_export"),
      toggle("&Ignore Droppable Items", "nodrop_only"),
      toggle("Tick Before Loot (Quake Mode)", "tick_before_loot"),
      toggle("Use &Cached Player Data", "remember_player_data"),
    ],
    [
      toggle("&Audio Alerts", "alerts.audio_enabled"),
      toggle("&Text Alerts", "alerts.text_enabled"),
    ],
  ];
  function close() {
    hoverOpened.current = false;
    focusFirst.current = false;
    open(-1);
    expand(-1);
  }
  function show(i: number, focus = false) {
    hoverOpened.current = false;
    focusFirst.current = focus;
    expand(-1);
    open(i);
  }
  useEffect(() => {
    function key(e: globalThis.KeyboardEvent) {
      if (document.querySelector("dialog[open]")) return;
      const letter = e.key.toLowerCase();
      if (e.altKey && !e.ctrlKey && !e.metaKey) {
        const i = roots.findIndex((s) => mnemonic(s) === letter);
        if (i >= 0) {
          e.preventDefault();
          labels.current[i]?.focus();
          show(i, true);
        }
      }
      if (e.ctrlKey || e.metaKey) close();
    }
    function outside(e: PointerEvent) {
      if (!bar.current?.contains(e.target as Node)) close();
    }
    window.addEventListener("keydown", key);
    window.addEventListener("pointerdown", outside);
    window.addEventListener("blur", close);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("blur", close);
    };
  }, []);
  useEffect(() => {
    if (focusFirst.current && root >= 0) {
      focusFirst.current = false;
      bar.current
        ?.querySelector<HTMLButtonElement>(
          child >= 0 ? ".submenu button:enabled" : ".dropdown button:enabled",
        )
        ?.focus();
    }
  }, [root, child]);
  function keys(e: KeyboardEvent<HTMLElement>) {
    if (e.altKey || e.ctrlKey || e.metaKey) return;
    const key = e.key;
    const target = e.target as HTMLButtonElement;
    const menu = target.closest('[role="menu"]');
    const nested = menu?.classList.contains("submenu");
    const index = labels.current.indexOf(target);
    const items = Array.from(
      menu?.querySelectorAll<HTMLButtonElement>(
        ":scope > div > button:enabled",
      ) ?? [],
    );
    if (key === "Tab") {
      close();
      return;
    }
    if (key === "Escape" || (nested && key === "ArrowLeft")) {
      if (nested) {
        expand(-1);
        menu?.previousElementSibling instanceof HTMLButtonElement &&
          menu.previousElementSibling.focus();
      } else {
        close();
        labels.current[root]?.focus();
      }
    } else if (
      key === "ArrowRight" &&
      menu &&
      target.hasAttribute("aria-haspopup")
    ) {
      focusFirst.current = child !== Number(target.dataset.index);
      if (child === Number(target.dataset.index))
        target.nextElementSibling?.querySelector("button")?.focus();
      else expand(Number(target.dataset.index));
    } else if (key === "ArrowLeft" || key === "ArrowRight") {
      const next =
        ((index >= 0 ? index : root) +
          (key === "ArrowLeft" ? -1 : 1) +
          roots.length) %
        roots.length;
      labels.current[next]?.focus();
      if (root >= 0) show(next, true);
    } else if (["ArrowUp", "ArrowDown", "Home", "End"].includes(key)) {
      if (!menu) {
        if (index < 0) return;
        if (root !== index) show(index, true);
        else
          bar.current
            ?.querySelector<HTMLButtonElement>(".dropdown button:enabled")
            ?.focus();
      } else {
        if (!nested) expand(-1);
        const n = items.length;
        const next =
          key === "Home"
            ? 0
            : key === "End"
              ? n - 1
              : (items.indexOf(target) + (key === "ArrowUp" ? -1 : 1) + n) % n;
        items[next]?.focus();
      }
    } else if (root >= 0 && key.length === 1 && key !== " ") {
      const matches = items.filter((b) => b.dataset.key === key.toLowerCase());
      if (matches.length > 1) {
        // File has two &C entries. Cycle instead of immediately invoking one.
        matches[(matches.indexOf(target) + 1) % matches.length].focus();
        e.preventDefault();
        return;
      }
      const hit =
        matches[0] ??
        items.find((b) =>
          b
            .getAttribute("aria-label")
            ?.toLowerCase()
            .startsWith(key.toLowerCase()),
        );
      if (!hit) return;
      hit.click();
    } else return;
    e.preventDefault();
  }
  function popup(entries: Entry[], title: string, nested = false) {
    return (
      <div
        className={nested ? "dropdown submenu" : "dropdown"}
        role="menu"
        aria-label={title}
      >
        {entries.map((a, i) => {
          if (!a) return <hr role="separator" key={i} />;
          const submenu = a.children && child === i;
          return (
            <div
              key={i}
              className="menu-row"
              onMouseEnter={() => {
                if (!nested) expand(a.children ? i : -1);
              }}
            >
              <button
                role={
                  a.radio
                    ? "menuitemradio"
                    : a.checked === undefined
                      ? "menuitem"
                      : "menuitemcheckbox"
                }
                disabled={a.disabled}
                data-key={a.literal ? undefined : mnemonic(a.label)}
                data-index={i}
                aria-label={text(a)}
                aria-checked={a.checked}
                tabIndex={-1}
                aria-haspopup={a.children ? "menu" : undefined}
                aria-expanded={a.children ? !!submenu : undefined}
                onClick={() => {
                  if (a.children) {
                    if (submenu)
                      bar.current
                        ?.querySelector<HTMLButtonElement>(
                          ".submenu button:enabled",
                        )
                        ?.focus();
                    else {
                      focusFirst.current = true;
                      expand(i);
                    }
                  } else {
                    close();
                    labels.current[root]?.focus();
                    a.run?.();
                  }
                }}
              >
                <span
                  aria-hidden="true"
                  className={
                    a.checked !== undefined && !a.radio ? "menu-check" : ""
                  }
                >
                  {a.icon ? (
                    <img
                      width="16"
                      height="16"
                      src={icons["../data/icons/" + a.icon + ".png"]}
                      alt=""
                    />
                  ) : a.checked ? (
                    a.radio ? (
                      "●"
                    ) : (
                      "✓"
                    )
                  ) : (
                    ""
                  )}
                </span>
                <span>{caption(a.label, a.literal)}</span>
                <span aria-hidden="true">{a.children ? "▸" : a.shortcut}</span>
              </button>
              {submenu && popup(a.children!, text(a), true)}
            </div>
          );
        })}
      </div>
    );
  }
  return (
    <header
      className="menubar"
      role="menubar"
      aria-label="Main"
      ref={bar}
      onKeyDown={keys}
      onBlur={(e) => {
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget))
          close();
      }}
    >
      {roots.map((label, i) => (
        <div
          key={label}
          className="menu-root"
          onMouseEnter={() => {
            if (root >= 0 && root !== i) {
              labels.current[i]?.focus();
              show(i);
              hoverOpened.current = true;
            }
          }}
        >
          <button
            ref={(el) => {
              labels.current[i] = el;
            }}
            role="menuitem"
            aria-label={label.replace("&", "")}
            aria-haspopup="menu"
            aria-expanded={root === i}
            onClick={(e) => {
              if (root !== i) show(i, e.detail === 0);
              else if (hoverOpened.current) hoverOpened.current = false;
              else close();
            }}
          >
            {caption(label)}
          </button>
          {root === i && popup(menus[i], label.replace("&", ""))}
        </div>
      ))}
    </header>
  );
}
function caption(label: string, literal = false) {
  const i = label.indexOf("&");
  if (i === -1 || literal) return label;
  return (
    <>
      {label.slice(0, i)}
      <u>{label[i + 1]}</u>
      {label.slice(i + 2)}
    </>
  );
}
