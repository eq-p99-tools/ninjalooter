//! Compile the shipped EQ item and spell lists once for all raids.
use aho_corasick::AhoCorasick;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

#[derive(Deserialize)]
pub(crate) struct Rules {
    pub titles: HashMap<String, String>,
    pub ignored_kills: HashSet<String>,
    pub islands: HashMap<String, f32>,
}

pub(crate) static RULES: LazyLock<Rules> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../data/raid_rules.json")).expect("shipped raid rules")
});

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Item {
    #[serde(default)]
    pub classes: Vec<String>,
    pub nodrop: Option<bool>,
    pub min_dkp: Option<i32>,
}

static ITEMS: LazyLock<std::sync::Arc<HashMap<String, Item>>> = LazyLock::new(|| {
    let items: HashMap<String, Item> =
        serde_json::from_str(include_str!("../../../item_data.json"))
            .expect("shipped item metadata");
    std::sync::Arc::new(
        items
            .into_iter()
            // Python bundles the class and NO DROP data only. The example
            // prices apply when item_data.json is installed as an override.
            .map(|(name, mut item)| {
                item.min_dkp = None;
                (name.to_ascii_lowercase(), item)
            })
            .collect(),
    )
});

pub fn item_rules() -> std::sync::Arc<HashMap<String, Item>> {
    ITEMS.clone()
}

static PATHS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let mut items: HashMap<String, String> =
        serde_json::from_str(include_str!("../../../data/items.json")).expect("shipped item links");
    let spells: HashMap<String, String> =
        serde_json::from_str(include_str!("../../../data/spells.json"))
            .expect("shipped spell links");
    for (spell, path) in spells {
        items.insert(format!("SPELL: {spell}"), path.clone());
        items.insert(format!("SONG: {spell}"), path);
    }
    items
});

pub fn wiki_path(item: &str) -> Option<&'static str> {
    let key = item.to_ascii_uppercase();
    PATHS
        .get(&key)
        .or_else(|| PATHS.get(&key.replace('`', "'")))
        .or_else(|| PATHS.get(&key.replace('\'', "`")))
        .map(String::as_str)
        .filter(|path| path.starts_with('/') && !path.starts_with("//"))
}

static INDEX: LazyLock<AhoCorasick> = LazyLock::new(|| {
    let mut patterns: Vec<_> = PATHS.keys().cloned().collect();
    for i in 0..patterns.len() {
        if patterns[i].contains('\'') {
            patterns.push(patterns[i].replace('\'', "`"));
        }
        if patterns[i].contains('`') {
            patterns.push(patterns[i].replace('`', "'"));
        }
    }
    patterns.retain(|s| !s.is_empty());
    AhoCorasick::builder()
        .ascii_case_insensitive(true)
        .build(patterns)
        .expect("EQ item index")
});

/// Prefer longest matches globally. A shorter name can bridge two adjacent links.
/// The remainder is used for prices so numbers inside item names are never bids.
pub(crate) fn extract(text: &str) -> (Vec<&str>, String) {
    let mut hits: Vec<_> = INDEX
        .find_overlapping_iter(text)
        .map(|m| m.range())
        .collect();
    hits.sort_unstable_by_key(|r| (Reverse(r.len()), r.start));
    let mut chosen: Vec<std::ops::Range<usize>> = vec![];
    for hit in hits {
        if !chosen
            .iter()
            .any(|r| r.start < hit.end && hit.start < r.end)
        {
            chosen.push(hit);
        }
    }
    chosen.sort_unstable_by_key(|r| r.start);
    let mut names = vec![];
    let mut remainder = String::new();
    let mut last = 0;
    for range in chosen {
        remainder.push_str(&text[last..range.start]);
        remainder.push(' ');
        last = range.end;
        names.push(&text[range]);
    }
    remainder.push_str(&text[last..]);
    (names, remainder)
}
