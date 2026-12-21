use crate::{background, Desktop, Reply};
use ninjalooter_runtime::tail;
use raid_core::{timestamp, DateTime};
use std::{
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
};
use tauri::State;

#[tauri::command]
pub async fn replay_bounds(
    state: State<'_, Desktop>,
    path: PathBuf,
) -> Reply<Option<(DateTime, DateTime)>> {
    background(state, move |d| {
        let directory = d.lock().directory();
        let (mut file, _) = tail::selected(&directory, &path)?;
        Ok(bounds(&mut file)?)
    })
    .await
}

// Sample the ends rather than scanning a multi-gigabyte active log on dialog open.
// Leave the date fields blank if either sample lacks a usable timestamp. A manual
// scan still reads the entire file and returns the true minimum and maximum.
fn bounds(file: &mut (impl Read + Seek)) -> std::io::Result<Option<(DateTime, DateTime)>> {
    const SAMPLE: usize = 64 * 1024;
    let len = file.seek(SeekFrom::End(0))?;
    let size = len.min(SAMPLE as u64) as usize;
    let mut buf = vec![0; size];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut buf)?;
    let first = String::from_utf8_lossy(&buf).lines().find_map(timestamp);
    if len > size as u64 {
        file.seek(SeekFrom::Start(len - size as u64))?;
        file.read_exact(&mut buf)?;
    }
    let last = String::from_utf8_lossy(&buf)
        .lines()
        .rev()
        .find_map(timestamp);
    Ok(first.zip(last).filter(|(start, end)| start <= end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn sample_log_bounds_without_requiring_clean_utf8_or_a_final_newline() {
        let first = "[Sun Aug 16 22:46:29 2020] Hello";
        let last = "[Sun Aug 16 22:55:00 2020] Bye";
        let mut bytes = b"\xff\n".to_vec();
        bytes.extend(first.as_bytes());
        bytes.push(b'\n');
        bytes.resize(200_000, b'x');
        bytes.push(b'\n');
        bytes.extend(last.as_bytes());
        assert_eq!(
            bounds(&mut Cursor::new(bytes)).unwrap(),
            timestamp(first).zip(timestamp(last))
        );
        assert_eq!(
            bounds(&mut Cursor::new(first)).unwrap(),
            timestamp(first).zip(timestamp(first))
        );
        for text in ["", "not a log", &format!("{last}\n{first}")] {
            assert!(bounds(&mut Cursor::new(text)).unwrap().is_none());
        }
    }
}
