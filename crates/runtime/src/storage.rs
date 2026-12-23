//! The Python save stays available for rollback. Only native snapshots are replaced.
use anyhow::{bail, ensure, Context, Result};
use raid_core::{
    Attendance, Auction, AuctionKind, DateTime, Drop, Kill, Message, Player, Raid, Roster,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use uuid::Uuid;

pub const NATIVE: &str = "state-v2.json";
const MAX_SAVE_BYTES: u64 = 128 * 1024 * 1024;

/// Read a single, finite local input. Logs use their own streaming reader.
pub fn read_limited(path: &Path, max_bytes: u64) -> Result<Vec<u8>> {
    let meta = fs::metadata(path)?;
    ensure!(
        meta.is_file(),
        "Expected a regular file: {}",
        path.display()
    );
    let too_large = || {
        format!(
            "File exceeds the {} MiB limit: {}",
            max_bytes / 1024 / 1024,
            path.display()
        )
    };
    ensure!(meta.len() <= max_bytes, "{}", too_large());
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= max_bytes, "{}", too_large());
    Ok(bytes)
}

/// Native picker filters are advisory. Never let Save a Copy replace live data.
pub fn check_destination(root: &Path, path: &Path, extension: &str) -> Result<()> {
    ensure!(!path.is_symlink(), "Choose a file instead of a link.");
    ensure!(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension)),
        "Choose a filename ending in .{extension}."
    );
    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        let managed = [
            NATIVE,
            "state-v2.previous.json",
            "state.json",
            "item_data.json",
        ];
        if managed.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            ensure!(
                path.parent()
                    .context("Missing output folder")?
                    .canonicalize()?
                    != root.canonicalize()?,
                "Choose another name. NinjaLooter manages {name} in this folder."
            );
        }
    }
    Ok(())
}

pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().context("Missing parent directory")?)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)
        .with_context(|| format!("Could not replace {}", path.display()))?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Save {
    pub schema: u32,
    pub raid: Raid,
    pub view: Value,
}

impl Default for Save {
    fn default() -> Self {
        Self {
            schema: 2,
            raid: Raid::default(),
            view: json!({}),
        }
    }
}

impl Save {
    pub fn read(path: &Path) -> Result<Self> {
        Self::decode(&read_limited(path, MAX_SAVE_BYTES)?, true)
    }
    fn decode(bytes: &[u8], legacy: bool) -> Result<Self> {
        let value: Value = serde_json::from_slice(bytes)?;
        let mut save = if !legacy || value.get("schema").is_some() {
            serde_json::from_value(value)?
        } else {
            migrate(&value)?
        };
        save.validate()?;
        sanitize_view(&mut save.view);
        save.raid.infer_observations();
        Ok(save)
    }

    fn validate(&self) -> Result<()> {
        ensure!(self.schema == 2, "Unsupported save format");
        let mut ids = std::collections::HashSet::new();
        for id in self.raid.ticks.iter().map(|t| &t.id).chain(
            self.raid
                .creditt
                .iter()
                .chain(&self.raid.gratss)
                .map(|m| &m.id),
        ) {
            ensure!(
                !id.is_empty() && ids.insert(id),
                "Duplicate or empty attendance record ID"
            );
        }
        for drop in self.raid.pending.iter().chain(&self.raid.ignored).chain(
            self.raid
                .active
                .iter()
                .chain(&self.raid.history)
                .map(|a| &a.item),
        ) {
            ensure!(
                !drop.name.trim().is_empty() && !drop.id.is_empty() && ids.insert(&drop.id),
                "Missing item name or invalid item ID"
            );
        }
        // Incoming bids are matched by item and rolls by target. Either must
        // select exactly one live auction, even after loading a legacy save.
        let mut items = std::collections::HashSet::new();
        let mut targets = std::collections::HashSet::new();
        for a in &self.raid.active {
            ensure!(
                a.end.is_none() && items.insert(a.item.name.to_ascii_lowercase()),
                "Invalid or duplicate active auction for {}",
                a.item.name
            );
            if let AuctionKind::Random { target } = a.kind {
                ensure!(
                    targets.insert(target),
                    "Duplicate active roll target {target}"
                );
                validate_rolls(a)?;
            }
        }
        Ok(())
    }

    pub fn load(root: &Path) -> Result<Self> {
        for name in [NATIVE, "state.json"] {
            let path = root.join(name);
            if path.try_exists()? {
                return Self::read(&path)
                    .with_context(|| format!("Cannot open {}", path.display()));
            }
        }
        Ok(Self::default())
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let data = serde_json::to_vec(self)?;
        ensure!(
            data.len() as u64 <= MAX_SAVE_BYTES,
            "Raid save exceeds 128 MiB"
        );
        Ok(data)
    }

