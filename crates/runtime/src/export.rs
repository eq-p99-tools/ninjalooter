use crate::config::Config;
use anyhow::Result;
use raid_core::{Attendance, AuctionKind, DateTime, Message, Raid};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook, Worksheet};
use std::collections::HashSet;

pub fn local(time: DateTime, cfg: &Config) -> DateTime {
    if cfg.enabled("export_time_in_eastern") {
        if let Ok(z) = time
            .to_zoned(jiff::tz::TimeZone::system())
            .and_then(|t| t.in_tz("America/New_York"))
        {
            return z.datetime();
        }
    }
    time
}
pub fn eq(time: DateTime, cfg: &Config) -> String {
    local(time, cfg)
        .strftime("%a %b %d %H:%M:%S %Y")
        .to_string()
}

/// Suggest a leaf name only. The native picker still chooses the destination.
pub fn workbook_filename(raid: &Raid, cfg: &Config, kind: &str, now: DateTime) -> String {
    let timestamped = || format!("NinjaLooter-{kind}-{}.xlsx", now.strftime("%Y%m%d-%H%M%S"));
    let pattern = cfg.options["export_filename"].trim();
    if pattern.is_empty() {
        return timestamped();
    }

    // Replay can append older ticks. Ignore ordinary /who snapshots.
    let first = raid
        .ticks
        .iter()
        .filter(|t| t.raidtick)
        .min_by_key(|t| t.time);
    let date = local(first.map_or(now, |t| t.time), cfg)
        .strftime("%Y-%m-%d")
        .to_string();
    let name = first
        .map(|t| t.name.trim())
        .filter(|n| !n.is_empty())
        .unwrap_or("Raid");
    // Limit expansion even for a malformed INI or a legacy save with an unbounded name.
    let suggested = pattern[..pattern.floor_char_boundary(256)]
        .replace("yyyy-mm-dd", &date)
        .replace("{tick1name}", &name[..name.floor_char_boundary(256)]);
    let stem = workbook_stem(&suggested);
    if stem.is_empty() {
        timestamped()
    } else {
        format!("{stem}.xlsx")
    }
}

fn workbook_stem(suggested: &str) -> String {
    let mut clean = suggested.replace(
        |c: char| {
            c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        },
        "-",
    );
    // Leave space for the folder, a possible device-name prefix and .xlsx.
    // A UTF-8 byte bound also bounds the number of Windows UTF-16 code units.
    clean.truncate(clean.floor_char_boundary(160));
    let mut stem = clean.trim_matches([' ', '.']);
    while stem.to_ascii_lowercase().ends_with(".xlsx") {
        stem = stem[..stem.len() - 5].trim_end_matches([' ', '.']);
    }
    // Windows reserves device names even when followed by an extension.
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    {
        return format!("_{stem}");
    }
    stem.to_owned()
}

