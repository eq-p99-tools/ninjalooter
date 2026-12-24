//! Track byte positions, never deduplicate by text. EQ often emits identical lines.
//! Only in a log that starts over, look for the last line read before.
use anyhow::{Context, Result};
use raid_core::timestamp;
use serde::Serialize;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

// EQ records are short. Bound a single record independently of the log file size.
pub(crate) const MAX_LINE_BYTES: usize = 16 * 1024;
const READ_LIMIT: u64 = 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
pub struct LogFile {
    pub path: PathBuf,
    pub character: String,
    pub server: String,
    pub modified: u64,
    #[serde(skip)]
    created: Option<SystemTime>,
    #[serde(skip)]
    length: u64,
    #[serde(skip)]
    mtime: SystemTime,
}

fn describe(path: PathBuf) -> Option<LogFile> {
    // The full path must round-trip through JSON for snapshots and replay.
    path.to_str()?;
    let filename = path.file_name()?.to_str()?;
    let name = filename.to_ascii_lowercase();
    let (character, server) = name
        .strip_prefix("eqlog_")?
        .strip_suffix(".txt")?
        .split_once('_')?;
    if character.is_empty() || server.is_empty() {
        return None;
    }
    let mut character = character.to_owned();
    character.get_mut(..1)?.make_ascii_uppercase();
    let meta = path.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta.modified().ok()?;
    Some(LogFile {
        path,
        character,
        server: server.into(),
        modified: mtime
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        created: meta.created().ok(),
        length: meta.len(),
        mtime,
    })
}
pub fn files(root: &Path) -> Result<Vec<LogFile>> {
    let mut paths = vec![root.to_owned()];
    let mut result = vec![];
    while let Some(path) = paths.pop() {
        if path.is_file() {
            if let Some(file) = describe(path) {
                result.push(file);
            }
            continue;
        }
        let items = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(e) if path == root => {
                return Err(e).with_context(|| format!("Open EQ directory {}", root.display()))
            }
            Err(_) => continue,
        };
        for child in items.flatten() {
            if child.file_type().is_ok_and(|t| t.is_file() || t.is_dir()) {
                paths.push(child.path());
            }
        }
    }
    result.sort_by(|a, b| b.mtime.cmp(&a.mtime).then(a.path.cmp(&b.path)));
    Ok(result)
}
#[derive(Clone, Default)]
pub struct Tail {
    pub current: Option<LogFile>,
    known: HashMap<PathBuf, Cursor>,
    last_line: Option<String>,
    initialized: bool,
    rescan: bool,
}

#[derive(Clone, Default)]
struct Cursor {
    created: Option<SystemTime>,
    offset: u64,
    anchor: Vec<u8>,
    partial: Vec<u8>,
    discarding: bool,
    rereading: bool,
}

#[derive(Default)]
pub struct Batch {
    pub switched: bool,
    pub lines: Vec<String>,
    // Positions where a damaged record interrupted a multi-line /who or roll.
    pub(crate) gaps: Vec<usize>,
}

impl Batch {
    fn last_line(&self) -> Option<&String> {
        self.lines.iter().rfind(|line| timestamp(line).is_some())
    }

    /// Drop the lines up to the last one read before, or older than it.
    /// Return whether there can be more of them.
    fn drop_known(&mut self, last: &str) -> bool {
        let time = timestamp(last);
        let new = match self.lines.iter().rposition(|line| line == last) {
            Some(known) => Some(known + 1),
            None => self.lines.iter().position(|line| timestamp(line) >= time),
        };
        let known = new.unwrap_or(self.lines.len());
        self.lines.drain(..known);
        self.gaps.retain(|gap| *gap >= known);
        self.gaps.iter_mut().for_each(|gap| *gap -= known);
        new.is_none()
    }
}

