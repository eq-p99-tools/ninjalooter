use crate::{
    actions::{self, Action},
    config::{alliances, Config, Options, SHIPPED},
    log_store::{LogLine, LogStore},
    now,
    storage::Save,
    tail::{Batch, Tail},
};
use anyhow::{ensure, Result};
use raid_core::{AuctionKind, DateTime, Engine, Mode, Raid};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

// The window watchdog must be able to write even while the session is locked.
fn append(root: &Path, timestamp: &str, level: &str, message: &str) {
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("ninjalooter.log"))
    {
        let line = format!("{timestamp} [{level}] {message}\n");
        let _ = file.write_all(line.as_bytes());
    }
}

/// File only. Never acquire the session or the UI's log buffer here.
pub fn window_diagnostic(root: &Path, message: &str) {
    append(
        root,
        &now().strftime("%H:%M:%S").to_string(),
        "WARN",
        message,
    );
}

// Capture state under the session lock and run filesystem work after releasing it.
pub struct LogRead {
    epoch: u64,
    tail: Tail,
    dir: PathBuf,
    auto: bool,
}
pub struct LogResult {
    read: LogRead,
    batch: Result<Batch>,
}
impl LogRead {
    pub fn run(mut self, scan: bool) -> LogResult {
        let batch = self.tail.poll(&self.dir, self.auto, scan);
        LogResult { read: self, batch }
    }
}

pub struct Configuration {
    root: PathBuf,
    base: Config,
    epoch: u64,
    paused: bool,
}
pub struct Prepared {
    base: Config,
    next: Config,
    first: Option<LogResult>,
    epoch: u64,
}
impl Configuration {
    pub fn prepare(self, changes: Options) -> Result<Prepared> {
        let next = self.base.prepare(changes)?;
        let first = if self.base.options["logdir"] != next.options["logdir"] && !self.paused {
            Some(
                LogRead {
                    epoch: self.epoch + 1,
                    tail: Tail::default(),
                    dir: directory(&self.root, &next),
                    auto: next.enabled("auto_swap_logfile"),
                }
                .run(true),
            )
        } else {
            None
        };
        Ok(Prepared {
            base: self.base,
            next,
            first,
            epoch: self.epoch,
        })
    }
}
fn directory(root: &Path, config: &Config) -> PathBuf {
    let path = &config.options["logdir"];
    root.join(if path.trim().is_empty() { "Logs" } else { path })
}

pub struct Session {
    pub root: PathBuf,
    pub config: Config,
    pub engine: Engine,
    pub view: Value,
    pub revision: u64,
    pub logs: LogStore,
    pub tail: Tail,
    pub alerts: Vec<Alert>,
    pub import_epoch: u64,
    pub load_error: Option<String>,
    dirty: Option<Instant>,
    expiry_notified: HashSet<String>,
    reminder: Option<(DateTime, u32)>,
    last_error: String,
}
#[derive(Clone, Debug)]
pub struct Alert {
    pub kind: &'static str,
    pub title: String,
    pub message: String,
}

