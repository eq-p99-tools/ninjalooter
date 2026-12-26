use crate::storage::{atomic, read_limited};
use anyhow::{ensure, Context, Result};
use encoding_rs::WINDOWS_1252;
use raid_core::{Channel, Item, Settings};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::Arc,
};

pub type Options = BTreeMap<String, String>;
const MAX_INI_BYTES: u64 = 1024 * 1024;
pub const SHIPPED:&str = "Good Guys:Good Guys;Lineage:Lineage,Venerate,Syndicate,Smoking Lounge;Castle:Castle,Ancient Blood,Gathered Might,Freya's Chariot,Black Lotus,Akatsuki,Dungeon Crawlers of Norrath,Senpai;Kingdom:Kingdom,Karens of Karana;";
mod schema;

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
// Version 1 saved its settings in the Windows encoding.
fn decode(bytes: &[u8]) -> Result<String> {
    // Even BOM-less UTF-16 can pass the UTF-8 check when the text is ASCII.
    ensure!(
        !bytes.contains(&0),
        "Invalid text encoding in ninjalooter.ini"
    );
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok(text.to_owned());
    }
    let (text, _) = WINDOWS_1252.decode_without_bom_handling(bytes);
    Ok(text.into_owned())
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
    // Compare the exact bytes on save, even if an editor only changed the encoding.
    raw: Vec<u8>,
}
impl Config {
    pub fn open(root: &Path) -> Result<Self> {
        let path = root.join("ninjalooter.ini");
        let raw = if path.try_exists()? {
            read_limited(&path, MAX_INI_BYTES)?
        } else {
            Vec::new()
        };
        let mut options = schema::defaults();
        let file = parse(&decode(&raw)?);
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
        let mut cfg = Self::build(raw, options).context("Check the settings in ninjalooter.ini")?;
        cfg.settings.items = load_item_rules(root)?;
        Ok(cfg)
    }

    fn build(raw: Vec<u8>, mut options: Options) -> Result<Self> {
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
        schema::validate_numbers(&options)?;
        let targets = schema::roll_targets(&options["numbers"])?;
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
        self.commit(root, self.prepare(changes)?)
    }

    pub(crate) fn prepare(&self, mut changes: Options) -> Result<Self> {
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
        ensure!(!path.is_symlink(), "Cannot replace a linked settings file");
        ensure!(
            self.raw.is_empty() || path.try_exists()?,
            "Settings file removed. Restart before saving."
        );
        if path.try_exists()? {
            if startup {
                ensure!(
                    !path.metadata()?.permissions().readonly(),
                    "Settings file is read-only"
                );
            }
            ensure!(
                read_limited(&path, MAX_INI_BYTES)? == self.raw,
                "Settings changed on disk. Restart before saving."
            );
        }
        let mut raw = decode(&self.raw)?;
        let mut expected = parse(&raw);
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
            let remove = v.is_empty() && matches!(field, "alliances" | "extra_alliances");
            if remove {
                expected.remove(&k);
            } else {
                expected.insert(k.clone(), v.clone());
            }
            let val = if field.contains("message") || v.trim() != v || v.starts_with(['"', '\'']) {
                format!("\"{v}\"")
            } else {
                v
            };
            let line = format!("{field} = {val}");
            if remove {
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
        ensure!(raw.len() as u64 <= MAX_INI_BYTES, "Settings exceed 1 MiB");
        // Fail before touching either file if duplicate keys or sections would
        // cause the next launch to see different settings from the active ones.
        ensure!(
            parse(&raw) == expected,
            "Cannot safely save settings. Check ninjalooter.ini for duplicate keys or sections."
        );
        if !self.raw.is_empty() && (!startup || !backup.try_exists()?) {
            atomic(&backup, &self.raw)?;
        }
        atomic(&path, raw.as_bytes())?;
        cfg.raw = raw.into_bytes();
        Ok(cfg)
    }
}

pub fn load_item_rules(root: &Path) -> Result<Arc<HashMap<String, Item>>> {
    let mut items = raid_core::item_rules();
    let path = root.join("item_data.json");
    if path.try_exists()? {
        let custom: HashMap<String, Item> =
            serde_json::from_slice(&read_limited(&path, 16 * 1024 * 1024)?)
                .context("Invalid item_data.json")?;
        Arc::make_mut(&mut items)
            .extend(custom.into_iter().map(|(n, i)| (n.to_ascii_lowercase(), i)));
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
        assert!(!cfg.options.contains_key("theme.native_file_dialogs"));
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
}
