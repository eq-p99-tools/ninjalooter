//! Independent of Tauri, the session, and the log reader. All activity
//! names are fixed at compile time so no raid content reaches diagnostics.
#[cfg(windows)]
mod native;

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub struct Activity {
    name: &'static str,
    active: AtomicUsize,
}

#[must_use]
pub struct Guard(&'static Activity);

impl Activity {
    pub fn enter(&'static self) -> Guard {
        self.active.fetch_add(1, Relaxed);
        #[cfg(windows)]
        if UI.get() == Some(&std::thread::current().id()) {
            LAST_UI.store(
                ALL.iter()
                    .position(|a| std::ptr::eq(*a, self))
                    .unwrap_or(usize::MAX),
                Relaxed,
            );
        }
        Guard(self)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Relaxed);
    }
}

macro_rules! activities {
    ($($id:ident => $name:literal),+ $(,)?) => {
        $(pub static $id: Activity = Activity { name: $name, active: AtomicUsize::new(0) };)+
        static ALL: &[&Activity] = &[$(&$id),+];
    }
}

activities! {
    SETUP => "setup",
    SNAPSHOT => "snapshot",
    LOGS => "log viewer",
    VIEW => "save view",
    TRAY => "tray menu",
    FOCUS => "restore/focus",
    HIDE => "hide to tray",
    TOP => "always on top",
    OPEN => "open detail",
    BUILD => "create webview",
    RETIRE => "retire detail",
    DESTROY => "destroy detail",
    EXIT => "close main",
    FLUSH => "save on exit",
    POLL => "monitor read/apply",
    SAVE => "monitor autosave",
    TITLE => "update title",
    EMIT => "notify page",
    AUDIO => "play audio",
}

static LAST_UI: AtomicUsize = AtomicUsize::new(usize::MAX);
#[cfg(windows)]
static UI: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();

/// Includes work on background threads that may be waiting on the UI.
pub fn context() -> String {
    let last = ALL.get(LAST_UI.load(Relaxed)).map_or("unknown", |a| a.name);
    let active = ALL
        .iter()
        .filter(|a| a.active.load(Relaxed) != 0)
        .map(|a| a.name)
        .collect::<Vec<_>>();
    format!("last_ui={last:?} active={active:?}")
}

#[cfg(any(windows, test))]
mod monitor {
    use std::time::{Duration, Instant};

    pub(super) const PROBE: Duration = Duration::from_secs(1);

    #[derive(Default)]
    pub(super) struct Monitor {
        missed: Option<(Instant, String)>,
        reported: bool,
        previous_end: Option<Instant>,
    }

    impl Monitor {
        // Count unreported silence afresh. An outage already in the log
        // stays the same one until the window answers.
        fn pause(&mut self) {
            if !self.reported {
                self.missed = None;
            }
            self.previous_end = None;
        }

        // A failed Win32 call need not be a timeout. Require a continuous
        // gap, log it once, and rearm on the next successful reply.
        pub(super) fn observe(
            &mut self,
            started: Instant,
            now: Instant,
            answered: bool,
        ) -> Option<String> {
            // Sleep or a suspended process can stretch either the probe or
            // the pause between probes. Give ordinary scheduling a second
            // of slack. A long probe supplies no usable evidence either way.
            if now.duration_since(started) > PROBE * 2 {
                self.pause();
                return None;
            }
            if self
                .previous_end
                .is_some_and(|end| started.duration_since(end) > PROBE * 2)
            {
                self.pause();
            }
            self.previous_end = Some(now);
            if answered {
                let (start, _) = self.missed.take()?;
                if !std::mem::take(&mut self.reported) {
                    return None;
                }
                return Some(format!(
                    "Main window responding again after {} ms",
                    now.duration_since(start).as_millis()
                ));
            }
            let (start, first) = self
                .missed
                .get_or_insert_with(|| (started, super::context()));
            let gap = now.duration_since(*start);
            if self.reported || gap < Duration::from_secs(5) {
                return None;
            }
            self.reported = true;
            // Writing the warning and querying Windows can themselves be
            // slow. Do not mistake that work for sleep and warn twice.
            self.previous_end = None;
            Some(format!(
                "Main window not responding for {} ms, first miss ({first}), now ({})",
                gap.as_millis(),
                super::context()
            ))
        }
    }
}