impl Tail {
    pub fn poll(&mut self, root: &Path, auto: bool, scan: bool) -> Result<Batch> {
        let mut batch = Batch::default();
        let current = self.current.as_ref().and_then(|f| describe(f.path.clone()));
        let file = if scan || self.rescan || current.is_none() {
            let logs = files(root)?;
            let Some(newest) = logs.first() else {
                batch.switched = self.current.take().is_some();
                self.initialized = true;
                self.known.clear();
                return Ok(batch);
            };
            // Only the initial scan establishes the EOF baseline. A later
            // observation of another log is not evidence that we consumed it.
            if !self.initialized {
                for f in &logs {
                    self.known.insert(
                        f.path.clone(),
                        Cursor {
                            created: f.created,
                            offset: f.length,
                            ..Default::default()
                        },
                    );
                }
                let mut end = Cursor {
                    offset: newest.length.saturating_sub(READ_LIMIT),
                    ..Default::default()
                };
                let mut old = Batch::default();
                end.read(newest, None, &mut old)?;
                self.last_line = old.last_line().cloned();
            }
            self.rescan = false;
            match current {
                Some(c) if !auto || c.mtime >= newest.mtime => c,
                Some(c)
                    if self.known.get(&c.path).is_some_and(|cursor| {
                        cursor.created == c.created && cursor.offset < c.length
                    }) =>
                {
                    // Deliver the outgoing batch under its original character.
                    // Retry the switch on the next poll, even between scans.
                    self.rescan = true;
                    c
                }
                _ => newest.clone(),
            }
        } else {
            current.context("No active file")?
        };
        batch.switched = self
            .current
            .as_ref()
            .is_none_or(|old| old.path != file.path || old.created != file.created);
        let cursor = self.known.entry(file.path.clone()).or_default();
        if cursor.created != file.created {
            *cursor = Cursor {
                created: file.created,
                ..Default::default()
            };
        }
        cursor.read(&file, self.last_line.as_deref(), &mut batch)?;
        if let Some(line) = batch.last_line() {
            self.last_line = Some(line.clone());
        }
        self.initialized = true;
        self.current = Some(file);
        Ok(batch)
    }
}

impl Cursor {
    fn read(&mut self, file: &LogFile, last_line: Option<&str>, batch: &mut Batch) -> Result<()> {
        let mut input = File::open(&file.path)?;
        if file.length < self.offset
            || (!self.anchor.is_empty() && read_anchor(&mut input, self.offset)? != self.anchor)
        {
            self.partial.clear();
            self.discarding = false;
            self.offset = 0;
            batch.switched = true;
        }
        // Tools such as GINA trim a log or move it into a subfolder. A log that
        // starts over can hold old lines then, and only its end can be new.
        if self.offset == 0 && last_line.is_some() {
            self.offset = file.length.saturating_sub(READ_LIMIT);
            self.discarding = self.offset > 0;
            self.rereading = true;
        }
        input.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        input
            .by_ref()
            .take((file.length - self.offset).min(READ_LIMIT))
            .read_to_end(&mut bytes)?;
        let offset = self.offset + bytes.len() as u64;
        self.anchor = read_anchor(&mut input, offset)?;
        self.offset = offset;
        for chunk in bytes.split_inclusive(|b| *b == b'\n') {
            let complete = chunk.ends_with(b"\n");
            if !self.discarding {
                if self.partial.len() + chunk.len() > MAX_LINE_BYTES || chunk.contains(&0) {
                    self.partial.clear();
                    self.discarding = true;
                    batch.gaps.push(batch.lines.len());
                } else {
                    self.partial.extend_from_slice(chunk);
                }
            }
            if complete {
                if !self.discarding {
                    batch.lines.push(
                        String::from_utf8_lossy(&self.partial)
                            .trim_end_matches(['\r', '\n'])
                            .to_owned(),
                    );
                }
                self.partial.clear();
                self.discarding = false;
            }
        }
        if let Some(last) = last_line.filter(|_| self.rereading) {
            self.rereading = batch.drop_known(last);
        }
        Ok(())
    }
}

fn read_anchor(input: &mut File, end: u64) -> Result<Vec<u8>> {
    let mut data = vec![0; end.min(64) as usize];
    input.seek(SeekFrom::Start(end - data.len() as u64))?;
    input.read_exact(&mut data)?;
    Ok(data)
}

pub fn selected(root: &Path, path: &Path) -> Result<(File, String)> {
    let log = files(root)?
        .into_iter()
        .find(|f| f.path == path)
        .context("Select a current EQ log in the configured directory")?;
    Ok((File::open(path)?, log.character))
}
