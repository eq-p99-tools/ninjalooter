use crate::{catalog::RULES, Attendance, Channel, DateTime, Engine, Kill, Message, Mode, Player};
use regex::Regex;
use std::sync::LazyLock;

macro_rules! pattern {
    ($name:ident, $pattern:literal) => {
        pub(crate) static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
    };
}
pub(crate) use pattern;

pattern!(WHO_START, r"^Players [oi]n EverQuest:");
pattern!(WHO_END, r"^There (?:are|is) \d+ players? in (.+)\.$");
pattern!(
    PLAYER,
    // Some servers name the class after the title: [60 Arch Mage (Magician)].
    r"^(?:AFK +|<LINKDEAD> *|\* *GM *\* *)*\[(?:(\d+) )?([A-Za-z ]+?)(?: \(([A-Za-z ]+)\))?\] +(\w+)(?: *\([^)]+\))?(?: *<([^>]+)>)?"
);
pattern!(TICK, r"(?i)raid ?tick");
pattern!(
    CREDITT,
    r"(?i)^(.+?) (?:-> \w+: |tells you, ')(.*creditt.*?)'?$"
);
pattern!(GRATSS, r"(?i)^(\w+) .*?(?:, '|: )(.*gratss.*?)'?$");
pattern!(
    KILL,
    r"^(?:(.+?) has been slain by .+|You have slain (.+))!$"
);
pattern!(DIE, r"^\*\*A Magic Die is rolled by (\w+)\.$");
pattern!(
    RESULT,
    r"^\*\*It could have been any number from 0 to (\d+), but this time it turned up a (\d+)\.$"
);
pattern!(
    CHAT,
    r"^(\w+) (says?|says? out of character|auctions?|shouts?|tells the guild|say to your guild|tells you), '(.*)'$"
);
pattern!(TELL, r"^(\w+) -> \w+: (.*)$");

pub(crate) fn parse_line(line: &str) -> Option<(DateTime, &str)> {
    let (stamp, body) = line.trim().strip_prefix('[')?.split_once("] ")?;
    let time = DateTime::strptime("%a %b %d %H:%M:%S %Y", stamp).ok()?;
    Some((time, body.trim_start()))
}

pub(crate) fn is_tick(body: &str) -> bool {
    TICK.is_match(body)
}

pub(crate) fn within_tick(time: DateTime, last: Option<DateTime>) -> bool {
    last.is_some_and(|t| (0..=3).contains(&time.duration_since(t).as_secs()))
}

impl Engine {
    pub(crate) fn process(&mut self, time: DateTime, body: &str, raw: &str) {
        let roller = self.roller.take();
        if WHO_START.is_match(body) {
            self.who = Some(Default::default());
        } else if let Some(end) = WHO_END.captures(body) {
            let Some(mut players) = self.who.take() else {
                return;
            };
            let zone = (!end[1].eq_ignore_ascii_case("EverQuest")).then(|| end[1].to_owned());
            if zone.is_some() {
                self.raid.zone.clone_from(&zone);
            }
            self.raid.last_who.clone_from(&players);
            // Qt sorts a new attendance snapshot once. Manual additions follow it.
            players.sort_keys();
            self.raid.ticks.push(Attendance {
                id: crate::id(),
                name: String::new(),
                time,
                zone,
                players,
                raidtick: within_tick(time, self.last_tick),
            });
        } else if let Some(player) = PLAYER.captures(body) {
            self.record_player(player, time);
        } else if is_tick(body) {
            self.last_tick = Some(time);
        } else if let Some(m) = CREDITT.captures(body) {
            self.raid.creditt.push(Message {
                id: crate::id(),
                applied: false,
                time,
                user: m[1].into(),
                text: m[2].into(),
                raw: raw.replace('(', "{").replace(')', "}"),
            });
        } else if self.mode == Mode::Full && self.announcement(time, body) {
            // Consume the operator's award before generic Gratss processing.
        } else if let Some(m) = GRATSS.captures(body) {
            if !self.is_own_award(&m[2]) {
                self.raid.gratss.push(Message {
                    id: crate::id(),
                    applied: false,
                    time,
                    user: m[1].into(),
                    text: m[2].into(),
                    raw: raw.into(),
                });
            }
        } else if self.mode != Mode::Attendance {
            if let Some(zone) = body
                .strip_prefix("You have entered ")
                .and_then(|s| s.strip_suffix('.'))
                // "an Arena (PvP) area" and the like are places within the zone.
                .filter(|place| !place.starts_with("an "))
            {
                self.raid.zone = Some(zone.into());
            } else if let Some(kill) = KILL.captures(body) {
                let (_, [victim]) = kill.extract();
                self.record_kill(time, victim);
            } else if let Some(m) = DIE.captures(body) {
                self.roller = Some(m[1].to_owned());
            } else if let Some(m) = RESULT.captures(body) {
                if let (Some(player), Ok(target), Ok(value)) = (roller, m[1].parse(), m[2].parse())
                {
                    self.add_roll(player, target, value);
                }
            } else if let Some(m) = CHAT.captures(body) {
                let channel = match &m[2] {
                    "say" | "says" => Channel::Say,
                    "say out of character" | "says out of character" => Channel::Ooc,
                    "auction" | "auctions" => Channel::Auction,
                    "shout" | "shouts" => Channel::Shout,
                    "tells you" => Channel::Tell,
                    _ => Channel::Guild,
                };
                self.chat(time, channel, &m[1], &m[3]);
            } else if let Some(m) = TELL.captures(body) {
                self.chat(time, Channel::Tell, &m[1], &m[2]);
            }
        }
    }

    fn record_player(&mut self, m: regex::Captures<'_>, time: DateTime) {
        let Some(who) = &mut self.who else { return };
        let name = &m[4];
        let class = m.get(3).map_or(&m[2], |v| v.as_str());
        let player = Player {
            class: RULES
                .titles
                .get(class)
                .cloned()
                .unwrap_or_else(|| class.to_owned()),
            level: m.get(1).and_then(|v| v.as_str().parse().ok()).unwrap_or(0),
            guild: m.get(5).map(|v| v.as_str().to_owned()),
        };
        self.raid.observe(
            name,
            &player,
            crate::Observed::from_player(&player, time),
            true,
        );
        let known = &self.raid.players[name];
        if name == self.settings.operator {
            if let Some(alliance) = player
                .guild
                .as_ref()
                .and_then(|g| self.settings.guild_alliances.get(g))
            {
                self.settings.alliance.clone_from(alliance);
            }
        }
        who.insert(
            name.into(),
            if self.settings.remember_players {
                known.clone()
            } else {
                player
            },
        );
    }

    fn record_kill(&mut self, time: DateTime, victim: &str) {
        if self.raid.players.contains_key(victim)
            || (victim.starts_with("Eye of ") && victim != "Eye of Veeshan")
            || RULES.ignored_kills.contains(victim)
        {
            return;
        }
        self.raid.kills.push(Kill {
            time,
            name: victim.into(),
            zone: self.raid.zone.clone(),
            island: RULES.islands.get(victim).copied(),
        });
    }
}
