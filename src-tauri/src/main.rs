#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
#[cfg(all(test, windows, feature = "custom-protocol"))]
mod detail_stress;
mod details;
mod exit_dialog;
mod replay_bounds;

use anyhow::{ensure, Context, Result};
use ninjalooter_runtime::{
    actions::Action,
    config::{load_item_rules, Options},
    export, releases, replay,
    session::Session,
    storage, tail,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    thread,
    time::Duration,
};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, State,
};
use tauri_plugin_notification::NotificationExt;
use window_watch as watch;

type Reply<T> = Result<T, String>;
#[derive(Clone)]
struct Desktop {
    session: Arc<Mutex<Session>>,
    replay: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    clipboard: Arc<Mutex<Option<arboard::Clipboard>>>,
    updating: Arc<AtomicBool>,
    #[cfg(windows)]
    update_pipe: Arc<Mutex<Option<std::process::ChildStdin>>>,
    // Always acquire before the session lock when replacing the raid on disk.
    writer: Arc<Mutex<()>>,
    // Only covers the log read and application of that batch, never UI or audio.
    reader: Arc<Mutex<()>>,
    details: Arc<details::Details>,
    exit_dialog: Arc<Mutex<exit_dialog::ExitDialog>>,
    closed: Arc<AtomicBool>,
}
impl Desktop {
    fn new(session: Session) -> Self {
        Self {
            session: Arc::new(Mutex::new(session)),
            replay: Default::default(),
            clipboard: Default::default(),
            updating: Default::default(),
            #[cfg(windows)]
            update_pipe: Default::default(),
            writer: Default::default(),
            reader: Default::default(),
            details: Default::default(),
            exit_dialog: Default::default(),
            closed: Default::default(),
        }
    }
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().expect("session lock")
    }
    fn editing(&self) -> Result<MutexGuard<'_, Session>> {
        let session = self.lock();
        ensure!(
            !self.closed.load(Ordering::Acquire),
            "NinjaLooter is closing"
        );
        Ok(session)
    }
    fn reload_items(&self) -> Result<()> {
        let root = self.lock().root.clone();
        let items = load_item_rules(&root)?;
        let mut s = self.editing()?;
        s.config.settings.items = items.clone();
        s.engine.settings.items = items;
        s.revision += 1;
        s.log("INFO", "Item rules refreshed");
        Ok(())
    }
    fn try_exit(&self, confirm: impl FnOnce() -> bool) -> Result<bool> {
        let ask = self.lock().config.enabled("confirm_exit");
        if ask && !confirm() {
            return Ok(false);
        }
        // Wait for a pending batch to reach the raid before taking the save lock.
        // Never join the monitor thread here: it can be waiting for the UI thread.
        let _saving = watch::FLUSH.enter();
        let _reader = self.reader.lock().expect("log reader");
        let _writer = self.writer.lock().expect("save writer");
        let mut session = self.lock();
        session.flush()?;
        self.closed.store(true, Ordering::Release);
        Ok(true)
    }
    fn report<T>(&self, result: Result<T>) -> Reply<T> {
        result.map_err(|e| {
            let msg = format!("{e:#}");
            self.lock().log("ERROR", &msg);
            msg
        })
    }
}
async fn background<T: Send + 'static>(
    state: State<'_, Desktop>,
    job: impl FnOnce(&Desktop) -> Result<T> + Send + 'static,
) -> Reply<T> {
    let desktop = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || desktop.report(job(&desktop)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn snapshot(state: State<Desktop>, since: Option<u64>) -> Option<Value> {
    let _activity = watch::SNAPSHOT.enter();
    let s = state.lock();
    (Some(s.revision) != since).then(|| s.snapshot())
}
#[tauri::command]
fn get_recent_logs(state: State<Desktop>, limit: usize, min_level: String) -> Value {
    let _activity = watch::LOGS.enter();
    let s = state.lock();
    json!({"lines":s.logs.recent_at_level(&min_level,limit.min(25000)),"file_path":s.root.join("ninjalooter.log")})
}
#[tauri::command]
fn clear_logs(state: State<Desktop>) {
    let _activity = watch::LOGS.enter();
    state.lock().logs.clear();
}
#[tauri::command]
fn view(state: State<Desktop>, changes: serde_json::Map<String, Value>) -> Reply<()> {
    let _activity = watch::VIEW.enter();
    let mut s = state.editing().map_err(|e| e.to_string())?;
    if let Some(v) = s.view.as_object_mut() {
        v.extend(changes);
        storage::sanitize_view(&mut s.view);
        s.changed();
    }
    Ok(())
}
#[tauri::command]
async fn act(state: State<'_, Desktop>, action: Action) -> Reply<Option<String>> {
    background(state, move |d| {
        let text = d.editing()?.act(action)?;
        if let Some(ref message) = text {
            let mut slot = d.clipboard.lock().expect("clipboard lock");
            if slot.is_none() {
                *slot = Some(
                    arboard::Clipboard::new()
                        .context("Action applied. Clipboard unavailable, use Copy to retry")?,
                );
            }
            if let Some(c) = slot.as_mut() {
                c.set_text(message.clone())
                    .context("Action applied. Could not copy, use Copy to retry")?;
            }
        }
        Ok(text)
    })
    .await
}
#[tauri::command]
async fn configure(state: State<'_, Desktop>, app: AppHandle, changes: Options) -> Reply<()> {
    background(state, move |d| {
        let plan = d.lock().configuration();
        let prepared = plan.prepare(changes)?;
        let top = {
            let mut s = d.editing()?;
            s.commit(prepared)?;
            s.config.enabled("always_on_top")
        };
        sync_always_on_top(&app, d, top);
        Ok(())
    })
    .await
}
#[tauri::command]
async fn files(state: State<'_, Desktop>) -> Reply<Vec<tail::LogFile>> {
    background(state, |d| {
        let directory = d.lock().directory();
        tail::files(&directory)
    })
    .await
}
#[tauri::command]
async fn import_log(
    state: State<'_, Desktop>,
    request: replay::Request,
    app: AppHandle,
) -> Reply<replay::Preview> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = state.replay.lock().expect("replay lock");
        if slot.is_some() {
            return Err("An import is already running".into());
        }
        *slot = Some(cancel.clone());
    }
    let slot = state.replay.clone();
    let result = background(state, move |d| {
        let (dir, settings, epoch) = {
            let s = d.lock();
            (s.directory(), s.config.settings.clone(), s.import_epoch)
        };
        let (preview, raid) = replay::run(&dir, request, settings, &cancel, |n| {
            let _ = app.emit("progress", n);
        })?;
        if let Some(raid) = raid {
            let _writer = d.writer.lock().expect("save writer");
            let mut s = d.editing()?;
            ensure!(!cancel.load(Ordering::Relaxed), "Import cancelled");
            s.merge(raid, epoch)?;
        }
        Ok(preview)
    })
    .await;
    *slot.lock().expect("replay lock") = None;
    result
}
#[tauri::command]
fn cancel_import(state: State<Desktop>) {
    if let Some(c) = state.replay.lock().expect("replay lock").as_ref() {
        c.store(true, Ordering::Relaxed);
    }
}
#[tauri::command]
async fn file_action(
    window: tauri::WebviewWindow,
    state: State<'_, Desktop>,
    kind: String,
) -> Reply<Option<String>> {
    background(state, move |d| {
        let dialog = rfd::FileDialog::new().set_parent(&window);
        match kind.as_str() {
            "directory" => {
                let dir = d.lock().directory();
                return Ok(dialog
                    .set_title("Select Log Directory")
                    .set_directory(dir)
                    .pick_folder()
                    .map(|p| p.display().to_string()));
            }
            "sound" => {
                return Ok(dialog
                    .set_title("Select Alert Sound")
                    .add_filter("Alert audio", &["wav", "mp3"])
                    .pick_file()
                    .map(|p| p.display().to_string()))
            }
            "load" => {
                let root = d.lock().root.clone();
                let Some(path) = dialog
                    .set_title("Open Statefile")
                    .set_directory(root)
                    .add_filter("Raid save", &["json"])
                    .pick_file()
                else {
                    return Ok(None);
                };
                let _writer = d.writer.lock().expect("save writer");
                d.editing()?.load(&path)?;
            }
            "clear" => {
                let _writer = d.writer.lock().expect("save writer");
                d.editing()?.clear()?;
            }
            "reload_items" => d.reload_items()?,
            "save" | "eqdkp" | "excel" => {
                let (title, filter, ext) = match kind.as_str() {
                    "excel" => ("Export to Excel", "Excel Spreadsheet", "xlsx"),
                    "eqdkp" => ("Export to EQDKPlus", "Excel Spreadsheet", "xlsx"),
                    _ => ("Save a Copy", "Raid save", "json"),
                };
                let now = ninjalooter_runtime::now();
                let filename = if kind == "save" {
                    format!("NinjaLooter-save-{}.json", now.strftime("%Y%m%d-%H%M%S"))
                } else {
                    let s = d.lock();
                    export::workbook_filename(&s.engine.raid, &s.config, &kind, now)
                };
                let Some(path) = dialog
                    .set_title(title)
                    .add_filter(filter, &[ext])
                    .set_file_name(filename)
                    .save_file()
                else {
                    return Ok(None);
                };
                let root = d.lock().root.clone();
                storage::check_destination(&root, &path, ext)?;
                let (save, cfg) = {
                    let s = d.lock();
                    ensure!(s.load_error.is_none(), "Recording paused");
                    (s.saved(), s.config.clone())
                };
                let bytes = match kind.as_str() {
                    "save" => save.encode()?,
                    "eqdkp" => export::eqdkp(&save.raid, &cfg)?,
                    _ => export::excel(&save.raid, &cfg)?,
                };
                storage::atomic(&path, &bytes)?;
                return Ok(Some(path.display().to_string()));
            }
            _ => anyhow::bail!("Unknown file action"),
        }
        Ok(Some("Done".into()))
    })
    .await
}
#[tauri::command]
fn wiki(item: String) -> Reply<()> {
    let path = raid_core::wiki_path(&item).ok_or("No wiki link for this item")?;
    open::that(format!("https://wiki.project1999.com{path}")).map_err(|e| e.to_string())
}
#[tauri::command]
fn open_release_link(url: String) -> Reply<()> {
    let url = tauri::Url::parse(&url).map_err(|e| e.to_string())?;
    if url.origin().ascii_serialization() != "https://github.com"
        || !url.username().is_empty()
        || url.password().is_some()
        || !url
            .path()
            .to_ascii_lowercase()
            .starts_with("/eq-p99-tools/ninjalooter/")
    {
        return Err("Expected a NinjaLooter repository link".into());
    }
    open::that(url.as_str()).map_err(|e| e.to_string())
}

