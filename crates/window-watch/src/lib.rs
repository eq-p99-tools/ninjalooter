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

    #[derive(Default)]
    pub(super) struct Monitor {
        missed: Option<(Instant, String)>,
        reported: bool,
    }

    impl Monitor {
        // A failed Win32 call need not be a timeout. Require a continuous
        // gap, log it once, and rearm on the next successful reply.
        pub(super) fn observe(
            &mut self,
            started: Instant,
            now: Instant,
            answered: bool,
        ) -> Option<String> {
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
            let mut monitor = monitor::Monitor::default();
            while !closed.load(Relaxed) {
                let began = Instant::now();
                let Some(ok) = window.responds(1000) else {
                    return;
                };
                if closed.load(Relaxed) {
                    return;
                }
                if let Some(line) = monitor.observe(began, Instant::now(), ok) {
                    log(&format!("{line}, {}", window.state()));
                }
                if ok || began.elapsed() < Duration::from_millis(500) {
                    thread::sleep(Duration::from_secs(1));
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
        assert!(monitor.observe(start, at(4), false).is_none());
        assert!(monitor.observe(at(4), at(4), true).is_none());
        let outer = BUILD.enter();
        let inner = BUILD.enter();
        drop(inner);
        assert!(monitor.observe(at(5), at(9), false).is_none());
        drop(outer);
        assert!(!context().contains("create webview"));
        let _restoring = FOCUS.enter();
        let line = monitor.observe(at(9), at(10), false).unwrap();
        assert!(line.contains("5000 ms") && line.contains("create webview"));
        assert!(line.contains("restore/focus"));
        assert!(monitor.observe(at(10), at(20), false).is_none());
        assert!(monitor
            .observe(at(20), at(21), true)
            .unwrap()
            .contains("16000 ms"));
        assert!(monitor.observe(at(21), at(22), true).is_none());
        assert!(monitor.observe(at(22), at(27), false).is_some());
    }
}
