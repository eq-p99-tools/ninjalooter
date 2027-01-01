//! One synchronous, read-only snapshot for the owner of the main HWND.
//! Never log named synchronization objects or full image paths.
use std::{mem::transmute, path::Path, ptr::null_mut, sync::Once};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, FARPROC},
    System::{
        Diagnostics::Debug as wct,
        LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

pub(crate) fn register_com() {
    static INIT: Once = Once::new();
    // SAFETY: WCT takes the documented OLE32 exports with these exact
    // signatures. Keep the system DLL loaded for the life of the callbacks.
    // Missing optional callbacks leave the other wait types available.
    INIT.call_once(|| unsafe {
        let ole = LoadLibraryExW(
            windows_sys::w!("ole32.dll"),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if ole.is_null() {
            return;
        }
        let call = GetProcAddress(ole, windows_sys::s!("CoGetCallState"));
        let activation = GetProcAddress(ole, windows_sys::s!("CoGetActivationState"));
        if call.is_some() && activation.is_some() {
            wct::RegisterWaitChainCOMCallback(
                transmute::<FARPROC, wct::PCOGETCALLSTATE>(call),
                transmute::<FARPROC, wct::PCOGETACTIVATIONSTATE>(activation),
            );
        }
    });
}

pub(super) fn describe(thread: u32) -> String {
    match query(thread) {
        Ok(chain) => format!("Main window wait chain {chain}"),
        Err(code) => format!("Main window wait chain error={code}"),
    }
}

fn query(thread: u32) -> Result<String, u32> {
    let mut nodes = [wct::WAITCHAIN_NODE_INFO::default(); wct::WCT_MAX_NODE_COUNT as usize];
    let mut count = nodes.len() as u32;
    let mut cycle = 0;
    let flags =
        wct::WCT_OUT_OF_PROC_FLAG | wct::WCT_OUT_OF_PROC_CS_FLAG | wct::WCT_OUT_OF_PROC_COM_FLAG;
    // SAFETY: synchronous session, no callback or retained pointers. The
    // count is the array capacity. Capture the error before closing once.
    unsafe {
        let session = wct::OpenThreadWaitChainSession(0, None);
        if session.is_null() {
            return Err(GetLastError());
        }
        let ok = wct::GetThreadWaitChain(
            session,
            0,
            flags,
            thread,
            &mut count,
            nodes.as_mut_ptr(),
            &mut cycle,
        );
        let result = if ok == 0 { Err(GetLastError()) } else { Ok(()) };
        wct::CloseThreadWaitChainSession(session);
        result?;
    }
    Ok(render(
        &nodes[..nodes.len().min(count as usize)],
        cycle != 0,
    ))
}

fn image(pid: u32) -> String {
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    // SAFETY: request only the right to query the image, never inherit the
    // handle. The writable buffer has len UTF-16 units. Close on both paths.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return format!("image_error={}", GetLastError());
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        let error = if ok == 0 { Some(GetLastError()) } else { None };
        CloseHandle(process);
        if let Some(code) = error {
            return format!("image_error={code}");
        }
    }
    basename(&String::from_utf16_lossy(&path[..len as usize]))
}

fn basename(path: &str) -> String {
    let file = Path::new(path).file_name().unwrap_or_default();
    format!("exe={file:?}")
}

fn render(nodes: &[wct::WAITCHAIN_NODE_INFO], cycle: bool) -> String {
    let mut links = Vec::new();
    for node in nodes {
        let mut label = match node.ObjectType {
            wct::WctThreadType => {
                // SAFETY: WctThreadType selects the ThreadObject union arm.
                let thread = unsafe { node.Anonymous.ThreadObject };
                let pid = thread.ProcessId;
                format!("thread tid={} pid={pid} {}", thread.ThreadId, image(pid))
            }
            wct::WctSendMessageType => "sent message".into(),
            wct::WctComType => "COM call".into(),
            wct::WctComActivationType => "COM activation".into(),
            wct::WctCriticalSectionType => "critical section".into(),
            wct::WctMutexType => "mutex".into(),
            wct::WctThreadWaitType => "thread wait".into(),
            wct::WctProcessWaitType => "process wait".into(),
            wct::WctAlpcType => "ALPC".into(),
            wct::WctSocketIoType => "socket I/O".into(),
            wct::WctSmbIoType => "SMB I/O".into(),
            other => format!("unknown({other})"),
        };
        if node.ObjectStatus == wct::WctStatusNoAccess {
            label.push_str(" (no access)");
        }
        links.push(label);
    }
    // WCT also returns just the queried thread for unsupported waits.
    if nodes.is_empty() || (nodes.len() == 1 && nodes[0].ObjectType == wct::WctThreadType) {
        links.push("no observed wait".into());
    }
    format!("cycle={cycle} [{}]", links.join(" -> "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_only_the_executable_name_and_escape_controls() {
        assert_eq!(basename(r"C:\private\logs\app.exe"), "exe=\"app.exe\"");
        assert!(!basename("C:\\private\\app\n.exe").contains('\n'));
    }

    #[test]
    fn distinguishes_a_cycle_from_no_observed_wait() {
        let thread = wct::WAITCHAIN_NODE_INFO {
            ObjectType: wct::WctThreadType,
            Anonymous: wct::WAITCHAIN_NODE_INFO_0 {
                ThreadObject: wct::WAITCHAIN_NODE_INFO_0_1 {
                    ProcessId: std::process::id(),
                    ThreadId: 123,
                    ..Default::default()
                },
            },
            ..Default::default()
        };
        let wait = |kind| wct::WAITCHAIN_NODE_INFO {
            ObjectType: kind,
            ..Default::default()
        };
        let line = render(
            &[
                thread,
                wait(wct::WctSendMessageType),
                thread,
                wait(wct::WctComType),
                thread,
            ],
            true,
        );
        assert!(line.contains("cycle=true") && line.contains("tid=123 pid="));
        assert!(line.contains("exe=") && !line.contains('\\'));
        assert!(line.contains("sent message") && line.contains("COM call"));
        assert!(!line.contains("no observed wait"));
        assert!(render(&[thread], false).contains("no observed wait"));
        assert_eq!(render(&[], false), "cycle=false [no observed wait]");
    }
}
