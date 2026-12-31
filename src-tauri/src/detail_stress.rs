//! Opt-in Windows desktop regression. See docs/rust-port.md.
use super::*;
use std::{
    sync::mpsc::{self, Sender},
    time::Instant,
};

const ROUNDS: usize = 300;

enum Progress {
    Reply,
    Round(usize),
    Stopped(i32),
    Failed(String),
}

fn exercise(app: &AppHandle, tx: &Sender<Progress>) -> Result<()> {
    let main = app.get_webview_window("main").context("no main window")?;
    let (bid, tick) = {
        let desktop = app.state::<Desktop>();
        let s = desktop.lock();
        let raid = &s.engine.raid;
        (raid.history[0].item.id.clone(), raid.ticks[0].id.clone())
    };
    // Force the ordering once, even if the machine happens to dispatch
    // all the racing close requests between builds. Exercise failure too.
    tauri::async_runtime::block_on(open_detail(
        app.clone(),
        app.state::<Desktop>(),
        "ignored".into(),
        String::new(),
    ))
    .map_err(anyhow::Error::msg)?;
    let first = app
        .get_webview_window("detail-ignored-")
        .context("no ignored window")?;
    let desktop = app.state::<Desktop>();
    let failed = desktop.details.open(app, || {
        first.close()?;
        while !desktop.details.retiring(first.label()) {
            thread::sleep(Duration::from_millis(2));
        }
        ensure!(!first.is_visible()?, "close did not hide the window");
        anyhow::bail!("synthetic creation failure")
    });
    ensure!(
        failed.unwrap_err().to_string() == "synthetic creation failure",
        "unexpected close during creation"
    );
    wait_for_removal(app, first.label());

    let mut previous: Option<tauri::WebviewWindow> = None;
    for round in 0..ROUNDS {
        let (kind, id) = match round % 3 {
            0 => ("bid", bid.clone()),
            1 => ("attendance", tick.clone()),
            _ => ("ignored", String::new()),
        };
        // Vary which message reaches the event loop first. close() goes
        // through CloseRequested, just like the title-bar button.
        thread::scope(|scope| -> Result<()> {
            let close = scope.spawn(|| -> Result<()> {
                if let Some(old) = &previous {
                    thread::sleep(Duration::from_millis([0, 1, 4, 12, 25][round % 5]));
                    old.close()?;
                }
                Ok(())
            });
            tauri::async_runtime::block_on(open_detail(
                app.clone(),
                app.state::<Desktop>(),
                kind.into(),
                id,
            ))
            .map_err(anyhow::Error::msg)?;
            close.join().expect("close worker")?;
            Ok(())
        })?;
        if let Some(old) = previous.take() {
            wait_for_removal(app, old.label());
        }
        let details: Vec<_> = app
            .webview_windows()
            .into_iter()
            .filter(|(label, _)| label.starts_with("detail-"))
            .collect();
        ensure!(details.len() == 1, "expected one detail on round {round}");
        let (label, current) = details.into_iter().next().unwrap();
        ensure!(
            label.starts_with(&format!("detail-{kind}-")),
            "wrong detail"
        );
        ensure!(current.is_visible()?, "new detail hidden on round {round}");
        previous = Some(current);
        tx.send(Progress::Round(round + 1))?;
    }
    let last = previous.unwrap();
    last.close()?;
    wait_for_removal(app, last.label());
    main.minimize()?;
    while !main.is_minimized()? {
        thread::sleep(Duration::from_millis(20));
    }
    main.unminimize()?;
    while main.is_minimized()? {
        thread::sleep(Duration::from_millis(20));
    }
    ensure!(main.is_visible()?, "main did not restore");
    main.close()?;
    Ok(())
}

fn wait_for_removal(app: &AppHandle, label: &str) {
    while app.get_webview_window(label).is_some() {
        thread::sleep(Duration::from_millis(2));
    }
}

fn desktop(tx: Sender<Progress>) -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut session = Session::open(home.path().to_owned())?;
    session.configure([("confirm_exit".into(), "false".into())].into())?;
    let fixture = home.path().join("python_state.json");
    std::fs::write(
        &fixture,
        include_bytes!("../../ninjalooter/tests/fixtures/python_state.json"),
    )?;
    session.engine.raid = storage::Save::read(&fixture)?.raid;
    let ready = tx.clone();
    let app = tauri::Builder::default()
        .any_thread()
        .manage(Desktop::new(session))
        .on_window_event(window_event)
        .invoke_handler(tauri::generate_handler![
            super::snapshot,
            details::register_attendance_close,
            details::close_attendance,
        ])
        .setup(move |app| {
            let main = app.get_webview_window("main").unwrap();
            let probe = ready.clone();
            // A synchronous native query must round-trip to the event loop.
            // Keep this separate from both the opener and the watchdog.
            thread::spawn(move || {
                while main.inner_size().is_ok() && probe.send(Progress::Reply).is_ok() {
                    thread::sleep(Duration::from_millis(200));
                }
            });
            let handle = app.handle().clone();
            thread::spawn(move || {
                if let Err(error) = exercise(&handle, &ready) {
                    let _ = ready.send(Progress::Failed(format!("{error:#}")));
                    handle.exit(1);
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())?;
    let code = app.run_return(|_, _| {});
    tx.send(Progress::Stopped(code))?;
    Ok(())
}

#[test]
#[ignore = "opens real WebView2 windows on an interactive Windows desktop"]
fn rapid_detail_windows() {
    let (tx, rx) = mpsc::channel();
    // Never join a stuck UI thread. Run only this test in its own process.
    thread::spawn(move || {
        if let Err(error) = desktop(tx.clone()) {
            let _ = tx.send(Progress::Failed(format!("{error:#}")));
        }
    });
    let mut rounds = 0;
    let mut last_round = Instant::now();
    let started = Instant::now();
    let mut last_reply = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(Progress::Reply) => last_reply = Some(Instant::now()),
            Ok(Progress::Round(n)) => {
                rounds = n;
                last_round = Instant::now();
            }
            Ok(Progress::Stopped(code)) => {
                assert_eq!(code, 0);
                assert_eq!(rounds, ROUNDS);
                assert!(last_reply.is_some());
                return;
            }
            Ok(Progress::Failed(error)) => panic!("after {rounds} rounds: {error}"),
            Err(mpsc::RecvTimeoutError::Disconnected) => panic!("desktop thread exited early"),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if let Some(sent) = last_reply {
            assert!(
                sent.elapsed() < Duration::from_secs(10),
                "main window stopped answering after {rounds} rounds"
            );
        } else {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "no initial window reply"
            );
        }
        assert!(
            last_round.elapsed() < Duration::from_secs(30),
            "startup, detail cycle or shutdown stalled after {rounds} rounds"
        );
    }
}
