use crate::storage::atomic;
use anyhow::{ensure, Context, Result};
use raid_core::{Channel, Item, Settings};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    sync::Arc,
};

pub type Options = BTreeMap<String, String>;
pub const SHIPPED:&str = "Good Guys:Good Guys;Lineage:Lineage,Venerate,Syndicate,Smoking Lounge;Castle:Castle,Ancient Blood,Gathered Might,Freya's Chariot,Black Lotus,Akatsuki,Dungeon Crawlers of Norrath,Senpai;Kingdom:Kingdom,Karens of Karana;";
const DEFAULTS: &str = r#"[default]
last_run_version =
logdir = C:\Everquest\
primary_bid_channel = auc
numbers = 1111,2222,3333,4444,5555,6666,7777,8888,9999
drop_channels = say,ooc
bid_channels = say,auc,shout,gu
min_bid_time = 150
drop_cooldown = 60
nodrop_only = false
restrict_bids = false
restrict_export = true
tick_before_loot = true
always_on_top = false
confirm_exit = true
raidtick_filter = false
hide_rots = false
backup_on_clear = true
auto_swap_logfile = true
allow_excel_export = false
export_time_in_eastern = true
remember_player_data = true
kill_timer_ttl_days = 7
overview_class_order = Warrior,Cleric,Bard,Magician,Wizard,Monk,Shaman,Enchanter,Rogue,Necromancer,Shadow Knight,Paladin,Druid,Ranger
default_alliance = Good Guys
alliances =
extra_alliances =
bid_message_new = "[{item}]{classes} - BID IN /{channel}, MIN {min} DKP. You MUST include the item name in your bid! Closing in {time_remaining}. "
bid_message_reminder = "[{item}]{classes} - BID IN /{channel}. You MUST include the item name in your bid! Currently: `{player}` with {number} DKP - Closing in {time_remaining}! "
roll_message = "[{item}]{classes} ROLL {target} NOW!"
grats_message_bid = "Gratss {player} on [{item}] ({number} DKP)!"
grats_message_roll = "Gratss {player} on [{item}] with {roll} / {target}!"
[theme]
mode = system
dark_mode = true
native_file_dialogs = true
[alerts]
text_enabled = true
audio_enabled = true
new_drop =
auction_expiring =
raidtick_reminder =
new_raidtick =
second_main_reminder_dkp =
alt_reminder_dkp =
max_raidtick_reminders = 5
[min_dkp]
default = 1
sheet_url =
sheet_name_column = Item
sheet_value_column = Minimum
sheet_restrictions_column = Restrictions
sheet_droppable_column = Droppable
"#;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Alliance {
    pub name: String,
    pub guilds: Vec<String>,
}

pub fn alliances(primary: &str, extra: &str) -> Vec<Alliance> {
    let mut rows: Vec<Alliance> = vec![];
    for entry in [
        if primary.trim().is_empty() {
            SHIPPED
        } else {
            primary
        },
        extra,
    ]
    .into_iter()
    .flat_map(|s| s.split(';'))
    {
        let Some((name, guilds)) = entry.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let pos = rows.iter().position(|r| r.name == name).unwrap_or_else(|| {
            rows.push(Alliance {
                name: name.into(),
                guilds: vec![],
            });
            rows.len() - 1
        });
        for g in list(guilds) {
            if !rows[pos].guilds.contains(&g) {
                rows[pos].guilds.push(g);
            }
        }
    }
    if rows.is_empty() {
        return alliances(SHIPPED, "");
    }
    let mut used = std::collections::HashSet::new();
    for row in rows.iter_mut().rev() {
        row.guilds.retain(|g| used.insert(g.clone()));
    }
    rows
}
pub fn list(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
pub fn yes(s: &str) -> bool {
    matches!(
        s.trim().to_lowercase().as_str(),
        "true" | "y" | "on" | "yes" | "1" | "t"
    )
}
fn key(section: &str, k: &str) -> String {
    let k = k.trim().to_lowercase();
    if section == "default" {
        k
    } else {
        format!("{section}.{k}")
    }
}
fn parse(raw: &str) -> Options {
    let mut section = String::from("default");
    let mut out = Options::new();
    for line in raw.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
            section = name.trim().to_lowercase();
            continue;
        }
        if let Some((k, v)) = line.split_once(['=', ':']) {
            let s = v.trim();
            let s = s
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(s);
            out.insert(key(&section, k), s.to_string());
        }
    }
    out
}

