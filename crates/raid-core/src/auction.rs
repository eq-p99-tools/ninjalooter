use crate::{catalog, parser::pattern, Channel, DateTime, Engine, Mode, Raid};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pattern!(AMOUNT, r"[0-9]+");
pattern!(
    OPEN,
    r"^~?\[([^\]]+)\](?: \([^)]+\))? - BID IN /\w+(?:, MIN (\d+) DKP)?\. You MUST include the item name in your bid! (?:Currently: `(\w+)` with (\d+) DKP - )?Closing in .+"
);
pattern!(ROLL, r"^~?\[([^\]]+)\](?: \([^)]+\))? ROLL (\d+) NOW!");
pattern!(
    AWARD,
    r"^~?Gratss (\w+(?:, \w+)*) on \[([^\]]+)\] (?:\((\d+) DKP\)|with (\d+) / (\d+))!"
);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Drop {
    pub id: String,
    pub minimum: Option<u32>,
    pub name: String,
    pub reporter: String,
    pub time: DateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuctionKind {
    Dkp { minimum: u32 },
    Random { target: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Auction {
    pub item: Drop,
    pub kind: AuctionKind,
    pub alliance: String,
    pub start: DateTime,
    pub end: Option<DateTime>,
    /// Keep arrival order, including tied rolls.
    pub entries: Vec<(String, u32)>,
}

impl Auction {
    pub fn highest(&self) -> Vec<(&str, u32)> {
        let Some(high) = self.entries.iter().map(|e| e.1).max() else {
            return vec![];
        };
        self.entries
            .iter()
            .filter(|e| e.1 == high)
            .map(|e| (e.0.as_str(), e.1))
            .collect()
    }

    fn submit(&mut self, name: &str, value: u32) {
        let valid = match self.kind {
            AuctionKind::Dkp { minimum } => {
                value > 0 && value >= minimum && self.entries.iter().all(|e| e.1 < value)
            }
            AuctionKind::Random { target } => {
                value <= target && !self.entries.iter().any(|e| e.0.eq_ignore_ascii_case(name))
            }
        };
        if valid {
            self.entries.push((name.into(), value));
        }
    }
}

impl Raid {
    fn active_index(&self, name: &str) -> Option<usize> {
        self.active
            .iter()
            .position(|a| a.item.name.eq_ignore_ascii_case(name))
    }

    /// Start from a selected pending drop. Reject conflicts without removing the drop.
    pub fn start(
        &mut self,
        index: usize,
        kind: AuctionKind,
        time: DateTime,
        alliance: String,
    ) -> Option<&mut Auction> {
        if self.active_index(&self.pending.get(index)?.name).is_some() {
            return None;
        }
        if let AuctionKind::Random { target } = kind {
            if target == 0 || self.active.iter().any(|a| a.kind == kind) {
                return None;
            }
        }
        self.active.push(Auction {
            item: self.pending.remove(index),
            kind,
            alliance,
            start: time,
            end: None,
            entries: vec![],
        });
        self.active.last_mut()
    }

    pub fn complete(&mut self, name: &str, time: DateTime) -> Option<&mut Auction> {
        let index = self.active_index(name)?;
        let mut auction = self.active.remove(index);
        auction.end = Some(time);
        self.history.push(auction);
        self.history.last_mut()
    }
}

impl Engine {
    pub(crate) fn chat(&mut self, time: DateTime, channel: Channel, sender: &str, text: &str) {
        let bids = self.mode == Mode::Full || self.settings.bid_channels.contains(&channel);
        let drops = channel != Channel::Tell
            && (self.mode == Mode::Full || self.settings.drop_channels.contains(&channel));
        if (!bids && !drops) || text.starts_with('~') {
            return;
        }
        let (items, remaining) = catalog::extract(text);
        if items.is_empty() {
            return;
        }
        let sender = if sender == "You" {
            self.settings.operator.as_str()
        } else {
            sender
        };
        let guild = self.raid.players.get(sender).and_then(|p| p.guild.as_ref());
        let alliance = guild.and_then(|g| self.settings.guild_alliances.get(g));
        let restrict = self.settings.restrict_bids && guild.is_some();
        if let Some(n) = AMOUNT
            .find_iter(&remaining)
            .find(|n| !remaining[n.end()..].starts_with("nd"))
        {
            if !bids || items.len() != 1 {
                return;
            }
            let Some(index) = self.raid.active_index(items[0]) else {
                return;
            };
            let auction = &mut self.raid.active[index];
            if !matches!(auction.kind, AuctionKind::Dkp { .. })
                || (restrict && alliance != Some(&auction.alliance))
            {
                return;
            }
            if let Ok(value) = n.as_str().parse() {
                let bidder = remaining
                    .replacen(n.as_str(), "", 1)
                    .split_whitespace()
                    .find_map(|word| {
                        self.raid
                            .players
                            .keys()
                            .find(|p| p.eq_ignore_ascii_case(word) && p.as_str() != sender)
                    })
                    .map(String::as_str)
                    .unwrap_or(sender);
                auction.submit(bidder, value);
            }
            return;
        }
        if !drops
            || (restrict && alliance.is_none())
            || text.to_ascii_lowercase().starts_with("looted")
            || remaining.bytes().any(|b| b.is_ascii_digit())
        {
            return;
        }
        for name in items {
            if self.raid.active_index(name).is_some()
                || self.raid.pending.iter().any(|d| {
                    d.name.eq_ignore_ascii_case(name)
                        && time.duration_since(d.time).as_secs()
                            < i64::from(self.settings.drop_cooldown_secs)
                })
            {
                continue;
            }
            let metadata = self.settings.items.get(&name.to_ascii_lowercase());
            let item = Drop {
                id: crate::id(),
                minimum: None,
                name: name.into(),
                reporter: sender.into(),
                time,
            };
            if self.settings.nodrop_only && metadata.is_some_and(|m| m.nodrop == Some(false)) {
                self.raid.ignored.push(item);
            } else {
                self.raid.pending.push(item);
            }
        }
    }

    pub(crate) fn add_roll(&mut self, name: String, target: u32, value: u32) {
        if let Some(a) = self
            .raid
            .active
            .iter_mut()
            .find(|a| a.kind == (AuctionKind::Random { target }))
        {
            a.submit(&name, value);
        }
    }

    pub(crate) fn is_own_award(&self, text: &str) -> bool {
        if !text.starts_with('~') {
            return false;
        }
        let Some(m) = AWARD.captures(text) else {
            return false;
        };
        let Some(number) = m
            .get(3)
            .or_else(|| m.get(4))
            .and_then(|n| n.as_str().parse::<u32>().ok())
        else {
            return false;
        };
        self.raid.history.iter().any(|a| {
            let matches_kind = match a.kind {
                AuctionKind::Dkp { .. } => m.get(3).is_some(),
                AuctionKind::Random { target } => {
                    m.get(5).and_then(|v| v.as_str().parse().ok()) == Some(target)
                }
            };
            matches_kind
                && a.item.name == m[2]
                && ((&m[1] == "ROT" && number == 0 && a.entries.is_empty())
                    || a.highest()
                        .into_iter()
                        .eq(m[1].split(", ").map(|p| (p, number))))
        })
    }

    fn replayed_drop(&mut self, item: &str, time: DateTime) -> Drop {
        if let Some(index) = self
            .raid
            .pending
            .iter()
            .rposition(|d| d.name.eq_ignore_ascii_case(item))
        {
            self.raid.pending.remove(index)
        } else {
            Drop {
                id: crate::id(),
                minimum: None,
                name: item.into(),
                reporter: "(replay)".into(),
                time,
            }
        }
    }

    /// Full replay recognizes the operator's announcements, even in a partial log.
    pub(crate) fn announcement(&mut self, time: DateTime, body: &str) -> bool {
        let Some((source, text)) = body.split_once(", '") else {
            return false;
        };
        if let Some(m) = AWARD.captures(text) {
            let item = &m[2];
            if item.trim().is_empty() {
                return false;
            }
            let Some(amount) = m
                .get(3)
                .or_else(|| m.get(4))
                .and_then(|s| s.as_str().parse().ok())
            else {
                return false;
            };
            let active = self.raid.active_index(item);
            let kind = if let Some(target) = m.get(5) {
                let Ok(target) = target.as_str().parse::<u32>() else {
                    return false;
                };
                if target == 0 || amount > target {
                    return false;
                }
                AuctionKind::Random { target }
            } else {
                match active.map(|i| self.raid.active[i].kind) {
                    Some(kind @ AuctionKind::Dkp { .. }) => kind,
                    _ => AuctionKind::Dkp {
                        minimum: self.settings.minimum_dkp,
                    },
                }
            };
            let winners: Vec<_> =
                if &m[1] != "ROT" && (amount > 0 || matches!(kind, AuctionKind::Random { .. })) {
                    m[1].split(", ")
                        .map(|name| (name.to_owned(), amount))
                        .collect()
                } else {
                    vec![]
                };
            // Only a different channel can echo the same speaker's exact award.
            // Matching the announcement preserves DKP vs roll and the roll target.
            if let Some((speaker, channel)) = source.split_once(' ') {
                let cooldown = i64::from(self.settings.drop_cooldown_secs);
                self.recent_awards.retain(|_, (end, _)| {
                    (0..cooldown).contains(&time.duration_since(*end).as_secs())
                });
                let key = (speaker.to_owned(), m[0].to_owned());
                if active.is_none() {
                    if let Some((_, channels)) = self.recent_awards.get_mut(&key) {
                        if channels.insert(channel.to_owned()) {
                            return true;
                        }
                    }
                }
                self.recent_awards
                    .insert(key, (time, [channel.to_owned()].into()));
            }
            // The award is authoritative even if an undo produced no chat line.
            // An award-only import must not reserve a live roll target.
            if active.is_none() {
                let drop = self.replayed_drop(item, time);
                self.raid.history.push(Auction {
                    item: drop,
                    kind,
                    alliance: self.settings.alliance.clone(),
                    start: time,
                    end: Some(time),
                    entries: vec![],
                });
            } else {
                self.raid.complete(item, time);
            }
            let auction = self.raid.history.last_mut().expect("just closed auction");
            auction.kind = kind;
            // An operator may have disqualified the high bidder or corrected a price.
            auction.entries = winners;
            return true;
        }

        let (item, kind, standing) = if let Some(m) = OPEN.captures(text) {
            // An absent minimum can use the item rule. An invalid one must
            // never silently change the price or replace an existing auction.
            let Ok(minimum) = m.get(2).map(|v| v.as_str().parse::<u32>()).transpose() else {
                return false;
            };
            let minimum = minimum
                .or_else(|| {
                    self.settings
                        .items
                        .get(&m[1].to_ascii_lowercase())
                        .and_then(|v| u32::try_from(v.min_dkp?).ok())
                })
                .unwrap_or(self.settings.minimum_dkp);
            let Ok(bid) = m.get(4).map(|v| v.as_str().parse::<u32>()).transpose() else {
                return false;
            };
            let standing = bid.map(|bid| (m[3].to_owned(), bid));
            (m[1].to_owned(), AuctionKind::Dkp { minimum }, standing)
        } else if let Some(m) = ROLL.captures(text) {
            let Ok(target) = m[2].parse::<u32>() else {
                return false;
            };
            if target == 0 {
                return false;
            }
            (m[1].to_owned(), AuctionKind::Random { target }, None)
        } else {
            return false;
        };

        if item.trim().is_empty() {
            return false;
        }
        if let Ok(cutoff) = time.checked_sub(jiff::SignedDuration::from_secs(1800)) {
            while let Some(a) = self.raid.active.iter().find(|a| a.start < cutoff) {
                self.raid.complete(&a.item.name.clone(), cutoff);
            }
        }
        if matches!(kind, AuctionKind::Random { .. })
            && self
                .raid
                .active
                .iter()
                .any(|a| a.kind == kind && !a.item.name.eq_ignore_ascii_case(&item))
        {
            return false;
        }
        if let Some(i) = self.raid.active_index(&item) {
            let a = &mut self.raid.active[i];
            // A reminder refreshes the same auction. A different opening replaces it.
            if a.kind != kind && !(standing.is_some() && matches!(a.kind, AuctionKind::Dkp { .. }))
            {
                a.kind = kind;
                a.start = time;
                a.entries.clear();
                a.entries.extend(standing);
            }
            return true;
        }
        if let Some((player, amount)) = &standing {
            if let Some(index) = self.raid.history.iter().position(|a| {
                matches!(a.kind, AuctionKind::Dkp { .. })
                    && a.item.name.eq_ignore_ascii_case(&item)
                    && a.highest() == [(player.as_str(), *amount)]
            }) {
                let mut reopened = self.raid.history.remove(index);
                reopened.end = None;
                self.raid.active.push(reopened);
                return true;
            }
        }
        let item = self.replayed_drop(&item, time);
        self.raid.active.push(Auction {
            item,
            kind,
            alliance: self.settings.alliance.clone(),
            start: time,
            end: None,
            entries: standing.into_iter().collect(),
        });
        true
    }
}
