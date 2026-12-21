//! Read an EQ log without modifying the installation or contacting any services.
use raid_core::{Engine, Mode, Settings};
use std::io::{self, BufRead, BufReader};
use std::{env, fs::File};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let path = args.next().ok_or("expected an EQ log file path")?;
    let mode = match args.next().as_deref().and_then(|s| s.to_str()) {
        None | Some("full") => Mode::Full,
        Some("attendance") => Mode::Attendance,
        _ => return Err("mode must be full or attendance".into()),
    };
    let mut engine = Engine::new(mode, Settings::default());
    let mut reader = BufReader::new(File::open(path)?);
    let mut buf = Vec::new();
    while reader.read_until(b'\n', &mut buf)? != 0 {
        engine.push_line(&String::from_utf8_lossy(&buf));
        buf.clear();
    }
    serde_json::to_writer_pretty(io::stdout().lock(), &engine.raid)?;
    Ok(())
}