impl Session {
    pub fn open(root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&root)?;
        let config = Config::open(&root)?;
        let (save, error) = match Save::load(&root) {
            Ok(save) => (save, None),
            Err(e) => {
                let reason=format!("{e:#}. Recording paused. Load a valid save or explicitly clear data to start over.");
                (Save::default(), Some(reason))
            }
        };
        let mut engine = Engine::new(Mode::Live, config.settings.clone());
        engine.raid = save.raid;
        let mut s = Self {
            root,
            config,
            engine,
            view: save.view,
            revision: 1,
            logs: LogStore::new(),
            tail: Tail::default(),
            alerts: vec![],
            import_epoch: 0,
            load_error: error,
            dirty: None,
            expiry_notified: HashSet::new(),
            reminder: None,
            last_error: String::new(),
        };
        s.log(
            "INFO",
            format!("NinjaLooter {} started", env!("CARGO_PKG_VERSION")),
        );
        if let Some(e) = &s.load_error {
            s.log("ERROR", e);
        }
        s.purge(now());
        Ok(s)
    }

    /// Called only at desktop launch, before creating windows or starting the monitor.
    /// Qt records the first launch silently and opens Changelog only after an upgrade.
    pub fn apply_startup_version(&mut self) -> Result<()> {
        if self.load_error.is_some() {
            return Ok(());
        }
        let current = semver::Version::parse(env!("CARGO_PKG_VERSION"))?;
        let last = semver::Version::parse(&self.config.options["last_run_version"]).ok();
        if last
            .as_ref()
            .is_some_and(|v| !current.cmp_precedence(v).is_gt())
        {
            return Ok(());
        }
        self.config = self.config.change(
            &self.root,
            [("last_run_version".into(), current.to_string())].into(),
        )?;
        if last.is_some() {
            // Do not rewrite the raid save just for the version notification.
            self.view["tab"] = json!(6);
        }
        Ok(())
    }
    pub fn log(&self, level: &str, msg: impl AsRef<str>) {
        let timestamp = now().strftime("%H:%M:%S").to_string();
        let message = msg.as_ref();
        self.logs.push(LogLine {
            timestamp: timestamp.clone(),
            level: level.into(),
            target: "ninjalooter".into(),
            message: message.into(),
        });
        if level != "DEBUG" {
            append(&self.root, &timestamp, level, message);
        }
    }

    pub fn directory(&self) -> PathBuf {
        directory(&self.root, &self.config)
    }
    pub fn saved(&self) -> Save {
        Save {
            schema: 2,
            raid: self.engine.raid.clone(),
            view: self.view.clone(),
        }
    }
    pub fn changed(&mut self) {
        self.revision += 1;
        self.dirty.get_or_insert_with(Instant::now);
    }
    pub fn autosave(&self) -> Option<(u64, Save, PathBuf)> {
        (self.load_error.is_none()
            && self
                .dirty
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(1)))
        .then(|| (self.revision, self.saved(), self.root.clone()))
    }
    pub fn saved_revision(&mut self, revision: u64) {
        if self.revision == revision {
            self.dirty = None;
        }
    }
    pub fn flush(&mut self) -> Result<()> {
        if self.dirty.is_some() && self.load_error.is_none() {
            self.saved().write(&self.root)?;
            self.dirty = None;
        }
        Ok(())
    }
    pub fn load(&mut self, path: &Path) -> Result<()> {
        let save = Save::read(path)?;
        self.replace(save, true)?;
        self.log("INFO", "Raid loaded");
        Ok(())
    }
    pub fn clear(&mut self) -> Result<()> {
        let mut save = Save {
            view: self.view.clone(),
            raid: Raid {
                players: self.engine.raid.players.clone(),
                observations: self.engine.raid.observations.clone(),
                kills: self.engine.raid.kills.clone(),
                ..Default::default()
            },
            ..Default::default()
        };
        if let Some(view) = save.view.as_object_mut() {
            for key in ["pinned", "overview", "adjust"] {
                view.remove(key);
            }
        }
        self.replace(save, self.config.enabled("backup_on_clear"))?;
        self.log("INFO", "Raid cleared");
        Ok(())
    }
    fn replace(&mut self, save: Save, backup: bool) -> Result<()> {
        if self.load_error.is_some() {
            let path = self.root.join(crate::storage::NATIVE);
            let bytes = save.encode()?;
            if path.try_exists()? {
                ensure!(path.is_file(), "Cannot back up a non-file raid save");
                std::fs::copy(
                    &path,
                    self.root
                        .join(format!("unreadable-{}.json", uuid::Uuid::new_v4())),
                )?;
            }
            // The unreadable original is already backed up. Avoid reading it
            // back into memory, especially when it exceeded the size limit.
            crate::storage::atomic(&path, &bytes)?;
        } else {
            if backup {
                self.saved().backup(&self.root)?;
            }
            save.write(&self.root)?;
        }
        self.engine.reset_stream();
        self.engine.raid = save.raid;
        self.view = save.view;
        self.load_error = None;
        self.expiry_notified.clear();
        self.reminder = None;
        self.dirty = None;
        self.import_epoch += 1;
        self.revision += 1;
        self.purge(now());
        Ok(())
    }
    pub fn configure(&mut self, changes: Options) -> Result<()> {
        self.commit(self.configuration().prepare(changes)?)
    }
    pub fn configuration(&self) -> Configuration {
        Configuration {
            root: self.root.clone(),
            base: self.config.clone(),
            epoch: self.import_epoch,
            paused: self.load_error.is_some(),
        }
    }
    pub fn commit(&mut self, prepared: Prepared) -> Result<()> {
        let Prepared {
            base,
            mut next,
            first,
            epoch,
        } = prepared;
        ensure!(
            self.config.options == base.options && self.import_epoch == epoch,
            "Settings or raid changed. Please retry."
        );
        // Preserve any character switch or local item reload during preparation.
        next.settings
            .operator
            .clone_from(&self.config.settings.operator);
        next.settings.items = self.config.settings.items.clone();
        let mut cfg = self.config.commit(&self.root, next)?;
        let switched = cfg.options["logdir"] != self.config.options["logdir"];
        if switched {
            self.tail = Tail::default();
            cfg.settings.operator.clear();
            self.last_error.clear();
            self.engine.reset_stream();
            self.import_epoch += 1;
        }
        self.engine.settings = cfg.settings.clone();
        self.config = cfg;
        self.purge(now());
        self.revision += 1;
        // Establish the new log offset before acknowledging the directory change.
        if let Some(first) = first {
            self.apply_read(first)?;
        }
        Ok(())
    }

    pub fn snapshot(&self) -> Value {
        let raid = &self.engine.raid;
        let items = raid
            .pending
            .iter()
            .chain(&raid.ignored)
            .chain(raid.active.iter().chain(&raid.history).map(|a| &a.item))
            .filter_map(|d| {
                self.engine
                    .settings
                    .items
                    .get(&d.name.to_ascii_lowercase())
                    .map(|m| (&d.name, m))
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        json!({
            "revision": self.revision,
            "version": env!("CARGO_PKG_VERSION"),
            "time": now(),
            "log": self.tail.current,
            "error": self.load_error,
            "monitor_error": self.last_error,
            "options": self.config.options,
            "alliances": self.config.alliances,
            "shipped": alliances(SHIPPED,""),
            "view": self.view,
            "raid": raid,
            "items": items,
        })
    }
    pub fn act(&mut self, action: Action) -> Result<Option<String>> {
        ensure!(
            self.load_error.is_none(),
            "Load a valid save or clear data before editing"
        );
        let read_only = matches!(
            action,
            Action::Copy { .. } | Action::CopyTick { .. } | Action::Population { .. }
        );
        let deleted = match &action {
            Action::DeleteTick { id } => Some(id.clone()),
            _ => None,
        };
        let text = actions::apply(&mut self.engine.raid, &self.config, now(), action)?;
        if let Some(id) = deleted {
            if self.view["pinned"] == id {
                self.view["pinned"] = json!("");
                self.view["adjust"] = json!({});
            }
            if self.view["overview"] == id {
                self.view["overview"] = json!("");
            }
        }
        if !read_only {
            self.changed();
        }
        Ok(text)
    }

    pub fn merge(&mut self, mut imported: Raid, epoch: u64) -> Result<()> {
        ensure!(
            self.import_epoch == epoch && self.load_error.is_none(),
            "Raid changed during import. Please rescan."
        );
        let r = &mut self.engine.raid;
        for a in &imported.active {
            ensure!(
                !r.active
                    .iter()
                    .any(|old| old.item.name.eq_ignore_ascii_case(&a.item.name)
                        || (matches!(a.kind, AuctionKind::Random { .. }) && old.kind == a.kind)),
                "Import conflicts with an active auction for {}",
                a.item.name
            );
        }
        // Commit to disk before publishing the new raid. A retry after a failed
        // write must not append the same import twice.
        let mut merged = self.saved();
        merged.backup(&self.root)?;
        let r = &mut merged.raid;
        imported.infer_observations();
        r.merge_players(imported.players, imported.observations);
        if imported
            .ticks
            .last()
            .is_some_and(|last| r.ticks.last().is_none_or(|old| last.time >= old.time))
        {
            r.last_who = imported.last_who;
            reset_latest_adjustment(&mut merged.view);
        }
        r.ticks.append(&mut imported.ticks);
        r.ticks.sort_by_key(|t| t.time);
        r.kills.append(&mut imported.kills);
        r.kills.sort_by_key(|k| k.time);
        r.gratss.append(&mut imported.gratss);
        r.gratss.sort_by_key(|m| m.time);
        r.creditt.append(&mut imported.creditt);
        r.creditt.sort_by_key(|m| m.time);
        r.pending.append(&mut imported.pending);
        r.ignored.append(&mut imported.ignored);
        r.active.append(&mut imported.active);
        r.history.append(&mut imported.history);
        r.history.sort_by_key(|a| a.end);
        merged.write(&self.root)?;
        self.engine.raid = merged.raid;
        self.view = merged.view;
        self.import_epoch += 1;
        self.revision += 1;
        self.dirty = None;
        self.log("INFO", "Log replay imported");
        Ok(())
    }
    fn purge(&mut self, time: DateTime) {
        let days = self.config.number("kill_timer_ttl_days");
        if days == 0 {
            return;
        }
        let kills = &mut self.engine.raid.kills;
        let old = kills.len();
        kills.retain(|k| time.duration_since(k.time).as_secs() < i64::from(days) * 86400);
        if old != kills.len() {
            self.changed();
        }
    }
    /// The Qt title showed the character selected by the reader, not a saved roster.
    pub fn monitor_label(&self) -> &str {
        match self.tail.current.as_ref() {
            Some(_) if !self.last_error.is_empty() => "RESTARTING...",
            Some(log) => &log.character,
            None => "None",
        }
    }

    pub fn step(&mut self, scan: bool) -> Result<()> {
        if let Some((revision, save, root)) = self.autosave() {
            save.write(&root)?;
            self.saved_revision(revision);
        }
        if let Some(read) = self.begin_read(scan) {
            self.apply_read(read.run(scan))?;
        }
        Ok(())
    }

    pub fn begin_read(&mut self, scan: bool) -> Option<LogRead> {
        if self.load_error.is_some() {
            return None;
        }
        if scan {
            let time = now();
            self.check_alerts(time);
            self.purge(time);
        }
        Some(LogRead {
            epoch: self.import_epoch,
            tail: self.tail.clone(),
            dir: self.directory(),
            auto: self.config.enabled("auto_swap_logfile"),
        })
    }

    pub fn apply_read(&mut self, completed: LogResult) -> Result<()> {
        let LogResult {
            read,
            batch: result,
        } = completed;
        if read.epoch != self.import_epoch || read.auto != self.config.enabled("auto_swap_logfile")
        {
            return Ok(());
        }
        let same_stream = self
            .tail
            .current
            .as_ref()
            .zip(read.tail.current.as_ref())
            .is_some_and(|(old, new)| old.character == new.character && old.server == new.server);
        self.tail = read.tail;
        let msg = match &result {
            Err(e) => format!("{e:#}"),
            Ok(_) if self.tail.current.is_none() => {
                "No EQ logs found. Choose an EQ log directory in File.".into()
            }
            _ => String::new(),
        };
        if msg != self.last_error {
            self.last_error = msg;
            if !self.last_error.is_empty() {
                self.log("WARN", &self.last_error);
                if self.tail.current.is_none() {
                    self.alerts.push(Alert {
                        kind: "",
                        title: "Not monitoring any logs".into(),
                        message: "No logfile detected. Please configure your EQ Log Directory via the File menu.".into(),
                    });
                }
            }
            self.revision += 1;
        }
        let Ok(batch) = result else {
            return Ok(());
        };
        if batch.switched {
            let name = self
                .tail
                .current
                .as_ref()
                .map(|f| f.character.clone())
                .unwrap_or_default();
            if same_stream {
                // A moved or trimmed log retains the zone only on the same server.
                self.engine.discard_partial_record();
            } else {
                self.engine.reset_stream();
            }
            if let Some(file) = self
                .tail
                .current
                .as_ref()
                .and_then(|log| log.path.file_name())
            {
                self.alerts.push(Alert {
                    kind: "",
                    title: format!("Now monitoring logs for {name}"),
                    message: format!(
                        "A recently modified logfile was detected: {}",
                        file.to_string_lossy()
                    ),
                });
                self.log("INFO", format!("Monitoring {name}"));
            }
            self.config.settings.operator.clone_from(&name);
            self.engine.settings.operator = name;
            self.revision += 1;
        }
        if !batch.gaps.is_empty() {
            self.log(
                "WARN",
                format!(
                    "Skipped {} oversized or binary EQ log lines",
                    batch.gaps.len()
                ),
            );
        }
        if !batch.lines.is_empty() || !batch.gaps.is_empty() {
            self.process_batch(&batch.lines, &batch.gaps, now())?;
        }
        Ok(())
    }
    pub fn process(&mut self, lines: &[String], time: DateTime) -> Result<()> {
        self.process_batch(lines, &[], time)
    }
    fn process_batch(&mut self, lines: &[String], gaps: &[usize], time: DateTime) -> Result<()> {
        let counts = |r: &Raid| {
            [
                r.pending.len(),
                r.ignored.len(),
                r.ticks.len(),
                r.kills.len(),
                r.creditt.len(),
                r.gratss.len(),
                r.active.iter().map(|a| a.entries.len()).sum(),
            ]
        };
        let before = counts(&self.engine.raid);
        let zone = self.engine.raid.zone.clone();
        let mut start = 0;
        for &end in gaps {
            for line in &lines[start..end] {
                self.engine.push_line(line);
            }
            self.engine.discard_partial_record();
            start = end;
        }
        for line in &lines[start..] {
            self.engine.push_line(line);
        }
        let r = &self.engine.raid;
        let after = counts(r);
        if before != after || r.zone != zone {
            if after[2] > before[2] {
                reset_latest_adjustment(&mut self.view);
            }
            if after[0] > before[0] {
                let message = r.pending[before[0]..]
                    .iter()
                    .map(|d| format!("\u{a0}• {}", d.name))
                    .collect::<Vec<_>>()
                    .join("\n");
                self.alerts.push(Alert {
                    kind: "new_drop",
                    title: "New Drops Detected".into(),
                    message,
                });
            }
            for tick in &r.ticks[before[2]..] {
                if tick.raidtick {
                    let settings = &self.engine.settings;
                    let alliance_count = tick
                        .players
                        .values()
                        .filter(|p| {
                            p.guild
                                .as_ref()
                                .and_then(|g| settings.guild_alliances.get(g))
                                == Some(&settings.alliance)
                        })
                        .count();
                    self.alerts.push(Alert {
                        kind: "new_raidtick",
                        title: "RaidTick Recorded".into(),
                        message: format!(
                            "Recorded a new RaidTick with {} player(s), {alliance_count} of which are in your alliance.",
                            tick.players.len()
                        ),
                    });
                    self.reminder = Some((time, 0));
                }
            }
            self.log(
                "DEBUG",
                format!(
                    "Processed {} lines. {} drops, {} ticks, {} kills, {} active bids",
                    lines.len(),
                    after[0],
                    after[2],
                    after[3],
                    after[6]
                ),
            );
            self.changed();
        }
        if self.engine.settings.alliance != self.config.settings.alliance {
            self.configure(
                [(
                    "default_alliance".into(),
                    self.engine.settings.alliance.clone(),
                )]
                .into(),
            )?;
        }
        Ok(())
    }
    pub fn check_alerts(&mut self, time: DateTime) {
        for a in &self.engine.raid.active {
            let secs = actions::remaining(a, &self.config, time);
            if secs > 30 {
                self.expiry_notified.remove(&a.item.id);
            } else if secs > 0 && self.expiry_notified.insert(a.item.id.clone()) {
                self.alerts.push(Alert {
                    kind: "auction_expiring",
                    title: "Auction Ending Soon".into(),
                    message: format!("The auction for '{}' is ending soon!", a.item.name),
                });
            }
        }
        if let Some((start, count)) = self.reminder {
            let max = self.config.number("alerts.max_raidtick_reminders");
            if count < max && time.duration_since(start).as_secs() >= 3600 + i64::from(count) * 600
            {
                let mut message = String::from(
                    "It has been more than an hour since your last recorded RaidTick.",
                );
                if count + 1 < max {
                    let remaining = max - count - 1;
                    let unit = if remaining == 1 {
                        "reminder"
                    } else {
                        "reminders"
                    };
                    message.push_str(&format!(
                        "\n{remaining} {unit} left. Next reminder: 10 minutes."
                    ));
                }
                self.alerts.push(Alert {
                    kind: "raidtick_reminder",
                    title: format!("RaidTick Reminder #{}", count + 1),
                    message,
                });
                self.reminder = Some((start, count + 1));
            }
        }
    }
}

fn reset_latest_adjustment(view: &mut Value) {
    if view["pinned"].as_str().is_none_or(str::is_empty) {
        view["adjust"] = json!({});
    }
}