#[derive(Clone)]
pub struct Config {
    pub options: Options,
    pub alliances: Vec<Alliance>,
    pub settings: Settings,
    pub targets: Vec<u32>,
    raw: String,
}
impl Config {
    pub fn open(root: &Path) -> Result<Self> {
        let path = root.join("ninjalooter.ini");
        let raw = if path.try_exists()? {
            fs::read_to_string(path)?
        } else {
            String::new()
        };
        let mut options = parse(DEFAULTS);
        let file = parse(&raw);
        for (key, value) in &file {
            if options.contains_key(key) {
                options.insert(key.clone(), value.clone());
            }
        }
        if !file.contains_key("theme.mode") && file.contains_key("theme.dark_mode") {
            options.insert(
                "theme.mode".into(),
                if yes(&file["theme.dark_mode"]) {
                    "dark"
                } else {
                    "light"
                }
                .into(),
            );
        }
        if let Some(min) = file
            .get("min_dkp")
            .filter(|_| !file.contains_key("min_dkp.default"))
        {
            options.insert("min_dkp.default".into(), min.clone());
        }
        if options["primary_bid_channel"] == "unset" {
            options.insert("primary_bid_channel".into(), "auc".into());
        }
        let mut cfg = Self::build(raw, options)?;
        let path = root.join("item_data.json");
        if path.try_exists()? {
            let custom: HashMap<String, Item> =
                serde_json::from_slice(&fs::read(path)?).context("Invalid item_data.json")?;
            Arc::make_mut(&mut cfg.settings.items)
                .extend(custom.into_iter().map(|(n, i)| (n.to_ascii_lowercase(), i)));
        }
        Ok(cfg)
    }

    fn build(raw: String, mut options: Options) -> Result<Self> {
        let alliances = alliances(&options["alliances"], &options["extra_alliances"]);
        if !alliances
            .iter()
            .any(|a| a.name == options["default_alliance"])
        {
            options.insert("default_alliance".into(), alliances[0].name.clone());
        }
        let channels = |k: &str| {
            list(&options[k])
                .into_iter()
                .filter_map(|c| match c.to_ascii_lowercase().as_str() {
                    "say" => Some(Channel::Say),
                    "auc" => Some(Channel::Auction),
                    "ooc" => Some(Channel::Ooc),
                    "gu" => Some(Channel::Guild),
                    "shout" => Some(Channel::Shout),
                    "tell" => Some(Channel::Tell),
                    _ => None,
                })
                .collect()
        };
        let targets = list(&options["numbers"])
            .into_iter()
            .map(|v| v.parse::<u32>())
            .collect::<Result<Vec<_>, _>>()?;
        ensure!(
            !targets.is_empty() && !targets.contains(&0),
            "Enter at least one positive roll target"
        );
        for k in [
            "min_bid_time",
            "kill_timer_ttl_days",
            "alerts.max_raidtick_reminders",
        ] {
            ensure!(
                options[k].parse::<u32>().is_ok_and(|n| n < 1_000_000),
                "Invalid {k}"
            );
        }
        for key in ["alerts.alt_reminder_dkp", "alerts.second_main_reminder_dkp"] {
            ensure!(
                options[key].is_empty() || options[key].parse::<u32>().is_ok(),
                "Invalid {key}"
            );
        }
        let settings = Settings {
            remember_players: yes(&options["remember_player_data"]),
            minimum_dkp: options["min_dkp.default"].parse()?,
            drop_cooldown_secs: options["drop_cooldown"].parse()?,
            nodrop_only: yes(&options["nodrop_only"]),
            drop_channels: channels("drop_channels"),
            bid_channels: channels("bid_channels"),
            restrict_bids: yes(&options["restrict_bids"]),
            alliance: options["default_alliance"].clone(),
            guild_alliances: alliances
                .iter()
                .flat_map(|a| a.guilds.iter().map(|g| (g.clone(), a.name.clone())))
                .collect(),
            ..Settings::default()
        };
        Ok(Self {
            settings,
            alliances,
            targets,
            raw,
            options,
        })
    }

    pub fn enabled(&self, k: &str) -> bool {
        yes(&self.options[k])
    }
    pub fn number(&self, k: &str) -> u32 {
        self.options[k].parse().unwrap_or_default()
    }

    pub fn change(&self, root: &Path, changes: Options) -> Result<Self> {
        self.commit(root, self.prepare(root, changes)?)
    }

    pub fn load_rules(&mut self, root: &Path) -> Result<()> {
        let mut items = Self::open(root)?.settings.items;
        if !self.options["min_dkp.sheet_url"].is_empty() {
            Arc::make_mut(&mut items).extend(sheet(self)?);
        }
        self.settings.items = items;
        Ok(())
    }

