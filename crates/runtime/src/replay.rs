//! Parse into an isolated raid while the live reader keeps running. Commit only a completed import.
use crate::tail;
use anyhow::{ensure, Result};
use raid_core::{DateTime, Engine, Mode, Raid, Scan, Settings};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Deserialize)]
pub struct Request {
    pub path: PathBuf,
    pub start: Option<DateTime>,
    pub end: Option<DateTime>,
    pub mode: String,
    pub source: Option<Source>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Source {
    path: PathBuf,
    len: u64,
    digest: [u8; 32],
}
#[derive(Serialize)]
pub struct Preview {
    pub source: Source,
    pub first: Option<DateTime>,
    pub last: Option<DateTime>,
    pub scan: Scan,
    pub lines: usize,
}
pub fn run(
    root: &Path,
    req: Request,
    mut settings: Settings,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<(Preview, Option<Raid>)> {
    let start = req.start.unwrap_or(DateTime::MIN);
    let end = req.end.unwrap_or(DateTime::MAX);
    ensure!(start <= end, "Start must be at or before end");
    let mode = match req.mode.as_str() {
        "scan" | "attendance" => Mode::Attendance,
        "full" => Mode::Full,
        _ => anyhow::bail!("Unknown replay mode"),
    };
    let (file, character) = tail::selected(root, &req.path)?;
    settings.operator = character;
    let mut scanner = raid_core::Scanner::default();
    let window = start..=end;
    let scan = req.mode == "scan";
    let available = file.metadata()?.len();
    let len = if scan {
        available
    } else {
        let source = req
            .source
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Scan this log before importing"))?;
        ensure!(
            source.path == req.path && source.len <= available,
            "Log changed. Scan it again."
        );
        source.len
    };
    // Hash exactly what the parser consumed, including lines outside the selected range.
    // EQ can keep appending after preview without moving the import boundary.
    let mut hash = Sha256::new();
    let mut read = BufReader::new(std::io::Read::take(file, len));
    let mut engine = Engine::new(mode, settings);
    let mut preview = Preview {
        source: Source {
            path: req.path,
            len,
            digest: [0; 32],
        },
        first: None,
        last: None,
        scan: Scan::default(),
        lines: 0,
    };
    let mut buf = vec![];
    let mut offset = 0;
    let mut previous = 0;
    loop {
        ensure!(!cancel.load(Ordering::Relaxed), "Import cancelled");
        buf.clear();
        let n = read
            .by_ref()
            .take(tail::MAX_LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut buf)?;
        ensure!(
            n <= tail::MAX_LINE_BYTES && !buf.contains(&0),
            "Oversized or binary EQ log line at byte {offset}. Check the log before importing."
        );
        if n == 0 {
            break;
        }
        offset += n as u64;
        hash.update(&buf);
        let percent = offset.saturating_mul(100) / len.max(1);
        if percent != previous {
            progress(percent);
            previous = percent;
        }
        let line = String::from_utf8_lossy(&buf);
        let Some(time) = (if scan {
            scanner.push(&line, &window)
        } else {
            raid_core::timestamp(&line)
        }) else {
            if !scan {
                engine.push_line(&line);
            }
            continue;
        };
        preview.first = Some(preview.first.unwrap_or(time).min(time));
        preview.last = Some(preview.last.unwrap_or(time).max(time));
        if !(start..=end).contains(&time) {
            continue;
        }
        preview.lines += 1;
        if !scan {
            engine.push_line(&line);
        }
    }
    ensure!(
        offset == len,
        "Log was truncated during import. Scan it again."
    );
    preview.source.digest = hash.finalize().into();
    ensure!(
        scan || req.source.as_ref() == Some(&preview.source),
        "Log changed. Scan it again."
    );
    let raid = engine.raid;
    preview.scan = if scan {
        scanner.result
    } else {
        Scan {
            total_whos: raid.ticks.len(),
            raidtick_whos: raid.ticks.iter().filter(|t| t.raidtick).count(),
            creditt_count: raid.creditt.len(),
            gratss_count: raid.gratss.len(),
        }
    };
    ensure!(!cancel.load(Ordering::Relaxed), "Import cancelled");
    Ok((preview, (req.mode != "scan").then_some(raid)))
}