pub fn tick_lines(tick: &Attendance, cfg: &Config) -> Vec<String> {
    let time = eq(tick.time, cfg);
    tick.players
        .iter()
        .filter_map(|(name, p)| {
            if cfg.enabled("restrict_export")
                && p.guild
                    .as_ref()
                    .and_then(|g| cfg.settings.guild_alliances.get(g))
                    != Some(&cfg.settings.alliance)
            {
                return None;
            }
            let mut line = format!("[{time}] [ANONYMOUS] {name}");
            if let Some(g) = p.guild.as_ref().filter(|s| !s.is_empty()) {
                line += &format!(" <{g}>");
            }
            if p.level != 0 {
                line += &format!(" {{{} {}}}", p.level, p.class);
            }
            Some(line)
        })
        .collect()
}
fn message(m: &Message, cfg: &Config) -> String {
    if let Some((_, rest)) = m.raw.split_once("] ") {
        format!("[{}] {rest}", eq(m.time, cfg))
    } else {
        m.raw.clone()
    }
}
// The Qt tick editor capped names at 32 characters before replacing separators.
// The worksheet itself has a separate 31-character limit.
pub(crate) fn tick_name(request: &str) -> String {
    request
        .chars()
        .take(32)
        .collect::<String>()
        .replace(['[', ']', ':', '?', '/', '\\'], "-")
        .replace('*', "")
}
fn unique(request: &str, used: &mut HashSet<String>) -> String {
    // Imported names can also contain characters that break worksheet XML.
    let clean = tick_name(request).replace(
        |c: char| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'),
        "-",
    );
    let clean = clean.trim_matches(['\'', ' ']);
    let base = if clean.is_empty() || clean.eq_ignore_ascii_case("history") {
        "Tick"
    } else {
        clean
    };
    let mut name: String = base.chars().take(31).collect();
    name.truncate(name.trim_end_matches('\'').len());
    if used.insert(name.to_lowercase()) {
        return name;
    }
    // Repeated numbered ticks advance the number, e.g. Sky 1, Sky 2, Sky 3.
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let (prefix, first) = match name[stem.len()..].parse::<u64>() {
        Ok(n) => (stem.to_owned(), u128::from(n) + 1),
        Err(_) => (format!("{name} "), 2),
    };
    for i in first.. {
        let suffix = i.to_string();
        let mut candidate = prefix.chars().take(31 - suffix.len()).collect::<String>();
        candidate += &suffix;
        if used.insert(candidate.to_lowercase()) {
            return candidate;
        }
    }
    unreachable!()
}
fn sheet_time(time: DateTime, cfg: &Config) -> String {
    local(time, cfg)
        .strftime("%Y.%m.%d %I.%M.%S %p")
        .to_string()
}
fn assign(times: &[DateTime], event: DateTime, before: bool) -> usize {
    if before {
        times.partition_point(|t| *t < event).saturating_sub(1)
    } else {
        times
            .partition_point(|t| *t <= event)
            .min(times.len().saturating_sub(1))
    }
}

pub fn eqdkp(r: &Raid, cfg: &Config) -> Result<Vec<u8>> {
    let mut book = Workbook::new();
    let mut used = HashSet::new();
    let sheet = book
        .add_worksheet()
        .set_name(unique("Creditt & Gratss", &mut used))?;
    sheet.set_column_width(0, 105)?;
    for (i, m) in r.creditt.iter().enumerate() {
        sheet.write_string(i as u32, 0, message(m, cfg))?;
    }
    for (i, m) in r.gratss.iter().enumerate() {
        sheet.write_string((r.creditt.len() + 1 + i) as u32, 0, message(m, cfg))?;
    }
    let mut ticks: Vec<_> = r
        .ticks
        .iter()
        .filter(|t| t.raidtick)
        .filter_map(|t| {
            let lines = tick_lines(t, cfg);
            (!lines.is_empty()).then_some((t, lines))
        })
        .collect();
    ticks.sort_by_key(|(t, _)| t.time);
    let times: Vec<_> = ticks.iter().map(|(t, _)| t.time).collect();
    let mut extra = vec![Vec::new(); ticks.len().max(1)];
    if !times.is_empty() {
        for m in &r.creditt {
            extra[assign(&times, m.time, true)].push(message(m, cfg));
        }
    }
    for a in &r.history {
        if let Some(&(winner, bid)) = a.highest().first() {
            let amount = if matches!(a.kind, AuctionKind::Dkp { .. }) {
                bid
            } else {
                0
            };
            let time = a.end.unwrap_or(a.start);
            extra[assign(&times, time, cfg.enabled("tick_before_loot"))].push(format!(
                "[{}] You say, 'LOOT:  {} {winner} {amount}'",
                eq(time, cfg),
                a.item.name
            ));
        }
    }
    if ticks.is_empty() && !extra[0].is_empty() {
        let sheet = book.add_worksheet().set_name("Loot")?;
        sheet.set_column_width(0, 105)?;
        for (i, line) in extra[0].iter().enumerate() {
            sheet.write_string(i as u32, 0, line)?;
        }
    }
    for ((tick, mut lines), additions) in ticks.into_iter().zip(extra) {
        let title = if tick.name.is_empty() {
            sheet_time(tick.time, cfg)
        } else {
            tick.name.clone()
        };
        let sheet = book.add_worksheet().set_name(unique(&title, &mut used))?;
        sheet.set_column_width(0, 105)?;
        lines.push(String::new());
        lines.extend(additions);
        for (i, line) in lines.iter().enumerate() {
            if !line.is_empty() {
                sheet.write_string(i as u32, 0, line)?;
            }
        }
    }
    Ok(book.save_to_buffer()?)
}

