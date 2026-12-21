import { useState } from "react";
import { Button } from "./components";
import { ColumnGrip, Modal, useRaid, type Auction, type Entry } from "./raid";

type Edit = { row: Entry; field: 0 | 1; value: string };

export function BidDetail({ auction }: { auction: Auction }) {
  const { act, error } = useRaid();
  const { entries, kind } = auction;
  const random = "Random" in kind;
  const amount = random ? "Roll" : "Bid";
  const fields: (0 | 1)[] = random ? [0, 1] : [1, 0];
  const labels = ["Player", amount];
  const key = (row: Entry) => (random ? row[0].toLowerCase() : row[1]);
  const [selected, select] = useState<string | number>();
  const [edit, setEdit] = useState<Edit>();
  const [adding, add] = useState(false);
  const [busy, setBusy] = useState(false);
  const [width, resize] = useState(100);
  const current = entries.find((row) => key(row) === selected);
  const rows = [...entries].sort((a, b) => b[1] - a[1]);
  const min = random ? 0 : 1;
  const max = random ? Math.min(kind.Random.target, 10000) : 100000;

  async function save(next: Entry[], selection?: Entry) {
    if (busy) return;
    setBusy(true);
    try {
      if (
        await act("entries", {
          id: auction.item.id,
          previous: entries,
          entries: next,
        })
      ) {
        select(selection && key(selection));
        return true;
      }
      return false;
    } finally {
      setBusy(false);
    }
  }

  function commit() {
    if (!edit) return;
    setEdit(undefined);
    const { field, value, row } = edit;
    const original = entries.find((r) => key(r) === key(row));
    // Incoming bids can reorder the display during an edit.
    if (!original || original[0] !== row[0] || original[1] !== row[1]) {
      error("This entry changed. Review the current bids and try again.");
      return;
    }
    const text = value.trim();
    if (!text || text === String(row[field])) return;
    const replacement: Entry =
      field === 0 ? [text, row[1]] : [row[0], Number(text)];
    if (
      !Number.isInteger(replacement[1]) ||
      replacement[1] < min ||
      replacement[1] > max
    ) {
      error("Enter a whole number from " + min + " to " + max + ".");
      return;
    }
    void save(
      entries.map((r) => (r === original ? replacement : r)),
      replacement,
    );
  }

  return (
    <>
      <div className="line button-row bid-actions">
        <Button variant="secondary" disabled={busy} onClick={() => add(true)}>
          Add
        </Button>
        <Button
          variant="secondary"
          disabled={busy}
          onClick={() => current && save(entries.filter((r) => r !== current))}
        >
          Remove
        </Button>
      </div>
      <div className="data-table-wrap raid-grid bid-detail">
        <table className="data-table" aria-label="Bid Detail">
          <thead>
            <tr className="column-header-row">
              <th aria-label="Row" style={{ width: 24 }} />
              <th style={{ width }}>
                {labels[fields[0]]}
                <ColumnGrip remaining={1} resize={resize} />
              </th>
              <th>{labels[fields[1]]}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row, i) => (
              <tr
                key={key(row)}
                className={key(row) === selected ? "selected" : ""}
                aria-selected={key(row) === selected}
                onClick={() => select(key(row))}
              >
                <th scope="row">{i + 1}</th>
                {fields.map((field) => {
                  const editing =
                    edit && key(edit.row) === key(row) && edit.field === field;
                  const begin = () => {
                    if (!busy && !editing) {
                      select(key(row));
                      setEdit({ row, field, value: String(row[field]) });
                    }
                  };
                  return (
                    <td
                      key={field}
                      tabIndex={0}
                      onDoubleClick={begin}
                      onKeyDown={(e) => {
                        if (
                          e.target === e.currentTarget &&
                          (e.key === "Enter" || e.key === "F2")
                        )
                          begin();
                        if (
                          e.target === e.currentTarget &&
                          ["ArrowUp", "ArrowDown"].includes(e.key)
                        ) {
                          e.preventDefault();
                          const next = e.key === "ArrowUp" ? i - 1 : i + 1;
                          if (rows[next]) {
                            select(key(rows[next]));
                            e.currentTarget
                              .closest("tbody")!
                              .rows[next].cells[
                                fields.indexOf(field) + 1
                              ].focus();
                          }
                        }
                      }}
                    >
                      {editing ? (
                        <input
                          autoFocus
                          aria-label={labels[field]}
                          value={edit.value}
                          onFocus={(e) => e.target.select()}
                          onChange={(e) =>
                            setEdit({ ...edit, value: e.target.value })
                          }
                          onBlur={commit}
                          onKeyDown={(e) => {
                            if (e.key === "Escape") setEdit(undefined);
                            if (e.key === "Enter") e.currentTarget.blur();
                          }}
                        />
                      ) : (
                        row[field]
                      )}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {adding && (
        <Modal title={"Add " + amount} busy={busy} close={() => add(false)}>
          <form
            className="fields"
            onSubmit={async (e) => {
              e.preventDefault();
              const form = new FormData(e.currentTarget);
              const player = String(form.get("player")).trim();
              if (!player) return;
              const row: Entry = [player, Number(form.get("number"))];
              if (await save([...entries, row], row)) add(false);
            }}
          >
            <label>
              Player:{" "}
              <input
                name="player"
                required
                data-initial-focus
                disabled={busy}
              />
            </label>
            <label>
              {amount}:{" "}
              <input
                name="number"
                disabled={busy}
                type="number"
                min={min}
                max={max}
                defaultValue={min}
                required
              />
            </label>
            <div className="line end">
              <Button type="submit" disabled={busy}>
                OK
              </Button>
              <Button
                variant="secondary"
                disabled={busy}
                onClick={() => add(false)}
              >
                Cancel
              </Button>
            </div>
          </form>
        </Modal>
      )}
    </>
  );
}
