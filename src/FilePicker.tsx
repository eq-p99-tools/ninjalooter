import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "./components";
import { Modal } from "./raid";

const titles = {
  directory: "Select Log Directory",
  load: "Open Statefile",
  save: "Save a Copy",
  excel: "Export to Excel",
  eqdkp: "Export to EQDKPlus",
  sound: "Choose Alert Sound",
};
export type PickKind = keyof typeof titles;
export function needsPicker(kind: string): kind is PickKind {
  return Object.hasOwn(titles, kind);
}
type Listing = {
  folder: string;
  up: string | null;
  home: string;
  separator: string;
  rows: [boolean, string][];
  suggestion: string;
};
export function FilePicker({
  kind,
  choose,
  close,
}: {
  kind: PickKind;
  choose: (path: string) => void;
  close: () => void;
}) {
  // Navigating to the same path again must retry a failed listing.
  const [target, navigate] = useState<{ folder: string }>();
  const go = (folder: string) => navigate({ folder });
  const [path, setPath] = useState("");
  const [listing, set] = useState<Listing>();
  const [name, select] = useState("");
  const [busy, working] = useState(true);
  const [failure, fail] = useState("");
  const save = ["save", "excel", "eqdkp"].includes(kind);
  useEffect(() => {
    let active = true;
    working(true);
    fail("");
    invoke<Listing>("browse_directory", {
      kind,
      folder: target?.folder ?? null,
    })
      .then((next) => {
        if (!active) return;
        set(next);
        setPath(next.folder);
        select((prev) => (save ? prev || next.suggestion : ""));
      })
      .catch((e) => {
        if (active) fail(String(e));
      })
      .finally(() => {
        if (active) working(false);
      });
    return () => {
      active = false;
    };
  }, [kind, target, save]);
  function join(file: string) {
    const { folder, separator } = listing!;
    return folder + (folder.endsWith(separator) ? "" : separator) + file;
  }
  function submit(filename: string) {
    if (!listing || busy) return;
    if (kind === "directory") {
      choose(path);
      return;
    }
    if (path !== listing.folder) {
      fail("Open the folder with Go before choosing a file.");
      return;
    }
    if (
      !filename ||
      /[\\/]/.test(filename) ||
      filename === "." ||
      filename === ".."
    ) {
      fail("Enter a file name in this folder.");
      return;
    }
    if (save) {
      const ext = kind === "save" ? ".json" : ".xlsx";
      if (!filename.toLowerCase().endsWith(ext)) filename += ext;
    }
    choose(join(filename));
  }
  return (
    <Modal title={titles[kind]} close={close}>
      <form
        className="line"
        onSubmit={(e) => {
          e.preventDefault();
          go(path);
        }}
      >
        <Button
          variant="secondary"
          disabled={!listing?.up || busy}
          onClick={() => go(listing!.up!)}
        >
          Up
        </Button>
        <Button
          variant="secondary"
          disabled={!listing || busy}
          onClick={() => go(listing!.home)}
        >
          App folder
        </Button>
        <input
          className="fill picker-input"
          aria-label="Folder path"
          value={path}
          onChange={(e) => setPath(e.target.value)}
        />
        <Button type="submit" disabled={!path || busy}>
          Go
        </Button>
      </form>
      <div className="file-list">
        {busy ? (
          <p>Loading…</p>
        ) : (
          listing?.rows.map(([file, item]) => (
            <button
              key={item}
              className={file && name === item ? "selected" : ""}
              onClick={() => (file ? select(item) : go(join(item)))}
              onDoubleClick={() => {
                if (file) submit(item);
              }}
            >
              {file ? "" : "▸ "}
              {item}
            </button>
          ))
        )}
        {!busy && listing?.rows.length === 0 && (
          <p>No matching files or folders.</p>
        )}
      </div>
      {failure && (
        <p role="alert" className="error-banner">
          {failure}
        </p>
      )}
      <form
        className="line end"
        onSubmit={(e) => {
          e.preventDefault();
          submit(name);
        }}
      >
        {kind !== "directory" && (
          <input
            className="fill picker-input"
            aria-label="File name"
            readOnly={!save}
            value={name}
            onChange={(e) => select(e.target.value)}
          />
        )}
        <Button variant="secondary" onClick={close}>
          Cancel
        </Button>
        <Button
          disabled={
            !listing ||
            busy ||
            (kind === "directory" ? !path : !name || path !== listing.folder)
          }
          type="submit"
        >
          {kind === "directory" ? "Select folder" : save ? "Save" : "Open"}
        </Button>
      </form>
    </Modal>
  );
}
