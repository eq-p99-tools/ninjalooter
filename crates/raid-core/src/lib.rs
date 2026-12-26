//! Deterministic EQ raid processing. Timestamps are local EQ wall times.
//! The caller supplies complete lines, so replay and live readers need no UI or I/O here.
mod auction;
mod catalog;
mod parser;
mod population;

pub use auction::{Auction, AuctionKind, Drop};
pub use catalog::{item_rules, wiki_path, Item};
pub use jiff::civil::DateTime;
use parser::{is_tick, parse_line, within_tick, WHO_END, WHO_START};
pub use population::Population;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::RangeInclusive;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Channel {
    Say,
    Ooc,
    Auction,
    Shout,
    Guild,
    Tell,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub items: std::sync::Arc<HashMap<String, Item>>,
    pub operator: String,
    pub remember_players: bool,
    pub minimum_dkp: u32,
    pub drop_cooldown_secs: u32,
    pub nodrop_only: bool,
    pub drop_channels: HashSet<Channel>,
    pub bid_channels: HashSet<Channel>,
    pub restrict_bids: bool,
    pub alliance: String,
    pub guild_alliances: HashMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        use Channel::*;
        Self {
            items: item_rules(),
            operator: String::new(),
            remember_players: true,
            minimum_dkp: 1,
            drop_cooldown_secs: 60,
            nodrop_only: false,
            drop_channels: [Say, Ooc].into(),
            bid_channels: [Say, Auction, Shout, Guild].into(),
            restrict_bids: false,
            alliance: String::new(),
            guild_alliances: HashMap::new(),
        }
    }
}

fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Player {
    pub class: String,
    pub level: u8,
    pub guild: Option<String>,
}