    pub fn write(&self, root: &Path) -> Result<()> {
        let path = root.join(NATIVE);
        let data = self.encode()?;
        if path.try_exists()? {
            let old = read_limited(&path, MAX_SAVE_BYTES)?;
            if old == data {
                return Ok(());
            }
            if Self::decode(&old, false).is_ok() {
                atomic(&root.join("state-v2.previous.json"), &old)?;
            }
        }
        atomic(&path, &data)
    }
    pub fn backup(&self, root: &Path) -> Result<()> {
        let name = format!(
            "state-{}-{}.json",
            crate::now().strftime("%Y%m%d-%H%M%S"),
            id()
        );
        atomic(&root.join(name), &self.encode()?)
    }
}

pub(crate) fn validate_rolls(a: &Auction) -> Result<()> {
    if let AuctionKind::Random { target } = a.kind {
        ensure!(target > 0, "Roll target must be positive");
        let mut seen = std::collections::HashSet::new();
        ensure!(
            a.entries.iter().all(|(player, roll)| *roll <= target
                && !player.trim().is_empty()
                && seen.insert(player.to_ascii_lowercase())),
            "Invalid player, duplicate player or out-of-range roll for {}",
            a.item.name
        );
    }
    Ok(())
}

pub fn sanitize_view(view: &mut Value) {
    let Some(fields) = view.as_object_mut() else {
        *view = json!({});
        return;
    };
    let weight = |v: &Value| v.as_f64().is_some_and(|n| n > 0.0 && n <= 1_000_000.0);
    fields.retain(|name, v| match name.as_str() {
        "biddingSplit" | "attendanceSplit" => v
            .as_array()
            .is_some_and(|a| a.len() == 3 && a.iter().all(weight)),
        "activeHeight" | "historyHeight" | "creditHeight" | "gratssHeight" => weight(v),
        "guilds" | "expanded" => v
            .as_object()
            .is_some_and(|o| o.values().all(Value::is_boolean)),
        "adjust" => v.as_object().is_some_and(|o| {
            o.values()
                .all(|n| n.as_i64().is_some_and(|n| (-999..=999).contains(&n)))
        }),
        "pinned" | "overview" | "filter" => v.is_string(),
        "tab" => v.as_u64().is_some_and(|n| n <= 7),
        _ => true,
    });
}