    pub(crate) fn prepare(&self, root: &Path, mut changes: Options) -> Result<Self> {
        let refresh = changes.keys().any(|k| k.starts_with("min_dkp."));
        for (k, v) in &changes {
            ensure!(
                self.options.contains_key(k) && !v.contains(['\n', '\r', '\0']),
                "Invalid setting {k}"
            );
        }
        if let Some(theme) = changes.get("theme.mode") {
            changes.insert(
                "theme.dark_mode".into(),
                (!matches!(theme.as_str(), "light" | "erudin")).to_string(),
            );
        }
        let mut opts = self.options.clone();
        opts.extend(changes);
        let mut cfg = Self::build(self.raw.clone(), opts)?;
        cfg.settings.items = self.settings.items.clone();
        cfg.settings.operator.clone_from(&self.settings.operator);
        if refresh {
            cfg.load_rules(root)
                .context("Settings unchanged. Could not load item rules")?;
        }
        Ok(cfg)
    }

    pub(crate) fn commit(&self, root: &Path, mut cfg: Self) -> Result<Self> {
        let mut updates: Options = cfg
            .options
            .iter()
            .filter(|(k, v)| self.options[*k] != **v)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if updates.is_empty() {
            return Ok(cfg);
        }
        let path = root.join("ninjalooter.ini");
        let startup = updates.len() == 1 && updates.contains_key("last_run_version");
        if startup {
            ensure!(
                !path.is_symlink(),
                "Skipping version write through a linked settings file"
            );
            ensure!(
                self.raw.is_empty() || path.try_exists()?,
                "Settings file removed during startup"
            );
        }
        if path.try_exists()? {
            if startup {
                ensure!(
                    !path.metadata()?.permissions().readonly(),
                    "Settings file is read-only"
                );
            }
            ensure!(
                fs::read_to_string(&path)? == self.raw,
                "Settings changed on disk. Restart before saving."
            );
        }
        let mut raw = self.raw.clone();
        for (k, v) in std::mem::take(&mut updates) {
            let (section, field) = k.split_once('.').unwrap_or(("default", &k));
            let mut lines: Vec<_> = raw.lines().map(str::to_owned).collect();
            let header = format!("[{section}]");
            let pos = lines
                .iter()
                .position(|s| {
                    s.trim()
                        .trim_start_matches('\u{feff}')
                        .eq_ignore_ascii_case(&header)
                })
                .unwrap_or_else(|| {
                    lines.push(header);
                    lines.len() - 1
                });
            let end = lines[pos + 1..]
                .iter()
                .position(|s| s.trim_start().starts_with('['))
                .map_or(lines.len(), |i| i + pos + 1);
            let idx = (pos + 1..end).find(|&i| {
                lines[i]
                    .split_once(['=', ':'])
                    .is_some_and(|(s, _)| s.trim().eq_ignore_ascii_case(field))
            });
            let val = if field.contains("message") {
                format!("\"{v}\"")
            } else {
                v
            };
            let line = format!("{field} = {val}");
            if val.is_empty() && matches!(field, "alliances" | "extra_alliances") {
                if let Some(i) = idx {
                    lines.remove(i);
                }
            } else if let Some(i) = idx {
                lines[i] = line;
            } else {
                lines.insert(end, line);
            }
            raw = lines.join("\r\n") + "\r\n";
        }
        let backup = root.join("ninjalooter.ini.bak");
        if startup {
            // A launch must never replace a previous user settings backup or
            // rewrite an ambiguous INI in a way that changes other options.
            let mut expected = parse(&self.raw);
            expected.insert(
                "last_run_version".into(),
                cfg.options["last_run_version"].clone(),
            );
            ensure!(
                parse(&raw) == expected,
                "Cannot safely update the version in this settings file"
            );
        }
        if !self.raw.is_empty() && (!startup || !backup.try_exists()?) {
            atomic(&backup, self.raw.as_bytes())?;
        }
        atomic(&path, raw.as_bytes())?;
        cfg.raw = raw;
        Ok(cfg)
    }
}

pub fn sheet(cfg: &Config) -> Result<HashMap<String, Item>> {
    let opt = &cfg.options;
    let id = opt["min_dkp.sheet_url"].trim();
    let id = id.split_once("/spreadsheets/d/").map_or(id, |(_, s)| {
        s.split(['/', '?', '#']).next().unwrap_or_default()
    });
    ensure!(
        !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "Invalid Google sheet ID"
    );
    let data = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()?
        .get(format!(
            "https://docs.google.com/spreadsheets/d/{id}/export?format=csv"
        ))
        .send()?
        .error_for_status()?;
    parse_sheet(opt, data)
}