/// Copy Tick and both exports keep the saved order, including manual additions.
pub type Roster = indexmap::IndexMap<String, Player>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attendance {
    pub id: String,
    pub name: String,
    pub time: DateTime,
    pub raidtick: bool,
    pub zone: Option<String>,
    pub players: Roster,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub applied: bool,
    pub time: DateTime,
    pub user: String,
    pub text: String,
    pub raw: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Kill {
    pub time: DateTime,
    pub name: String,
    pub zone: Option<String>,
    pub island: Option<f32>,
}

impl Kill {
    pub fn new(time: DateTime, name: String, zone: Option<String>) -> Self {
        let island = catalog::RULES.islands.get(&name).copied();
        Self {
            time,
            name,
            zone,
            island,
        }
    }
    pub fn effective_zone(&self) -> &str {
        if self.island.is_some() {
            "Plane of Sky"
        } else {
            self.zone.as_deref().unwrap_or("Unknown")
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Raid {
    pub last_who: Roster,
    pub next_roll: usize,
    pub ticks: Vec<Attendance>,
    pub players: Roster,
    #[serde(default)]
    pub observations: BTreeMap<String, Observed>,
    pub zone: Option<String>,
    pub creditt: Vec<Message>,
    pub gratss: Vec<Message>,
    pub kills: Vec<Kill>,
    pub pending: Vec<Drop>,
    pub ignored: Vec<Drop>,
    pub active: Vec<Auction>,
    pub history: Vec<Auction>,
}

// Anonymous /who lines can reveal a guild without revealing class or level.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Observed {
    details: Option<DateTime>,
    guild: Option<DateTime>,
}

impl Observed {
    fn from_player(p: &Player, time: DateTime) -> Self {
        let visible = !matches!(p.class.as_str(), "" | "ANONYMOUS");
        Self {
            details: visible.then_some(time),
            guild: (visible || p.guild.is_some()).then_some(time),
        }
    }
}

impl Raid {
    fn observe(&mut self, name: &str, player: &Player, seen: Observed, live: bool) {
        let cached = self
            .players
            .entry(name.to_owned())
            .or_insert_with(|| player.clone());
        let old = self.observations.entry(name.to_owned()).or_default();
        if seen.details.is_some()
            && (seen.details > old.details || live && seen.details == old.details)
        {
            cached.class.clone_from(&player.class);
            cached.level = player.level;
            old.details = seen.details;
        }
        if seen.guild.is_some() && (seen.guild > old.guild || live && seen.guild == old.guild) {
            cached.guild.clone_from(&player.guild);
            old.guild = seen.guild;
        }
    }

    pub fn merge_players(&mut self, players: Roster, mut observations: BTreeMap<String, Observed>) {
        for (name, p) in players {
            self.observe(
                &name,
                &p,
                observations.remove(&name).unwrap_or_default(),
                false,
            );
        }
    }

    // Older saves predate per-player timestamps. Infer them once from their ticks.
    pub fn infer_observations(&mut self) {
        if !self.observations.is_empty() {
            return;
        }
        for tick in &self.ticks {
            for (name, p) in &tick.players {
                let seen = Observed::from_player(p, tick.time);
                let old = self.observations.entry(name.clone()).or_default();
                old.details = old.details.max(seen.details);
                old.guild = old.guild.max(seen.guild);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Restrict chat to configured channels. Auctions are opened by the operator.
    Live,
    /// Import /who, raid ticks, Creditt and Gratss only.
    Attendance,
    /// Recover auctions from announcements across all supported channels.
    Full,
}

pub struct Engine {
    pub settings: Settings,
    pub raid: Raid,
    mode: Mode,
    last_tick: Option<DateTime>,
    who: Option<Roster>,
    roller: Option<String>,
    // Replay-only evidence, never reconstructed from the saved auction history.
    recent_awards: HashMap<(String, String), (DateTime, HashSet<String>)>,
}

impl Engine {
    pub fn reset_stream(&mut self) {
        self.discard_partial_record();
        self.raid.zone = None;
    }

    pub fn discard_partial_record(&mut self) {
        self.last_tick = None;
        self.who = None;
        self.roller = None;
    }
    pub fn new(mode: Mode, settings: Settings) -> Self {
        Self {
            mode,
            settings,
            raid: Raid::default(),
            last_tick: None,
            who: None,
            roller: None,
            recent_awards: HashMap::new(),
        }
    }

    pub fn push_line(&mut self, line: &str) {
        if let Some((time, body)) = parse_line(line) {
            self.process(time, body, line.trim_end());
        } else {
            self.roller = None;
        }
    }

    /// Start with empty raid state. Feed only the requested inclusive window.
    pub fn replay<'a>(
        mode: Mode,
        settings: Settings,
        lines: impl IntoIterator<Item = &'a str>,
        window: RangeInclusive<DateTime>,
    ) -> Raid {
        let mut engine = Self::new(mode, settings);
        for line in lines {
            if let Some((time, body)) = parse_line(line) {
                if window.contains(&time) {
                    engine.process(time, body, line.trim_end());
                }
            } else {
                engine.roller = None;
            }
        }
        engine.raid
    }
}

#[derive(Default, Debug, Serialize, PartialEq, Eq)]
pub struct Scan {
    pub total_whos: usize,
    pub raidtick_whos: usize,
    pub creditt_count: usize,
    pub gratss_count: usize,
}

/// Read-only attendance preview. Avoid allocating rosters or building the item index.
pub fn scan<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    window: RangeInclusive<DateTime>,
) -> Scan {
    let mut scanner = Scanner::default();
    for line in lines {
        scanner.push(line, &window);
    }
    scanner.result
}

#[derive(Default)]
pub struct Scanner {
    pub result: Scan,
    last_tick: Option<DateTime>,
    in_who: bool,
}
impl Scanner {
    pub fn push(&mut self, line: &str, window: &RangeInclusive<DateTime>) -> Option<DateTime> {
        let (time, body) = parse_line(line)?;
        if !window.contains(&time) {
            return Some(time);
        }
        if is_tick(body) {
            self.last_tick = Some(time);
        } else if parser::CREDITT.is_match(body) {
            self.result.creditt_count += 1;
        } else if parser::GRATSS.is_match(body) {
            self.result.gratss_count += 1;
        } else if WHO_START.is_match(body) {
            self.in_who = true;
        } else if self.in_who && WHO_END.is_match(body) {
            self.in_who = false;
            self.result.total_whos += 1;
            self.result.raidtick_whos += usize::from(within_tick(time, self.last_tick));
        }
        Some(time)
    }
}

pub fn timestamp(line: &str) -> Option<DateTime> {
    parse_line(line).map(|(time, _)| time)
}
