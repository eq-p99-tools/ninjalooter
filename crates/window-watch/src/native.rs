//! The watchdog's native boundary. Only probe our own main window.
//! Wait-chain diagnostics use limited queries for executable names.
#![allow(unsafe_code)]
mod chain;
pub(super) use chain::register_com;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DisableProcessWindowsGhosting, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SendMessageTimeoutW, SMTO_BLOCK, SMTO_ERRORONEXIT, WM_NULL,
};

pub(super) fn disable_ghosting() {
    // SAFETY: no arguments. Applies to the calling process until exit.
    unsafe { DisableProcessWindowsGhosting() }
}

pub(super) struct Window {
    handle: usize,
    thread: u32,
}

fn owner(handle: usize) -> Option<u32> {
    let mut pid = 0;
    // SAFETY: a borrowed HWND is an opaque User32 identifier. The output
    // points to a live u32. An invalid handle yields thread id zero.
    let thread = unsafe { GetWindowThreadProcessId(handle as _, &mut pid) };
    (thread != 0 && pid == std::process::id()).then_some(thread)
}

impl Window {
    pub(super) fn new(handle: usize) -> Option<Self> {
        Some(Self {
            handle,
            thread: owner(handle)?,
        })
    }

    pub(super) fn responds(&self, ms: u32) -> Option<bool> {
        if owner(self.handle) != Some(self.thread) {
            return None;
        }
        // SAFETY: WM_NULL carries no data and no result pointer. Even if
        // the window disappears during this call nothing borrows our stack.
        let result = unsafe {
            SendMessageTimeoutW(
                self.handle as _,
                WM_NULL,
                0,
                0,
                SMTO_BLOCK | SMTO_ERRORONEXIT,
                ms,
                std::ptr::null_mut(),
            )
        };
        (owner(self.handle) == Some(self.thread)).then_some(result != 0)
    }

    pub(super) fn wait_chain(&self) -> String {
        chain::describe(self.thread)
    }

    pub(super) fn state(&self) -> String {
        let hwnd = self.handle as windows_sys::Win32::Foundation::HWND;
        // SAFETY: both queries take the opaque handle by value and tolerate
        // destruction of the window during shutdown.
        let (visible, minimized) = unsafe { (IsWindowVisible(hwnd) != 0, IsIconic(hwnd) != 0) };
        format!(
            "ui_tid={} visible={visible} minimized={minimized}",
            self.thread
        )
    }
}