fn parse_sheet(opt: &Options, data: impl std::io::Read) -> Result<HashMap<String, Item>> {
    let mut csv = csv::Reader::from_reader(data);
    let headers = csv.headers()?.clone();
    let index = |name: &str| {
        headers
            .iter()
            .position(|h| h == opt[&format!("min_dkp.sheet_{name}_column")])
    };
    let name = index("name").context("Missing item column")?;
    let val = index("value").context("Missing minimum column")?;
    let mut out = HashMap::new();
    for row in csv.records() {
        let row = row?;
        if row[name].trim().is_empty() {
            continue;
        }
        let min = match row[val].trim().to_lowercase().as_str() {
            "" => 1,
            "random" => -1,
            "bank" => -2,
            s => s.parse().unwrap_or(-3),
        };
        out.insert(
            row[name].trim().to_lowercase(),
            Item {
                min_dkp: Some(min),
                nodrop: index("droppable")
                    .and_then(|i| row.get(i))
                    .filter(|s| !s.is_empty())
                    .map(|s| !yes(s)),
                classes: index("restrictions")
                    .and_then(|i| row.get(i))
                    .map(list)
                    .unwrap_or_default(),
            },
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_sheet_columns_match_qt_prices_restrictions_and_droppable_flags() {
        let mut options = parse(DEFAULTS);
        for (field, column) in [
            ("name", "Name"),
            ("value", "Price"),
            ("restrictions", "Classes"),
            ("droppable", "Tradeable"),
        ] {
            options.insert(format!("min_dkp.sheet_{field}_column"), column.into());
        }
        let csv = b"Name,Price,Classes,Tradeable\nBlade,25,\"WAR, CLR\",no\nDisc,RANDOM,,YES\nPearl,Bank,,\nPine,??,,\nMap,,,\n";
        let prices = parse_sheet(&options, &csv[..]).unwrap();
        for (item, value) in [
            ("blade", 25),
            ("disc", -1),
            ("pearl", -2),
            ("pine", -3),
            ("map", 1),
        ] {
            assert_eq!(prices[item].min_dkp, Some(value));
        }
        assert_eq!(prices["blade"].classes, ["WAR", "CLR"]);
        assert_eq!(prices["blade"].nodrop, Some(true));
        assert_eq!(prices["disc"].nodrop, Some(false));
        assert_eq!(prices["pearl"].nodrop, None);
    }

    #[test]
    fn legacy_settings_survive_roundtrip_and_detect_an_external_edit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("ninjalooter.ini");
        let raw = "[default]\nmin_dkp = 9\nbid_message_new = \"{item} {min} \"\n[theme]\ndark_mode = false\nnative_file_dialogs = false\n";
        fs::write(&path, raw).unwrap();
        let cfg = Config::open(root).unwrap();
        assert_eq!(cfg.settings.minimum_dkp, 9);
        assert_eq!(cfg.options["bid_message_new"], "{item} {min} ");
        assert_eq!(cfg.options["theme.mode"], "light");
        assert!(!cfg.enabled("theme.native_file_dialogs"));
        cfg.change(
            root,
            [
                ("theme.mode".into(), "dark".into()),
                ("min_dkp.default".into(), "18".into()),
            ]
            .into(),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(root.join("ninjalooter.ini.bak")).unwrap(),
            raw
        );
        let cfg = Config::open(root).unwrap();
        assert!(cfg.enabled("theme.dark_mode"));
        assert_eq!(cfg.settings.minimum_dkp, 18);
        let edit = "[default]\nmin_dkp = 7\n";
        fs::write(&path, edit).unwrap();
        let result = cfg.change(root, [("always_on_top".into(), "true".into())].into());
        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), edit);
    }

    #[test]
    fn a_sheet_missing_a_required_column_is_not_a_valid_replacement() {
        let opts = parse(DEFAULTS);
        let good = parse_sheet(&opts, &b"Item,Minimum\nBlade of Carnage,25\n"[..]).unwrap();
        assert_eq!(good["blade of carnage"].min_dkp, Some(25));
        let err = parse_sheet(&opts, &b"Item,Price\nBlade of Carnage,50\n"[..]).unwrap_err();
        assert!(err.to_string().contains("Missing minimum column"));
    }
}