fn bid_window(item: &str) -> (String, f64, f64) {
    (format!("Bid Detail - {item}"), 400., 400.)
}

#[tauri::command]
async fn open_detail(
    app: AppHandle,
    state: State<'_, Desktop>,
    kind: String,
    id: String,
) -> Reply<()> {
    background(state, move |d| {
        let (title, width, height, top) = {
            let s = d.lock();
            let raid = &s.engine.raid;
            let (title, width, height) = match kind.as_str() {
                "bid" => {
                    let a = raid
                        .active
                        .iter()
                        .chain(&raid.history)
                        .find(|a| a.item.id == id)
                        .context("Missing auction")?;
                    bid_window(&a.item.name)
                }
                "attendance" => {
                    let t = raid
                        .ticks
                        .iter()
                        .find(|t| t.id == id)
                        .context("Missing attendance record")?;
                    (
                        format!(
                            "Attendance Record: {}",
                            t.time.strftime("%Y-%m-%d %H:%M:%S")
                        ),
                        520.,
                        800.,
                    )
                }
                "ignored" if id.is_empty() => (
                    "Ignored Auctions (Double Click to Restore)".into(),
                    616.,
                    600.,
                ),
                _ => anyhow::bail!("Unknown detail window"),
            };
            (title, width, height, s.config.enabled("always_on_top"))
        };
        // Legacy saves can contain arbitrary strings in place of UUIDs.
        let key: String = id.bytes().fold(String::new(), |mut out, byte| {
            use std::fmt::Write;
            write!(out, "{byte:02x}").unwrap();
            out
        });
        let label = format!("detail-{kind}-{key}");
        let _opening = watch::OPEN.enter();
        d.details.open(&app, || {
            if let Some(existing) = app.get_webview_window(&label) {
                existing.show()?;
                existing.unminimize()?;
                existing.set_focus()?;
                return Ok(());
            }
            let main = app
                .get_webview_window("main")
                .context("Missing main window")?;
            let _creating = watch::BUILD.enter();
            tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::default())
                .parent(&main)?
                .title(title)
                .inner_size(width, height)
                .always_on_top(top)
                .build()?;
            Ok(())
        })
    })
    .await
}

