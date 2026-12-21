//! The dialog and the INI loader share the same ordered field definitions.
//! Presentation-only metadata is consumed directly by the frontend.
use super::{list, Options};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::sync::LazyLock;

// These keys belong to other controls, startup or legacy INI compatibility.
// Never expose arbitrary keys from a user's INI as editable settings.
const OUTSIDE_DIALOG: &[(&str, &str)] = &[
    ("last_run_version", ""),
    ("logdir", r"C:\Everquest\"),
    ("raidtick_filter", "false"),
    ("hide_rots", "false"),
    ("default_alliance", "Good Guys"),
    ("alliances", ""),
    ("extra_alliances", ""),
    ("theme.dark_mode", "true"),
];

#[derive(Deserialize)]
struct Group {
    pages: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    blocks: Vec<Block>,
}

#[derive(Deserialize)]
struct Block {
    fields: Vec<Field>,
}

#[derive(Deserialize)]
struct Field {
    key: String,
    label: String,
    default: String,
    #[serde(flatten)]
    kind: Kind,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Kind {
    Checkbox,
    Text,
    Integer {
        max: u32,
        #[serde(default)]
        optional: bool,
    },
    Targets,
    Theme,
    Channel,
    Channels,
    Sound,
}

static FIELDS: LazyLock<Vec<Field>> = LazyLock::new(|| {
    serde_json::from_str::<Vec<Group>>(include_str!("settings.json"))
        .expect("Invalid bundled settings schema")
        .into_iter()
        .flat_map(|group| group.pages)
        .flat_map(|page| page.blocks)
        .flat_map(|block| block.fields)
        .collect()
});

pub(super) fn defaults() -> Options {
    OUTSIDE_DIALOG
        .iter()
        .map(|&(key, value)| (key.to_owned(), value.to_owned()))
        .chain(FIELDS.iter().map(|f| (f.key.clone(), f.default.clone())))
        .collect()
}

pub(super) fn validate_numbers(options: &Options) -> Result<()> {
    for field in FIELDS.iter() {
        if let Kind::Integer { max, optional } = field.kind {
            let value = &options[&field.key];
            ensure!(
                (optional && value.is_empty()) || value.parse::<u32>().is_ok_and(|n| n <= max),
                "{} must be a whole number from 0 to {max}{}",
                field.label,
                if optional { " or blank" } else { "" }
            );
        }
    }
    Ok(())
}

pub(super) fn roll_targets(value: &str) -> Result<Vec<u32>> {
    let targets = list(value)
        .into_iter()
        .map(|v| v.parse::<u32>())
        .collect::<Result<Vec<_>, _>>()
        .context("Roll targets must be positive whole numbers")?;
    ensure!(
        !targets.is_empty() && !targets.contains(&0),
        "Enter at least one positive roll target"
    );
    Ok(targets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_unique_and_valid() {
        let options = defaults();
        assert_eq!(options.len(), OUTSIDE_DIALOG.len() + FIELDS.len());
        validate_numbers(&options).unwrap();
        for field in FIELDS.iter() {
            assert!(!field.key.is_empty() && !field.label.is_empty());
            match field.kind {
                Kind::Checkbox => assert!(matches!(field.default.as_str(), "true" | "false")),
                Kind::Targets => assert!(!roll_targets(&field.default).unwrap().is_empty()),
                _ => {}
            }
        }
    }

    #[test]
    fn schema_limits_apply_to_file_loads_and_updates() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("ninjalooter.ini");
        let cfg = super::super::Config::open(root).unwrap();
        for (key, valid, invalid) in [
            ("min_bid_time", "999999", "1000000"),
            ("kill_timer_ttl_days", "0", "-1"),
            ("alerts.max_raidtick_reminders", "0", "1000000"),
            ("alerts.alt_reminder_dkp", "", "1.5"),
            (
                "alerts.second_main_reminder_dkp",
                "4294967295",
                "4294967296",
            ),
            ("min_dkp.default", "0", ""),
            ("drop_cooldown", "4294967295", "4294967296"),
            ("numbers", "1, 2,", "1,0"),
        ] {
            cfg.prepare(root, [(key.into(), valid.into())].into())
                .unwrap();
            assert!(
                cfg.change(root, [(key.into(), invalid.into())].into())
                    .is_err(),
                "{key}"
            );
            assert!(!path.exists());
        }
        std::fs::write(&path, "[default]\nmin_bid_time = 1000000\n").unwrap();
        assert!(super::super::Config::open(root).is_err());
    }
}
