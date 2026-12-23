use crate::{config::Config, export};
use anyhow::{bail, ensure, Context, Result};
use jiff::SignedDuration;
use raid_core::{Auction, AuctionKind, DateTime, Raid};
use serde::Deserialize;

#[derive(Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    Start {
        id: String,
        random: bool,
        minimum: Option<u32>,
    },
    Ignore {
        id: String,
    },
    Restore {
        id: String,
    },
    UndoStart {
        id: String,
    },
    Reopen {
        id: String,
    },
    Time {
        id: String,
        minutes: i32,
    },
    Copy {
        id: String,
    },
    Complete {
        id: String,
    },
    Entries {
        id: String,
        previous: Vec<(String, u32)>,
        entries: Vec<(String, u32)>,
    },
    Minimum {
        id: String,
        value: Option<u32>,
    },
    Toggle {
        id: String,
    },
    Name {
        id: String,
        name: String,
    },
    DeleteTick {
        id: String,
    },
    CopyTick {
        id: String,
    },
    AddPlayer {
        id: String,
        player: String,
    },
    RemovePlayer {
        id: String,
        player: String,
    },
    Credit {
        id: String,
        tick: String,
        player: String,
        replace: String,
    },
    IgnoreMessage {
        id: String,
    },
    ClearKills,
    Population {
        tick: Option<String>,
        adjusted: Vec<(String, i64)>,
        roll: bool,
    },
}

fn character(name: &str) -> Result<String> {
    let mut s = name.trim().to_ascii_lowercase();
    ensure!(
        !s.is_empty() && s.len() <= 64 && s.bytes().all(|c| c.is_ascii_alphabetic()),
        "Enter an EQ character name"
    );
    s[..1].make_ascii_uppercase();
    Ok(s)
}
pub fn remaining(a: &Auction, cfg: &Config, time: DateTime) -> i64 {
    (i64::from(cfg.number("min_bid_time")) + 1
        - time.duration_since(a.start).as_secs_f64().ceil() as i64)
        .max(0)
}

fn announcement(a: &Auction, cfg: &Config, time: DateTime, closing: bool) -> Result<String> {
    let highest = a.highest();
    let player = if highest.is_empty() {
        "ROT".into()
    } else {
        highest.iter().map(|e| e.0).collect::<Vec<_>>().join(", ")
    };
    let number = highest.first().map_or(0, |e| e.1).to_string();
    let (template, target) = match a.kind {
        AuctionKind::Random { target } => (
            if closing {
                "grats_message_roll"
            } else {
                "roll_message"
            },
            target,
        ),
        AuctionKind::Dkp { minimum } => (
            if closing {
                "grats_message_bid"
            } else if highest.is_empty() {
                "bid_message_new"
            } else {
                "bid_message_reminder"
            },
            minimum,
        ),
    };
    let channel = cfg.options["primary_bid_channel"]
        .trim_start_matches('/')
        .to_uppercase();
    let secs = remaining(a, cfg, time);
    let clock = if secs <= 30 {
        "a few moments".into()
    } else if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m{:02}s", secs / 60, secs % 60)
    };
    let classes = cfg
        .settings
        .items
        .get(&a.item.name.to_ascii_lowercase())
        .filter(|m| !m.classes.is_empty())
        .map_or_else(String::new, |m| format!(" ({})", m.classes.join(", ")));
    let target = target.to_string();
    let fields = [
        ("item", &a.item.name),
        ("player", &player),
        ("min", &target),
        ("target", &target),
        ("number", &number),
        ("roll", &number),
        ("channel", &channel),
        ("classes", &classes),
        ("time_remaining", &clock),
    ];
    // Expand the template once. Text from the log or item rules is literal,
    // even if it looks like another field. Never copy a partial command.
    const LIMIT: usize = 16 * 1024;
    let mut text = format!("/{channel} ~");
    let mut parts = cfg.options[template].split('{');
    text.push_str(parts.next().unwrap_or_default());
    for part in parts {
        if let Some((value, tail)) = part.split_once('}').and_then(|(key, tail)| {
            fields
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| (*value, tail))
        }) {
            ensure!(
                text.len() + value.len() + tail.len() <= LIMIT,
                "Auction message is too long"
            );
            text.push_str(value);
            text.push_str(tail);
        } else {
            text.push('{');
            text.push_str(part);
        }
    }
    ensure!(text.len() <= LIMIT, "Auction message is too long");
    ensure!(
        !text.contains(['\n', '\r', '\0']),
        "Auction messages must be a single line"
    );
    Ok(text)
}

