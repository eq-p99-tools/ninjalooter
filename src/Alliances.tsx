import { useState, useEffect, useRef } from "react";
import { Button } from "./components";
import { MessageBox, Modal, useRaid, type Alliance } from "./raid";
import "./styles/alliances.css";

function encode(rows: Alliance[]) {
  return rows.map((r) => r.name + ":" + r.guilds.join(",") + ";").join("");
}

function hint({ name, guilds }: Alliance, shipped: Alliance[]) {
  const original = shipped.find((r) => r.name === name);
  if (!original) {
    const home =
      guilds.length === 1 && shipped.find((r) => r.guilds.includes(guilds[0]));
    return home
      ? guilds[0] + " is inside " + home.name + " in this version."
      : name + " is not in this version.";
  }
  if (guilds.join(",") === original.guilds.join(","))
    return "Same guilds as this version.";
  const missing = original.guilds.filter((g) => !guilds.includes(g));
  const added = guilds.filter((g) => !original.guilds.includes(g));
  if (missing.length === 1 && !added.length)
    return missing[0] + " is inside " + name + " in this version.";
  if (added.length === 1 && !missing.length)
    return added[0] + " is not in " + name + " in this version.";
  return "Guilds differ from this version.";
}

export function Alliances({ close }: { close: () => void }) {
  const {
    data: { alliances, shipped },
    config,
  } = useRaid();
  const [rows, edit] = useState(alliances);
  const [index, select] = useState(0);
  const current = rows[index];
  const [reference, compare] = useState(
    shipped.find((r) => r.name === current.name) ?? shipped[0],
  );
  const [guild, choose] = useState("");
  const [tag, typeTag] = useState("");
  const [prompt, ask] = useState<
    "Add alliance" | "Rename alliance" | "Reset alliances"
  >();
  const [input, typeName] = useState("");
  const nameField = useRef<HTMLInputElement>(null);
  const [warning, warn] = useState("");
  const [message, report] = useState("");
  const [busy, working] = useState(false);
  const defaults = encode(rows) === encode(shipped);
  useEffect(() => {
    // showModal() focuses the close button before this effect runs.
    nameField.current?.focus();
    nameField.current?.select();
  }, [prompt]);

  function show(next: Alliance[], i: number, selected = "") {
    edit(next);
    select(i);
    choose(selected);
    compare(shipped.find((r) => r.name === next[i].name) ?? reference);
    report("");
  }
  function move(delta: number) {
    const next = rows.slice();
    next.splice(index, 1);
    next.splice(index + delta, 0, current);
    show(next, index + delta);
  }
  function rename() {
    typeName(current.name);
    ask("Rename alliance");
  }
  function submitName() {
    const name = input.trim();
    const adding = prompt === "Add alliance";
    if (!name) return warn("The alliance name cannot be empty.");
    if (/[:;,]/.test(name))
      return warn("Alliance names cannot include colon, semicolon, or comma.");
    if (rows.some((r, i) => r.name === name && (adding || i !== index)))
      return warn(name + " is already an alliance.");
    if (adding) show([...rows, { name, guilds: [] }], rows.length);
    else
      show(
        rows.map((r, i) => (i === index ? { ...r, name } : r)),
        index,
      );
    dismiss();
  }
  function dismiss() {
    ask(undefined);
    warn("");
  }
  function addGuild() {
    const value = tag.trim();
    if (!value) return;
    if (/[:;,]/.test(value))
      return report("Guild tags cannot include colon, semicolon, or comma.");
    const previous = rows.find(
      (r, i) => i !== index && r.guilds.includes(value),
    );
    const next = rows.map((row, i) => {
      if (i === index && !row.guilds.includes(value))
        return { ...row, guilds: [...row.guilds, value] };
      if (row === previous)
        return { ...row, guilds: row.guilds.filter((g) => g !== value) };
      return row;
    });
    show(next, index, value);
    typeTag("");
    if (previous) report("Moved " + value + " out of " + previous.name + ".");
  }
  async function save(reset = false) {
    working(true);
    const ok = await config({
      alliances: reset || defaults ? "" : encode(rows),
      extra_alliances: "",
    });
    working(false);
    if (!ok) return;
    if (reset) show(shipped, 0);
    else close();
  }

  return (
    <Modal title="Edit Alliances" close={close} busy={busy}>
      <fieldset className="alliance-editor" disabled={busy}>
        <p>
          {defaults ? "Using the version defaults." : "Custom alliances."} A
          guild counts in one alliance.
        </p>
        <div className="alliance-columns">
          <section>
            <strong>Yours</strong>
            <div className="alliance-controls">
              <select
                size={7}
                aria-label="Yours"
                value={current.name}
                onChange={(e) => show(rows, e.currentTarget.selectedIndex)}
                onDoubleClick={rename}
                onKeyDown={(e) => {
                  if (e.key === "F2" || e.key === "Enter") rename();
                }}
              >
                {rows.map((r) => (
                  <option value={r.name} key={r.name}>
                    {r.name}
                  </option>
                ))}
              </select>
              <div>
                <Button
                  variant="secondary"
                  onClick={() => {
                    typeName("");
                    ask("Add alliance");
                  }}
                >
                  Add
                </Button>
                <Button
                  variant="secondary"
                  disabled={rows.length <= 1}
                  onClick={() =>
                    show(
                      rows.filter((_, i) => i !== index),
                      0,
                    )
                  }
                >
                  Remove
                </Button>
                <Button
                  variant="secondary"
                  disabled={index === 0}
                  onClick={() => move(-1)}
                >
                  Up
                </Button>
                <Button
                  variant="secondary"
                  disabled={index === rows.length - 1}
                  onClick={() => move(1)}
                >
                  Down
                </Button>
              </div>
            </div>
            <strong>Guilds in {current.name}</strong>
            <select
              size={7}
              aria-label="Your guilds"
              value={guild}
              onChange={(e) => choose(e.target.value)}
            >
              <option hidden value="" />
              {current.guilds.map((g) => (
                <option value={g} key={g}>
                  {g}
                </option>
              ))}
            </select>
            <form
              className="line"
              onSubmit={(e) => {
                e.preventDefault();
                addGuild();
              }}
            >
              <input
                aria-label="Guild tag"
                placeholder="Guild tag"
                value={tag}
                onChange={(e) => typeTag(e.target.value)}
              />
              <Button variant="secondary" type="submit">
                Add guild
              </Button>
              <Button
                variant="secondary"
                disabled={!guild}
                onClick={() =>
                  show(
                    rows.map((r, i) =>
                      i === index
                        ? { ...r, guilds: r.guilds.filter((g) => g !== guild) }
                        : r,
                    ),
                    index,
                  )
                }
              >
                Remove guild
              </Button>
            </form>
          </section>
          <section>
            <strong>Shipped with this version</strong>
            <select
              size={7}
              aria-label="Shipped with this version"
              value={reference?.name}
              onChange={(e) => compare(shipped[e.currentTarget.selectedIndex])}
            >
              {shipped.map((r) => (
                <option value={r.name} key={r.name}>
                  {r.name}
                </option>
              ))}
            </select>
            <strong>
              {reference ? "Guilds in " + reference.name : "Guilds"}
            </strong>
            <select size={7} aria-label="Shipped guilds">
              {reference?.guilds.map((g) => (
                <option key={g}>{g}</option>
              ))}
            </select>
            <p>{hint(current, shipped)}</p>
          </section>
        </div>
        <p role="status">{message}</p>
        <div className="line end">
          <Button onClick={() => save()}>Save</Button>
          <Button
            variant="secondary"
            disabled={!shipped.length}
            onClick={() => ask("Reset alliances")}
          >
            Reset to defaults
          </Button>
          <Button variant="secondary" onClick={close}>
            Cancel
          </Button>
        </div>
      </fieldset>
      {prompt === "Reset alliances" ? (
        <MessageBox
          title={prompt}
          icon="warning"
          close={dismiss}
          accept={() => {
            dismiss();
            void save(true);
          }}
        >
          <p>Replace your alliances with the ones shipped in this version?</p>
          <p>This clears the custom alliance settings.</p>
        </MessageBox>
      ) : (
        prompt && (
          <Modal title={prompt} close={dismiss}>
            <form
              onSubmit={(e) => {
                e.preventDefault();
                submitName();
              }}
            >
              <label className="line">
                Alliance name:
                <input
                  ref={nameField}
                  className="fill"
                  value={input}
                  onChange={(e) => typeName(e.target.value)}
                />
              </label>
              {warning && (
                <p role="alert" className="error-banner">
                  {warning}
                </p>
              )}
              <div className="line end">
                <Button type="submit">OK</Button>
                <Button variant="secondary" onClick={dismiss}>
                  Cancel
                </Button>
              </div>
            </form>
          </Modal>
        )
      )}
    </Modal>
  );
}
