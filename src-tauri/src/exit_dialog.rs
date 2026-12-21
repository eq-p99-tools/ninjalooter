//! All quit paths go through the main window's close handler. The webview
//! supplies the answer only. Rust still decides whether to ask and flushes
//! the raid before allowing a close.
use super::{Desktop, Reply};
use tauri::{ipc::Channel, State, Window};

#[derive(Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Asking,
    Approved,
}

#[derive(Default)]
pub(super) struct ExitDialog {
    // None as a message requests confirmation. A string reports a save error.
    channel: Option<Channel<Option<String>>>,
    phase: Phase,
}

impl ExitDialog {
    pub(super) fn take_approval(&mut self) -> bool {
        if self.phase != Phase::Approved {
            return false;
        }
        self.phase = Phase::Idle;
        true
    }

    fn answer(&mut self, confirmed: bool) -> bool {
        if self.phase != Phase::Asking {
            return false;
        }
        self.phase = if confirmed {
            Phase::Approved
        } else {
            Phase::Idle
        };
        confirmed
    }
}

// The main window registers only after the themed UI mounts. Until then,
// the close handler can still use the platform's native message box.
#[tauri::command]
pub(super) fn register_exit_dialog(
    window: Window,
    state: State<'_, Desktop>,
    channel: Channel<Option<String>>,
) -> Reply<()> {
    if window.label() != "main" {
        return Err("Only the main window handles exit".into());
    }
    *state.exit_dialog.lock().unwrap() = ExitDialog {
        channel: Some(channel),
        phase: Phase::Idle,
    };
    Ok(())
}

pub(super) fn show(window: &Window, desktop: &Desktop, error: Option<String>) -> bool {
    // Tray Quit must bring the prompt into view. Do not hold any session
    // or dialog locks across native window operations.
    if window.show().is_err()
        || (window.is_minimized().unwrap_or(false) && window.unminimize().is_err())
    {
        return false;
    }
    let _ = window.set_focus();
    let channel = {
        let mut dialog = desktop.exit_dialog.lock().unwrap();
        let Some(channel) = dialog.channel.clone() else {
            return false;
        };
        dialog.phase = if error.is_some() {
            Phase::Idle
        } else {
            Phase::Asking
        };
        channel
    };
    if channel.send(error).is_err() {
        *desktop.exit_dialog.lock().unwrap() = ExitDialog::default();
        return false;
    }
    true
}

#[tauri::command]
pub(super) fn answer_exit(window: Window, state: State<'_, Desktop>, confirmed: bool) -> Reply<()> {
    if window.label() != "main" {
        return Err("Only the main window handles exit".into());
    }
    let close = state.exit_dialog.lock().unwrap().answer(confirmed);
    if close {
        if let Err(error) = window.close() {
            state.exit_dialog.lock().unwrap().take_approval();
            return Err(error.to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_requires_a_pending_prompt_and_is_consumed_even_if_saving_fails() {
        let mut dialog = ExitDialog::default();
        assert!(!dialog.answer(true));
        assert!(!dialog.take_approval());
        dialog.phase = Phase::Asking;
        assert!(!dialog.answer(false));
        assert!(!dialog.answer(true));
        assert!(!dialog.take_approval());
        dialog.phase = Phase::Asking;
        assert!(dialog.answer(true));
        assert!(!dialog.answer(true));
        assert!(dialog.take_approval());
        assert!(!dialog.take_approval());
    }
}
