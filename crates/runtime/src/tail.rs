//! Track byte positions, never deduplicate by text. EQ often emits identical lines.
use anyhow::{Context, Result};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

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
#[derive(Default)]
pub struct Tail {
    pub current: Option<LogFile>,
    known: HashMap<PathBuf, (Option<SystemTime>, u64)>,
    initialized: bool,
    offset: u64,
    anchor: Vec<u8>,
    partial: Vec<u8>,
}

#[derive(Default)]
pub struct Batch {
    pub switched: bool,
    pub lines: Vec<String>,
}

impl Tail {
    pub fn poll(&mut self, root: &Path, auto: bool, scan: bool) -> Result<Batch> {
        let mut batch = Batch::default();
        let current = self.current.as_ref().and_then(|f| describe(f.path.clone()));
        let file = if scan || current.is_none() {
            let logs = files(root)?;
            let Some(newest) = logs.first() else {
                batch.switched = self.current.take().is_some();
                self.initialized = true;
                self.known.clear();
                return Ok(batch);
            };
            let file = match current {
                Some(c) if !auto || c.mtime >= newest.mtime => c,
                _ => newest.clone(),
            };
            for f in &logs {
                if f.path != file.path {
                    self.known.insert(f.path.clone(), (f.created, f.length));
                }
            }
            file
        } else {
            current.context("No active file")?
        };
        let mut input = File::open(&file.path)?;
        let same = self
            .current
            .as_ref()
            .is_some_and(|old| old.path == file.path && old.created == file.created);
        if !same {
            batch.switched = true;
            self.offset = if !self.initialized {
                file.length
            } else {
                self.known
                    .get(&file.path)
                    .filter(|(created, len)| *created == file.created && *len <= file.length)
                    .map(|v| v.1)
                    .unwrap_or_default()
            };
            self.anchor.clear();
            self.partial.clear();
        }
        self.initialized = true;
        if file.length < self.offset
            || (!self.anchor.is_empty() && read_anchor(&mut input, self.offset)? != self.anchor)
        {
            self.partial.clear();
            self.offset = 0;
            batch.switched = true;
        }
        input.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        input.by_ref().take(1024 * 1024).read_to_end(&mut bytes)?;
        let offset = self.offset + bytes.len() as u64;
        self.anchor = read_anchor(&mut input, offset)?;
        self.offset = offset;
        self.known.insert(file.path.clone(), (file.created, offset));
        self.current = Some(file);
        self.partial.extend(bytes);
        let mut start = 0;
        for (i, ch) in self.partial.iter().enumerate() {
            if *ch == b'\n' {
                batch.lines.push(
                    String::from_utf8_lossy(&self.partial[start..i])
                        .trim_end_matches('\r')
                        .to_owned(),
                );
                start = i + 1;
            }
        }
        self.partial.drain(..start);
        if self.partial.len() > 1024 * 1024 {
            self.partial.clear();
            anyhow::bail!("Discarded oversized incomplete EQ log line")
        }
        Ok(batch)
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
