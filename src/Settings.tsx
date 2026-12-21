import { FilePicker } from "./FilePicker";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { THEME_OPTIONS } from "./app/theme";
import { Button } from "./components";
import {
  bidChannels,
  dropChannels,
  Modal,
  useRaid,
  yes,
  type Options,
} from "./raid";

const flags: Record<string, string> = {
  "theme.native_file_dialogs": "Use native file dialogs",
  always_on_top: "Always on top",
  auto_swap_logfile: "Auto-switch characters",
  confirm_exit: "Confirm exit",
  backup_on_clear: "Back up on clear",
  export_time_in_eastern: "Export in Eastern time",
  allow_excel_export: "Enable legacy Excel export",
  restrict_bids: "Restrict bids to alliance",
  restrict_export: "Restrict export to alliance",
  nodrop_only: "Ignore droppable items",
  tick_before_loot: "Tick before loot (Quake mode)",
  remember_player_data: "Use cached player data",
  "alerts.audio_enabled": "Audio alerts",
  "alerts.text_enabled": "Text alerts",
};
const inputs: Record<string, string> = {
  kill_timer_ttl_days: "Keep kill timers for days (0 keeps all)",
  overview_class_order: "Class order",
  min_bid_time: "Bid time in seconds",
  drop_cooldown: "Drop cooldown in seconds",
  numbers: "Roll targets",
  "min_dkp.default": "Default minimum DKP",
  "min_dkp.sheet_url": "Public Google sheet URL or ID",
  "min_dkp.sheet_name_column": "Item column",
  "min_dkp.sheet_value_column": "Minimum column",
  "min_dkp.sheet_restrictions_column": "Class restrictions column",
  "min_dkp.sheet_droppable_column": "Droppable column",
  bid_message_new: "New auction",
  bid_message_reminder: "Reminder",
  roll_message: "Roll",
  grats_message_bid: "DKP award",
  grats_message_roll: "Roll award",
  "alerts.second_main_reminder_dkp": "Second main cap in DKP",
  "alerts.alt_reminder_dkp": "Alt cap in DKP",
  "alerts.max_raidtick_reminders": "Maximum tick reminders",
};
const sounds: Options = {
  "alerts.new_drop": "New drop",
  "alerts.auction_expiring": "Auction expiring",
  "alerts.new_raidtick": "New raid tick",
  "alerts.raidtick_reminder": "Raid tick reminder",
};
const groups = {
  "Menu settings": ["Options", "Bidding", "Alerts"],
  Advanced: [
    "Raid data",
    "Auction timing",
    "Item rules",
    "Messages",
    "Alert details",
  ],
} as const;
type Page = (typeof groups)[keyof typeof groups][number];
function list(value: string) {
  return value
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}
export function Settings({
  close,
  previewTheme,
}: {
  close: () => void;
  previewTheme: (theme: string) => void;
}) {
  const [page, select] = useState<Page>("Options");
  const { data, config, error, notice } = useRaid();
  const [sound, pick] = useState<string>();
  const [initial] = useState(data.options);
  const [opts, set] = useState(initial);
  const [busy, working] = useState(false);
  const put = (k: string, v: string) => set((prev) => ({ ...prev, [k]: v }));
  function flagsFor(...names: string[]) {
    return (
      <div className="flags">
        {names.map((k) => (
          <label key={k}>
            <input
              type="checkbox"
              checked={yes(opts[k])}
              onChange={(e) => put(k, String(e.target.checked))}
            />
            {flags[k]}
          </label>
        ))}
      </div>
    );
  }
  function fields(...names: string[]) {
    return names.map((k) => (
      <label key={k}>
        {inputs[k]}
        <input value={opts[k] ?? ""} onChange={(e) => put(k, e.target.value)} />
      </label>
    ));
  }

  function channel(k: string, title: string, names: string[]) {
    const checked = list((opts[k] ?? "").toLowerCase());
    return (
      <div className="line">
        <strong>{title}</strong>
        {names.map((c) => (
          <label key={c}>
            <input
              type="checkbox"
              checked={checked.includes(c)}
              onChange={(e) =>
                put(
                  k,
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
  async function save() {
    if (busy) return;
    const changes = Object.fromEntries(
      Object.entries(opts).filter(([k, v]) => v !== initial[k]),
    );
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
          {Object.entries(groups).map(([name, pages]) => (
            <div key={name}>
              <strong>{name}</strong>
              {pages.map((p) => (
                <button
                  key={p}
                  type="button"
                  disabled={busy}
                  aria-current={page === p ? "page" : undefined}
                  onClick={() => select(p)}
                >
                  {p}
                </button>
              ))}
            </div>
          ))}
        </nav>
        <fieldset
          className="fields settings-page"
          key={page}
          disabled={busy}
          style={{ minWidth: 0, margin: 0 }}
        >
          {page === "Options" && (
            <>
              <strong>Appearance</strong>
              <label>
                Theme
                <select
                  className="field-select"
                  value={opts["theme.mode"]}
                  onChange={(e) => {
                    put("theme.mode", e.target.value);
                    previewTheme(e.target.value);
                  }}
                >
                  {THEME_OPTIONS.map((t) => (
                    <option key={t.value} value={t.value}>
                      {t.label}
                    </option>
                  ))}
                </select>
              </label>
              <p className="muted">
                Preview a theme here. Save to keep it or Cancel to go back.
              </p>
              <strong>Options</strong>
              {flagsFor(
                "always_on_top",
                "auto_swap_logfile",
                "confirm_exit",
                "export_time_in_eastern",
                "theme.native_file_dialogs",
              )}
              <p className="muted">
                Native file dialogs use your operating system’s appearance. Turn
                this off to use NinjaLooter’s theme.
              </p>
            </>
          )}
          {page === "Raid data" && (
            <>
              <strong>Raid data</strong>
              {flagsFor("backup_on_clear", "allow_excel_export")}
              {fields("kill_timer_ttl_days", "overview_class_order")}
              <p className="muted">
                Separate class names with commas to set the order in Raid
                Overview. Changes are saved in ninjalooter.ini.
              </p>
            </>
          )}
          {page === "Bidding" && (
            <>
              <label>
                Announce in
                <select
                  className="field-select"
                  value={opts.primary_bid_channel}
                  onChange={(e) => put("primary_bid_channel", e.target.value)}
                >
                  {bidChannels.map((c) => (
                    <option key={c} value={c}>
                      /{c}
                    </option>
                  ))}
                </select>
              </label>
              {channel("drop_channels", "Drops", dropChannels)}
              {channel("bid_channels", "Bids", bidChannels)}
              {flagsFor(
                "restrict_bids",
                "restrict_export",
                "nodrop_only",
                "tick_before_loot",
                "remember_player_data",
              )}
              <p className="muted">
                Edit guilds and roll order under Bidding → Alliance → Edit
                Alliances.
              </p>
            </>
          )}
          {page === "Auction timing" && (
            <>
              <strong>Auctions and rolls</strong>
              {fields("min_bid_time", "drop_cooldown", "numbers")}
              <p className="muted">Separate roll targets with commas.</p>
            </>
          )}
          {page === "Messages" && (
            <>
              <p>Available fields</p>
              <code>
                {
                  "{item} {classes} {player} {min} {target} {roll} {number} {channel} {time_remaining}"
                }
              </code>
              {fields(
                "bid_message_new",
                "bid_message_reminder",
                "roll_message",
                "grats_message_bid",
                "grats_message_roll",
              )}
            </>
          )}
          {page === "Item rules" && (
            <>
              {fields(
                ...Object.keys(inputs).filter((k) => k.startsWith("min_dkp.")),
              )}
              <p>
                Leave the sheet blank to use the bundled data and local
                item_data.json.
              </p>
            </>
          )}
          {page === "Alerts" && (
            <>
              <strong>Alerts menu</strong>
              {flagsFor("alerts.audio_enabled", "alerts.text_enabled")}
              <p className="muted">
                Set sounds and reminder thresholds under Alert details.
              </p>
            </>
          )}
          {page === "Alert details" && (
            <>
              {fields(
                ...Object.keys(inputs).filter((k) => k.startsWith("alerts.")),
              )}
              <p>Leave sound paths blank to use the bundled alerts.</p>
              {Object.entries(sounds).map(([k, title]) => (
                <div className="line" key={k}>
                  <label className="fill">
                    {title}
                    <input
                      value={opts[k] ?? ""}
                      onChange={(e) => put(k, e.target.value)}
                    />
                  </label>
                  <Button
                    variant="secondary"
                    onClick={() =>
                      !yes(data.options["theme.native_file_dialogs"] ?? "true")
                        ? pick(k)
                        : invoke<string | null>("file_action", {
                            kind: "sound",
                          })
                            .then((path) => path && put(k, path))
                            .catch(error)
                    }
                  >
                    Browse
                  </Button>
                </div>
              ))}
            </>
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
