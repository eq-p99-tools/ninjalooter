//! A single output stream for the lifetime of the monitor, shared by all cues.
use anyhow::Result;
use ninjalooter_runtime::{config::Config, session::Alert};
use rodio::{
    cpal::traits::HostTrait, mixer::Mixer, DeviceSinkBuilder, DeviceTrait, MixerDeviceSink,
};
use std::{
    io::Cursor,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

fn audio(alert: &Alert, path: &str, root: &Path) -> Result<Vec<u8>> {
    if !path.is_empty() {
        let file = root.join(path);
        if file.is_file() || !path.replace('\\', "/").starts_with("data/sounds/") {
            return ninjalooter_runtime::storage::read_limited(&file, 32 * 1024 * 1024);
        }
    }
    let data: &[u8] = match alert.kind {
        "auction_expiring" => include_bytes!("../../data/sounds/auc_expiring.mp3"),
        "new_drop" => include_bytes!("../../data/sounds/new_drop.mp3"),
        "new_raidtick" => include_bytes!("../../data/sounds/new_raidtick.mp3"),
        _ => include_bytes!("../../data/sounds/raidtick_reminder.mp3"),
    };
    Ok(data.to_vec())
}

pub struct Output<D> {
    // Own the OS stream for as long as we feed this mixer.
    _stream: D,
    mixer: Mixer,
    failed: Arc<AtomicBool>,
}

pub fn open() -> Result<Output<MixerDeviceSink>> {
    // Install our error callback on *every* device, including a non-default
    // fallback. Each stream gets a fresh flag so late errors cannot close its successor.
    let connect = |builder: DeviceSinkBuilder| {
        let failed = Arc::new(AtomicBool::new(false));
        let flag = failed.clone();
        let stream = builder
            .with_error_callback(move |_| flag.store(true, Ordering::Release))
            .open_sink_or_fallback()?;
        Ok(Output {
            mixer: stream.mixer().clone(),
            _stream: stream,
            failed,
        })
    };
    let error = match DeviceSinkBuilder::from_default_device().and_then(connect) {
        Ok(output) => return Ok(output),
        Err(error) => error,
    };
    for device in rodio::cpal::default_host().output_devices()? {
        if device
            .description()
            .is_ok_and(|desc| desc.driver() == Some("null"))
        {
            continue;
        }
        if let Ok(output) = DeviceSinkBuilder::from_device(device).and_then(connect) {
            return Ok(output);
        }
    }
    Err(error.into())
}

pub fn play<D>(
    output: &mut Option<Output<D>>,
    cfg: &Config,
    root: &Path,
    alert: &Alert,
    open: impl FnOnce() -> Result<Output<D>>,
) -> Result<()> {
    if alert.kind.is_empty() || !cfg.enabled("alerts.audio_enabled") {
        return Ok(());
    }
    let path = &cfg.options[&format!("alerts.{}", alert.kind)];
    let bytes = audio(alert, path, root)?;
    if output
        .as_ref()
        .is_some_and(|o| o.failed.load(Ordering::Acquire))
    {
        // Release the previous audio client *before* trying to acquire a new one.
        *output = None;
    }
    let device = match output {
        Some(existing) => existing,
        None => output.insert(open()?),
    };
    rodio::play(&device.mixer, Cursor::new(bytes))?.detach();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use crate::{monitor_step, Action, Desktop, Session};
    use std::io::Write;
    use std::time::Duration;

    fn memory_output() -> Result<Output<rodio::mixer::MixerSource>> {
        let (mixer, source) = rodio::mixer::mixer(1.try_into().unwrap(), 44100.try_into().unwrap());
        Ok(Output {
            mixer,
            _stream: source,
            failed: Arc::default(),
        })
    }

    #[test]
    fn log_and_timer_alerts_mix_their_expected_sounds_with_text_off() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::write(
            root.join("ninjalooter.ini"),
            "[default]\nlogdir = .\n[alerts]\ntext_enabled = false\n",
        )?;
        let mut file = fs::File::create(root.join("eqlog_bill_green.txt"))?;
        let desktop = Desktop::new(Session::open(root.into())?);
        monitor_step(&desktop, true)?;
        let mut output = None;
        {
            let mut s = desktop.lock();
            let monitoring = s.alerts.pop().unwrap();
            assert!(monitoring.kind.is_empty());
            play(&mut output, &s.config, root, &monitoring, memory_output)?;
            assert!(output.is_none());
        }
        for line in [
            "Jim says, 'Copper Disc'",
            "Jim tells the guild, 'RAIDTICK'",
            "Players on EverQuest:",
            "---------------------------",
            "[50 Warrior] Bill (Dark Elf) <Kingdom>",
            "There are 1 player in Plane of Sky.",
        ] {
            writeln!(file, "[Sun Aug 16 22:46:32 2020] {line}")?;
        }
        monitor_step(&desktop, false)?;
        let mut s = desktop.lock();
        let id = s.engine.raid.pending[0].id.clone();
        s.act(Action::Start {
            id,
            random: false,
            minimum: Some(10),
        })?;
        let start = s.engine.raid.active[0].start;
        s.check_alerts(start.checked_add(Duration::from_secs(121))?);
        s.check_alerts(start.checked_add(Duration::from_secs(3601))?);
        // Approximate recording lengths in milliseconds, allowing for MP3 padding.
        let expected = [
            ("new_drop", "new_drop.mp3", 1331),
            ("new_raidtick", "new_raidtick.mp3", 4000),
            ("auction_expiring", "auc_expiring.mp3", 3707),
            ("raidtick_reminder", "raidtick_reminder.mp3", 4443),
        ];
        assert_eq!(s.alerts.len(), expected.len());
        for (alert, (kind, filename, milliseconds)) in s.alerts.iter().zip(expected) {
            assert_eq!(alert.kind, kind);
            let reference = fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../data/sounds")
                    .join(filename),
            )?;
            assert_eq!(audio(alert, "", root)?, reference, "{kind}");
            play(&mut output, &s.config, root, alert, memory_output)?;
            let samples = output
                .as_mut()
                .unwrap()
                ._stream
                .by_ref()
                .take(44100 * 15)
                .collect::<Vec<_>>();
            assert!(
                (samples.len() * 1000 / 44100).abs_diff(milliseconds) < 100,
                "{kind}: {} samples",
                samples.len()
            );
            assert!(samples.iter().all(|x| x.is_finite()));
            assert!(samples.iter().any(|x| x.abs() > 0.01), "{kind} is silent");
        }
        Ok(())
    }

    // Mono 16-bit PCM at the test mixer rate (44.1 kHz).
    fn short_wave(silent: bool) -> Vec<u8> {
        let mut bytes = b"RIFF\x24\x04\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x44\xac\0\0\x88\x58\x01\0\x02\0\x10\0data\0\x04\0\0".to_vec();
        for _ in 0..512 {
            bytes.extend(if silent { 0i16 } else { 4096i16 }.to_le_bytes());
        }
        bytes
    }

    fn custom(root: &Path, silent: bool) -> Result<(Config, Alert)> {
        fs::write(root.join("custom.wav"), short_wave(silent))?;
        fs::write(
            root.join("ninjalooter.ini"),
            "[alerts]\nnew_drop = custom.wav\n",
        )?;
        Ok((
            Config::open(root)?,
            Alert {
                kind: "new_drop",
                title: String::new(),
                message: String::new(),
            },
        ))
    }

    #[test]
    fn repeated_cues_release_finished_sources_and_replace_only_failed_devices() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let (mut cfg, alert) = custom(root, false)?;
        let mut output = None;
        cfg.options
            .insert("alerts.audio_enabled".into(), "false".into());
        play(&mut output, &cfg, root, &alert, memory_output)?;
        assert!(output.is_none());
        cfg.options
            .insert("alerts.audio_enabled".into(), "true".into());
        let mut opened = 0;
        for _ in 0..10_000 {
            play(&mut output, &cfg, root, &alert, || {
                opened += 1;
                memory_output()
            })?;
            let source = &mut output.as_mut().unwrap()._stream;
            let samples = source
                .by_ref()
                .take(1024)
                .filter(|x| x.abs() > 0.01)
                .count();
            // Account for the player queue's initial resampling span.
            assert!((460..=512).contains(&samples), "{samples} audible samples");
            assert_eq!(source.next(), None, "cue never drained");
        }
        assert_eq!(opened, 1);
        let old = output.as_ref().unwrap();
        let old_flag = old.failed.clone();
        old_flag.store(true, Ordering::Release);
        let err = play(&mut output, &cfg, root, &alert, || {
            assert_eq!(Arc::strong_count(&old_flag), 1, "old output still held");
            anyhow::bail!("unplugged")
        });
        assert!(err.is_err() && output.is_none());
        play(&mut output, &cfg, root, &alert, memory_output)?;
        old_flag.store(true, Ordering::Release);
        play(&mut output, &cfg, root, &alert, || {
            panic!("stale failure reopened the new output")
        })?;
        let mix = &mut output.as_mut().unwrap()._stream;
        assert!(
            mix.by_ref().take(1024).any(|x| x > 0.2),
            "overlapping cues did not mix"
        );
        fs::remove_file(root.join("custom.wav"))?;
        assert!(play(&mut output, &cfg, root, &alert, memory_output).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires an actual audio output, plays silence"]
    fn silent_device_smoke() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (cfg, alert) = custom(dir.path(), true)?;
        let mut output = None;
        let mut opened = 0;
        for _ in 0..100 {
            play(&mut output, &cfg, dir.path(), &alert, || {
                opened += 1;
                open()
            })?;
            std::thread::sleep(Duration::from_millis(3));
        }
        let device = output.unwrap();
        let sentinel = rodio::play(&device.mixer, Cursor::new(short_wave(true)))?;
        for _ in 0..300 {
            if sentinel.empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(sentinel.empty(), "device did not consume audio");
        assert!(!device.failed.load(Ordering::Acquire));
        assert_eq!(opened, 1);
        Ok(())
    }
}
