#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod picker;

use anyhow::{ensure, Context, Result};
use ninjalooter_runtime::{
    actions::Action,
    config::Options,
    export, releases, replay,
    session::{Alert, Session},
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
}
impl Desktop {
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().expect("session lock")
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
    let s = state.lock();
    (Some(s.revision) != since).then(|| s.snapshot())
}
#[tauri::command]
fn get_recent_logs(state: State<Desktop>, limit: usize, min_level: String) -> Value {
    let s = state.lock();
    json!({"lines":s.logs.recent_at_level(&min_level,limit.min(25000)),"file_path":s.root.join("ninjalooter.log")})
}
#[tauri::command]
fn clear_logs(state: State<Desktop>) {
    state.lock().logs.clear();
}
#[tauri::command]
fn view(state: State<Desktop>, changes: serde_json::Map<String, Value>) {
    let mut s = state.lock();
    if let Some(v) = s.view.as_object_mut() {
        v.extend(changes);
        storage::sanitize_view(&mut s.view);
        s.changed();
    }
}
#[tauri::command]
async fn act(state: State<'_, Desktop>, action: Action) -> Reply<Option<String>> {
    background(state, move |d| {
        let text = d.lock().act(action)?;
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
fn sheet(d: &Desktop) -> Result<()> {
    let (mut cfg, root) = {
        let s = d.lock();
        (s.config.clone(), s.root.clone())
    };
    cfg.load_rules(&root)?;
    let items = cfg.settings.items.clone();
    let mut s = d.lock();
    if cfg
        .options
        .iter()
        .filter(|(k, _)| k.starts_with("min_dkp."))
        .all(|(k, v)| s.config.options[k] == *v)
    {
        s.config.settings.items = items.clone();
        s.engine.settings.items = items;
        s.revision += 1;
        s.log("INFO", "Item rules refreshed");
    }
    Ok(())
}
#[tauri::command]
async fn configure(state: State<'_, Desktop>, app: AppHandle, changes: Options) -> Reply<()> {
    background(state, move |d| {
        let plan = d.lock().configuration();
        let prepared = plan.prepare(changes)?;
        let top = {
            let mut s = d.lock();
            s.commit(prepared)?;
            s.config.enabled("always_on_top")
        };
        if let Some(w) = app.get_webview_window("main") {
            w.set_always_on_top(top)?;
        }
        if let Some(item) = app.try_state::<CheckMenuItem<tauri::Wry>>() {
            item.set_checked(top)?;
        }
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
            let mut s = d.lock();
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
    path: Option<PathBuf>,
) -> Reply<Option<String>> {
    background(state, move |d| {
        let dir = d.lock().directory();
        let root = d.lock().root.clone();
        if let Some(p) = &path {
            ensure!(
                !d.lock().config.enabled("theme.native_file_dialogs"),
                "Use the native picker"
            );
            picker::validate(&kind, p)?;
        }
        let dialog = rfd::FileDialog::new().set_parent(&window);
        match kind.as_str() {
            "directory" => {
                return Ok(path
                    .or_else(|| {
                        dialog
                            .set_title("Select Log Directory")
                            .set_directory(dir)
                            .pick_folder()
                    })
                    .map(|p| p.display().to_string()))
            }
            "sound" => {
                return Ok(path
                    .or_else(|| {
                        dialog
                            .add_filter("Alert audio", &["wav", "mp3"])
                            .pick_file()
                    })
                    .map(|p| p.display().to_string()))
            }
            "load" => {
                if let Some(p) = path.or_else(|| {
                    dialog
                        .set_directory(root)
                        .add_filter("Raid save", &["json"])
                        .pick_file()
                }) {
                    let _writer = d.writer.lock().expect("save writer");
                    d.lock().load(&p)?;
                } else {
                    return Ok(None);
                }
            }
            "clear" => {
                let _writer = d.writer.lock().expect("save writer");
                d.lock().clear()?;
            }
            "sheet" => sheet(d)?,
            "save" | "eqdkp" | "excel" => {
                let ext = picker::extension(&kind);
                let chosen = if let Some(p) = path {
                    if p.try_exists()?
                        && rfd::MessageDialog::new()
                            .set_title("Replace existing file?")
                            .set_description(format!("Replace {}?", p.display()))
                            .set_buttons(rfd::MessageButtons::YesNo)
                            .show()
                            != rfd::MessageDialogResult::Yes
                    {
                        return Ok(None);
                    }
                    Some(p)
                } else {
                    dialog
                        .add_filter("Export", &[ext])
                        .set_file_name(picker::suggestion(&kind))
                        .save_file()
                };
                if let Some(path) = chosen {
                    let (save, cfg) = {
                        let s = d.lock();
                        ensure!(s.load_error.is_none(), "Recording paused");
                        (s.saved(), s.config.clone())
                    };
                    let bytes = match kind.as_str() {
                        "save" => serde_json::to_vec(&save)?,
                        "eqdkp" => export::eqdkp(&save.raid, &cfg)?,
                        _ => export::excel(&save.raid, &cfg)?,
                    };
                    storage::atomic(&path, &bytes)?;
                    return Ok(Some(path.display().to_string()));
                } else {
                    return Ok(None);
                }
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
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
fn quit(app: &AppHandle) {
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
    if app.try_state::<CheckMenuItem<tauri::Wry>>().is_none() {
        return Err("Tray unavailable".into());
    }
    if let Some(w) = app.get_webview_window("main") {
        w.hide().map_err(|e| e.to_string())?
    }
    Ok(())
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
        .menu(&menu)
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, event| match event.id.as_ref() {
        "top" => {
            let d = app.state::<Desktop>();
            let value = !d.lock().config.enabled("always_on_top");
            let result = d
                .lock()
                .configure([("always_on_top".into(), value.to_string())].into());
            if d.report(result).is_ok() {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = d.report(w.set_always_on_top(value).map_err(Into::into));
                }
            } else if let Some(item) = app.try_state::<CheckMenuItem<tauri::Wry>>() {
                let _ = item.set_checked(!value);
            }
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
fn audio(alert: &Alert, path: &str, root: &std::path::Path) -> Result<Vec<u8>> {
    if !path.is_empty() {
        let file = root.join(path);
        if file.is_file() || !path.replace('\\', "/").starts_with("data/sounds/") {
            return Ok(std::fs::read(file)?);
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
fn monitor_step(d: &Desktop, scan: bool) -> Result<()> {
    let plan = d.lock().begin_read(scan);
    if let Some(plan) = plan {
        let result = plan.run(scan);
        d.lock().apply_read(result)?;
    }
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
    loop {
        let error = monitor_step(&d, count == 0)
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_default();
        if last_error != error {
            if !error.is_empty() {
                d.lock().log("ERROR", &error);
            }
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
                    let _ = app.emit("alert", format!("{} · {}", alert.title, alert.message));
                    let _ = app
                        .notification()
                        .builder()
                        .title(&alert.title)
                        .body(&alert.message)
                        .show();
                }
                if !alert.kind.is_empty() && cfg.enabled("alerts.audio_enabled") {
                    let result = (|| -> Result<()> {
                        let path = &cfg.options[&format!("alerts.{}", alert.kind)];
                        let bytes = audio(&alert, path, &root)?;
                        if sink.is_none() {
                            sink = Some(rodio::DeviceSinkBuilder::open_default_sink()?);
                        }
                        if let Some(device) = &sink {
                            rodio::play(device.mixer(), std::io::Cursor::new(bytes))?.detach();
                        }
                        Ok(())
                    })();
                    if let Err(e) = result {
                        d.lock().log("WARN", format!("Alert audio failed: {e}"));
                    }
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
            let session = Session::open(root()?)?;
            let handle = app.handle().clone();
            let window = handle
                .get_webview_window("main")
                .context("Missing main window")?;
            window.set_always_on_top(session.config.enabled("always_on_top"))?;
            let refresh = !session.config.options["min_dkp.sheet_url"].is_empty();
            let d = Desktop {
                session: Arc::new(Mutex::new(session)),
                replay: Default::default(),
                clipboard: Default::default(),
                updating: Default::default(),
                #[cfg(windows)]
                update_pipe: Default::default(),
                writer: Default::default(),
            };
            app.manage(d.clone());
            if let Err(e) = tray(&handle) {
                d.lock().log("WARN", format!("Tray unavailable: {e}"));
            }
            if refresh {
                let d = d.clone();
                thread::spawn(move || {
                    let _ = d.report(sheet(&d));
                });
            }
            thread::spawn(move || monitor(handle, d));
            Ok(())
        })
        .on_window_event(|w, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let d = w.state::<Desktop>();
                let confirm = d.lock().config.enabled("confirm_exit");
                if confirm
                    && rfd::MessageDialog::new()
                        .set_title("Quit NinjaLooter?")
                        .set_description("Save the raid and stop monitoring?")
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show()
                        != rfd::MessageDialogResult::Yes
                {
                    api.prevent_close();
                    return;
                }
                let _writer = d.writer.lock().expect("save writer");
                let flushed = d.lock().flush();
                if let Err(e) = flushed {
                    api.prevent_close();
                    rfd::MessageDialog::new()
                        .set_title("Could not save raid")
                        .set_description(format!("{e:#}"))
                        .show();
                };
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            get_recent_logs,
            clear_logs,
            view,
            act,
            configure,
            files,
            import_log,
            cancel_import,
            file_action,
            picker::browse_directory,
            hide_to_tray,
            wiki,
            history,
            install,
            exit_app
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        rfd::MessageDialog::new()
            .set_title("NinjaLooter failed to start")
            .set_description(format!("{e}"))
            .show();
        std::process::exit(1);
    }
}
