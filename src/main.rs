#![windows_subsystem = "windows"]

mod bars;
mod cli;
mod config;
mod glaze;
mod keymap;
mod log;
mod platform;
mod state;
mod ui;
mod zoom;

use std::{
    process::{Command, ExitCode},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::Duration,
};

use anyhow::Context as _;

use gpui::{App, AppContext as _, AsyncApp, QuitMode};

use config::Config;
use glaze::client::Request;
use platform::{
    audio, cloak, icons,
    instance::{self, Lock, QuitEvent, SwitcherEvent},
    maximized::Watcher,
    stats, tray, window,
};
use state::{AppState, Update};
fn main() -> ExitCode {
    cli::run()
}

/// `tczbar start`：顯示狀態列直到被要求結束或 GlazeWM 結束。
fn run_bar() -> anyhow::Result<()> {
    // GlazeWM 重新啟動時，舊的執行個體可能還在收尾，因此等一段時間。
    let Some(lock) = Lock::acquire(instance::BAR, Duration::from_secs(5))? else {
        tracing::info!("tczbar 已在執行");
        return Ok(());
    };
    let quit = QuitEvent::create().context("無法建立結束事件")?;
    let switcher = SwitcherEvent::create()
        .inspect_err(|error| tracing::error!("無法建立視窗選擇器事件：{error}"))
        .ok();
    let config = config::load();

    let (updates, received) = async_channel::unbounded();
    let client = glaze::client::start(updates.clone(), config.layout(), config.restore_workspaces);
    let sender = updates.clone();
    thread::spawn(move || {
        quit.wait();
        let _ = sender.try_send(Update::Exit);
    });
    if let Some(switcher) = switcher {
        let sender = updates.clone();
        thread::spawn(
            move || {
                while switcher.wait() && sender.try_send(Update::Switcher).is_ok() {}
            },
        );
    }
    let sender = updates.clone();
    let tray = tray::start(move |command| {
        let _ = sender.try_send(Update::Tray(command));
    });

    let requests = client.requests;
    let restore_workspaces = client.restore_workspaces;
    let restart = Arc::new(AtomicBool::new(false));
    let restart_requested = restart.clone();
    gpui_platform::application()
        .with_assets(ui::theme::Assets)
        // 睡眠或拔掉螢幕時可能暫時沒有任何視窗，不可因此結束。
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx| {
            let app = Startup {
                config,
                requests,
                restore_workspaces,
                restart: restart_requested,
            };
            start(app, updates, received, cx)
        });

    if let Some(tray) = tray {
        tray.stop();
    }
    window::hide_thread_windows();
    // 先讓出執行個體，重新啟動的 GlazeWM 可以立刻開啟新的狀態列。
    drop(lock);
    // mutex 已釋放，新行程不會誤判為已在執行。
    if restart.load(Ordering::Relaxed) {
        std::env::current_exe()
            .and_then(|exe| Command::new(exe).arg("start").spawn())
            .context("無法重新啟動")?;
    }
    // `quit` 可能比 `application_exiting` 早一點到（shutdown_commands 先執行）。
    if client.exiting.recv_timeout(Duration::from_secs(1)).is_ok() {
        let managed = client.managed.lock().map(|m| m.clone()).unwrap_or_default();
        cloak::restore_after_glazewm(managed);
    }
    Ok(())
}

/// GPUI 啟動時需要的資料。
struct Startup {
    config: Config,
    requests: Sender<Request>,
    restore_workspaces: Arc<AtomicBool>,
    /// 系統匣要求重新啟動。
    restart: Arc<AtomicBool>,
}

fn start(
    startup: Startup,
    updates: async_channel::Sender<Update>,
    received: async_channel::Receiver<Update>,
    cx: &mut App,
) {
    let Startup {
        config,
        requests,
        restore_workspaces,
        restart,
    } = startup;
    ui::theme::load_fonts(cx);
    let layout = config.layout();

    let sender = updates.clone();
    let icon_requests = icons::start(move |icons| sender.try_send(Update::Icons(icons)).is_ok());
    let sender = updates.clone();
    let audio = audio::start(move |volume| sender.try_send(Update::Volume(volume)).is_ok());
    stats::start(move |sample| {
        let update = match sample {
            stats::Sample::Usage { cpu, memory } => Update::Usage { cpu, memory },
            stats::Sample::Clock(clock) => Update::Clock(clock),
        };
        updates.try_send(update).is_ok()
    });

    let state = cx.new(|_| {
        let mut state = AppState::new(requests, icon_requests, Some(audio));
        state.config = config.clone();
        state.restore_workspaces = restore_workspaces;
        state
    });

    let watcher = Watcher::start(layout.reserved())
        .inspect_err(|error| tracing::error!("無法啟動最大化修正：{error:#}"))
        .ok()
        .map(Rc::new);
    if let Some(watcher) = watcher.clone() {
        cx.on_app_quit(move |_| {
            watcher.stop();
            async {}
        })
        .detach();
    }

    let app_state = state.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Ok(update) = received.recv().await {
            cx.update(|cx| {
                match update {
                    Update::Exit | Update::Tray(tray::Command::Quit) => return cx.quit(),
                    Update::Tray(tray::Command::Restart) => {
                        restart.store(true, Ordering::Relaxed);
                        return cx.quit();
                    }
                    Update::Tray(tray::Command::Settings) => {
                        return ui::settings::open(None, app_state.clone(), cx);
                    }
                    Update::Switcher => return ui::switcher::open(None, app_state.clone(), cx),
                    _ => {}
                }
                // 各狀態列自行比對內容，沒有改變就不重繪。
                let unused = app_state.update(cx, |app, cx| {
                    cx.notify();
                    app.apply(update)
                });
                for image in unused {
                    cx.drop_image(image, None);
                }
            });
        }
    })
    .detach();

    let settings = bars::Settings {
        layout,
        dock_expanded: config.dock_expanded,
        state,
    };
    cx.spawn(async move |cx: &mut AsyncApp| bars::watch_monitors(settings, watcher, cx).await)
        .detach();
}
