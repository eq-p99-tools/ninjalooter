//! Line-oriented parity probe. Pass an absolute, disposable profile directory.
//! Wait for the first poll reply before appending to its synthetic EQ logs.
use anyhow::{ensure, Context, Result};
use ninjalooter_runtime::{actions::Action, export, now, session::Session, storage, tail};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, Write},
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Command {
    Poll,
    Act { action: Action },
    Export,
    Quit,
}

fn open(root: &Path) -> Result<Session> {
    ensure!(
        root.is_absolute() && root.join("ninjalooter.ini").is_file(),
        "Expected an absolute test profile with ninjalooter.ini"
    );
    let mut session = Session::open(root.to_owned())?;
    ensure!(
        session
            .directory()
            .canonicalize()?
            .starts_with(root.canonicalize()?),
        "Keep test logs inside the test profile"
    );
    // Attach before the caller starts writing. A restart deliberately skips
    // existing lines, just like opening a saved raid in the desktop app.
    read(&mut session, true)?;
    Ok(session)
}

fn read(session: &mut Session, scan: bool) -> Result<()> {
    let plan = session
        .begin_read(scan)
        .context("Cannot read while recording is paused")?;
    session.apply_read(plan.run(scan))
}

fn poll(session: &mut Session) -> Result<()> {
    // Tail reads at most 1 MiB per step. A switch first drains the old
    // character and needs another step to select and drain the new log.
    // Bound the steps by the file sizes at the start of this command.
    let files = tail::files(&session.directory())?;
    let current = session.tail.current.as_ref().map(|f| &f.path);
    let mut steps = 1;
    for (index, file) in files.iter().enumerate() {
        if index == 0 || Some(&file.path) == current {
            steps += file.path.metadata()?.len().div_ceil(1024 * 1024);
        }
    }
    for step in 0..steps {
        read(session, step == 0)?;
    }
    session.check_alerts(now());
    Ok(())
}

fn run(session: &mut Session, command: Command) -> Result<Value> {
    let mut clipboard = None;
    match command {
        Command::Poll => poll(session)?,
        Command::Act { action } => clipboard = session.act(action)?,
        Command::Export => {
            let raid = &session.engine.raid;
            let cfg = &session.config;
            storage::atomic(&session.root.join("excel.xlsx"), &export::excel(raid, cfg)?)?;
            storage::atomic(&session.root.join("eqdkp.xlsx"), &export::eqdkp(raid, cfg)?)?;
        }
        Command::Quit => {}
    }
    session.flush()?;
    let alerts = session
        .alerts
        .drain(..)
        .map(|a| json!({"kind":a.kind,"title":a.title,"message":a.message}))
        .collect::<Vec<_>>();
    Ok(json!({
        "snapshot": session.snapshot(), "clipboard": clipboard, "alerts": alerts,
        "logs": {"lines": session.logs.recent_at_level("INFO", 25000), "file_path": session.root.join("ninjalooter.log")}
    }))
}

fn main() -> Result<()> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("Usage: raid_probe PROFILE")?,
    );
    let mut session = open(&root)?;
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let command = serde_json::from_str::<Command>(&line?);
        let quit = matches!(command, Ok(Command::Quit));
        let reply = command
            .map_err(anyhow::Error::from)
            .and_then(|c| run(&mut session, c))
            .unwrap_or_else(|e| json!({"error":format!("{e:#}")}));
        writeln!(stdout, "{reply}")?;
        stdout.flush()?;
        if quit {
            break;
        }
    }
    Ok(())
}