fn add_player(raid: &mut Raid, cfg: &Config, tick: &str, name: &str, replace: &str) -> Result<()> {
    let name = character(name)?;
    let tick = raid
        .ticks
        .iter_mut()
        .find(|t| t.id == tick)
        .context("Tick no longer exists")?;
    let mut p = raid.players.get(&name).cloned().unwrap_or_default();
    if p.guild.is_none() {
        p.guild = cfg
            .alliances
            .iter()
            .find(|a| a.name == cfg.settings.alliance)
            .and_then(|a| a.guilds.first())
            .cloned();
    }
    if !replace.trim().is_empty() {
        let old = character(replace)?;
        ensure!(
            tick.players.contains_key(&old),
            "Player to replace is absent"
        );
        if old != name {
            tick.players.shift_remove(&old);
        }
    }
    tick.players.entry(name).or_insert(p);
    Ok(())
}

/// Validate the affected row by stable ID. UI selection can lag behind a live update.
pub fn apply(
    raid: &mut Raid,
    cfg: &Config,
    time: DateTime,
    action: Action,
) -> Result<Option<String>> {
    use Action::*;
    macro_rules! find {
        ($list:expr,$id:expr,$field:ident) => {
            $list
                .iter()
                .position(|x| x.$field == $id)
                .context("Selected entry changed or no longer exists")?
        };
    }
    let active = |r: &Raid, id: &str| {
        r.active
            .iter()
            .position(|a| a.item.id == id)
            .context("Auction is no longer active")
    };
    match action {
        Start {
            id,
            random,
            minimum,
        } => {
            let index = find!(raid.pending, id, id);
            let d = &raid.pending[index];
            let mut cursor = raid.next_roll;
            let kind = if random {
                let count = cfg.targets.len();
                let next = (0..count)
                    .map(|i| (cursor.wrapping_add(i)) % count)
                    .find(|&i| {
                        !raid.active.iter().any(|a| {
                            a.kind
                                == (AuctionKind::Random {
                                    target: cfg.targets[i],
                                })
                        })
                    })
                    .context("All configured roll targets are in use")?;
                cursor = (next + 1) % count;
                AuctionKind::Random {
                    target: cfg.targets[next],
                }
            } else {
                let meta = cfg.settings.items.get(&d.name.to_ascii_lowercase());
                let minimum = minimum
                    .or(d.minimum)
                    .or_else(|| meta.and_then(|m| u32::try_from(m.min_dkp?).ok()))
                    .unwrap_or(cfg.settings.minimum_dkp);
                AuctionKind::Dkp { minimum }
            };
            let a = raid
                .start(index, kind, time, cfg.settings.alliance.clone())
                .context("An auction for this item is already active")?;
            let text = match announcement(a, cfg, time, false) {
                Ok(text) => text,
                Err(err) => {
                    // start moved this exact drop from pending to the end of active.
                    let started = raid.active.pop().context("Missing new auction")?;
                    raid.pending.insert(index, started.item);
                    return Err(err);
                }
            };
            if !random && minimum.is_some() {
                a.item.minimum = minimum;
            }
            raid.next_roll = cursor;
            return Ok(Some(text));
        }
        Minimum { id, value } => {
            let i = find!(raid.pending, id, id);
            raid.pending[i].minimum = value;
        }
        Ignore { id } => {
            let i = find!(raid.pending, id, id);
            raid.ignored.push(raid.pending.remove(i));
        }
        Restore { id } => {
            let i = find!(raid.ignored, id, id);
            raid.pending.push(raid.ignored.remove(i));
        }
        UndoStart { id } => {
            let i = active(raid, &id)?;
            raid.pending.push(raid.active.remove(i).item);
        }
        Complete { id } => {
            let a = &raid.active[active(raid, &id)?];
            let text = announcement(a, cfg, time, true)?;
            raid.complete(&a.item.name.clone(), time)
                .context("Missing auction")?;
            return Ok(Some(text));
        }
        Reopen { id } => {
            let i = raid
                .history
                .iter()
                .position(|a| a.item.id == id)
                .context("Auction not found")?;
            let old = &raid.history[i];
            crate::storage::validate_rolls(old)?;
            ensure!(
                !raid
                    .active
                    .iter()
                    .any(|a| a.item.name.eq_ignore_ascii_case(&old.item.name)
                        || (matches!(old.kind, AuctionKind::Random { .. }) && old.kind == a.kind)),
                "Item or roll target already in use"
            );
            let mut a = raid.history.remove(i);
            a.end = None;
            raid.active.push(a);
        }
        Time { id, minutes } => {
            ensure!((-30..=30).contains(&minutes), "Choose up to 30 minutes");
            let i = active(raid, &id)?;
            let a = &mut raid.active[i];
            let start = if minutes > 0 && remaining(a, cfg, time) == 0 {
                time.checked_sub(SignedDuration::from_secs(
                    i64::from(cfg.number("min_bid_time")) + 1,
                ))?
            } else {
                a.start
            };
            a.start = start.checked_add(SignedDuration::from_secs(i64::from(minutes) * 60))?;
        }
        Copy { id } => {
            let a = raid
                .active
                .iter()
                .chain(&raid.history)
                .find(|a| a.item.id == id)
                .context("Missing auction")?;
            return Ok(Some(announcement(a, cfg, time, a.end.is_some())?));
        }
        Entries {
            id,
            previous,
            mut entries,
        } => {
            let a = raid
                .active
                .iter_mut()
                .chain(&mut raid.history)
                .find(|a| a.item.id == id)
                .context("Missing auction")?;
            ensure!(
                previous == a.entries,
                "A live bid arrived. Review the latest entries and try again."
            );
            let mut seen = std::collections::HashSet::new();
            for (name, value) in &mut entries {
                *name = character(name)?;
                match a.kind {
                    AuctionKind::Dkp { .. } => ensure!(
                        *value > 0 && seen.insert(value.to_string()),
                        "Enter distinct positive bids"
                    ),
                    AuctionKind::Random { target } => ensure!(
                        *value <= target && seen.insert(name.clone()),
                        "Use one roll per player within the die range"
                    ),
                }
            }
            a.entries = entries;
        }
        Toggle { id } => {
            let i = find!(raid.ticks, id, id);
            raid.ticks[i].raidtick = !raid.ticks[i].raidtick;
        }
        Name { id, name } => {
            let i = find!(raid.ticks, id, id);
            raid.ticks[i].name = export::tick_name(&name);
        }
        DeleteTick { id } => {
            let i = find!(raid.ticks, id, id);
            raid.ticks.remove(i);
        }
        CopyTick { id } => {
            let lines = export::tick_lines(&raid.ticks[find!(raid.ticks, id, id)], cfg);
            ensure!(
                !lines.is_empty(),
                "No eligible players. Check alliance export settings."
            );
            return Ok(Some(lines.join("\n") + "\n"));
        }
        AddPlayer { id, player } => add_player(raid, cfg, &id, &player, "")?,
        RemovePlayer { id, player } => {
            let i = find!(raid.ticks, id, id);
            raid.ticks[i]
                .players
                .shift_remove(&player)
                .context("Unknown player")?;
        }
        Credit {
            id,
            tick,
            player,
            replace,
        } => {
            let i = find!(raid.creditt, id, id);
            ensure!(!raid.creditt[i].applied, "Already applied");
            ensure!(
                raid.ticks[find!(raid.ticks, tick, id)].raidtick,
                "Select a raid tick"
            );
            add_player(raid, cfg, &tick, &player, &replace)?;
            raid.creditt[i].applied = true;
        }
        IgnoreMessage { id } => {
            if let Some(i) = raid.creditt.iter().position(|m| m.id == id) {
                raid.creditt.remove(i);
            } else {
                let i = find!(raid.gratss, id, id);
                raid.gratss.remove(i);
            }
        }
        ClearKills => raid.kills.clear(),
        Population {
            tick,
            adjusted,
            roll,
        } => {
            if let Some(id) = tick {
                let _ = find!(raid.ticks, id, id);
            }
            ensure!(
                adjusted
                    .iter()
                    .map(|e| &e.0)
                    .eq(cfg.alliances.iter().map(|a| &a.name)),
                "Alliance list changed"
            );
            let pop = raid_core::Population(adjusted);
            let text = if roll {
                pop.roll_text().unwrap_or_default()
            } else {
                pop.populations_text()
            };
            if text.is_empty() {
                bail!("No population to copy")
            }
            return Ok(Some(text));
        }
    }
    Ok(None)
}