fn id() -> String {
    Uuid::new_v4().to_string()
}
fn text(v: &Value) -> Result<&str> {
    v.as_str().context("Expected text in Python save")
}
fn date(v: &Value) -> Result<DateTime> {
    let raw = text(v)?;
    raw.parse()
        .or_else(|_| DateTime::strptime("%a %b %d %H:%M:%S %Y", raw))
        .with_context(|| format!("Invalid time {raw}"))
}
fn values(v: Option<&Value>) -> Result<Vec<&Value>> {
    match v {
        None => Ok(vec![]),
        Some(Value::Object(m)) => Ok(m.values().collect()),
        Some(Value::Array(a)) => Ok(a.iter().collect()),
        _ => bail!("Expected a list or dictionary in Python save"),
    }
}
fn roster(v: Option<&Value>) -> Result<Roster> {
    let mut players = Roster::new();
    let Some(v) = v else { return Ok(players) };
    for (name, p) in v.as_object().context("Invalid player list")? {
        ensure!(
            p.is_object() || p.is_string() || p.is_null(),
            "Invalid player {name}"
        );
        let guild = p
            .as_str()
            .or_else(|| p["guild"].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        players.insert(
            name.clone(),
            Player {
                class: p["pclass"].as_str().unwrap_or_default().into(),
                level: p["level"].as_u64().unwrap_or_default().try_into()?,
                guild,
            },
        );
    }
    Ok(players)
}
fn item(v: &Value) -> Result<Drop> {
    Ok(Drop {
        id: v["uuid"].as_str().map(str::to_owned).unwrap_or_else(id),
        name: text(&v["name"])?.into(),
        time: date(&v["timestamp"])?,
        reporter: text(&v["reporter"])?.into(),
        minimum: v["min_dkp_override"]
            .as_u64()
            .and_then(|m| m.try_into().ok()),
    })
}
fn auction(v: &Value, closed: bool) -> Result<Auction> {
    let item = item(&v["item"])?;
    let start = date(&v["start_time"])?;
    let end = if closed {
        Some(if v["end_time"].is_null() {
            start
        } else {
            date(&v["end_time"])?
        })
    } else {
        None
    };
    let mut entries = vec![];
    let kind = match text(&v["json_type"])? {
        "DKPAuction" => {
            for (number, player) in v["bids"].as_object().context("Invalid bids")? {
                let value = number.strip_suffix(".0").unwrap_or(number).parse::<u32>()?;
                entries.push((text(player)?.into(), value));
            }
            entries.sort_by_key(|e| e.1);
            AuctionKind::Dkp {
                minimum: v["min_dkp"]
                    .as_u64()
                    .and_then(|n| n.try_into().ok())
                    .or(item.minimum)
                    .unwrap_or(1),
            }
        }
        "RandomAuction" => {
            for (player, number) in v["rolls"].as_object().context("Invalid rolls")? {
                entries.push((
                    player.clone(),
                    number.as_u64().context("Invalid roll")?.try_into()?,
                ));
            }
            AuctionKind::Random {
                target: v["number"].as_u64().context("Invalid target")?.try_into()?,
            }
        }
        other => bail!("Unknown auction type {other}"),
    };
    Ok(Auction {
        item,
        kind,
        start,
        end,
        entries,
        alliance: v["alliance"].as_str().unwrap_or_default().into(),
    })
}
fn migrate(old: &Value) -> Result<Save> {
    ensure!(
        [
            "PENDING_AUCTIONS",
            "ACTIVE_AUCTIONS",
            "HISTORICAL_AUCTIONS",
            "ATTENDANCE_LOGS",
            "WHO_LOG",
            "PLAYER_AFFILIATIONS",
            "KILL_TIMERS"
        ]
        .iter()
        .any(|k| old.get(*k).is_some()),
        "Unrecognized Python raid save"
    );
    let mut save = Save::default();
    let r = &mut save.raid;
    r.last_who = roster(
        old.get("LAST_WHO_SNAPSHOT")
            .or(old.get("PLAYER_AFFILIATIONS")),
    )?;
    r.players = roster(old.get("PLAYER_DB").or(old.get("HISTORICAL_AFFILIATIONS")))?;
    for v in values(old.get("ATTENDANCE_LOGS").or(old.get("WHO_LOG")))? {
        r.ticks.push(Attendance {
            id: id(),
            time: date(&v["time"])?,
            name: v["tick_name"].as_str().unwrap_or_default().into(),
            raidtick: v["raidtick"].as_bool().unwrap_or_default(),
            zone: v["zone"].as_str().map(str::to_owned),
            players: roster(Some(&v["log"]))?,
        });
    }
    for (name, list) in [
        ("PENDING_AUCTIONS", &mut r.pending),
        ("IGNORED_AUCTIONS", &mut r.ignored),
    ] {
        for v in values(old.get(name))? {
            list.push(item(v)?);
        }
    }
    for (name, list, closed) in [
        ("ACTIVE_AUCTIONS", &mut r.active, false),
        ("HISTORICAL_AUCTIONS", &mut r.history, true),
    ] {
        for v in values(old.get(name))? {
            list.push(auction(v, closed)?);
        }
    }
    for (name, list) in [
        ("CREDITT_LOG", &mut r.creditt),
        ("GRATSS_LOG", &mut r.gratss),
    ] {
        for v in values(old.get(name))? {
            list.push(Message {
                id: id(),
                time: date(&v["time"])?,
                user: text(&v["user"])?.into(),
                text: text(&v["message"])?.into(),
                raw: text(&v["raw_message"])?.into(),
                applied: v["applied"].as_bool().unwrap_or(false),
            });
        }
    }
    for v in values(old.get("KILL_TIMERS"))? {
        r.kills.push(Kill::new(
            date(&v["time"])?,
            text(&v["name"])?.into(),
            v["zone"].as_str().map(str::to_owned),
        ));
    }
    for (key, name) in [
        ("TAB_SELECTION", "tab"),
        ("RAID_OVERVIEW_GUILDS_ENABLED_CACHE", "guilds"),
        ("KILL_TIMER_SECTIONS_EXPANDED_CACHE", "expanded"),
        ("CREDITT_SASH_POS", "creditHeight"),
        ("GRATSS_SASH_POS", "gratssHeight"),
        ("ACTIVE_SASH_POS", "activeHeight"),
        ("HISTORICAL_SASH_POS", "historyHeight"),
    ] {
        if let Some(v) = old.get(key) {
            save.view[name] = v.clone();
        }
    }
    Ok(save)
}