#[tauri::command]
async fn history(state: State<'_, Desktop>) -> Reply<releases::History> {
    background(state, |_| releases::fetch()).await
}
fn executable() -> Result<PathBuf> {
    if cfg!(target_os = "linux") {
        if let Some(path) = std::env::var_os("APPIMAGE") {
            return Ok(path.into());
        }
    }
    Ok(std::env::current_exe()?)
}
#[tauri::command]
async fn install(state: State<'_, Desktop>, tag: String) -> Reply<String> {
    background(state, move |d| {
        ensure!(
            !cfg!(debug_assertions),
            "Updates are disabled in development builds"
        );
        ensure!(
            !d.updating.swap(true, Ordering::SeqCst),
            "Update already in progress or installed"
        );
        let result = install_verified(d, tag);
        if result.is_err() {
            d.updating.store(false, Ordering::SeqCst);
        }
        result
    })
    .await
}
fn install_verified(d: &Desktop, tag: String) -> Result<String> {
    let info = releases::fetch()?
        .update
        .filter(|v| v.tag == tag)
        .context("Release changed. Refresh updates.")?;
    let bytes = releases::download(&info)?;
    let root = {
        let _writer = d.writer.lock().expect("save writer");
        let mut s = d.lock();
        s.flush()?;
        s.root.clone()
    };
    if cfg!(target_os = "macos") {
        let dmg = root.join(info.filename);
        storage::atomic(&dmg, &bytes)?;
        open::that(dmg)?;
        return Ok(
            "Verified disk image opened. Quit NinjaLooter and drag the new app into Applications."
                .to_owned(),
        );
    }
    ensure!(
        !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some(),
        "Use the AppImage for updates"
    );
    let current = executable()?;
    #[cfg(windows)]
    {
        let (backup, pipe) = releases::windows::defer(&current, &bytes)?;
        *d.update_pipe.lock().expect("update pipe") = Some(pipe);
        Ok(format!("Verified {tag}. Quit NinjaLooter to finish installing, then reopen it. Backup saved at {}",backup.display()))
    }
    #[cfg(not(windows))]
    {
        let backup = releases::stage(&current, &bytes)?.publish(&current)?;
        Ok(format!(
            "Installed {tag}. Quit and reopen NinjaLooter to use it. Backup saved at {}",
            backup.display()
        ))
    }
}
fn focus(app: &AppHandle) {
    let _activity = watch::FOCUS.enter();
    for (label, window) in app.webview_windows() {
        if label.starts_with("detail-") && !app.state::<Desktop>().details.retiring(&label) {
            let _ = window.show();
        }
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
fn quit(app: &AppHandle) {
    let _activity = watch::EXIT.enter();
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.close();
    }
}
#[tauri::command]
fn exit_app(app: AppHandle) {
    quit(&app);
}
#[tauri::command]
fn hide_to_tray(app: AppHandle) -> Reply<()> {
    let _activity = watch::HIDE.enter();
    if app.try_state::<CheckMenuItem<tauri::Wry>>().is_none() {
        return Err("Tray unavailable".into());
    }
    for w in app.webview_windows().into_values() {
        w.hide().map_err(|e| e.to_string())?
    }
    Ok(())
}
fn sync_always_on_top(app: &AppHandle, d: &Desktop, top: bool) {
    let _activity = watch::TOP.enter();
    // The preference is committed already. A child can close between enumeration
    // and the OS call. Keep updating the other windows and the tray either way.
    for (label, window) in app.webview_windows() {
        if let Err(e) = window.set_always_on_top(top) {
            d.lock().log(
                "WARN",
                format!("Could not set Always On Top for {label}: {e}"),
            );
        }
    }
    if let Some(item) = app.try_state::<CheckMenuItem<tauri::Wry>>() {
        if let Err(e) = item.set_checked(top) {
            d.lock()
                .log("WARN", format!("Could not update tray checkbox: {e}"));
        }
    }
}
fn tray(app: &AppHandle) -> tauri::Result<()> {
    let initial = app
        .state::<Desktop>()
        .lock()
        .config
        .enabled("always_on_top");
    let top = CheckMenuItem::with_id(app, "top", "Always On Top", true, initial, None::<&str>)?;
    let update = MenuItem::with_id(app, "update", "Check for Updates", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &top,
            &PredefinedMenuItem::separator(app)?,
            &update,
            &PredefinedMenuItem::separator(app)?,
            &exit,
        ],
    )?;
    let mut tray = TrayIconBuilder::new()
        .tooltip(concat!("NinjaLooter ", env!("CARGO_PKG_VERSION")))
        .menu(&menu)
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "top" => {
            let _activity = watch::TRAY.enter();
            let d = app.state::<Desktop>();
            let result = d.editing().and_then(|mut s| {
                let value = !s.config.enabled("always_on_top");
                s.configure([("always_on_top".into(), value.to_string())].into())
            });
            let _ = d.report(result);
            let top = d.lock().config.enabled("always_on_top");
            sync_always_on_top(app, &d, top);
        }
        "quit" => quit(app),
        "update" => {
            focus(app);
            let _ = app.emit("check-update", ());
        }
        _ => (),
    })
    .on_tray_icon_event(|tray, event| {
        if matches!(
            event,
            tauri::tray::TrayIconEvent::Click {
                button: tauri::tray::MouseButton::Left,
                button_state: tauri::tray::MouseButtonState::Up,
                ..
            }
        ) {
            focus(tray.app_handle())
        }
    })
    .build(app)?;
    app.manage(top);
    Ok(())
}
fn monitor_step(d: &Desktop, scan: bool) -> Result<()> {
    let poll = watch::POLL.enter();
    let reader = d.reader.lock().expect("log reader");
    if d.closed.load(Ordering::Acquire) {
        return Ok(());
    }
    let plan = d.lock().begin_read(scan);
    if let Some(plan) = plan {
        let result = plan.run(scan);
        d.lock().apply_read(result)?;
    }
    drop(reader);
    drop(poll);
    let _saving = watch::SAVE.enter();
    let _writer = d.writer.lock().expect("save writer");
    let pending = d.lock().autosave();
    if let Some((revision, save, root)) = pending {
        save.write(&root)?;
        d.lock().saved_revision(revision);
    }
    Ok(())
}
fn monitor(app: AppHandle, d: Desktop) {
    let root = d.lock().root.clone();
    let mut count = 0;
    let mut sink = None;
    let mut last_error = String::new();
    let mut title_label = String::new();
    while !d.closed.load(Ordering::Acquire) {
        let error = monitor_step(&d, count == 0)
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default();
        if last_error != error {
            if !error.is_empty() {
                d.lock().log("ERROR", &error);
            }
            let _activity = watch::EMIT.enter();
            let _ = app.emit("monitor-failure", &error);
            last_error = error;
        }
        let (alerts, cfg, title_change) = {
            let mut s = d.lock();
            let alerts = std::mem::take(&mut s.alerts);
            let cfg = (!alerts.is_empty()).then(|| s.config.clone());
            let label = s.monitor_label();
            let change = (label != title_label).then(|| label.to_owned());
            (alerts, cfg, change)
        };
        // Updating a native window can block on the UI thread. Release the session lock first.
        if let Some(label) = title_change {
            let _activity = watch::TITLE.enter();
            if let Some(window) = app.get_webview_window("main") {
                let title = format!(
                    "NinjaLooter EQ Raid Manager v{} - {label}",
                    env!("CARGO_PKG_VERSION")
                );
                if window.set_title(&title).is_ok() {
                    title_label = label;
                }
            }
        }
        count = (count + 1) % 5;
        if let Some(cfg) = cfg {
            for alert in alerts {
                if cfg.enabled("alerts.text_enabled") {
                    let _activity = watch::EMIT.enter();
                    let _ = app.emit("alert", format!("{} · {}", alert.title, alert.message));
                    let _ = app
                        .notification()
                        .builder()
                        .title(&alert.title)
                        .body(&alert.message)
                        .show();
                }
                let _activity = watch::AUDIO.enter();
                if let Err(e) = audio::play(&mut sink, &cfg, &root, &alert) {
                    d.lock().log("WARN", format!("Alert audio failed: {e}"));
                }
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
}
fn root() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("NINJALOOTER_HOME") {
        return Ok(dir.into());
    }
    if cfg!(target_os = "macos") {
        return Ok(
            PathBuf::from(std::env::var_os("HOME").context("Missing home directory")?)
                .join("Library/Application Support/NinjaLooter"),
        );
    }
    Ok(executable()?
        .parent()
        .context("Missing executable directory")?
        .to_owned())
}
fn startup_failed(error: impl std::fmt::Display) -> ! {
    rfd::MessageDialog::new()
        .set_title("NinjaLooter failed to start")
        .set_description(format!("{error:#}"))
        .show();
    std::process::exit(1)
}

fn window_event(w: &tauri::Window, event: &tauri::WindowEvent) {
    if w.label().starts_with("detail-") {
        w.state::<Desktop>().details.event(w, event);
        return;
    }
    if w.label() != "main" {
        return;
    }
    if matches!(event, tauri::WindowEvent::Destroyed) {
        let _activity = watch::EXIT.enter();
        for (label, child) in w.app_handle().webview_windows() {
            if label.starts_with("detail-") {
                let _ = child.destroy();
            }
        }
    }
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        let _activity = watch::EXIT.enter();
        let d = w.state::<Desktop>();
        if !d.details.request_quit() {
            api.prevent_close();
            return;
        }
        let approved = d.exit_dialog.lock().unwrap().take_approval();
        let result = d.try_exit(|| {
            if approved {
                return true;
            }
            if exit_dialog::show(w, &d, None) {
                // Cancel the OS close until the user answers in the webview.
                return false;
            }
            rfd::MessageDialog::new()
                .set_parent(w)
                .set_title("Confirm Exit")
                .set_description("Do you really want to close this application?")
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show()
                == rfd::MessageDialogResult::Ok
        });
        if !matches!(result, Ok(true)) {
            d.details.cancel_quit();
            api.prevent_close();
        }
        if let Err(e) = result {
            if exit_dialog::show(w, &d, Some(format!("{e:#}"))) {
                return;
            }
            rfd::MessageDialog::new()
                .set_parent(w)
                .set_title("Could not save raid")
                .set_description(format!("{e:#}"))
                .show();
        };
    }
}

#[cfg(windows)]
fn watch_main(window: &tauri::WebviewWindow, d: &Desktop) -> Result<()> {
    let root = d.lock().root.clone();
    watch::start(window.hwnd()?.0 as usize, d.closed.clone(), move |line| {
        ninjalooter_runtime::session::window_diagnostic(
            &root,
            &format!("{line}, version={}", env!("CARGO_PKG_VERSION")),
        );
    })?;
    Ok(())
}

fn main() {
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == releases::windows::FINISH)
    {
        if let Err(e) = releases::windows::finish() {
            rfd::MessageDialog::new()
                .set_title("Update failed")
                .set_description(format!("The current version was kept. {e:#}"))
                .show();
        }
        return;
    }
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| focus(app)))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // Tauri panics on errors returned by setup. Report bad local files
            // before starting the monitor or writing any settings.
            let mut session = match root().and_then(Session::open) {
                Ok(session) => session,
                Err(e) => startup_failed(e),
            };
            if let Err(e) = session.apply_startup_version() {
                session.log("WARN", format!("Could not record startup version: {e:#}"));
            }
            let handle = app.handle().clone();
            let window = handle
                .get_webview_window("main")
                .context("Missing main window")?;
            let top = session.config.enabled("always_on_top");
            let d = Desktop::new(session);
            #[cfg(windows)]
            if let Err(error) = watch_main(&window, &d) {
                d.lock()
                    .log("WARN", format!("Window watchdog unavailable: {error}"));
            }
            let _setup = watch::SETUP.enter();
            window.set_always_on_top(top)?;
            app.manage(d.clone());
            if let Err(e) = tray(&handle) {
                d.lock().log("WARN", format!("Tray unavailable: {e}"));
            }
            thread::spawn(move || monitor(handle, d));
            Ok(())
        })
        .on_window_event(window_event)
        .invoke_handler(tauri::generate_handler![
            snapshot,
            open_detail,
            details::register_attendance_close,
            details::close_attendance,
            open_release_link,
            replay_bounds::replay_bounds,
            get_recent_logs,
            clear_logs,
            view,
            act,
            configure,
            files,
            import_log,
            cancel_import,
            file_action,
            hide_to_tray,
            wiki,
            history,
            install,
            exit_dialog::register_exit_dialog,
            exit_dialog::answer_exit,
            exit_app
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        startup_failed(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    #[test]
    fn qt_launch_size_and_bid_window_contract() {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let main = &config["app"]["windows"][0];
        assert_eq!(
            (main["width"].as_u64(), main["height"].as_u64()),
            (Some(855), Some(800))
        );
        let reference: Value = serde_json::from_str(include_str!(
            "../../ninjalooter/tests/fixtures/bid_detail.json"
        ))
        .unwrap();
        for (kind, name) in [("dkp", "Belt of Iniquity"), ("roll", "Platinum Disc")] {
            let (title, width, height) = bid_window(name);
            assert_eq!(reference[kind]["title"], title);
            assert_eq!(reference[kind]["size"][0].as_f64(), Some(width));
            assert_eq!(reference[kind]["size"][1].as_f64(), Some(height));
        }
    }

    fn desktop(dir: &std::path::Path) -> (Desktop, fs::File) {
        let file = fs::File::create(dir.join("eqlog_bill_green.txt")).unwrap();
        fs::write(dir.join("ninjalooter.ini"), "[default]\nlogdir = .\n").unwrap();
        let d = Desktop::new(Session::open(dir.to_owned()).unwrap());
        monitor_step(&d, true).unwrap();
        (d, file)
    }

    #[test]
    fn local_item_refresh_survives_settings_saves_and_invalid_replacements() {
        let dir = tempfile::tempdir().unwrap();
        let (d, _log) = desktop(dir.path());
        let path = dir.path().join("item_data.json");
        let bundled = d.lock().engine.settings.items.clone();
        let save = d
            .lock()
            .configuration()
            .prepare([("min_dkp.default".into(), "33".into())].into())
            .unwrap();
        fs::write(&path, r#"{"Copper Disc":{"min_dkp":13}}"#).unwrap();
        d.reload_items().unwrap();
        d.lock().commit(save).unwrap();
        let items = d.lock().engine.settings.items.clone();
        assert_eq!(items["copper disc"].min_dkp, Some(13));
        fs::write(&path, "invalid json").unwrap();
        assert!(d.reload_items().is_err());
        assert!(Arc::ptr_eq(&items, &d.lock().engine.settings.items));
        fs::remove_file(path).unwrap();
        d.reload_items().unwrap();
        assert!(Arc::ptr_eq(&bundled, &d.lock().engine.settings.items));
    }

    #[test]
    fn final_save_waits_for_an_in_flight_log_batch_and_closes_the_edit_gate() {
        let dir = tempfile::tempdir().unwrap();
        let (d, mut log) = desktop(dir.path());
        writeln!(log, "[Sun Aug 16 22:48:00 2020] Bill -> Mary: creditt Bill").unwrap();
        let reader = d.reader.lock().unwrap();
        let plan = d.lock().begin_read(false).unwrap();
        let completed = plan.run(false);
        let other = d.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let close = thread::spawn(move || {
            other.try_exit(|| {
                tx.send(()).unwrap();
                true
            })
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // The confirmation callback runs without either the reader or session lock.
        d.lock().apply_read(completed).unwrap();
        drop(reader);
        assert!(close.join().unwrap().unwrap());
        let saved = storage::Save::load(dir.path()).unwrap();
        assert_eq!(saved.raid.creditt[0].user, "Bill");
        assert!(d.editing().is_err());
        writeln!(log, "[Sun Aug 16 22:49:00 2020] Ted -> Mary: creditt Ted").unwrap();
        monitor_step(&d, false).unwrap();
        assert_eq!(d.lock().engine.raid.creditt.len(), 1);
    }

    #[test]
    fn cancelling_or_failing_to_save_keeps_monitoring_until_retry_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let (d, mut log) = desktop(dir.path());
        assert!(!d.try_exit(|| false).unwrap());
        writeln!(log, "[Sun Aug 16 22:48:00 2020] Bill -> Mary: creditt Bill").unwrap();
        monitor_step(&d, false).unwrap();
        assert_eq!(d.lock().engine.raid.creditt.len(), 1);
        let path = dir.path().join(storage::NATIVE);
        fs::create_dir(&path).unwrap();
        assert!(d.try_exit(|| true).is_err());
        fs::remove_dir(path).unwrap();
        writeln!(log, "[Sun Aug 16 22:49:00 2020] Ted -> Mary: creditt Ted").unwrap();
        monitor_step(&d, false).unwrap();
        d.editing()
            .unwrap()
            .configure([("confirm_exit".into(), "false".into())].into())
            .unwrap();
        assert!(d.try_exit(|| panic!("confirmation disabled")).unwrap());
        let saved = storage::Save::load(dir.path()).unwrap();
        assert_eq!(
            saved
                .raid
                .creditt
                .iter()
                .map(|m| m.user.as_str())
                .collect::<Vec<_>>(),
            ["Bill", "Ted"]
        );
    }
}
