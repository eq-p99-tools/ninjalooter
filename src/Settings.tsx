import { FilePicker } from "./FilePicker";
import { Fragment, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { THEME_OPTIONS } from "./app/theme";
import { Button } from "./components";
import { bidChannels, dropChannels, Modal, useRaid, yes } from "./raid";

import {
  list,
  settingsGroups,
  settingsPages,
  validateSetting,
  type Setting,
} from "./settingsSchema";

export function Settings({
  close,
  previewTheme,
}: {
  close: () => void;
  previewTheme: (theme: string) => void;
}) {
  const [page, select] = useState(settingsPages[0]);
  const [invalid, setInvalid] = useState<{ key: string; message: string }>();
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (invalid) input.current?.focus();
  }, [invalid, page]);
  const { data, config, error, notice } = useRaid();
  const [sound, pick] = useState<string>();
  const [initial] = useState(data.options);
  const [opts, set] = useState(initial);
  const [busy, working] = useState(false);

  function put(key: string, value: string) {
    if (invalid?.key === key) setInvalid(undefined);
    set((prev) => ({ ...prev, [key]: value }));
  }

  function renderField(field: Setting) {
    const { key, label, kind } = field;
    const value = opts[key] ?? "";
    const help = {
      title: field.description,
      "aria-description": field.description,
    };
    if (kind === "checkbox") {
      return (
        <label key={key}>
          <input
            {...help}
            type="checkbox"
            checked={yes(value)}
            onChange={(e) => put(key, String(e.target.checked))}
          />
          {label}
        </label>
      );
    }
    if (kind === "theme" || kind === "channel") {
      const choices =
        kind === "theme"
          ? THEME_OPTIONS
          : bidChannels.map((c) => ({ value: c, label: "/" + c }));
      return (
        <label key={key}>
          {label}
          <select
            {...help}
            className="field-select"
            value={value}
            onChange={(e) => {
              put(key, e.target.value);
              if (kind === "theme") previewTheme(e.target.value);
            }}
          >
            {choices.map((choice) => (
              <option key={choice.value} value={choice.value}>
                {choice.label}
              </option>
            ))}
          </select>
        </label>
      );
    }
    if (kind === "channels") {
      const names = field.choices === "drop" ? dropChannels : bidChannels;
      const checked = list(value.toLowerCase());
      return (
        <div className="line" key={key}>
          <strong>{label}</strong>
          {names.map((c) => (
            <label key={c}>
              <input
                {...help}
                type="checkbox"
                checked={checked.includes(c)}
                onChange={(e) =>
                  put(
                    key,
                    (e.target.checked
                      ? [...checked, c]
                      : checked.filter((v) => v !== c)
                    ).join(","),
                  )
                }
              />
              /{c}
            </label>
          ))}
        </div>
      );
    }
    const message = invalid?.key === key ? invalid.message : undefined;
    const editor = (
      <label className={kind === "sound" ? "fill" : undefined}>
        {label}
        <input
          {...help}
          value={value}
          onChange={(e) => put(key, e.target.value)}
          inputMode={kind === "integer" ? "numeric" : undefined}
          ref={message ? input : undefined}
          aria-invalid={message ? true : undefined}
          aria-describedby={message ? "setting-error" : undefined}
        />
      </label>
    );
    if (kind === "sound") {
      return (
        <div key={key} className="line">
          {editor}
          <Button
            variant="secondary"
            onClick={() =>
              !yes(data.options["theme.native_file_dialogs"] ?? "true")
                ? pick(key)
                : invoke<string | null>("file_action", { kind: "sound" })
                    .then((path) => path && put(key, path))
                    .catch(error)
            }
          >
            Browse
          </Button>
        </div>
      );
    }
    return (
      <Fragment key={key}>
        {editor}
        {message && (
          <p id="setting-error" role="alert">
            {message}
          </p>
        )}
      </Fragment>
    );
  }

  async function save() {
    if (busy) return;
    const changes = Object.fromEntries(
      Object.entries(opts).filter(([k, v]) => v !== initial[k]),
    );
    // A previous page may contain the first invalid edit.
    for (const section of settingsPages) {
      for (const field of section.blocks.flatMap((block) => block.fields)) {
        if (!Object.hasOwn(changes, field.key)) continue;
        const message = validateSetting(field, changes[field.key]);
        if (message) {
          select(section);
          setInvalid({ key: field.key, message });
          return;
        }
      }
    }
    working(true);
    const ok = await config(changes);
    working(false);
    if (ok) {
      notice("Settings saved");
      close();
    }
  }
  return (
    <Modal title="Settings" close={close} busy={busy}>
      <form
        className="settings-form"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <nav className="settings-nav" aria-label="Settings sections">
          {settingsGroups.map(({ label, pages }) => (
            <div key={label}>
              <strong>{label}</strong>
              {pages.map((p) => (
                <button
                  key={p.label}
                  type="button"
                  disabled={busy}
                  aria-current={page === p ? "page" : undefined}
                  onClick={() => select(p)}
                >
                  {p.label}
                </button>
              ))}
            </div>
          ))}
        </nav>
        <fieldset
          className="fields settings-page"
          key={page.label}
          disabled={busy}
          style={{ minWidth: 0, margin: 0 }}
        >
          {page.blocks.map(
            ({ heading, intro, example, fields, description, note }) => (
              <Fragment key={fields[0].key}>
                {heading && <strong>{heading}</strong>}
                {intro && <p>{intro}</p>}
                {example && <code>{example}</code>}
                {fields.every((f) => f.kind === "checkbox") ? (
                  <div className="flags">{fields.map(renderField)}</div>
                ) : (
                  fields.map(renderField)
                )}
                {description && <p className="muted">{description}</p>}
                {note && <p>{note}</p>}
              </Fragment>
            ),
          )}
        </fieldset>
        <div className="line end">
          <Button variant="secondary" disabled={busy} onClick={close}>
            Cancel
          </Button>
          <Button busy={busy} type="submit">
            {busy ? "Saving…" : "Save"}
          </Button>
        </div>
      </form>
      {sound && (
        <FilePicker
          kind="sound"
          close={() => pick(undefined)}
          choose={(path) => {
            put(sound, path);
            pick(undefined);
          }}
        />
      )}
    </Modal>
  );
}