/// Call on the GUI thread after acquiring the main HWND. The updater
/// process and the WebView2 child processes do not run this code.
#[cfg(windows)]
pub fn start(
    handle: usize,
    closed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    log: impl Fn(&str) + Send + 'static,
) -> std::io::Result<()> {
    use std::{
        thread,
        time::{Duration, Instant},
    };
    let window = native::Window::new(handle)
        .ok_or_else(|| std::io::Error::other("Main window unavailable"))?;
    let _ = UI.set(thread::current().id());
    native::disable_ghosting();
    thread::Builder::new()
        .name("window-watch".into())
        .spawn(move || {
            native::register_com();
            let mut monitor = monitor::Monitor::default();
            while !closed.load(Relaxed) {
                let began = Instant::now();
                let Some(ok) = window.responds(monitor::PROBE.as_millis() as u32) else {
                    return;
                };
                if closed.load(Relaxed) {
                    return;
                }
                if let Some(line) = monitor.observe(began, Instant::now(), ok) {
                    log(&format!("{line}, {}", window.state()));
                    if !ok {
                        log(&window.wait_chain());
                    }
                }
                if ok || began.elapsed() < Duration::from_millis(500) {
                    thread::sleep(monitor::PROBE);
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn one_warning_per_outage_and_one_recovery() {
        let mut monitor = monitor::Monitor::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        for s in 0..4 {
            assert!(monitor.observe(at(s), at(s + 1), false).is_none());
        }
        assert!(monitor.observe(at(4), at(4), true).is_none());
        let outer = BUILD.enter();
        let inner = BUILD.enter();
        drop(inner);
        for s in 5..9 {
            assert!(monitor.observe(at(s), at(s + 1), false).is_none());
        }
        drop(outer);
        assert!(!context().contains("create webview"));
        let _restoring = FOCUS.enter();
        let line = monitor.observe(at(9), at(10), false).unwrap();
        assert!(line.contains("5000 ms") && line.contains("create webview"));
        assert!(line.contains("restore/focus"));
        // The wait-chain query itself took three seconds.
        for s in 13..20 {
            assert!(monitor.observe(at(s), at(s + 1), false).is_none());
        }
        assert!(monitor
            .observe(at(20), at(21), true)
            .unwrap()
            .contains("16000 ms"));
        assert!(monitor.observe(at(21), at(22), true).is_none());
        for s in 22..26 {
            assert!(monitor.observe(at(s), at(s + 1), false).is_none());
        }
        assert!(monitor.observe(at(26), at(27), false).is_some());
    }

    #[test]
    fn a_slow_probe_or_sleep_neither_repeats_a_warning_nor_hides_the_recovery() {
        let mut monitor = monitor::Monitor::default();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut warnings = 0;
        // An hour of one hang, with every tenth probe delayed.
        for s in (0..3600).step_by(10) {
            for probe in 0..7 {
                let line = monitor.observe(at(s + probe), at(s + probe + 1), false);
                warnings += usize::from(line.is_some());
            }
            assert!(monitor.observe(at(s + 7), at(s + 10), false).is_none());
        }
        assert_eq!(warnings, 1);
        let line = monitor.observe(at(7200), at(7200), true).unwrap();
        assert!(line.contains("responding again"));
    }

    #[test]
    fn sleep_during_or_between_probes_requires_five_fresh_seconds() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        for suspended_probe in [Some(false), Some(true), None] {
            let mut monitor = monitor::Monitor::default();
            for s in 0..4 {
                assert!(monitor.observe(at(s), at(s + 1), false).is_none());
            }
            if let Some(answer) = suspended_probe {
                assert!(monitor.observe(at(4), at(3604), answer).is_none());
            }
            for s in 3604..3608 {
                assert!(monitor.observe(at(s), at(s + 1), false).is_none());
            }
            let warning = monitor.observe(at(3608), at(3609), false).unwrap();
            assert!(warning.contains("5000 ms"));
        }
    }
}
