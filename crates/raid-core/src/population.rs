use crate::{Attendance, Settings};
use serde::Serialize;
use std::collections::HashMap;

/// A view of one /who snapshot in configured alliance order. Recalculate on
/// alliance edits so old ticks use the current membership rules.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Population(pub Vec<(String, i64)>);

impl Attendance {
    pub fn population(&self, settings: &Settings, order: &[String]) -> Population {
        let mut counts = HashMap::new();
        for player in self.players.values() {
            if let Some(name) = player
                .guild
                .as_ref()
                .and_then(|g| settings.guild_alliances.get(g))
            {
                *counts.entry(name).or_insert(0) += 1;
            }
        }
        Population(
            order
                .iter()
                .map(|name| (name.clone(), counts.remove(name).unwrap_or(0)))
                .collect(),
        )
    }
}

impl Population {
    /// Feed both clipboard actions from the same adjusted preview.
    pub fn populations_text(&self) -> String {
        self.0
            .iter()
            .filter(|(_, count)| *count > 0)
            .map(|(name, count)| format!("{name}: {count}"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn roll_text(&self) -> Option<String> {
        let mut ranges = vec![];
        let mut end: i64 = 0;
        for (name, count) in &self.0 {
            if *count <= 0 {
                continue;
            }
            let start = end.checked_add(1)?;
            end = end.checked_add(*count)?;
            ranges.push(format!("{start}-{end} {name}"));
        }
        (!ranges.is_empty()).then(|| format!("/shout {}\n/random 1 {end}", ranges.join(" // ")))
    }
}
