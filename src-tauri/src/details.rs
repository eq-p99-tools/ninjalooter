//! WebView2 pumps window messages while Wry creates a webview. Dropping
//! another webview from that nested loop can take the same context lock
//! twice (tauri-apps/tauri#16609). Only an opener on a worker may wait.
use super::{Desktop, Reply};
use anyhow::{ensure, Result};
use std::{
    collections::{HashMap, HashSet},
    sync::{Condvar, Mutex},
};
use tauri::{ipc::Channel, AppHandle, Manager, State, Window, WindowEvent};

#[derive(Default)]
struct Queue {
    opening: bool,
    // destroy() posts a request. Keep the label until Destroyed arrives.
    retiring: HashSet<String>,
    quit: bool,
}

impl Queue {
    fn busy(&self) -> bool {
        self.opening || !self.retiring.is_empty()
    }

    fn retire(&mut self, label: &str) -> bool {
        self.retiring.insert(label.into()) && !self.opening
    }

    fn finished(&mut self) -> Vec<String> {
        self.opening = false;
        self.retiring.iter().cloned().collect()
    }

    fn request_quit(&mut self) -> bool {
        self.quit = true;
        !self.opening
    }
}

#[derive(Default)]
pub(super) struct Details {
    queue: Mutex<Queue>,
    ready: Condvar,
    editors: Mutex<HashMap<String, Channel<()>>>,
}

impl Details {
    pub(super) fn retiring(&self, label: &str) -> bool {
        self.queue.lock().unwrap().retiring.contains(label)
    }

    // Never hold a lock across a native call, including build(), hide()
    // or a channel send. Drain deferred closes even if the build failed.
    pub(super) fn open(&self, app: &AppHandle, build: impl FnOnce() -> Result<()>) -> Result<()> {
        {
            let queue = self.queue.lock().unwrap();
            let mut queue = self
                .ready
                .wait_while(queue, |q| q.busy() && !q.quit)
                .unwrap();
            ensure!(!queue.quit, "NinjaLooter is closing");
            queue.opening = true;
        }
        let result = build();
        let (pending, quit) = {
            let mut queue = self.queue.lock().unwrap();
            (queue.finished(), queue.quit)
        };
        self.ready.notify_all();
        for label in pending {
            self.destroy(app, &label);
        }
        if quit {
            super::quit(app);
        }
        result
    }

    fn hide(&self, window: &Window) -> tauri::Result<()> {
        let _activity = window_watch::RETIRE.enter();
        window.hide()?;
        let now = self.queue.lock().unwrap().retire(window.label());
        if now {
            self.destroy(window.app_handle(), window.label());
        }
        Ok(())
    }

    fn destroy(&self, app: &AppHandle, label: &str) {
        let _activity = window_watch::DESTROY.enter();
        if let Some(window) = app.get_webview_window(label) {
            match window.destroy() {
                Ok(()) => return,
                Err(error) => {
                    eprintln!("Could not remove detail window: {error}");
                    let _ = window.show();
                }
            }
        }
        self.release(label);
    }

    fn release(&self, label: &str) {
        self.queue.lock().unwrap().retiring.remove(label);
        self.ready.notify_all();
    }

    pub(super) fn event(&self, window: &Window, event: &WindowEvent) {
        let label = window.label();
        match event {
            WindowEvent::CloseRequested { api, .. } => {
                let _activity = window_watch::RETIRE.enter();
                api.prevent_close();
                if self.retiring(label) {
                    return;
                }
                let editor = self.editors.lock().unwrap().get(label).cloned();
                if let Some(channel) = editor {
                    // Keep the editor visible until the name was saved.
                    if let Err(error) = channel.send(()) {
                        eprintln!("Could not ask the attendance editor to save: {error}");
                    }
                } else if let Err(error) = self.hide(window) {
                    eprintln!("Could not hide detail window: {error}");
                }
            }
            WindowEvent::Destroyed => {
                let _activity = window_watch::DESTROY.enter();
                let editor = self.editors.lock().unwrap().remove(label);
                drop(editor);
                self.release(label);
            }
            _ => {}
        }
    }

    // Closing the owner also tears down its webviews. Retry the ordinary
    // confirmation and save path after the worker finishes opening one.
    pub(super) fn request_quit(&self) -> bool {
        self.queue.lock().unwrap().request_quit()
    }

    pub(super) fn cancel_quit(&self) {
        self.queue.lock().unwrap().quit = false;
        self.ready.notify_all();
    }
}

#[tauri::command]
pub(super) fn register_attendance_close(
    window: Window,
    state: State<'_, Desktop>,
    channel: Channel<()>,
) -> Reply<()> {
    if !window.label().starts_with("detail-attendance-") {
        return Err("Expected an attendance window".into());
    }
    let old = state
        .details
        .editors
        .lock()
        .unwrap()
        .insert(window.label().into(), channel);
    drop(old);
    Ok(())
}

#[tauri::command]
pub(super) fn close_attendance(window: Window, state: State<'_, Desktop>) -> Reply<()> {
    if !window.label().starts_with("detail-attendance-") {
        return Err("Expected an attendance window".into());
    }
    state.details.hide(&window).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_during_creation_waits_for_both_build_and_destruction() {
        let mut q = Queue {
            opening: true,
            ..Queue::default()
        };
        assert!(!q.retire("a"));
        assert!(!q.retire("a"));
        assert!(!q.retire("b"));
        assert!(!q.request_quit());
        let mut pending = q.finished();
        pending.sort();
        assert_eq!(pending, ["a", "b"]);
        assert!(q.request_quit());
        q.retiring.remove("a");
        assert!(q.busy());
        q.retiring.remove("b");
        assert!(!q.busy());
    }

    #[test]
    fn idle_close_posts_destroy_once_and_blocks_a_racing_open() {
        let mut q = Queue::default();
        assert!(q.retire("a"));
        assert!(!q.retire("a"));
        assert!(q.busy());
    }
}