fn table<'a>(
    book: &'a mut Workbook,
    title: &str,
    columns: &[&str],
    count: usize,
) -> Result<&'a mut Worksheet> {
    let sheet = book.add_worksheet().set_name(title)?;
    let bold = Format::new().set_bold();
    for (i, header) in columns.iter().enumerate() {
        sheet.write_string_with_format(0, i as u16, *header, &bold)?;
        sheet.set_column_width(i as u16, if columns.len() == 1 { 105 } else { 26 })?;
    }
    sheet.set_freeze_panes(1, 0)?;
    sheet.autofilter(0, 0, count as u32, columns.len() as u16 - 1)?;
    Ok(sheet)
}
fn excel_time(t: DateTime, cfg: &Config) -> Result<ExcelDateTime> {
    Ok(ExcelDateTime::parse_from_str(
        &local(t, cfg).strftime("%Y-%m-%d %H:%M:%S").to_string(),
    )?)
}
pub fn excel(r: &Raid, cfg: &Config) -> Result<Vec<u8>> {
    let mut book = Workbook::new();
    let date = Format::new().set_num_format("m/d/yyyy h:mm:ss AM/PM");
    if !r.history.is_empty() {
        let s = table(
            &mut book,
            "Completed Auctions",
            &["time", "item", "winner", "type", "bid"],
            r.history.len(),
        )?;
        for (i, a) in r.history.iter().enumerate() {
            let row = i as u32 + 1;
            let highest = a.highest();
            s.write_datetime_with_format(
                row,
                0,
                &excel_time(a.end.unwrap_or(a.start), cfg)?,
                &date,
            )?;
            s.write_string(row, 1, &a.item.name)?;
            s.write_string(
                row,
                2,
                highest.iter().map(|e| e.0).collect::<Vec<_>>().join(", "),
            )?;
            if matches!(a.kind, AuctionKind::Dkp { .. }) {
                s.write_string(row, 3, "DKP")?;
                if let Some((_, bid)) = highest.first() {
                    s.write_number(row, 4, *bid)?;
                } else {
                    s.write_string(row, 4, "None")?;
                }
            } else {
                s.write_string(row, 3, "Random")?
                    .write_string(row, 4, "N/A")?;
            }
        }
    }
    if !r.kills.is_empty() {
        let s = table(
            &mut book,
            "Kill Times",
            &["time", "mob", "island", "zone"],
            r.kills.len(),
        )?;
        for (i, k) in r.kills.iter().enumerate() {
            let row = i as u32 + 1;
            s.write_datetime_with_format(row, 0, &excel_time(k.time, cfg)?, &date)?;
            s.write_string(row, 1, &k.name)?
                .write_string(row, 2, k.island.map_or("Other".into(), |n| n.to_string()))?
                .write_string(row, 3, k.effective_zone())?;
        }
    }
    let count = r.creditt.len() + r.gratss.len();
    if count > 0 {
        let s = table(&mut book, "Creditt & Gratss", &["creditt/gratss"], count)?;
        for (i, m) in r.creditt.iter().chain(&r.gratss).enumerate() {
            s.write_string(i as u32 + 1, 0, message(m, cfg))?;
        }
    }
    let mut attendance_counts = std::collections::HashMap::new();
    for tick in r.ticks.iter().filter(|t| !t.players.is_empty()) {
        let time = sheet_time(tick.time, cfg);
        let count = attendance_counts.entry(time.clone()).or_insert(0usize);
        let title = if *count == 0 {
            time
        } else {
            format!("{time} ({count})")
        };
        *count += 1;
        let s = table(
            &mut book,
            &title,
            &["name", "level", "class", "guild"],
            tick.players.len(),
        )?;
        for (i, (name, p)) in tick.players.iter().enumerate() {
            let row = i as u32 + 1;
            s.write_string(row, 0, name)?;
            if p.level > 0 {
                s.write_number(row, 1, p.level)?;
            }
            s.write_string(row, 2, &p.class)?.write_string(
                row,
                3,
                p.guild.as_deref().unwrap_or_default(),
            )?;
        }
    }
    Ok(book.save_to_buffer()?)
}
